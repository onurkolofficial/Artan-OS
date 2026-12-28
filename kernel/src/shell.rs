//! # Artan OS Interactive Shell (`kernel/src/shell.rs`)
//!
//! Evaluates interactive commands for both the Artan UI Desktop Terminal window
//! and headless/fallback consoles via the [`ShellSink`] output trait.
//! Supports native Artan OS directory navigation (`cd`, `pwd`, `ls`, `cat`,
//! `write`, `mkdir`, `rm`, `disk`), Ring 3 ELF64 execution (`run`, `hello`,
//! `sysinfo`, `listdir`), and scheduler/memory diagnostics.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::{self, Write};
use core::sync::atomic::{AtomicI32, Ordering};

use crate::arch::{self, syscall};
use crate::drivers::{ahci, keyboard, mouse, rtc, timer};
use crate::framebuffer::RgbColor;
use crate::fs::{self, fat, VfsNodeKind};
use crate::memory::{heap, pmm};
use crate::security;
use crate::serial_println;
use crate::sync::IrqSpinLock;
use crate::task;
use crate::ui;

/// Abstract terminal surface receiving colored text and clear requests from the shell.
pub trait ShellSink {
    fn set_color(&mut self, fg: RgbColor);
    fn write_text(&mut self, s: &str);
    fn clear(&mut self);
}

/// Adapter implementing `core::fmt::Write` over any [`ShellSink`].
struct SinkWriter<'a, S: ShellSink + ?Sized>(&'a mut S);

impl<S: ShellSink + ?Sized> Write for SinkWriter<'_, S> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.0.write_text(s);
        Ok(())
    }
}

/// Persistent current working directory (`cwd`) of the interactive shell.
static SHELL_CWD: IrqSpinLock<String> = IrqSpinLock::new(String::new());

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
fn locate_elf_binary(prog: &str) -> Option<String> {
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
fn launch_elf_internal(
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
fn launch_elf_path(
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

static LAST_EXIT_CODE: AtomicI32 = AtomicI32::new(0);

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

    let text_primary = RgbColor::new(230, 237, 243);
    let ok_green = RgbColor::new(63, 185, 80);
    let dir_cyan = RgbColor::new(88, 166, 255);
    let warn_amber = RgbColor::new(210, 153, 34);

    match cmd {
        "help" | "?" => {
            let code = crate::help::dispatch_help(rest, sink);
            LAST_EXIT_CODE.store(code, Ordering::Relaxed);
        }
        "pwd" => {
            let cwd = current_dir();
            sink.set_color(dir_cyan);
            let _ = writeln!(SinkWriter(sink), "{}", cwd);
            serial_println!("[PWD] {}", cwd);
        }
        "cd" => {
            let target = if rest.is_empty() {
                String::from("/")
            } else {
                resolve_path(rest)
            };
            if fs::dir_exists(&target) {
                let rel = target.trim_matches('/');
                let mut cwd = SHELL_CWD.lock();
                cwd.clear();
                cwd.push_str(rel);
                drop(cwd);
                serial_println!("[CD] -> {}", current_dir());
            } else {
                sink.set_color(warn_amber);
                let _ = writeln!(SinkWriter(sink), "cd: directory not found '{}'", target);
            }
        }
        "ls" => {
            let target = if rest.is_empty() {
                current_dir()
            } else {
                resolve_path(rest)
            };
            match fs::list_dir(&target) {
                Ok(entries) => {
                    if entries.is_empty() {
                        sink.set_color(text_primary);
                        let _ = writeln!(SinkWriter(sink), "(empty directory)");
                    } else {
                        for entry in &entries {
                            match entry.kind {
                                VfsNodeKind::Directory => {
                                    sink.set_color(dir_cyan);
                                    let _ = writeln!(SinkWriter(sink), "  [DIR]  {}/", entry.name);
                                    serial_println!("[LS {}] DIR  {}/", target, entry.name);
                                }
                                VfsNodeKind::Symlink => {
                                    sink.set_color(ok_green);
                                    let _ = writeln!(
                                        SinkWriter(sink),
                                        "  [LINK] {:<20} ({} B)",
                                        entry.name, entry.size
                                    );
                                    serial_println!(
                                        "[LS {}] LINK {} ({} B)",
                                        target,
                                        entry.name,
                                        entry.size
                                    );
                                }
                                VfsNodeKind::File => {
                                    sink.set_color(text_primary);
                                    let _ = writeln!(
                                        SinkWriter(sink),
                                        "  [FILE] {:<20} ({} B)",
                                        entry.name, entry.size
                                    );
                                    serial_println!(
                                        "[LS {}] FILE {} ({} B)",
                                        target,
                                        entry.name,
                                        entry.size
                                    );
                                }
                            }
                        }
                    }
                }
                Err(err) => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "ls error: {}", err);
                }
            }
        }
        "cat" => {
            if rest.is_empty() {
                sink.set_color(warn_amber);
                let _ = writeln!(SinkWriter(sink), "Usage: cat <path>");
                return None;
            }
            let target = resolve_path(rest);
            match fs::read_file(&target) {
                Ok(bytes) => {
                    if let Ok(text) = core::str::from_utf8(&bytes) {
                        sink.set_color(text_primary);
                        let preview = if text.len() > 512 { &text[..512] } else { text };
                        sink.write_text(preview);
                        if !preview.ends_with('\n') {
                            sink.write_text("\n");
                        }
                        serial_println!("[CAT {}] {}", target, preview.trim_end());
                    } else {
                        sink.set_color(ok_green);
                        let head_len = bytes.len().min(8);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Binary file ({} bytes), header={:02X?}",
                            bytes.len(),
                            &bytes[..head_len]
                        );
                    }
                }
                Err(err) => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "cat error: {}", err);
                }
            }
        }
        "write" => {
            let (raw_path, content) = match rest.find(' ') {
                Some(idx) => (&rest[..idx], &rest[idx + 1..]),
                None => ("", ""),
            };
            if raw_path.is_empty() {
                sink.set_color(warn_amber);
                let _ = writeln!(SinkWriter(sink), "Usage: write /Data/Temp/<file> <text>");
                return None;
            }
            let target = resolve_path(raw_path);
            let mut payload = String::from(content);
            payload.push('\n');
            match fs::write_file(&target, payload.as_bytes()) {
                Ok(()) => {
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Wrote {} bytes to {}",
                        payload.len(),
                        target
                    );
                    serial_println!("[WRITE] {} ({} bytes)", target, payload.len());
                }
                Err(err) => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "write error: {}", err);
                }
            }
        }
        "mkdir" => {
            if rest.is_empty() {
                sink.set_color(warn_amber);
                let _ = writeln!(SinkWriter(sink), "Usage: mkdir <path>");
                return None;
            }
            let target = resolve_path(rest);
            match fs::create_dir(&target) {
                Ok(()) => {
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Created directory {}", target);
                }
                Err(err) => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "mkdir error: {}", err);
                }
            }
        }
        "rm" => {
            if rest.is_empty() {
                sink.set_color(warn_amber);
                let _ = writeln!(SinkWriter(sink), "Usage: rm <path>");
                return None;
            }
            let target = resolve_path(rest);
            match fs::remove(&target) {
                Ok(()) => {
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Removed {}", target);
                }
                Err(err) => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "rm error: {}", err);
                }
            }
        }
        "run" | "exec" => {
            if rest.is_empty() {
                sink.set_color(warn_amber);
                let _ = writeln!(SinkWriter(sink), "Usage: run <app_or_path> [args]");
                return None;
            }
            let (app, app_args) = match rest.find(' ') {
                Some(idx) => (&rest[..idx], rest[idx + 1..].trim()),
                None => (rest, ""),
            };
            let (found, pid) = launch_elf_internal(app, app_args, sink, blocking_fg);
            if !found {
                sink.set_color(warn_amber);
                let _ = writeln!(SinkWriter(sink), "Application not found: '{}'", app);
            }
            return pid;
        }
        "sync" => {
            ui::request_save_all_states();
            match fs::sync() {
                Ok(()) => {
                    let io = ahci::io_stats();
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Disk cache & app states synced (read={}s, written={}s, flushes={})",
                        io.sectors_read, io.sectors_written, io.flushes
                    );
                }
                Err(err) => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "sync error: {}", err);
                }
            }
        }
        "panel" => {
            if rest.is_empty() {
                let cur = ui::panel::current_mode();
                let fl = ui::panel::is_floating();
                let dm = ui::panel::current_dock_mode();
                let dw = ui::panel::current_dock_width();
                let da = ui::panel::current_dock_align();
                sink.set_color(dir_cyan);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Active Panel: {} ({}), floating={}, dock={}, width={}, align={} | Config: {}",
                    cur.as_cfg_str(),
                    cur.label(),
                    fl,
                    dm.as_cfg_str(),
                    dw.as_cfg_str(),
                    da.as_cfg_str(),
                    ui::panel::DESKTOP_CFG_PATH
                );
                sink.set_color(text_primary);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Usage: panel <top|bottom|both | float [on|off] | dock <icon|title> | dockwidth <full|content> | dockalign <left|center|right>>"
                );
            } else if rest.eq_ignore_ascii_case("float") || rest.eq_ignore_ascii_case("floating") {
                let next = !ui::panel::is_floating();
                ui::request_panel_floating(next);
                sink.set_color(ok_green);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Floating panel mode -> {}",
                    if next { "ON (Floating)" } else { "OFF (Docked)" }
                );
            } else if let Some(arg) = rest.strip_prefix("float ") {
                if let Some(fl) = ui::constants::parse_bool_flag(arg) {
                    ui::request_panel_floating(fl);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Floating panel mode -> {}",
                        if fl { "ON (Floating)" } else { "OFF (Docked)" }
                    );
                } else {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "Usage: panel float <on | off>");
                }
            } else if let Some(arg) = rest
                .strip_prefix("dock ")
                .or_else(|| rest.strip_prefix("dockbar "))
            {
                if let Some(dm) = ui::panel::DockDisplayMode::from_name(arg) {
                    ui::request_dock_mode(dm);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Dockbar mode -> '{}' ({})",
                        dm.as_cfg_str(),
                        dm.label()
                    );
                } else {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "Usage: panel dock <icon | title>");
                }
            } else if let Some(arg) = rest
                .strip_prefix("dockwidth ")
                .or_else(|| rest.strip_prefix("width "))
            {
                if let Some(dw) = ui::panel::DockWidthMode::from_name(arg) {
                    ui::request_dock_width(dw);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Dockbar width -> '{}' ({})",
                        dw.as_cfg_str(),
                        dw.label()
                    );
                } else {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "Usage: panel dockwidth <full | content>");
                }
            } else if let Some(arg) = rest
                .strip_prefix("dockalign ")
                .or_else(|| rest.strip_prefix("align "))
            {
                if let Some(da) = ui::panel::DockAlignment::from_name(arg) {
                    ui::request_dock_align(da);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Dockbar alignment -> '{}' ({})",
                        da.as_cfg_str(),
                        da.label()
                    );
                } else {
                    sink.set_color(warn_amber);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Usage: panel dockalign <left | center | right>"
                    );
                }
            } else if let Some(arg) = rest
                .strip_prefix("kbd ")
                .or_else(|| rest.strip_prefix("keyboard "))
            {
                if let Some(en) = ui::constants::parse_bool_flag(arg) {
                    ui::set_panel_show_kbd(en);
                    let state_lbl = if en {
                        crate::i18n::tr("common.on", "On")
                    } else {
                        crate::i18n::tr("common.off", "Off")
                    };
                    let msg = crate::i18n::tr_fmt(
                        "settings.panel.status_kbd",
                        "Panel keyboard indicator: {val}",
                        &[("val", &state_lbl)],
                    );
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "{}", msg);
                } else {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "Usage: panel kbd <on | off>");
                }
            } else if let Some(arg) = rest
                .strip_prefix("battery ")
                .or_else(|| rest.strip_prefix("batpct "))
            {
                if let Some(en) = ui::constants::parse_bool_flag(arg) {
                    ui::set_panel_show_battery_pct(en);
                    let state_lbl = if en {
                        crate::i18n::tr("common.on", "On")
                    } else {
                        crate::i18n::tr("common.off", "Off")
                    };
                    let msg = crate::i18n::tr_fmt(
                        "settings.panel.status_bat_pct",
                        "Panel battery percentage: {val}",
                        &[("val", &state_lbl)],
                    );
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "{}", msg);
                } else {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "Usage: panel battery <on | off>");
                }
            } else if let Some(mode) = ui::panel::PanelMode::from_name(rest) {
                ui::request_panel_mode(mode);
                sink.set_color(ok_green);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Panel layout -> '{}' ({})",
                    mode.as_cfg_str(),
                    mode.label()
                );
            } else {
                sink.set_color(warn_amber);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Unknown panel option '{}'. Choose: top, bottom, both, float [on|off]",
                    rest
                );
            }
        }
        "open" => {
            if rest.is_empty() {
                sink.set_color(warn_amber);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Usage: open <app | /vfs/path>  (apps: terminal, filemanager, monitor, settings, devices, uikit, notepad, photos, clock, video, media, archive, capture, calculator)"
                );
                return None;
            }
            let (first, tail) = match rest.split_once(' ') {
                Some((a, b)) => (a.trim(), b.trim()),
                None => (rest.trim(), ""),
            };
            let apps = &crate::constants::PATH.APP;
            let direct_app = match first.to_ascii_lowercase().as_str() {
                "notepad" | "editor" => Some(apps.NOTEPAD),
                "photos" | "image" => Some(apps.PHOTOS),
                "clock" => Some(apps.CLOCK),
                "video" => Some(apps.VIDEO),
                "media" | "music" => Some(apps.MEDIA),
                "archive" | "zip" | "tar" => Some(apps.ARCHIVE),
                "capture" => Some(apps.CAPTURE),
                "camera" | "cam" => Some("/System/Apps/camera.artapp"),
                "calculator" | "calc" => Some("/System/Apps/calculator.artapp"),
                _ => None,
            };
            if let Some(pkg) = direct_app {
                let resolved_arg = if tail.is_empty() {
                    String::new()
                } else {
                    resolve_path(tail)
                };
                match crate::task::artapp::spawn_artapp_from_vfs(pkg, &resolved_arg) {
                    Ok((pid, _)) => {
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "Opened {} (PID={})", pkg, pid);
                    }
                    Err(e) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Failed to open {}: {}", pkg, e);
                    }
                }
            } else if let Some(kind) = ui::lifecycle::BuiltinAppKind::from_name(rest) {
                ui::request_spawn_app(kind);
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "Opening window: {:?}", kind);
            } else if !first.contains('/')
                && matches!(resolve_in_paths(first), Some((_, false)))
            {
                if let Some((pkg, false)) = resolve_in_paths(first) {
                    let resolved_arg = if tail.is_empty() {
                        String::new()
                    } else {
                        resolve_path(tail)
                    };
                    match crate::task::artapp::spawn_artapp_from_vfs(&pkg, &resolved_arg) {
                        Ok((pid, _)) => {
                            sink.set_color(ok_green);
                            let _ = writeln!(SinkWriter(sink), "Opened {} (PID={})", pkg, pid);
                        }
                        Err(e) => {
                            sink.set_color(warn_amber);
                            let _ = writeln!(SinkWriter(sink), "Failed to open {}: {}", pkg, e);
                        }
                    }
                }
            } else {
                // Phase 19D: MIME file-type association launch for any VFS file or directory path!
                let path = resolve_path(rest);
                let low = path.to_ascii_lowercase();
                let assoc: Option<(&'static str, &str)> = if low.ends_with(".artapp") {
                    None
                } else if fs::dir_exists(&path) {
                    Some((apps.FILE_MANAGER, path.as_str()))
                } else if crate::image::is_supported_extension(&path) {
                    Some((apps.PHOTOS, path.as_str()))
                } else if crate::video::is_video_extension(&path) {
                    Some((apps.VIDEO, path.as_str()))
                } else if crate::audio::is_audio_extension(&path) {
                    Some((apps.MEDIA, path.as_str()))
                } else if low.ends_with(".zip") || low.ends_with(".tar") {
                    Some((apps.ARCHIVE, path.as_str()))
                } else if fs::read_file(&path).is_ok() {
                    Some((apps.NOTEPAD, path.as_str()))
                } else {
                    None
                };

                if low.ends_with(".artapp") {
                    match crate::task::artapp::spawn_artapp_from_vfs(&path, "") {
                        Ok((pid, _)) => {
                            sink.set_color(ok_green);
                            let _ = writeln!(SinkWriter(sink), "Launched {} (PID={})", path, pid);
                        }
                        Err(e) => {
                            sink.set_color(warn_amber);
                            let _ = writeln!(SinkWriter(sink), "Launch error: {}", e);
                        }
                    }
                } else if !fs::dir_exists(&path) {
                    if let Some(handler) = crate::ui::file_assoc::resolve_file_handler(&path) {
                        match crate::ui::file_assoc::launch_with_handler(&handler, &path) {
                            Ok(pid) => {
                                sink.set_color(ok_green);
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "Opened '{}' (PID={})",
                                    path,
                                    pid
                                );
                            }
                            Err(e) => {
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "Launch error: {}", e);
                            }
                        }
                    } else if fs::read_file(&path).is_ok() {
                        crate::ui::shell_svc::queue_action(
                            crate::ui::shell_svc::ShellPendingAction::OpenPath(path.clone()),
                        );
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Opening '{}' (Open With dialog)...",
                            path
                        );
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Unknown app or file '{}'. Try: notepad, photos, clock, video, media, archive, settings, terminal, filemanager, devices",
                            rest
                        );
                    }
                } else if let Some((pkg, arg)) = assoc {
                    match crate::task::artapp::spawn_artapp_from_vfs(pkg, arg) {
                        Ok((pid, _)) => {
                            sink.set_color(ok_green);
                            let _ = writeln!(SinkWriter(sink), "Opened '{}' via {} (PID={})", path, pkg, pid);
                        }
                        Err(e) => {
                            sink.set_color(warn_amber);
                            let _ = writeln!(SinkWriter(sink), "MIME launch error: {}", e);
                        }
                    }
                } else {
                    sink.set_color(warn_amber);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Unknown app or file '{}'. Try: notepad, photos, clock, video, media, archive, settings, terminal, filemanager, devices",
                        rest
                    );
                }
            }
        }
        "theme" | "tema" => {
            if rest.is_empty() {
                let cur = ui::theme::current_theme_mode();
                let acc = ui::ipc::current_shared_theme().accent;
                sink.set_color(dir_cyan);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Active Theme: {} ({}) Accent: #{:06X} | Usage: theme <dark|light|toggle|accent #RRGGBB|accent default>",
                    cur.as_cfg_str(),
                    cur.label(),
                    acc & 0x00FF_FFFF
                );
            } else if let Some(arg) = rest.strip_prefix("accent").map(str::trim) {
                if arg.is_empty() {
                    let acc = ui::ipc::current_shared_theme().accent;
                    sink.set_color(dir_cyan);
                    let _ = writeln!(SinkWriter(sink), "Accent: #{:06X}", acc & 0x00FF_FFFF);
                } else if arg.eq_ignore_ascii_case("default") || arg.eq_ignore_ascii_case("reset") {
                    ui::request_accent_color(None);
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Accent color reset to theme default.");
                } else if let Some(rgb) = ui::theme::parse_hex_rgb24(arg) {
                    ui::request_accent_color(Some(rgb));
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Accent color updated -> #{:06X}", rgb);
                } else {
                    sink.set_color(warn_amber);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Invalid accent color '{}'. Use #RRGGBB or 'default'.",
                        arg
                    );
                }
            } else if rest.eq_ignore_ascii_case("toggle") {
                let next = ui::theme::current_theme_mode().toggle();
                ui::request_theme_mode(next);
                sink.set_color(ok_green);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Theme switched -> '{}' ({})",
                    next.as_cfg_str(),
                    next.label()
                );
            } else if let Some(tmode) = ui::theme::ThemeMode::from_name(rest) {
                ui::request_theme_mode(tmode);
                sink.set_color(ok_green);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Theme switched -> '{}' ({})",
                    tmode.as_cfg_str(),
                    tmode.label()
                );
            } else {
                sink.set_color(warn_amber);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Unknown theme '{}'. Choose: dark, light, toggle",
                    rest
                );
            }
        }
        "start" | "menu" => {
            let trimmed = rest.trim();
            if trimmed.is_empty() {
                ui::request_toggle_start_menu();
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "Toggled Artan Start Menu.");
            } else {
                let mut upd = ui::PendingLauncherUpdate {
                    open: None,
                    display: None,
                    view: None,
                    sort: None,
                    icon_size: None,
                };
                let mut valid = true;
                for tok in trimmed.split_whitespace() {
                    if tok.eq_ignore_ascii_case("open") {
                        upd.open = Some(true);
                    } else if tok.eq_ignore_ascii_case("close") {
                        upd.open = Some(false);
                    } else if let Some(d) = ui::start_menu::LauncherDisplayMode::from_name(tok) {
                        upd.display = Some(d);
                    } else if let Some(v) = ui::start_menu::LauncherViewMode::from_name(tok) {
                        upd.view = Some(v);
                    } else if let Some(s) = ui::start_menu::LauncherSortMode::from_name(tok) {
                        upd.sort = Some(s);
                    } else if let Some(sz) = ui::start_menu::LauncherIconSize::from_name(tok) {
                        upd.icon_size = Some(sz);
                    } else {
                        valid = false;
                        sink.set_color(warn_amber);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Unknown start option '{}'. Options: open|close, panel|fullscreen, list|grid, alphabet|flat, small|medium|large",
                            tok
                        );
                        break;
                    }
                }
                if valid {
                    ui::request_launcher_update(upd);
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Updated Artan Start Menu ({}).", trimmed);
                }
            }
        }
        "calendar" | "takvim" => {
            ui::request_toggle_calendar();
            sink.set_color(ok_green);
            let _ = writeln!(SinkWriter(sink), "Toggled Artan Calendar Popup.");
        }
        "quick" | "hizli" => {
            let trimmed = rest.trim();
            if trimmed.is_empty() {
                ui::request_toggle_quick_settings();
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "Toggled Artan Quick Settings.");
            } else if let Some(arg) = trimmed.strip_prefix("fullscreen").map(str::trim) {
                if let Some(en) = ui::constants::parse_bool_flag(arg) {
                    ui::request_quick_config(Some(en), None);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Quick Settings fullscreen panel -> {}",
                        if en { "ON" } else { "OFF" }
                    );
                } else {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "Usage: quick fullscreen <on|off>");
                }
            } else if let Some(arg) = trimmed
                .strip_prefix("cols")
                .or_else(|| trimmed.strip_prefix("columns"))
                .map(str::trim)
            {
                if let Ok(n) = arg.parse::<u8>() {
                    if (1..=3).contains(&n) {
                        ui::request_quick_config(None, Some(n));
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Quick Settings button column count -> {}",
                            n
                        );
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: quick cols <1|2|3>");
                    }
                } else {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "Usage: quick cols <1|2|3>");
                }
            } else {
                sink.set_color(warn_amber);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Usage: quick [fullscreen <on|off> | cols <1|2|3>]"
                );
            }
        }
        "notify" | "bildirim" => {
            let arg = rest.trim();
            if arg.is_empty() || arg.eq_ignore_ascii_case("toggle") {
                ui::request_toggle_notifications();
                sink.set_color(ok_green);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Toggled Notification Center (unread={}, dnd={}).",
                    ui::notifications::unread_count(),
                    ui::notifications::is_dnd()
                );
            } else if arg.eq_ignore_ascii_case("clear") {
                ui::notifications::clear_all();
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "Cleared all notifications.");
            } else if arg.eq_ignore_ascii_case("dnd") {
                let state = ui::notifications::toggle_dnd();
                sink.set_color(ok_green);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Do Not Disturb -> {}",
                    if state { "ON" } else { "OFF" }
                );
            } else if let Some(val) = arg.strip_prefix("dnd ") {
                if let Some(en) = ui::constants::parse_bool_flag(val) {
                    ui::notifications::set_dnd(en);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Do Not Disturb -> {}",
                        if en { "ON" } else { "OFF" }
                    );
                } else {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "Usage: notify dnd <on | off>");
                }
            } else if arg.eq_ignore_ascii_case("policy_raw") {
                for id in ui::notifications::blocked_apps_snapshot() {
                    let _ = writeln!(SinkWriter(sink), "BLOCKED|{}", id);
                }
            } else if let Some(app_id) = arg.strip_prefix("allow ") {
                match ui::notifications::set_app_allowed(app_id.trim(), true) {
                    Ok(()) => {
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Notifications allowed for '{}'.",
                            app_id.trim()
                        );
                    }
                    Err(e) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "notify allow error: {}", e);
                    }
                }
            } else if let Some(app_id) = arg.strip_prefix("block ") {
                match ui::notifications::set_app_allowed(app_id.trim(), false) {
                    Ok(()) => {
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Notifications blocked for '{}'.",
                            app_id.trim()
                        );
                    }
                    Err(e) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "notify block error: {}", e);
                    }
                }
            } else if arg.eq_ignore_ascii_case("reset") {
                ui::notifications::reset_app_policies();
                sink.set_color(ok_green);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Reset all application notification permissions."
                );
            } else if let Some(app_id) = arg.strip_prefix("test ") {
                let target = app_id.trim();
                let id = ui::notifications::push_from_app(
                    target,
                    target,
                    "Test Notification",
                    "Notification permission check",
                    ui::notifications::NotifyTone::Info,
                );
                if id == 0 {
                    sink.set_color(warn_amber);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Notification suppressed (app '{}' is blocked).",
                        target
                    );
                } else {
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Test notification #{} sent for '{}'.",
                        id,
                        target
                    );
                }
            } else {
                let (title, body) = match arg.find('|') {
                    Some(pos) => (arg[..pos].trim(), arg[pos + 1..].trim()),
                    None => ("Artan OS", arg),
                };
                let id = ui::notifications::push(
                    "Shell",
                    if title.is_empty() { "Artan OS" } else { title },
                    body,
                    ui::notifications::NotifyTone::Info,
                );
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "Notification #{} sent.", id);
            }
        }
        "capture" => {
            ui::request_open_capture(rest.trim());
            sink.set_color(ok_green);
            let _ = writeln!(SinkWriter(sink), "Opening Artan Capture (Screenshot & Screen Recorder).");
        }
        "camera" => {
            let sub = rest.trim();
            if sub.eq_ignore_ascii_case("photo") {
                match crate::drivers::camera::capture_photo() {
                    Ok(p) => {
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "Camera photo saved: {}", p);
                    }
                    Err(e) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Camera photo failed: {}", e);
                    }
                }
            } else if sub.eq_ignore_ascii_case("status") {
                let s = crate::drivers::camera::snapshot();
                sink.set_color(ok_green);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Camera: {} | {}x{} @ {} FPS | Ready={} | Streaming={} | Recording={}",
                    s.device_name, s.width, s.height, s.fps, s.driver_ready, s.streaming, s.recording
                );
            } else {
                let _ = crate::task::artapp::spawn_artapp_from_vfs("/System/Apps/camera.artapp", "");
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "Opening Artan Camera.");
            }
        }
        "record" | "rec" => {
            let mut parts = rest.split_whitespace();
            let sub = parts.next().unwrap_or("status");
            if sub.eq_ignore_ascii_case("stop") {
                crate::video::queue_request(crate::video::CaptureRequest::StopRecording);
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "Stopping screen recording and saving .avi...");
            } else if sub.eq_ignore_ascii_case("start") {
                let mut region = false;
                let mut fps = 8u32;
                for tok in parts {
                    if tok.eq_ignore_ascii_case("region") || tok.eq_ignore_ascii_case("area") {
                        region = true;
                    } else if let Ok(v) = tok.parse::<u32>() {
                        fps = v.clamp(4, 15);
                    }
                }
                if region {
                    crate::video::queue_request(crate::video::CaptureRequest::SelectRegion {
                        after_action: 2,
                        fps,
                        hide_capture_win: false,
                    });
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Drag on screen to select recording region ({} FPS .avi)...",
                        fps
                    );
                } else {
                    crate::video::queue_request(crate::video::CaptureRequest::StartRecording {
                        region: None,
                        fps,
                    });
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Started full-screen .avi recording at {} FPS (run 'record stop' or click REC pill to save).",
                        fps
                    );
                }
            } else {
                let st = crate::video::snapshot_status();
                sink.set_color(dir_cyan);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Recorder: active={} | elapsed={}ms | frames={} | est={}KB | last='{}'",
                    st.recording,
                    st.elapsed_ms,
                    st.frame_count,
                    (st.est_bytes + 512) / 1024,
                    st.last_saved_path
                );
                sink.set_color(text_primary);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Usage: record <start [full|region] [fps] | stop | status>"
                );
            }
        }
        "video" => {
            let mut parts = rest.split_whitespace();
            let sub = parts.next().unwrap_or("");
            let path_raw = parts.next().unwrap_or("");
            if sub.eq_ignore_ascii_case("info") && !path_raw.is_empty() {
                let full = resolve_path(path_raw);
                match crate::video::probe_video_vfs(&full) {
                    Ok(info) => {
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Video '{}': {} ({}) {}x{} @ {} FPS | {} frames ({} ms) | playable={}",
                            full,
                            info.format.as_str(),
                            info.codec,
                            info.width,
                            info.height,
                            info.fps,
                            info.frame_count,
                            info.duration_ms,
                            info.playable
                        );
                        serial_println!(
                            "[VIDEO] '{}' -> {} ({}) {}x{} @ {}fps frames={} playable={}",
                            full,
                            info.format.as_str(),
                            info.codec,
                            info.width,
                            info.height,
                            info.fps,
                            info.frame_count,
                            info.playable
                        );
                    }
                    Err(e) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "video info error: {}", e);
                    }
                }
            } else {
                sink.set_color(text_primary);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Supported extensions: .avi (MJPG/RGB), .mjpeg/.mjpg, .y4m, .artvid, .mp4/.mov/.mkv/.webm"
                );
                let _ = writeln!(
                    SinkWriter(sink),
                    "Usage: video info <path>  (Dedicated video.artapp player planned for Phase 19B)"
                );
            }
        }
        "screenshot" | "ss" => {
            let arg = rest.trim();
            if arg.eq_ignore_ascii_case("region") || arg.eq_ignore_ascii_case("area") {
                ui::request_screenshot(true);
                sink.set_color(ok_green);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Drag on screen to capture region PNG (Esc / Right-Click to cancel)."
                );
            } else if arg.is_empty() || arg.eq_ignore_ascii_case("full") {
                ui::request_screenshot(false);
                sink.set_color(ok_green);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Capturing full-screen PNG to {}/Pictures/...",
                    crate::security::active_user().home_dir
                );
            } else {
                sink.set_color(warn_amber);
                let _ = writeln!(SinkWriter(sink), "Usage: screenshot [full | region]");
            }
        }
        "dialog" => {
            let sub = rest.split_whitespace().next().unwrap_or("");
            match sub {
                "info" | "" => {
                    ui::request_dialog(ui::dialog::DialogRequest::Message {
                        tag: String::from("shell_info"),
                        tone: ui::dialog::DialogTone::Info,
                        title: String::from("Artan UI Info"),
                        body: String::from("Artan UI Modal Dialog system is active.\nClick OK or press Enter to dismiss."),
                    });
                }
                "confirm" => {
                    ui::request_dialog(ui::dialog::DialogRequest::Confirm {
                        tag: String::from("shell_confirm"),
                        tone: ui::dialog::DialogTone::Question,
                        title: String::from("Confirmation Required"),
                        body: String::from("Do you want to proceed with this action?"),
                        ok_label: String::from("Confirm"),
                    });
                }
                "input" => {
                    ui::request_dialog(ui::dialog::DialogRequest::Input {
                        tag: String::from("shell_input"),
                        tone: ui::dialog::DialogTone::Question,
                        title: String::from("Text Input"),
                        prompt: String::from("Enter text:"),
                        initial: String::new(),
                        password: false,
                        ok_label: String::from("Submit"),
                    });
                }
                "open" | "file" => {
                    ui::request_dialog(ui::dialog::DialogRequest::File {
                        tag: String::from("shell_open"),
                        mode: ui::dialog::FileDialogMode::Open,
                        title: String::from("Open File (VFS)"),
                        initial_dir: current_dir(),
                        initial_name: String::new(),
                    });
                }
                "save" => {
                    ui::request_dialog(ui::dialog::DialogRequest::File {
                        tag: String::from("shell_save"),
                        mode: ui::dialog::FileDialogMode::SaveAs,
                        title: String::from("Save As (VFS)"),
                        initial_dir: String::from("/Artan/Users"),
                        initial_name: String::from("belge.txt"),
                    });
                }
                _ => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Usage: dialog <info | confirm | input | open | save>"
                    );
                }
            }
        }
        "lock" | "kilitle" => {
            ui::request_lock_session();
            sink.set_color(ok_green);
            let _ = writeln!(SinkWriter(sink), "Session locked.");
        }
        "logout" | "signout" | "oturumkapat" => {
            ui::request_sign_out();
            sink.set_color(ok_green);
            let _ = writeln!(SinkWriter(sink), "Signing out current session...");
        }
        "switchuser" | "switch" | "kullanicidegistir" => {
            ui::request_switch_user();
            sink.set_color(ok_green);
            let _ = writeln!(SinkWriter(sink), "Opening Switch User screen...");
        }
        "session" | "oturum" => {
            let mut parts = rest.split_whitespace();
            let sub = parts.next().unwrap_or("status");
            if sub.eq_ignore_ascii_case("status") {
                let u = crate::security::active_user();
                sink.set_color(dir_cyan);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Session: state={} | user={} ({}) | boot_login={} | uac_mode={}",
                    crate::security::session_state().as_str(),
                    u.username,
                    u.role.as_str(),
                    crate::security::require_login_on_boot(),
                    crate::security::admin_auth_mode().as_str()
                );
            } else if sub.eq_ignore_ascii_case("lock") {
                ui::request_lock_session();
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "Session locked.");
            } else if sub.eq_ignore_ascii_case("logout") || sub.eq_ignore_ascii_case("signout") {
                ui::request_sign_out();
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "Signing out current session...");
            } else if sub.eq_ignore_ascii_case("switch") {
                ui::request_switch_user();
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "Opening Switch User screen...");
            } else if sub.eq_ignore_ascii_case("bootlogin") {
                let arg = parts.next().unwrap_or("");
                let enable = if arg.eq_ignore_ascii_case("on") || arg == "1" || arg.eq_ignore_ascii_case("true") {
                    Some(true)
                } else if arg.eq_ignore_ascii_case("off") || arg == "0" || arg.eq_ignore_ascii_case("false") {
                    Some(false)
                } else {
                    None
                };
                match enable {
                    Some(val) => match crate::security::set_require_login_on_boot(val) {
                        Ok(()) => {
                            sink.set_color(ok_green);
                            let _ = writeln!(
                                SinkWriter(sink),
                                "Require sign-in screen on boot: {}",
                                if val { "enabled" } else { "disabled" }
                            );
                        }
                        Err(e) => {
                            sink.set_color(warn_amber);
                            let _ = writeln!(SinkWriter(sink), "session error: {}", e);
                        }
                    },
                    None => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: session bootlogin <on|off>");
                    }
                }
            } else if sub.eq_ignore_ascii_case("uac") {
                let arg = parts.next().unwrap_or("");
                if arg.is_empty() || arg.eq_ignore_ascii_case("status") {
                    sink.set_color(dir_cyan);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Administrator permission mode: {}",
                        crate::security::admin_auth_mode().as_str()
                    );
                } else if arg.eq_ignore_ascii_case("password") || arg.eq_ignore_ascii_case("confirm") {
                    let mode = crate::security::AdminAuthMode::from_str(arg);
                    match crate::security::set_admin_auth_mode(mode) {
                        Ok(()) => {
                            sink.set_color(ok_green);
                            let _ = writeln!(
                                SinkWriter(sink),
                                "Administrator permission mode set to '{}'.",
                                mode.as_str()
                            );
                        }
                        Err(e) => {
                            sink.set_color(warn_amber);
                            let _ = writeln!(SinkWriter(sink), "session uac error: {}", e);
                        }
                    }
                } else {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "Usage: session uac <password|confirm>");
                }
            } else {
                sink.set_color(warn_amber);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Usage: session <status | lock | logout | switch | bootlogin <on|off> | uac <password|confirm>>"
                );
            }
        }
        "whoami" => {
            let u = crate::security::active_user();
            sink.set_color(dir_cyan);
            let _ = writeln!(
                SinkWriter(sink),
                "{} ({}) | role={} | admin_clearance={} | home={}",
                u.username,
                u.display_name,
                u.role.as_str(),
                crate::security::is_admin_active(),
                u.home_dir
            );
        }
        "users" => {
            let active = crate::security::active_user();
            if rest.trim().eq_ignore_ascii_case("list_raw") {
                for u in crate::security::list_users() {
                    let is_act = if u.username == active.username { 1 } else { 0 };
                    let has_pw = if u.has_password() { 1 } else { 0 };
                    let _ = writeln!(
                        SinkWriter(sink),
                        "USER|{}|{}|{}|{}|{}|{}",
                        u.username.replace('|', "_"),
                        u.display_name.replace('|', " "),
                        u.role.as_str(),
                        u.home_dir.replace('|', "/"),
                        has_pw,
                        is_act
                    );
                }
            } else {
                sink.set_color(dir_cyan);
                let _ = writeln!(SinkWriter(sink), "Artan OS Local Accounts (/Data/System/users.cfg):");
                sink.set_color(text_primary);
                for u in crate::security::list_users() {
                    let mark = if u.username == active.username { "*" } else { " " };
                    let _ = writeln!(
                        SinkWriter(sink),
                        " {} {:<12} {:<18} [{:<8}] {}",
                        mark,
                        u.username,
                        u.display_name,
                        u.role.as_str(),
                        u.home_dir
                    );
                }
            }
        }
        "userrole" => {
            let mut parts = rest.split_whitespace();
            let uname = parts.next().unwrap_or("");
            let role_s = parts.next().unwrap_or("");
            if uname.is_empty() || role_s.is_empty() {
                sink.set_color(warn_amber);
                let _ = writeln!(SinkWriter(sink), "Usage: userrole <username> <admin|standard>");
            } else {
                let role = crate::security::UserRole::from_str(role_s);
                match crate::security::set_user_role(uname, role) {
                    Ok(()) => {
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Updated role for '{}' to '{}'.",
                            uname,
                            role.as_str()
                        );
                    }
                    Err(e) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "userrole error: {}", e);
                    }
                }
            }
        }
        "su" | "login" => {
            let mut parts = rest.split_whitespace();
            let uname = parts.next().unwrap_or("");
            let pass = parts.next().unwrap_or("");
            if uname.is_empty() {
                sink.set_color(warn_amber);
                let _ = writeln!(SinkWriter(sink), "Usage: su <username> [password]");
            } else {
                match crate::security::login(uname, pass) {
                    Ok(u) => {
                        ui::request_session_reload();
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Switched session -> '{}' ({})",
                            u.username,
                            u.role.label()
                        );
                    }
                    Err(e) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Login failed: {}", e);
                    }
                }
            }
        }
        "sudo" | "admin" => {
            if rest.eq_ignore_ascii_case("drop") || rest.eq_ignore_ascii_case("off") {
                crate::security::drop_elevation();
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "Dropped temporary Administrator elevation.");
            } else if rest.is_empty() {
                ui::request_dialog(ui::dialog::DialogRequest::AdminAuth {
                    tag: String::from("admin_elevate"),
                    title: crate::i18n::tr("uac.title", "Administrator Authentication"),
                    prompt: crate::i18n::tr(
                        "uac.elevate_prompt",
                        "Grant administrator privileges to the current session?",
                    ),
                    app_name: String::from("Artan Shell (sudo)"),
                });
            } else {
                match crate::security::elevate(rest) {
                    Ok(()) => {
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "Elevated to Administrator privileges.");
                    }
                    Err(e) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Elevation denied: {}", e);
                    }
                }
            }
        }
        "useradd" => {
            let mut parts = rest.split_whitespace();
            let uname = parts.next().unwrap_or("");
            let role_s = parts.next().unwrap_or("standard");
            let pass = parts.next().unwrap_or("");
            if uname.is_empty() {
                sink.set_color(warn_amber);
                let _ = writeln!(SinkWriter(sink), "Usage: useradd <name> [admin|standard] [pass]");
            } else {
                match crate::security::add_user(
                    uname,
                    uname,
                    crate::security::UserRole::from_str(role_s),
                    pass,
                ) {
                    Ok(()) => {
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "Created user '{}'.", uname);
                    }
                    Err(e) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "useradd error: {}", e);
                    }
                }
            }
        }
        "userdel" => {
            let uname = rest.trim();
            if uname.is_empty() {
                sink.set_color(warn_amber);
                let _ = writeln!(SinkWriter(sink), "Usage: userdel <username>");
            } else {
                match crate::security::remove_user(uname) {
                    Ok(()) => {
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "Removed user '{}'.", uname);
                    }
                    Err(e) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "userdel error: {}", e);
                    }
                }
            }
        }
        "passwd" => {
            let mut parts = rest.split_whitespace();
            let uname = parts.next().unwrap_or("");
            let np = parts.next().unwrap_or("");
            if uname.is_empty() {
                sink.set_color(warn_amber);
                let _ = writeln!(SinkWriter(sink), "Usage: passwd <username> <new_password>");
            } else {
                match crate::security::change_password(uname, np) {
                    Ok(()) => {
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "Updated password for '{}'.", uname);
                    }
                    Err(e) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "passwd error: {}", e);
                    }
                }
            }
        }
        "ws" => {
            let mut parts = rest.split_whitespace();
            match parts.next() {
                None | Some("status") => {
                    sink.set_color(dir_cyan);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Active Virtual Workspace: {} / 4 (Shortcuts: Super+1..4 or Alt+1..4)",
                        ui::active_workspace_index() + 1
                    );
                    sink.set_color(text_primary);
                    let _ = writeln!(SinkWriter(sink), "Usage: ws <1..4 | move <1..4>>");
                }
                Some("move") => {
                    if let Some(n) = parts.next().and_then(|s| s.parse::<u8>().ok()) {
                        if (1..=4).contains(&n) {
                            ui::request_move_focused_workspace(n - 1);
                            sink.set_color(ok_green);
                            let _ = writeln!(
                                SinkWriter(sink),
                                "Moved focused window to Workspace {}.",
                                n
                            );
                        } else {
                            sink.set_color(warn_amber);
                            let _ = writeln!(SinkWriter(sink), "Workspace must be 1..4.");
                        }
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: ws move <1..4>");
                    }
                }
                Some(arg) => {
                    if let Ok(n) = arg.parse::<u8>() {
                        if (1..=4).contains(&n) {
                            ui::request_switch_workspace(n - 1);
                            sink.set_color(ok_green);
                            let _ = writeln!(SinkWriter(sink), "Switched to Workspace {}.", n);
                        } else {
                            sink.set_color(warn_amber);
                            let _ = writeln!(SinkWriter(sink), "Workspace must be 1..4.");
                        }
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: ws <1..4 | move <1..4>>");
                    }
                }
            }
        }
        "snap" => {
            use crate::ui::window::SnapZone;
            use crate::ui::PendingSnapCmd;
            let cmd = match rest.trim() {
                s if s.eq_ignore_ascii_case("left") => Some(PendingSnapCmd::Zone(SnapZone::LeftHalf)),
                s if s.eq_ignore_ascii_case("right") => Some(PendingSnapCmd::Zone(SnapZone::RightHalf)),
                s if s.eq_ignore_ascii_case("wide") || s.eq_ignore_ascii_case("leftwide") => {
                    Some(PendingSnapCmd::Zone(SnapZone::LeftWide))
                }
                s if s.eq_ignore_ascii_case("narrow") || s.eq_ignore_ascii_case("rightnarrow") => {
                    Some(PendingSnapCmd::Zone(SnapZone::RightNarrow))
                }
                s if s.eq_ignore_ascii_case("tl") || s.eq_ignore_ascii_case("topleft") => {
                    Some(PendingSnapCmd::Zone(SnapZone::TopLeft))
                }
                s if s.eq_ignore_ascii_case("tr") || s.eq_ignore_ascii_case("topright") => {
                    Some(PendingSnapCmd::Zone(SnapZone::TopRight))
                }
                s if s.eq_ignore_ascii_case("bl") || s.eq_ignore_ascii_case("bottomleft") => {
                    Some(PendingSnapCmd::Zone(SnapZone::BottomLeft))
                }
                s if s.eq_ignore_ascii_case("br") || s.eq_ignore_ascii_case("bottomright") => {
                    Some(PendingSnapCmd::Zone(SnapZone::BottomRight))
                }
                s if s.eq_ignore_ascii_case("max") || s.eq_ignore_ascii_case("maximize") => {
                    Some(PendingSnapCmd::Zone(SnapZone::Maximized))
                }
                s if s.eq_ignore_ascii_case("restore") || s.eq_ignore_ascii_case("normal") => {
                    Some(PendingSnapCmd::Restore)
                }
                s if s.eq_ignore_ascii_case("top") || s.eq_ignore_ascii_case("pin") => {
                    Some(PendingSnapCmd::TogglePin)
                }
                _ => None,
            };
            if let Some(c) = cmd {
                ui::request_snap_cmd(c);
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "Applied window snap '{}' to focused window.", rest.trim());
            } else {
                sink.set_color(warn_amber);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Usage: snap <left|right|tl|tr|bl|br|max|restore|pin>"
                );
            }
        }
        "clip" => {
            if rest.is_empty() || rest.eq_ignore_ascii_case("get") {
                let (data, mime, rev) = ui::ipc::clipboard_get();
                let mime_name = if mime == artan_shared::clipboard_mime::FILE_PATHS {
                    "file-paths"
                } else {
                    "text/utf8"
                };
                sink.set_color(dir_cyan);
                let _ = writeln!(
                    SinkWriter(sink),
                    "System Clipboard (rev={}, mime={}, {} bytes):",
                    rev,
                    mime_name,
                    data.len()
                );
                sink.set_color(text_primary);
                if data.is_empty() {
                    let _ = writeln!(SinkWriter(sink), "  (empty)");
                } else {
                    let _ = writeln!(SinkWriter(sink), "  {}", data);
                }
            } else if rest.eq_ignore_ascii_case("clear") {
                ui::ipc::clipboard_clear();
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "Clipboard cleared.");
            } else if let Some(val) = rest.strip_prefix("set ") {
                ui::ipc::clipboard_set(val, artan_shared::clipboard_mime::TEXT_UTF8);
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "Copied {} bytes to clipboard.", val.len());
            } else {
                ui::ipc::clipboard_set(rest, artan_shared::clipboard_mime::TEXT_UTF8);
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "Copied {} bytes to clipboard.", rest.len());
            }
        }
        "perf" => {
            let mut parts = rest.split_whitespace();
            match parts.next() {
                Some("dirty") => match parts.next() {
                    Some(v) if v.eq_ignore_ascii_case("on") => {
                        ui::compositor::set_dirty_rect_enabled(true);
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "Dirty-rect partial blitting: ON");
                    }
                    Some(v) if v.eq_ignore_ascii_case("off") => {
                        ui::compositor::set_dirty_rect_enabled(false);
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Dirty-rect partial blitting: OFF (full diff)");
                    }
                    _ => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: perf dirty <on|off>");
                    }
                },
                _ => {
                    let st = ui::compositor::stats();
                    sink.set_color(dir_cyan);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Compositor Perf (Phase 16D): dirty_rect={}, fps={}, total_frames={}, partial_frames={}, cursor_frames={}",
                        st.dirty_rect_enabled,
                        st.fps,
                        st.total_frames,
                        st.dirty_frames,
                        st.cursor_frames
                    );
                    sink.set_color(text_primary);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "  last_blitted_pixels={}, last_dirty_rects={}  (Usage: perf dirty <on|off>)",
                        st.last_pixels_blitted,
                        st.last_dirty_rects
                    );
                }
            }
        }
        "anim" => {
            if rest.is_empty() || rest.eq_ignore_ascii_case("status") {
                sink.set_color(dir_cyan);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Animation Engine: enabled={}, speed={}% (Curves: SpringOut, CubicOut, CubicIn, SmoothStep)",
                    ui::animation::is_enabled(),
                    ui::animation::speed_percent()
                );
                sink.set_color(text_primary);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Usage: anim <on | off | slow | normal | fast>"
                );
            } else if rest.eq_ignore_ascii_case("on") {
                ui::animation::set_enabled(true);
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "Animations enabled.");
            } else if rest.eq_ignore_ascii_case("off") {
                ui::animation::set_enabled(false);
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "Animations disabled (instant snap).");
            } else if rest.eq_ignore_ascii_case("slow") {
                ui::animation::set_enabled(true);
                ui::animation::set_speed_percent(55);
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "Animation speed -> 55% (cinematic slow-motion).");
            } else if rest.eq_ignore_ascii_case("normal") {
                ui::animation::set_enabled(true);
                ui::animation::set_speed_percent(100);
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "Animation speed -> 100% (default).");
            } else if rest.eq_ignore_ascii_case("fast") {
                ui::animation::set_enabled(true);
                ui::animation::set_speed_percent(175);
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "Animation speed -> 175% (snappy).");
            } else {
                sink.set_color(warn_amber);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Unknown anim option '{}'. Try: on, off, slow, normal, fast",
                    rest
                );
            }
        }
        "shutdown" | "poweroff" | "kapat" => {
            sink.set_color(warn_amber);
            let _ = writeln!(SinkWriter(sink), "Syncing disk and powering off Artan OS...");
            ui::request_power_shutdown();
        }
        "reboot" | "yenidenbaslat" => {
            sink.set_color(warn_amber);
            let _ = writeln!(SinkWriter(sink), "Syncing disk and rebooting Artan OS...");
            ui::request_power_reboot();
        }
        "wm" | "windows" => {
            let snap = ui::window_snapshot_lines();
            let focus = ui::focus_summary();
            sink.set_color(dir_cyan);
            let _ = writeln!(
                SinkWriter(sink),
                "Open Windows ({} active, panel={}, focus={}):",
                snap.len(),
                ui::panel::current_mode().as_cfg_str(),
                focus
            );
            sink.set_color(text_primary);
            for line in &snap {
                let _ = writeln!(SinkWriter(sink), "{}", line);
                serial_println!("[WM] {}", line);
            }
        }
        "disk" => {
            sink.set_color(text_primary);
            let io = ahci::io_stats();
            let backend = ahci::active_backend_label();
            if let Some(d) = ahci::disk_info() {
                let _ = writeln!(
                    SinkWriter(sink),
                    "Root [{}] '{}' ({} MiB) | R:{}s W:{}s F:{}",
                    backend,
                    d.model,
                    (d.total_sectors * 512) / (1024 * 1024),
                    io.sectors_read,
                    io.sectors_written,
                    io.flushes
                );
            } else {
                let _ = writeln!(SinkWriter(sink), "Disk: No active root block device.");
            }
            if let Some(f) = fat::mount_info() {
                let free_mib =
                    ((f.free_clusters as u64) * (f.bytes_per_cluster as u64)) / (1024 * 1024);
                let tot_mib =
                    ((f.total_clusters as u64) * (f.bytes_per_cluster as u64)) / (1024 * 1024);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Root '/': {:?} '{}' LBA={} free={}/{} MiB (cluster={}B)",
                    f.fat_type,
                    f.volume_label,
                    f.partition_lba,
                    free_mib,
                    tot_mib,
                    f.bytes_per_cluster
                );
            }
        }
        "tasks" => {
            task::reap_zombies();
            let list = task::snapshot_tasks();
            let st = task::stats();
            sink.set_color(text_primary);
            let _ = writeln!(
                SinkWriter(sink),
                "Tasks={} | CtxSw={} | Steals={} | Syscalls={} | Heartbeats={} | Reaped={}",
                st.active_tasks,
                st.context_switches,
                st.total_steals,
                syscall::total_syscalls(),
                st.bg_heartbeats,
                st.reaped_tasks
            );
            for t in &list {
                let state_desc = match t.state {
                    task::TaskState::Running => String::from("Running"),
                    task::TaskState::Ready => String::from("Ready"),
                    task::TaskState::Sleeping { wake_tick } => format!("Sleep(@{})", wake_tick),
                    task::TaskState::Exited(code) => format!("Exited({})", code),
                };
                let _ = writeln!(
                    SinkWriter(sink),
                    "  PID {:02} [R{} CPU{}] {:<15} ticks={:<4} {}",
                    t.pid, t.ring, t.last_cpu, t.name, t.cpu_ticks, state_desc
                );
            }
        }
        "spawn" => {
            let pid = task::spawn_kernel_thread("worker-r0", task::demo_worker_job);
            sink.set_color(ok_green);
            let _ = writeln!(
                SinkWriter(sink),
                "Spawned Ring 0 kernel thread 'worker-r0' (PID={})",
                pid
            );
        }
        "ring3" => {
            let code = crate::script::run_script_file("/System/Scripts/sysinfo.artsc", &[], sink);
            LAST_EXIT_CODE.store(code, Ordering::Relaxed);
        }
        "ring3fault" => match task::artapp::spawn_artapp_from_vfs("/Artan/Apps/crashtest.artapp", "pf") {
            Ok((pid, _)) => {
                if blocking_fg {
                    wait_foreground_process(pid, sink);
                } else {
                    return Some(pid);
                }
            }
            Err(err) => {
                sink.set_color(warn_amber);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Failed to spawn Ring 3 fault test: {}",
                    err
                );
            }
        },
        "mem" => {
            task::reap_zombies();
            let p = pmm::stats();
            let h = heap::stats();
            let free_mib = (p.free_frames * 4096) / (1024 * 1024);

            sink.set_color(text_primary);
            let _ = writeln!(
                SinkWriter(sink),
                "PMM  : {} / {} free ({} used, {} tracked, {} MiB)",
                p.free_frames, p.usable_frames, p.used_frames, p.tracked_frames, free_mib
            );
            let _ = writeln!(
                SinkWriter(sink),
                "Heap : {} B used, {} KiB free / {} KiB ({} allocs)",
                h.used_bytes,
                h.free_bytes / 1024,
                h.total_bytes / 1024,
                h.active_allocations
            );
            serial_println!(
                "[MEM] PMM free={}/{} (used={}), Heap used={}B",
                p.free_frames,
                p.usable_frames,
                p.used_frames,
                h.used_bytes
            );
        }
        "heaptest" => {
            let before = heap::stats();
            let peak_bytes;
            let peak_allocs;
            let sample_text: String;

            {
                let mut items: Vec<String> = Vec::with_capacity(8);
                for i in 1..=8 {
                    items.push(format!("block#{}", i));
                }
                let matrix = Box::new([42u64; 32]);
                sample_text = format!("{} + box[0]={}", items[7], matrix[0]);

                let mid = heap::stats();
                peak_bytes = mid.used_bytes;
                peak_allocs = mid.active_allocations;
            }
            drop(sample_text);

            let after = heap::stats();
            let clean = after.used_bytes == before.used_bytes;

            sink.set_color(if clean { ok_green } else { warn_amber });
            let _ = writeln!(
                SinkWriter(sink),
                "Heap test {}: peak={} B ({} allocs) -> after={} B",
                if clean { "OK" } else { "LEAK" },
                peak_bytes,
                peak_allocs,
                after.used_bytes
            );
        }
        "date" | "clock" | "time" => {
            let local = rtc::now_local();
            let hw_utc = rtc::read_hardware_utc();
            let (up_s, up_t) = timer::uptime_parts();
            let sign = if local.tz_offset_mins >= 0 { '+' } else { '-' };
            let abs_m = local.tz_offset_mins.abs();

            sink.set_color(ok_green);
            let _ = writeln!(
                SinkWriter(sink),
                "Local   : {}, {:04}-{:02}-{:02} {:02}:{:02}:{:02} (UTC{}{:02}:{:02})",
                rtc::weekday_short_en(local.weekday),
                local.year,
                local.month,
                local.day,
                local.hour,
                local.minute,
                local.second,
                sign,
                abs_m / 60,
                abs_m % 60
            );
            sink.set_color(text_primary);
            let _ = writeln!(
                SinkWriter(sink),
                "CMOS UTC: {:04}-{:02}-{:02} {:02}:{:02}:{:02}Z | Uptime: {}.{}s",
                hw_utc.year,
                hw_utc.month,
                hw_utc.day,
                hw_utc.hour,
                hw_utc.minute,
                hw_utc.second,
                up_s,
                up_t
            );
            serial_println!(
                "[DATE] Local={:04}-{:02}-{:02} {:02}:{:02}:{:02} UTC{}{:02}:{:02} | CMOS={:04}-{:02}-{:02} {:02}:{:02}:{:02}Z",
                local.year,
                local.month,
                local.day,
                local.hour,
                local.minute,
                local.second,
                sign,
                abs_m / 60,
                abs_m % 60,
                hw_utc.year,
                hw_utc.month,
                hw_utc.day,
                hw_utc.hour,
                hw_utc.minute,
                hw_utc.second
            );
        }
        "tz" => {
            if rest.is_empty() {
                let mins = rtc::timezone_offset_mins();
                let sign = if mins >= 0 { '+' } else { '-' };
                sink.set_color(dir_cyan);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Active timezone: UTC{}{:02}:{:02} ({} mins). Usage: tz +3 | tz 0 | tz -5 | tz +5:30",
                    sign,
                    mins.abs() / 60,
                    mins.abs() % 60,
                    mins
                );
                return None;
            }
            match parse_tz_spec(rest) {
                Some(mins) => {
                    rtc::set_timezone_offset_mins(mins);
                    rtc::save_config();
                    crate::ui::shell_svc::notify_panel_state_changed();
                    crate::ui::request_redraw();
                    let sign = if mins >= 0 { '+' } else { '-' };
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Timezone set to UTC{}{:02}:{:02} (persisted=true)",
                        sign,
                        mins.abs() / 60,
                        mins.abs() % 60,
                    );
                    serial_println!("[TZ] offset_mins={} persisted=true", mins);
                }
                None => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "Invalid offset '{}'. Examples: tz +3, tz 0, tz -5", rest);
                }
            }
        }
        "stat" => {
            if rest.is_empty() {
                sink.set_color(warn_amber);
                let _ = writeln!(SinkWriter(sink), "Usage: stat <path>");
                return None;
            }
            let target = resolve_path(rest);
            match fs::stat(&target, false) {
                Ok(meta) => {
                    let mode_str = fs::format_mode_string(meta.kind, meta.mode);
                    let owner = crate::security::uid_to_name(meta.uid);
                    let stamp_str = match fs::modified_timestamp(&target) {
                        Some((yr, mo, da, hr, mi, sc)) => {
                            format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", yr, mo, da, hr, mi, sc)
                        }
                        None if meta.mtime_utc > 0 => format!("utc:{}", meta.mtime_utc),
                        None => String::from("-"),
                    };
                    sink.set_color(if meta.kind == VfsNodeKind::Directory {
                        dir_cyan
                    } else {
                        ok_green
                    });
                    let _ = writeln!(
                        SinkWriter(sink),
                        "{} | FS={} | {} ({:04o}) | {}:{} | Inode={} | {} B | MTime={}",
                        target,
                        meta.fs_kind.name(),
                        mode_str,
                        meta.mode,
                        owner,
                        meta.gid,
                        meta.inode,
                        meta.size,
                        stamp_str
                    );
                    if let Some(ref sym) = meta.symlink_target {
                        sink.set_color(text_primary);
                        let _ = writeln!(SinkWriter(sink), "  -> symlink target: {}", sym);
                    }
                    serial_println!(
                        "[STAT] {} fs={} mode={:04o} uid={} size={} ino={}",
                        target,
                        meta.fs_kind.name(),
                        meta.mode,
                        meta.uid,
                        meta.size,
                        meta.inode
                    );
                }
                Err(err) => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "stat error ({}): {}", target, err);
                }
            }
        }
        "mount" => {
            let parts: Vec<&str> = rest.split_whitespace().collect();
            if parts.first().map_or(false, |p| p.eq_ignore_ascii_case("raw")) {
                for m in fs::list_mounts() {
                    let _ = writeln!(
                        SinkWriter(sink),
                        "MOUNT|{}|{}|{}|{}|{}|{}|{}",
                        m.mount_point,
                        m.label,
                        m.fs_kind.name(),
                        if m.writable { "rw" } else { "ro" },
                        m.total_bytes,
                        m.free_bytes,
                        m.source
                    );
                }
            } else if parts.is_empty() || parts[0].eq_ignore_ascii_case("list") {
                sink.set_color(dir_cyan);
                let _ = writeln!(SinkWriter(sink), "Mounted Filesystems (AFS, FAT12/16/32, NTFS, ext4, RamFS):");
                for m in fs::list_mounts() {
                    sink.set_color(if m.writable { ok_green } else { warn_amber });
                    let _ = writeln!(
                        SinkWriter(sink),
                        "  {:<22} {:<6} [{}] {} ({})",
                        m.mount_point,
                        m.fs_kind.name(),
                        if m.writable { "R/W" } else { "R/O" },
                        m.source,
                        m.summary
                    );
                }
            } else if parts.len() >= 2 {
                let img = resolve_path(parts[0]);
                let mp = resolve_path(parts[1]);
                match fs::mount_image(&img, &mp) {
                    Ok(kind) => {
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Mounted {} ({}) at {}",
                            img,
                            kind.name(),
                            mp
                        );
                    }
                    Err(e) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "mount error: {}", e);
                    }
                }
            } else {
                sink.set_color(warn_amber);
                let _ = writeln!(SinkWriter(sink), "Usage: mount [list | <image_path> <mountpoint>]");
            }
        }
        "unmount" | "umount" => {
            if rest.is_empty() {
                sink.set_color(warn_amber);
                let _ = writeln!(SinkWriter(sink), "Usage: unmount <mountpoint>");
            } else {
                let mp = resolve_path(rest);
                match fs::unmount(&mp) {
                    Ok(()) => {
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "Unmounted {}", mp);
                    }
                    Err(e) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "unmount error: {}", e);
                    }
                }
            }
        }
        "mkfs" => {
            let parts: Vec<&str> = rest.split_whitespace().collect();
            if parts.len() < 2 || !parts[0].eq_ignore_ascii_case("afs") {
                sink.set_color(warn_amber);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Usage: mkfs afs <image_path> [size_kib=512] [label=ARTAN_AFS]"
                );
            } else {
                let img = resolve_path(parts[1]);
                let size_kib = parts.get(2).and_then(|s| s.parse::<usize>().ok()).unwrap_or(512);
                let label = parts.get(3).copied().unwrap_or("ARTAN_AFS");
                match fs::format_afs_image(&img, size_kib, label) {
                    Ok(summary) => {
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "Formatted {}: {}", img, summary);
                        serial_println!("[MKFS] AFS created '{}' ({})", img, summary);
                    }
                    Err(e) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "mkfs error: {}", e);
                    }
                }
            }
        }
        "chmod" => {
            let parts: Vec<&str> = rest.split_whitespace().collect();
            if parts.len() < 2 {
                sink.set_color(warn_amber);
                let _ = writeln!(SinkWriter(sink), "Usage: chmod <octal_mode> <path>");
            } else {
                let mode_res = u16::from_str_radix(parts[0].trim_start_matches("0o"), 8);
                let target = resolve_path(parts[1]);
                match mode_res {
                    Ok(mode) => match fs::chmod(&target, mode) {
                        Ok(()) => {
                            sink.set_color(ok_green);
                            let _ = writeln!(SinkWriter(sink), "chmod {:04o} -> {}", mode & 0o777, target);
                        }
                        Err(e) => {
                            sink.set_color(warn_amber);
                            let _ = writeln!(SinkWriter(sink), "chmod error: {}", e);
                        }
                    },
                    Err(_) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "chmod: invalid octal mode '{}'", parts[0]);
                    }
                }
            }
        }
        "chown" => {
            let parts: Vec<&str> = rest.split_whitespace().collect();
            if parts.len() < 2 {
                sink.set_color(warn_amber);
                let _ = writeln!(SinkWriter(sink), "Usage: chown <user|uid> <path>");
            } else if let Some((uid, gid)) = crate::security::lookup_uid_gid(parts[0]) {
                let target = resolve_path(parts[1]);
                match fs::chown(&target, uid, gid) {
                    Ok(()) => {
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "chown {}:{} -> {}", uid, gid, target);
                    }
                    Err(e) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "chown error: {}", e);
                    }
                }
            } else {
                sink.set_color(warn_amber);
                let _ = writeln!(SinkWriter(sink), "chown: unknown user '{}'", parts[0]);
            }
        }
        "ln" => {
            let parts: Vec<&str> = rest.split_whitespace().collect();
            let (target_arg, link_arg) = if parts.len() >= 3 && parts[0] == "-s" {
                (parts[1], parts[2])
            } else if parts.len() >= 2 {
                (parts[0], parts[1])
            } else {
                sink.set_color(warn_amber);
                let _ = writeln!(SinkWriter(sink), "Usage: ln -s <target> <link_path>");
                return None;
            };
            let link_path = resolve_path(link_arg);
            match fs::create_symlink(&link_path, target_arg) {
                Ok(()) => {
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Symlink created: {} -> {}", link_path, target_arg);
                }
                Err(e) => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "ln error: {}", e);
                }
            }
        }
        "ver" | "uname" => {
            sink.set_color(dir_cyan);
            let _ = writeln!(
                SinkWriter(sink),
                "Artan OS {} (Kernel {}, x86_64 Bare-Metal Rust)",
                artan_shared::ARTAN_OS_VERSION,
                artan_shared::ARTAN_KERNEL_VERSION
            );
            sink.set_color(text_primary);
            let _ = writeln!(
                SinkWriter(sink),
                "Filesystems: AFS (WAL Journal), FAT12/16/32, NTFS 3.x, ext4, RamFS"
            );
            serial_println!(
                "[VER] Artan OS {} (Kernel {})",
                artan_shared::ARTAN_OS_VERSION,
                artan_shared::ARTAN_KERNEL_VERSION
            );
        }
        "secinfo" | "caps" => {
            let (nx, wx_viols, kguards) = crate::memory::vmm::hardening_stats();
            let cap_denials = crate::arch::syscall::capability_denials();
            let smep = crate::arch::has_smep();
            let smap = crate::arch::has_smap();
            let fsgs = crate::arch::has_fsgsbase();
            let perm_rules = security::runtime_permissions_count();
            let active_user = security::active_user();
            let vault_stat = fs::vault::status_summary(&active_user.username);
            sink.set_color(dir_cyan);
            let _ = writeln!(
                SinkWriter(sink),
                "Artan OS {} Security & Memory Hardening (Phase 25A):",
                artan_shared::ARTAN_OS_VERSION
            );
            sink.set_color(ok_green);
            let _ = writeln!(
                SinkWriter(sink),
                "  CPU Hardening : NX={} | SMEP={} | SMAP={} | FSGSBASE={} | Strict W^X=ON (rejects={})",
                nx, smep, smap, fsgs, wx_viols
            );
            let _ = writeln!(
                SinkWriter(sink),
                "  Isolation     : ASLR=ON | Active Kernel Guards={} | Cap Denials={} | Runtime Perm Rules={}",
                kguards, cap_denials, perm_rules
            );
            let _ = writeln!(
                SinkWriter(sink),
                "  Home Vault    : {}",
                vault_stat
            );
            let filter_pid = rest.trim().parse::<u64>().ok();
            for s in task::security_snapshots() {
                if let Some(fp) = filter_pid {
                    if s.pid != fp {
                        continue;
                    }
                }
                sink.set_color(text_primary);
                if s.ring == 3 {
                    let _ = writeln!(
                        SinkWriter(sink),
                        "  PID={:<2} R3 {:<14} id={:<18} stack=0x{:X} (guard=0x{:X}) heap=0x{:X} shm=0x{:X} caps=[{}]",
                        s.pid,
                        s.name,
                        s.app_id,
                        s.stack_top,
                        s.stack_guard,
                        s.heap_base,
                        s.shm_base,
                        s.caps.describe()
                    );
                } else {
                    let _ = writeln!(
                        SinkWriter(sink),
                        "  PID={:<2} R0 {:<14} kguard=0x{:X} caps=[{}]",
                        s.pid,
                        s.name,
                        s.kstack_guard,
                        s.caps.describe()
                    );
                }
            }
            serial_println!(
                "[SECINFO] nx={} wx_rejects={} kguards={} cap_denials={}",
                nx,
                wx_viols,
                kguards,
                cap_denials
            );
        }
        "uptime" => {
            let (secs, tenths) = timer::uptime_parts();
            sink.set_color(text_primary);
            let _ = writeln!(
                SinkWriter(sink),
                "Uptime: {}.{}s ({} ticks @ 100 Hz, {} kbd IRQs, {} mouse pkts)",
                secs,
                tenths,
                timer::ticks(),
                keyboard::irq_count(),
                mouse::packet_count()
            );
        }
        "imginfo" => {
            if rest.is_empty() {
                sink.set_color(warn_amber);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Usage: imginfo <path>  (PNG, JPEG, GIF, WebP, BMP, ICO, TGA, PNM)"
                );
                return None;
            }
            let target = resolve_path(rest);
            let t0 = timer::ticks();
            match fs::read_file(&target) {
                Ok(bytes) => {
                    let detected = crate::image::ImageFormat::detect(&bytes);
                    let res = match detected {
                        Some(crate::image::ImageFormat::Gif | crate::image::ImageFormat::WebP) => {
                            crate::image::AnimatedImage::decode(&bytes).map(|anim| {
                                let frames = anim.frames.len();
                                let dur = anim.total_duration_ms();
                                let loops = anim.loop_count;
                                let is_anim = anim.is_animated();
                                let aw = anim.width;
                                let ah = anim.height;
                                let afmt = anim.format;
                                let mut first = anim.frames.into_iter().next().unwrap().image;
                                first.orig_width = aw;
                                first.orig_height = ah;
                                first.format = afmt;
                                (first, frames, dur, loops, is_anim)
                            })
                        }
                        _ => crate::image::ImageBuffer::decode_bounded(&bytes, 320, 180)
                            .map(|img| (img, 1usize, 0u32, 0u16, false)),
                    };
                    match res {
                        Ok((img, frames, dur_ms, loops, is_anim)) => {
                            let dt_ms = timer::ticks().saturating_sub(t0) * 10;
                            let sample_px = img.pixels.first().copied().unwrap_or(0);
                            let mid_px = img
                                .pixels
                                .get((img.height as usize / 2) * (img.width as usize) + (img.width as usize / 2))
                                .copied()
                                .unwrap_or(0);
                            sink.set_color(ok_green);
                            if is_anim {
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "{}: {} {}x{} (alpha={}, frames={}, duration={}ms, loops={}, decoded in {}ms)",
                                    target,
                                    img.format.as_str(),
                                    img.orig_width,
                                    img.orig_height,
                                    img.has_alpha,
                                    frames,
                                    dur_ms,
                                    loops,
                                    dt_ms
                                );
                            } else {
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "{}: {} {}x{} (alpha={}, decoded in {}ms)",
                                    target,
                                    img.format.as_str(),
                                    img.orig_width,
                                    img.orig_height,
                                    img.has_alpha,
                                    dt_ms
                                );
                            }
                            serial_println!(
                                "[IMGINFO] {} -> {} {}x{} alpha={} frames={} dur={}ms p0=0x{:08x} pmid=0x{:08x} ({}ms)",
                                target,
                                img.format.as_str(),
                                img.orig_width,
                                img.orig_height,
                                img.has_alpha,
                                frames,
                                dur_ms,
                                sample_px,
                                mid_px,
                                dt_ms
                            );
                        }
                        Err(err) => {
                            sink.set_color(warn_amber);
                            let _ = writeln!(SinkWriter(sink), "imginfo error ({}): {}", target, err);
                            serial_println!("[IMGINFO] ERROR {}: {}", target, err);
                        }
                    }
                }
                Err(err) => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "imginfo error ({}): {}", target, err);
                    serial_println!("[IMGINFO] ERROR {}: {}", target, err);
                }
            }
        }
        "fx" => {
            if rest.is_empty() {
                let c = ui::effects::config();
                let ps = ui::effects::is_power_saver_active();
                sink.set_color(dir_cyan);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Artan UI FX (PowerSaver={}):\n  Panels  : blur={}px  alpha={}\n  Windows : blur={}px  alpha={}\n  Launcher: blur={}px  alpha={}\n  Shadow  : {}px  |  Radius: {}px",
                    if ps { "ON (override)" } else { "off" },
                    c.panel_blur, c.panel_alpha,
                    c.window_blur, c.window_alpha,
                    c.launcher_blur, c.launcher_alpha,
                    c.shadow_spread, c.corner_radius
                );
                sink.set_color(text_primary);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Set: fx panel|window|launcher blur <0..16> | alpha <96..255> | fx shadow <0..16> | fx reset | fx wp [path]"
                );
                return None;
            }
            let (sub, val_str) = match rest.find(' ') {
                Some(idx) => (&rest[..idx], rest[idx + 1..].trim()),
                None => (rest, ""),
            };
            match sub {
                "panel" | "window" | "launcher" => {
                    let mut it = val_str.split_whitespace();
                    let prop = it.next().unwrap_or("");
                    let num = it.next().unwrap_or("");
                    match (prop, num.parse::<u8>()) {
                        ("blur", Ok(v)) => {
                            let c = v.min(16);
                            match sub {
                                "panel" => ui::effects::set_panel_blur(c),
                                "window" => ui::effects::set_window_blur(c),
                                _ => {
                                    ui::effects::set_launcher_blur(c);
                                    ui::ipc::refresh_shared_fx();
                                }
                            }
                            ui::request_save_effects();
                            ui::request_redraw();
                            sink.set_color(ok_green);
                            let _ = writeln!(SinkWriter(sink), "{} blur -> {}px", sub, c);
                        }
                        ("alpha" | "opacity", Ok(v)) => {
                            let c = v.clamp(96, 255);
                            match sub {
                                "panel" => ui::effects::set_panel_alpha(c),
                                "window" => ui::effects::set_window_alpha(c),
                                _ => {
                                    ui::effects::set_launcher_alpha(c);
                                    ui::ipc::refresh_shared_fx();
                                }
                            }
                            ui::request_save_effects();
                            ui::request_redraw();
                            sink.set_color(ok_green);
                            let _ = writeln!(SinkWriter(sink), "{} opacity -> {}/255", sub, c);
                        }
                        _ => {
                            sink.set_color(warn_amber);
                            let _ = writeln!(
                                SinkWriter(sink),
                                "Usage: fx {} blur <0..16> | fx {} alpha <96..255>",
                                sub, sub
                            );
                        }
                    }
                }
                "blur" => match val_str.parse::<u8>() {
                    Ok(v) => {
                        ui::effects::set_blur_radius(v);
                        ui::ipc::refresh_shared_fx();
                        ui::request_save_effects();
                        ui::request_redraw();
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "Frosted blur radius -> {}px", v.min(16));
                    }
                    Err(_) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: fx blur <0..16>");
                    }
                },
                "alpha" => match val_str.parse::<u8>() {
                    Ok(v) => {
                        ui::effects::set_window_alpha(v);
                        ui::request_save_effects();
                        ui::request_redraw();
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Window translucency alpha -> {}",
                            v.clamp(96, 255)
                        );
                    }
                    Err(_) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: fx alpha <96..255>");
                    }
                },
                "shadow" => match val_str.parse::<u8>() {
                    Ok(v) => {
                        ui::effects::set_shadow_spread(v);
                        ui::request_save_effects();
                        ui::request_redraw();
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "Ambient shadow spread -> {}px", v.min(16));
                    }
                    Err(_) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: fx shadow <0..16>");
                    }
                },
                "radius" => match val_str.parse::<u8>() {
                    Ok(v) => {
                        ui::effects::set_corner_radius(v);
                        ui::request_save_effects();
                        ui::request_redraw();
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "Window corner radius -> {}px", v.min(16));
                    }
                    Err(_) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: fx radius <0..16>");
                    }
                },
                "reset" => {
                    ui::effects::reset_defaults();
                    ui::ipc::refresh_shared_fx();
                    ui::request_save_effects();
                    ui::request_redraw();
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Restored default Artan UI FX settings.");
                }
                "wp" => {
                    if val_str.eq_ignore_ascii_case("default")
                        || val_str.eq_ignore_ascii_case("procedural")
                    {
                        ui::request_wallpaper_change(None);
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "Restored procedural Artan UI backdrop.");
                    } else {
                        let wp = if val_str.is_empty() {
                            String::from("/System/ui/Wallpapers/wallpaper_06.jpg")
                        } else {
                            resolve_path(val_str)
                        };
                        match fs::read_file(&wp) {
                            Ok(bytes) if crate::image::ImageFormat::detect(&bytes).is_some() => {
                                ui::request_wallpaper_change(Some(&wp));
                                sink.set_color(ok_green);
                                let _ = writeln!(SinkWriter(sink), "Wallpaper updated: {}", wp);
                            }
                            Ok(_) => {
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "Unsupported image format: {}", wp);
                            }
                            Err(_) => {
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "Wallpaper file not found: {}", wp);
                            }
                        }
                    }
                }
                _ => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Unknown fx option '{}'. Try: panel, window, launcher, blur, alpha, shadow, radius, reset, wp",
                        sub
                    );
                }
            }
        }
        "wallpaper" | "wp" => {
            let trimmed = rest.trim();
            if trimmed.is_empty() {
                let cur = ui::pending_wallpaper_override()
                    .unwrap_or_else(|| ui::theme::DesktopConfig::load().wallpaper_path)
                    .unwrap_or_else(|| String::from("procedural"));
                sink.set_color(dir_cyan);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Active Wallpaper: {} (Usage: wallpaper <default | path>)",
                    cur
                );
            } else {
                let target = trimmed
                    .strip_prefix("set ")
                    .unwrap_or(trimmed)
                    .trim()
                    .trim_matches('"');
                if target.eq_ignore_ascii_case("default")
                    || target.eq_ignore_ascii_case("procedural")
                    || target.eq_ignore_ascii_case("reset")
                {
                    ui::request_wallpaper_change(None);
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Restored procedural Artan UI backdrop.");
                } else {
                    let wp = resolve_path(target);
                    match fs::read_file(&wp) {
                        Ok(bytes) if crate::image::ImageFormat::detect(&bytes).is_some() => {
                            ui::request_wallpaper_change(Some(&wp));
                            sink.set_color(ok_green);
                            let _ = writeln!(SinkWriter(sink), "Wallpaper updated: {}", wp);
                        }
                        Ok(_) => {
                            sink.set_color(warn_amber);
                            let _ = writeln!(SinkWriter(sink), "Unsupported image format: {}", wp);
                        }
                        Err(_) => {
                            sink.set_color(warn_amber);
                            let _ = writeln!(SinkWriter(sink), "Wallpaper file not found: {}", wp);
                        }
                    }
                }
            }
        }
        "wifi" => {
            let mut it = rest.split_whitespace();
            match it.next() {
                None => {
                    let s = crate::drivers::net::snapshot();
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Wi-Fi: {} (SSID: {}) | Usage: wifi <on|off|toggle|connect <ssid>>",
                        if s.wifi_enabled { "On" } else { "Off" },
                        s.wifi_ssid
                    );
                }
                Some("on") | Some("enable") => {
                    crate::drivers::net::set_wifi_enabled(true);
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Wi-Fi adapter enabled.");
                }
                Some("off") | Some("disable") => {
                    crate::drivers::net::set_wifi_enabled(false);
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Wi-Fi adapter disabled.");
                }
                Some("toggle") => {
                    let next = !crate::drivers::net::snapshot().wifi_enabled;
                    crate::drivers::net::set_wifi_enabled(next);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Wi-Fi adapter: {}",
                        if next { "On" } else { "Off" }
                    );
                }
                Some("connect") => {
                    let ssid = rest.trim().strip_prefix("connect").unwrap_or("").trim();
                    let ssid = if ssid.is_empty() { "Artan-5G" } else { ssid };
                    crate::drivers::net::connect_wifi_profile(ssid);
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Connected to Wi-Fi network '{}'.", ssid);
                }
                Some("autoconnect") => {
                    let cur = crate::drivers::net::snapshot().wifi_autoconnect;
                    let next = it
                        .next()
                        .and_then(crate::constants::parse_bool_flag)
                        .unwrap_or(!cur);
                    crate::drivers::net::set_wifi_autoconnect(next);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Wi-Fi auto-connect: {}",
                        if next { "On" } else { "Off" }
                    );
                }
                Some("randmac") => {
                    let cur = crate::drivers::net::snapshot().wifi_rand_mac;
                    let next = it
                        .next()
                        .and_then(crate::constants::parse_bool_flag)
                        .unwrap_or(!cur);
                    crate::drivers::net::set_wifi_rand_mac(next);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Wi-Fi randomized MAC: {}",
                        if next { "On" } else { "Off" }
                    );
                }
                Some("band") => {
                    let band = it.next().unwrap_or("auto");
                    crate::drivers::net::set_wifi_band(band);
                    let s = crate::drivers::net::snapshot();
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Wi-Fi preferred band: {}", s.wifi_band);
                }
                Some("airplane") => {
                    let cur = crate::drivers::net::airplane_mode();
                    let next = it
                        .next()
                        .and_then(crate::constants::parse_bool_flag)
                        .unwrap_or(!cur);
                    crate::drivers::net::set_airplane_mode(next);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Airplane mode: {}",
                        if next { "On" } else { "Off" }
                    );
                }
                Some("hotspot") => {
                    let cur = crate::drivers::net::hotspot_enabled();
                    let next = it
                        .next()
                        .and_then(crate::constants::parse_bool_flag)
                        .unwrap_or(!cur);
                    crate::drivers::net::set_hotspot_enabled(next);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Mobile hotspot: {}",
                        if next { "On" } else { "Off" }
                    );
                }
                Some("saved") => {
                    let profiles = crate::drivers::net::saved_wifi_profiles();
                    for p in profiles {
                        let _ = writeln!(
                            SinkWriter(sink),
                            "WIFI|{}|{}|{}|{}|{}",
                            p.ssid,
                            p.security,
                            p.band,
                            p.signal_pct,
                            if p.autoconnect { 1 } else { 0 }
                        );
                    }
                }
                Some("disconnect") => {
                    crate::drivers::net::disconnect_wifi();
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Disconnected from Wi-Fi network.");
                }
                Some("forget") => {
                    let ssid = rest.trim().strip_prefix("forget").unwrap_or("").trim();
                    if ssid.is_empty() {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: wifi forget <ssid>");
                    } else if crate::drivers::net::forget_wifi_profile(ssid) {
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "Forgot Wi-Fi network '{}'.", ssid);
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Saved Wi-Fi network '{}' not found.", ssid);
                    }
                }
                Some("profile_auto") => {
                    let after = rest.trim().strip_prefix("profile_auto").unwrap_or("").trim();
                    let mut sp = after.splitn(2, char::is_whitespace);
                    let flag_s = sp.next().unwrap_or("");
                    let ssid = sp.next().unwrap_or("").trim();
                    if let (Some(on), false) = (crate::constants::parse_bool_flag(flag_s), ssid.is_empty()) {
                        if crate::drivers::net::set_wifi_profile_autoconnect(ssid, on) {
                            sink.set_color(ok_green);
                            let _ = writeln!(
                                SinkWriter(sink),
                                "Auto-connect for '{}': {}",
                                ssid,
                                if on { "On" } else { "Off" }
                            );
                        } else {
                            sink.set_color(warn_amber);
                            let _ = writeln!(SinkWriter(sink), "Saved Wi-Fi network '{}' not found.", ssid);
                        }
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: wifi profile_auto <on|off> <ssid>");
                    }
                }
                Some("add") => {
                    let ssid = rest.trim().strip_prefix("add").unwrap_or("").trim();
                    if ssid.is_empty() {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: wifi add <ssid>");
                    } else {
                        let _ = crate::drivers::net::add_wifi_profile(ssid, "WPA3-SAE", "5 GHz");
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "Saved and connected to Wi-Fi '{}'.", ssid);
                    }
                }
                Some(other) => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Unknown wifi option '{}'. Usage: wifi <on|off|toggle|connect <ssid>|disconnect|saved|add <ssid>|forget <ssid>|profile_auto <on|off> <ssid>|autoconnect|randmac|band|airplane|hotspot>",
                        other
                    );
                }
            }
        }
        "hotspot" => {
            let mut it = rest.split_whitespace();
            match it.next() {
                None => {
                    let on = crate::drivers::net::hotspot_enabled();
                    let s = crate::drivers::net::snapshot();
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Hotspot: {} | SSID: {} | Security: {} | Band: {} | Gateway: 192.168.137.1/24 | Source: {} | Max Clients: {}",
                        if on { "On" } else { "Off" },
                        s.hotspot_ssid,
                        s.hotspot_security,
                        s.hotspot_band,
                        s.hotspot_share_from,
                        s.hotspot_max_clients
                    );
                }
                Some("on") | Some("enable") => {
                    crate::drivers::net::set_hotspot_enabled(true);
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Mobile hotspot enabled.");
                }
                Some("off") | Some("disable") => {
                    crate::drivers::net::set_hotspot_enabled(false);
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Mobile hotspot disabled.");
                }
                Some("toggle") => {
                    let next = !crate::drivers::net::hotspot_enabled();
                    crate::drivers::net::set_hotspot_enabled(next);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Mobile hotspot: {}",
                        if next { "On" } else { "Off" }
                    );
                }
                Some("ssid") => {
                    let name = rest.trim().strip_prefix("ssid").unwrap_or("").trim();
                    if name.is_empty() {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: hotspot ssid <name>");
                    } else {
                        crate::drivers::net::set_hotspot_ssid(name);
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "Hotspot SSID set to '{}'.", name);
                    }
                }
                Some("password") | Some("pass") => {
                    let after = rest
                        .trim()
                        .strip_prefix("password")
                        .or_else(|| rest.trim().strip_prefix("pass"))
                        .unwrap_or("")
                        .trim();
                    crate::drivers::net::set_hotspot_password(after);
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Hotspot password updated.");
                }
                Some("band") => {
                    let b = it.next().unwrap_or("5ghz");
                    crate::drivers::net::set_hotspot_band(b);
                    let s = crate::drivers::net::snapshot();
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Hotspot frequency band: {}", s.hotspot_band);
                }
                Some("security") | Some("sec") => {
                    let sec = it.next().unwrap_or("wpa3");
                    crate::drivers::net::set_hotspot_security(sec);
                    let s = crate::drivers::net::snapshot();
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Hotspot security: {}", s.hotspot_security);
                }
                Some("share") | Some("source") => {
                    let src = it.next().unwrap_or("ethernet");
                    crate::drivers::net::set_hotspot_share_from(src);
                    let s = crate::drivers::net::snapshot();
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Hotspot internet source: {}", s.hotspot_share_from);
                }
                Some("maxclients") | Some("max") => {
                    let n = it.next().and_then(|v| v.parse::<u8>().ok()).unwrap_or(8);
                    crate::drivers::net::set_hotspot_max_clients(n);
                    let s = crate::drivers::net::snapshot();
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Hotspot max clients: {}", s.hotspot_max_clients);
                }
                Some(other) => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Unknown hotspot option '{}'. Usage: hotspot <on|off|toggle|ssid <name>|password <pass>|band <2.4ghz|5ghz>|security <wpa3|wpa2|open>|share <ethernet|wifi>|maxclients <1-16>>",
                        other
                    );
                }
            }
        }
        "vpn" => {
            let mut it = rest.split_whitespace();
            match it.next() {
                None => {
                    let s = crate::drivers::net::snapshot();
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "VPN: {} | Profile: {} | Protocol: {} | KillSwitch={} | AutoConnect={} | DNSProtect={}",
                        if s.vpn_enabled { "Connected" } else { "Disconnected" },
                        s.vpn_profile,
                        s.vpn_protocol,
                        s.vpn_killswitch,
                        s.vpn_autoconnect,
                        s.vpn_dns_protect
                    );
                }
                Some("on") | Some("enable") => {
                    crate::drivers::net::set_vpn_enabled(true);
                    let s = crate::drivers::net::snapshot();
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "VPN connected ({}, {}).",
                        s.vpn_profile,
                        s.vpn_protocol
                    );
                }
                Some("off") | Some("disable") => {
                    crate::drivers::net::set_vpn_enabled(false);
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "VPN disconnected.");
                }
                Some("toggle") => {
                    let next = !crate::drivers::net::snapshot().vpn_enabled;
                    crate::drivers::net::set_vpn_enabled(next);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "VPN: {}",
                        if next { "Connected" } else { "Disconnected" }
                    );
                }
                Some("profile") => {
                    let name = rest.trim().strip_prefix("profile").unwrap_or("").trim();
                    let name = if name.is_empty() {
                        "Artan WireGuard"
                    } else {
                        name
                    };
                    crate::drivers::net::set_vpn_profile(name);
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "VPN profile active: {}", name);
                }
                Some("protocol") | Some("proto") => {
                    let p = it.next().unwrap_or("wireguard");
                    crate::drivers::net::set_vpn_protocol(p);
                    let s = crate::drivers::net::snapshot();
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "VPN protocol: {}", s.vpn_protocol);
                }
                Some("killswitch") => {
                    let cur = crate::drivers::net::snapshot().vpn_killswitch;
                    let next = it
                        .next()
                        .and_then(crate::constants::parse_bool_flag)
                        .unwrap_or(!cur);
                    crate::drivers::net::set_vpn_killswitch(next);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "VPN kill switch: {}",
                        if next { "On" } else { "Off" }
                    );
                }
                Some("autoconnect") => {
                    let cur = crate::drivers::net::snapshot().vpn_autoconnect;
                    let next = it
                        .next()
                        .and_then(crate::constants::parse_bool_flag)
                        .unwrap_or(!cur);
                    crate::drivers::net::set_vpn_autoconnect(next);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "VPN auto-connect: {}",
                        if next { "On" } else { "Off" }
                    );
                }
                Some("dnsprotect") => {
                    let cur = crate::drivers::net::snapshot().vpn_dns_protect;
                    let next = it
                        .next()
                        .and_then(crate::constants::parse_bool_flag)
                        .unwrap_or(!cur);
                    crate::drivers::net::set_vpn_dns_protect(next);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "VPN DNS leak protection: {}",
                        if next { "On" } else { "Off" }
                    );
                }
                Some(other) => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Unknown vpn option '{}'. Usage: vpn <on|off|toggle|profile <name>|protocol <wireguard|ikev2|openvpn>|killswitch|autoconnect|dnsprotect>",
                        other
                    );
                }
            }
        }
        "mouse" => {
            let mut it = rest.split_whitespace();
            match it.next() {
                None => {
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Mouse: speed={}% | primary={} | natural_scroll={} | wheel={} | packets={}",
                        crate::drivers::mouse::sensitivity_percent(),
                        if crate::drivers::mouse::left_handed() { "Right" } else { "Left" },
                        crate::drivers::mouse::natural_scroll(),
                        crate::drivers::mouse::has_scroll_wheel(),
                        crate::drivers::mouse::packet_count()
                    );
                }
                Some("speed") | Some("sensitivity") => {
                    if let Some(v) = it.next().and_then(|s| s.parse::<u16>().ok()) {
                        crate::drivers::mouse::set_sensitivity_percent(v);
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Pointer speed: {}%",
                            crate::drivers::mouse::sensitivity_percent()
                        );
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: mouse speed <50..200>");
                    }
                }
                Some("button") | Some("primary") => {
                    let side = it.next().unwrap_or("");
                    if side.eq_ignore_ascii_case("right") {
                        crate::drivers::mouse::set_left_handed(true);
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "Primary mouse button: Right (Left-Handed)");
                    } else if side.eq_ignore_ascii_case("left") {
                        crate::drivers::mouse::set_left_handed(false);
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "Primary mouse button: Left (Standard)");
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: mouse button <left|right>");
                    }
                }
                Some("natural") => {
                    let cur = crate::drivers::mouse::natural_scroll();
                    let next = match it.next() {
                        Some(v) => crate::constants::parse_bool_flag(v).unwrap_or(!cur),
                        None => !cur,
                    };
                    crate::drivers::mouse::set_natural_scroll(next);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Natural scrolling: {}",
                        if next { "On" } else { "Off" }
                    );
                }
                Some(other) => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Unknown mouse option '{}'. Usage: mouse [speed <50..200> | button <left|right> | natural <on|off>]",
                        other
                    );
                }
            }
        }
        "desktop" => {
            let mut it = rest.split_whitespace();
            match it.next() {
                Some("iconsize") | Some("icon_size") => {
                    let sz = it.next().unwrap_or("medium").to_ascii_lowercase();
                    let canon = if sz == "small" || sz == "0" {
                        "small"
                    } else if sz == "large" || sz == "2" {
                        "large"
                    } else {
                        "medium"
                    };
                    let home = crate::security::active_user().home_dir;
                    let data_dir = alloc::format!("{}/Data", home);
                    let _ = fs::create_dir(&data_dir);
                    let cfg_path = alloc::format!("{}/desktop_icon_size.cfg", data_dir);
                    let _ = fs::write_file(&cfg_path, canon.as_bytes());
                    crate::ui::shell_svc::bump_user_gen();
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Desktop icon size: {}", canon);
                }
                _ => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "Usage: desktop iconsize <small|medium|large>");
                }
            }
        }
        "font" => {
            let mut it = rest.split_whitespace();
            match it.next() {
                None | Some("list") => {
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Active Font: {} (id={}, size={}, ttf={})",
                        crate::font::active_font_name(),
                        crate::font::active_font_id(),
                        crate::font::active_font_size().label(),
                        crate::font::is_ttf_active()
                    );
                    sink.set_color(text_primary);
                    let cur_id = crate::font::active_font_id();
                    for d in crate::font::list_font_catalog() {
                        let mark = if d.id == cur_id { "*" } else { " " };
                        let _ = writeln!(
                            SinkWriter(sink),
                            "  {} {:<20} -> {}",
                            mark,
                            d.id,
                            d.display_name
                        );
                    }
                    let _ = writeln!(
                        SinkWriter(sink),
                        "UTF-8 Sample: Çç Ğğ İı Öö Şş Üü • ₺ € ° ✓"
                    );
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Usage: font [list | next | prev | set <artan|artan-light|artan-medium|artan-semibold|artan-bold|arial|times|tahoma|courier> | size <small|medium|large|xlarge>]"
                    );
                }
                Some("next") => {
                    let name = crate::font::cycle_font(1);
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Active font switched: {}", name);
                }
                Some("prev") => {
                    let name = crate::font::cycle_font(-1);
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Active font switched: {}", name);
                }
                Some("size") => {
                    let target = it.next().unwrap_or("");
                    if target.is_empty() {
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Active Font Size: {} (options: small, medium, large, xlarge)",
                            crate::font::active_font_size().label()
                        );
                    } else if let Some(sz) = crate::font::FontSize::from_str(target) {
                        crate::font::set_font_size(sz);
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "System font size updated: {}", sz.label());
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Unknown font size '{}'. Use: small | medium | large | xlarge",
                            target
                        );
                    }
                }
                Some("set") => {
                    let target = it.next().unwrap_or("");
                    match crate::font::set_font_by_name(target) {
                        Ok(name) => {
                            sink.set_color(ok_green);
                            let _ = writeln!(
                                SinkWriter(sink),
                                "Font updated: {} (Çç Ğğ İı Öö Şş Üü)",
                                name
                            );
                        }
                        Err(err) => {
                            sink.set_color(warn_amber);
                            let _ = writeln!(
                                SinkWriter(sink),
                                "{}: '{}'. Example: font set artan | artan-light | artan-semibold | artan-bold | arial",
                                err,
                                target
                            );
                        }
                    }
                }
                Some(other) => match crate::font::set_font_by_name(other) {
                    Ok(name) => {
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "Active font: {}", name);
                    }
                    Err(err) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "{}. Usage: font [list | next | prev | set <arial|times|tahoma|courier|sans|mono|bold>]",
                            err
                        );
                    }
                },
            }
        }
        "kbd" => {
            if rest.is_empty() {
                let cur = crate::drivers::keyboard::layout();
                sink.set_color(ok_green);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Keyboard Layout: {} ({}) | Options: trq, trf, us (switch with Alt+Shift)",
                    cur.display_name(),
                    cur.slug()
                );
            } else if let Some(lay) = crate::drivers::keyboard::KeyboardLayout::from_str(rest) {
                crate::drivers::keyboard::set_layout(lay);
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "Keyboard layout set to: {}", lay.display_name());
            } else {
                sink.set_color(warn_amber);
                let _ = writeln!(SinkWriter(sink), "Usage: kbd <trq|trf|us>");
            }
        }
        "lang" => {
            let trimmed = rest.trim();
            if trimmed.is_empty() {
                let code = crate::i18n::active_code();
                let name = crate::i18n::active_name();
                let keys = crate::i18n::active_key_count();
                sink.set_color(ok_green);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Active Locale: {} ({}) [{} .artloc keys] -> {}",
                    name,
                    code,
                    keys,
                    crate::i18n::tr("common.welcome", "Welcome to Artan OS!")
                );
                sink.set_color(text_primary);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Usage: lang <list|next|set <code>|tr <key>|en-US|tr-TR>"
                );
            } else if trimmed.eq_ignore_ascii_case("list") {
                let cur = crate::i18n::active_code();
                sink.set_color(dir_cyan);
                let _ = writeln!(SinkWriter(sink), "Installed .artloc Language Packs (/System/Languages):");
                for d in crate::i18n::available_locales() {
                    let active = if artan_shared::artloc::locale_eq(&d.code, &cur) {
                        "*"
                    } else {
                        " "
                    };
                    sink.set_color(if active == "*" { ok_green } else { text_primary });
                    let _ = writeln!(
                        SinkWriter(sink),
                        "  [{}] {:<8} {} ({})",
                        active,
                        d.code,
                        d.name,
                        d.english_name
                    );
                }
            } else if trimmed.eq_ignore_ascii_case("next") {
                let d = crate::i18n::cycle_locale();
                sink.set_color(ok_green);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Language switched: {} ({}) -> {}",
                    d.name,
                    d.code,
                    crate::i18n::tr("common.welcome", "Welcome to Artan OS!")
                );
            } else if let Some(key_q) = trimmed.strip_prefix("tr ").or_else(|| trimmed.strip_prefix("get ")) {
                let k = key_q.trim();
                match crate::i18n::tr_opt(k) {
                    Some(v) => {
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "{} = {}", k, v);
                    }
                    None => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Key '{}' not found in active .artloc catalog.", k);
                    }
                }
            } else {
                let target = trimmed.strip_prefix("set ").unwrap_or(trimmed).trim();
                match crate::i18n::set_locale(target) {
                    Ok(d) => {
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Language switched: {} ({}) -> {}",
                            d.name,
                            d.code,
                            crate::i18n::tr("common.welcome", "Welcome to Artan OS!")
                        );
                    }
                    Err(e) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Error: {} (run 'lang list')", e);
                    }
                }
            }
        }
        "fsck" => {
            let parts: Vec<&str> = rest.split_whitespace().collect();
            if parts.len() >= 2 && parts[0].eq_ignore_ascii_case("afs") {
                let target = resolve_path(parts[1]);
                match fs::fsck_afs(&target) {
                    Ok(r) => {
                        sink.set_color(if r.ok { ok_green } else { warn_amber });
                        let _ = writeln!(
                            SinkWriter(sink),
                            "AFS fsck '{}': ok={} | SB={} BackupSB={} | WAL_replayed={} | inodes={} (corrupt={}) | used_blks={} free={}/{}",
                            target,
                            r.ok,
                            r.superblock_ok,
                            r.backup_superblock_ok,
                            r.journal_replayed,
                            r.inodes_checked,
                            r.corrupt_inodes,
                            r.used_blocks_verified,
                            r.free_blocks_actual,
                            r.free_blocks_reported
                        );
                        serial_println!(
                            "[FSCK-AFS] '{}' ok={} inodes={} free={}/{}",
                            target,
                            r.ok,
                            r.inodes_checked,
                            r.free_blocks_actual,
                            r.free_blocks_reported
                        );
                    }
                    Err(e) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "fsck afs error: {}", e);
                    }
                }
            } else {
                let repair = rest.trim().eq_ignore_ascii_case("repair")
                    || rest.trim().eq_ignore_ascii_case("--repair")
                    || rest.trim().eq_ignore_ascii_case("-y");
                for (tone, line) in crate::recovery::run_fsck(repair) {
                    sink.set_color(match tone {
                        crate::recovery::TONE_ACCENT => dir_cyan,
                        crate::recovery::TONE_OK => ok_green,
                        crate::recovery::TONE_WARN => warn_amber,
                        crate::recovery::TONE_ERR => RgbColor::new(248, 113, 113),
                        _ => text_primary,
                    });
                    let _ = writeln!(SinkWriter(sink), "{}", line);
                }
            }
        }
        "recovery" => {
            let sub = rest.trim().to_ascii_lowercase();
            match sub.as_str() {
                "" | "enter" | "open" => {
                    sink.set_color(dir_cyan);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Entering Ring 0 Artan OS Kernel Recovery Environment..."
                    );
                    crate::ui::request_enter_recovery();
                }
                "status" | "health" => {
                    for (tone, line) in crate::recovery::health_summary_lines() {
                        sink.set_color(match tone {
                            crate::recovery::TONE_ACCENT => dir_cyan,
                            crate::recovery::TONE_OK => ok_green,
                            crate::recovery::TONE_WARN => warn_amber,
                            crate::recovery::TONE_ERR => RgbColor::new(248, 113, 113),
                            _ => text_primary,
                        });
                        let _ = writeln!(SinkWriter(sink), "{}", line);
                    }
                }
                "verify" => {
                    for (tone, line) in crate::recovery::run_package_verification() {
                        sink.set_color(match tone {
                            crate::recovery::TONE_ACCENT => dir_cyan,
                            crate::recovery::TONE_OK => ok_green,
                            crate::recovery::TONE_WARN => warn_amber,
                            crate::recovery::TONE_ERR => RgbColor::new(248, 113, 113),
                            _ => text_primary,
                        });
                        let _ = writeln!(SinkWriter(sink), "{}", line);
                    }
                }
                "reset-ui" => {
                    for (tone, line) in crate::recovery::reset_ui_and_autostart() {
                        sink.set_color(match tone {
                            crate::recovery::TONE_ACCENT => dir_cyan,
                            crate::recovery::TONE_OK => ok_green,
                            crate::recovery::TONE_WARN => warn_amber,
                            crate::recovery::TONE_ERR => RgbColor::new(248, 113, 113),
                            _ => text_primary,
                        });
                        let _ = writeln!(SinkWriter(sink), "{}", line);
                    }
                }
                "boot-once" | "recovery-once" => {
                    match crate::recovery::set_boot_mode_cfg(crate::recovery::BootMode::Recovery, true) {
                        Ok(()) => {
                            sink.set_color(ok_green);
                            let _ = writeln!(
                                SinkWriter(sink),
                                "Next boot scheduled for Kernel Recovery Environment (one-shot)."
                            );
                        }
                        Err(e) => {
                            sink.set_color(RgbColor::new(248, 113, 113));
                            let _ = writeln!(SinkWriter(sink), "Error: {}", e);
                        }
                    }
                }
                "safe-once" => {
                    match crate::recovery::set_boot_mode_cfg(crate::recovery::BootMode::Safe, true) {
                        Ok(()) => {
                            sink.set_color(ok_green);
                            let _ = writeln!(
                                SinkWriter(sink),
                                "Next boot scheduled for Safe Boot Mode (one-shot)."
                            );
                        }
                        Err(e) => {
                            sink.set_color(RgbColor::new(248, 113, 113));
                            let _ = writeln!(SinkWriter(sink), "Error: {}", e);
                        }
                    }
                }
                "safe" => {
                    match crate::recovery::set_boot_mode_cfg(crate::recovery::BootMode::Safe, false) {
                        Ok(()) => {
                            sink.set_color(ok_green);
                            let _ = writeln!(
                                SinkWriter(sink),
                                "Persistent Safe Boot Mode enabled in /Data/System/boot_mode.cfg."
                            );
                        }
                        Err(e) => {
                            sink.set_color(RgbColor::new(248, 113, 113));
                            let _ = writeln!(SinkWriter(sink), "Error: {}", e);
                        }
                    }
                }
                "normal" => {
                    crate::recovery::set_safe_mode(false);
                    match crate::recovery::set_boot_mode_cfg(crate::recovery::BootMode::Normal, false) {
                        Ok(()) => {
                            sink.set_color(ok_green);
                            let _ = writeln!(SinkWriter(sink), "Boot mode reset to Normal.");
                        }
                        Err(e) => {
                            sink.set_color(RgbColor::new(248, 113, 113));
                            let _ = writeln!(SinkWriter(sink), "Error: {}", e);
                        }
                    }
                }
                _ => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Usage: recovery <enter|status|verify|reset-ui|boot-once|safe-once|safe|normal>"
                    );
                }
            }
        }
        "bootscreen" => {
            let trimmed = rest.trim();
            let (sub, arg) = match trimmed.split_once(' ') {
                Some((a, b)) => (a.trim().to_ascii_lowercase(), b.trim()),
                None => (trimmed.to_ascii_lowercase(), ""),
            };
            match sub.as_str() {
                "" | "preview" | "boot" => {
                    sink.set_color(dir_cyan);
                    let _ = writeln!(SinkWriter(sink), "Launching live Boot Animation & Welcome preview...");
                    crate::ui::request_bootscreen_preview(1);
                }
                "update" | "preview-update" => {
                    sink.set_color(dir_cyan);
                    let _ = writeln!(SinkWriter(sink), "Launching live System Update screen preview...");
                    crate::ui::request_bootscreen_preview(2);
                }
                "welcome" => {
                    sink.set_color(dir_cyan);
                    let _ = writeln!(SinkWriter(sink), "Launching live Welcome screen preview...");
                    crate::ui::request_bootscreen_preview(3);
                }
                "shutdown" | "kapat" => {
                    sink.set_color(dir_cyan);
                    let _ = writeln!(SinkWriter(sink), "Launching live Shutting down screen preview...");
                    crate::ui::request_bootscreen_preview(4);
                }
                "reboot" | "restart" | "yenidenbaslat" => {
                    sink.set_color(dir_cyan);
                    let _ = writeln!(SinkWriter(sink), "Launching live Restarting screen preview...");
                    crate::ui::request_bootscreen_preview(5);
                }
                "stage-update" | "update-once" => {
                    let ver = if arg.is_empty() { "1.1.0" } else { arg };
                    match crate::ui::boot_splash::schedule_pending_update(
                        ver,
                        "Artan OS Core, Artan UI & .artloc System Update",
                    ) {
                        Ok(()) => {
                            sink.set_color(ok_green);
                            let _ = writeln!(
                                SinkWriter(sink),
                                "Staged offline System Update v{} in /Data/System/pending_update.cfg (will run on next boot).",
                                ver
                            );
                        }
                        Err(e) => {
                            sink.set_color(RgbColor::new(248, 113, 113));
                            let _ = writeln!(SinkWriter(sink), "Error: {}", e);
                        }
                    }
                }
                _ => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Usage: bootscreen <preview|update|welcome|shutdown|reboot|stage-update [ver]>"
                    );
                }
            }
        }
        "location" | "gps" | "konum" => {
            use crate::drivers::location::{self, LocationMode};
            let trimmed = rest.trim();
            if trimmed.is_empty() {
                let s = location::snapshot();
                sink.set_color(ok_green);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Location: {} | mode={} | fix={} | lat={} | lon={} | alt={} | acc=+-{}m | sats={}",
                    if s.enabled { "ON" } else { "OFF" },
                    s.mode.slug(),
                    s.has_fix,
                    location::format_coord(s.lat_e6, 'N', 'S'),
                    location::format_coord(s.lon_e6, 'E', 'W'),
                    location::format_altitude(s.alt_dm),
                    s.accuracy_m,
                    s.satellites
                );
            } else if trimmed.eq_ignore_ascii_case("policy_raw") {
                for id in location::blocked_apps_snapshot() {
                    let _ = writeln!(SinkWriter(sink), "BLOCKED|{}", id);
                }
            } else if trimmed.eq_ignore_ascii_case("on") || trimmed.eq_ignore_ascii_case("enable") {
                location::set_enabled(true);
                let val = crate::i18n::tr("common.on", "On");
                let msg = crate::i18n::tr_fmt(
                    "settings.location.status_enabled",
                    "Location services: {val}",
                    &[("val", &val)],
                );
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "{}", msg);
            } else if trimmed.eq_ignore_ascii_case("off") || trimmed.eq_ignore_ascii_case("disable") {
                location::set_enabled(false);
                let val = crate::i18n::tr("common.off", "Off");
                let msg = crate::i18n::tr_fmt(
                    "settings.location.status_enabled",
                    "Location services: {val}",
                    &[("val", &val)],
                );
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "{}", msg);
            } else if trimmed.eq_ignore_ascii_case("toggle") {
                let next = !location::is_enabled();
                location::set_enabled(next);
                let val = if next {
                    crate::i18n::tr("common.on", "On")
                } else {
                    crate::i18n::tr("common.off", "Off")
                };
                let msg = crate::i18n::tr_fmt(
                    "settings.location.status_enabled",
                    "Location services: {val}",
                    &[("val", &val)],
                );
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "{}", msg);
            } else if trimmed.eq_ignore_ascii_case("refresh") {
                let s = location::refresh_fix();
                let coords = format!(
                    "{}, {}",
                    location::format_coord(s.lat_e6, 'N', 'S'),
                    location::format_coord(s.lon_e6, 'E', 'W')
                );
                let msg = crate::i18n::tr_fmt(
                    "settings.location.status_refreshed",
                    "GPS fix updated: {val}",
                    &[("val", &coords)],
                );
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "{}", msg);
            } else if let Some(arg) = trimmed.strip_prefix("mode ").map(str::trim) {
                if let Some(m) = LocationMode::from_str(arg) {
                    location::set_mode(m);
                    let m_lbl = match m {
                        LocationMode::HighAccuracy => {
                            crate::i18n::tr("settings.location.mode_high", "High Accuracy")
                        }
                        LocationMode::BatterySaving => {
                            crate::i18n::tr("settings.location.mode_battery", "Battery Saving")
                        }
                        LocationMode::DeviceOnly => {
                            crate::i18n::tr("settings.location.mode_gps", "Device GPS Only")
                        }
                    };
                    let msg = crate::i18n::tr_fmt(
                        "settings.location.status_mode",
                        "Location accuracy: {val}",
                        &[("val", &m_lbl)],
                    );
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "{}", msg);
                } else {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "Usage: location mode <high|battery|gps>");
                }
            } else if let Some(arg) = trimmed.strip_prefix("preset ").map(str::trim) {
                if location::apply_preset(arg) {
                    let s = location::snapshot();
                    let coords = format!(
                        "{}, {}",
                        location::format_coord(s.lat_e6, 'N', 'S'),
                        location::format_coord(s.lon_e6, 'E', 'W')
                    );
                    let msg = crate::i18n::tr_fmt(
                        "settings.location.status_refreshed",
                        "GPS fix updated: {val}",
                        &[("val", &coords)],
                    );
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "{}", msg);
                } else {
                    sink.set_color(warn_amber);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Usage: location preset <istanbul|ankara|izmir|london|newyork|tokyo>"
                    );
                }
            } else if let Some(nmea) = trimmed.strip_prefix("nmea ").map(str::trim) {
                match location::ingest_nmea(nmea) {
                    Ok(fix) => {
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "NMEA parsed: {}, {} (sats={}, alt={})",
                            location::format_coord(fix.lat_e6, 'N', 'S'),
                            location::format_coord(fix.lon_e6, 'E', 'W'),
                            fix.satellites,
                            location::format_altitude(fix.alt_dm)
                        );
                    }
                    Err(e) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "NMEA error: {}", e);
                    }
                }
            } else if let Some(app_id) = trimmed.strip_prefix("allow ").map(str::trim) {
                let _ = location::set_app_allowed(app_id, true);
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "Location allowed for {}", app_id);
            } else if let Some(app_id) = trimmed.strip_prefix("block ").map(str::trim) {
                let _ = location::set_app_allowed(app_id, false);
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "Location blocked for {}", app_id);
            } else if trimmed.eq_ignore_ascii_case("reset") {
                location::reset_app_policies();
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "All application location permissions reset.");
            } else {
                sink.set_color(warn_amber);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Usage: location <on|off|toggle|refresh|mode <high|battery|gps>|preset <city>|nmea <$GP...>|allow <id>|block <id>|reset>"
                );
            }
        }
        "datefmt" => {
            if rest.is_empty() {
                sink.set_color(ok_green);
                let _ = writeln!(
                    SinkWriter(sink),
                    "{} | date={} time={} seconds={} (Usage: datefmt <dmy|ymd|mdy|24h|12h|seconds <on|off>>)",
                    rtc::format_panel_clock(rtc::now_local()),
                    rtc::date_format().slug(),
                    rtc::time_format().slug(),
                    rtc::show_seconds()
                );
            } else if let Some(arg) = rest
                .strip_prefix("seconds ")
                .or_else(|| rest.strip_prefix("sec "))
            {
                if let Some(en) = ui::constants::parse_bool_flag(arg) {
                    rtc::set_show_seconds(en);
                    let state_lbl = if en {
                        crate::i18n::tr("common.on", "On")
                    } else {
                        crate::i18n::tr("common.off", "Off")
                    };
                    let msg = crate::i18n::tr_fmt(
                        "settings.region.status_seconds",
                        "Show seconds: {val}",
                        &[("val", &state_lbl)],
                    );
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "{}", msg);
                } else {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "Usage: datefmt seconds <on|off>");
                }
            } else if let Some(df) = rtc::DateFormat::from_str(rest) {
                rtc::set_date_format(df);
                let val = rtc::format_date(rtc::now_local());
                let msg = crate::i18n::tr_fmt(
                    "settings.region.status_date_fmt",
                    "Date format: {val}",
                    &[("val", &val)],
                );
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "{}", msg);
            } else if let Some(tf) = rtc::TimeFormat::from_str(rest) {
                rtc::set_time_format(tf);
                let val = rtc::format_time(rtc::now_local());
                let msg = crate::i18n::tr_fmt(
                    "settings.region.status_time_fmt",
                    "Clock format: {val}",
                    &[("val", &val)],
                );
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "{}", msg);
            } else {
                sink.set_color(warn_amber);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Usage: datefmt <dmy|ymd|mdy|24h|12h|seconds <on|off>>"
                );
            }
        }
        "net" | "ifconfig" => {
            let mut it = rest.split_whitespace();
            match it.next() {
                Some("dns") => {
                    if let Some(ip) = it.next().and_then(crate::drivers::net::parse_ipv4) {
                        crate::drivers::net::set_dns_server(ip);
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "DNS server updated to {}.",
                            crate::drivers::net::fmt_ip(ip)
                        );
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: net dns <a.b.c.d>");
                    }
                }
                Some("metered") => {
                    let cur = crate::drivers::net::snapshot().eth_metered;
                    let next = it
                        .next()
                        .and_then(crate::constants::parse_bool_flag)
                        .unwrap_or(!cur);
                    crate::drivers::net::set_eth_metered(next);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Ethernet metered connection: {}",
                        if next { "On" } else { "Off" }
                    );
                }
                Some("autodhcp") => {
                    let cur = crate::drivers::net::snapshot().eth_auto_dhcp;
                    let next = it
                        .next()
                        .and_then(crate::constants::parse_bool_flag)
                        .unwrap_or(!cur);
                    crate::drivers::net::set_eth_auto_dhcp(next);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Ethernet automatic IPv4 (DHCP): {}",
                        if next { "On" } else { "Off" }
                    );
                }
                Some("ipv6") => {
                    let cur = crate::drivers::net::ipv6::is_enabled();
                    let next = it
                        .next()
                        .and_then(crate::constants::parse_bool_flag)
                        .unwrap_or(!cur);
                    crate::drivers::net::set_ipv6_enabled(next);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "IPv6 stack: {}",
                        if next { "Enabled" } else { "Disabled" }
                    );
                }
                Some("slaac") => {
                    if let Some(on) = it.next().and_then(crate::constants::parse_bool_flag) {
                        crate::drivers::net::set_ipv6_slaac(on);
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "IPv6 SLAAC autoconfiguration: {}",
                            if on { "Enabled" } else { "Disabled" }
                        );
                    } else {
                        match crate::drivers::net::ipv6::run_slaac() {
                            Ok(msg) => {
                                sink.set_color(ok_green);
                                let _ = writeln!(SinkWriter(sink), "{}", msg);
                            }
                            Err(e) => {
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "IPv6 SLAAC error: {}", e);
                            }
                        }
                    }
                }
                Some("ndp") => {
                    crate::drivers::net::poll_rx_all();
                    let entries = crate::drivers::net::ipv6::ndp_table();
                    sink.set_color(dir_cyan);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "IPv6 NDP Neighbor Table ({} entries):",
                        entries.len()
                    );
                    sink.set_color(text_primary);
                    if entries.is_empty() {
                        let _ = writeln!(SinkWriter(sink), "  (no IPv6 neighbors cached yet — run 'net slaac' or 'ping6')");
                    } else {
                        for (ip6, mac) in entries {
                            let _ = writeln!(
                                SinkWriter(sink),
                                "  {:<32} -> {}",
                                crate::drivers::net::ipv6::fmt_ipv6(ip6),
                                crate::drivers::net::fmt_mac(mac)
                            );
                        }
                    }
                }
                Some("tls") => {
                    let mode = it.next().unwrap_or("");
                    let cur = crate::drivers::net::tls_strict_verify();
                    let next = match mode {
                        "strict" | "on" | "true" | "1" => true,
                        "relaxed" | "off" | "false" | "0" => false,
                        _ => !cur,
                    };
                    crate::drivers::net::set_tls_strict_verify(next);
                    sink.set_color(if next { ok_green } else { warn_amber });
                    let _ = writeln!(
                        SinkWriter(sink),
                        "TLS 1.3 X.509 Root CA verification: {} ({} Root CAs loaded)",
                        if next { "STRICT" } else { "RELAXED (diagnostics only)" },
                        crate::crypto::x509::root_ca_count()
                    );
                }
                Some("certs") => {
                    let cas = crate::crypto::x509::list_root_cas();
                    sink.set_color(dir_cyan);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Trusted Root CAs ({}, /System/Security/roots.ca):",
                        cas.len()
                    );
                    sink.set_color(text_primary);
                    for ca in cas {
                        let _ = writeln!(
                            SinkWriter(sink),
                            "  [{}] {} (valid until {})",
                            ca.key_kind,
                            ca.subject,
                            ca.not_after_year
                        );
                    }
                }
                _ => {
                    crate::drivers::net::poll_rx_all();
                    let s = crate::drivers::net::snapshot();
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Adapter  : {} (hw={}, link={})",
                        s.adapter_name,
                        s.hardware_present,
                        s.link_up
                    );
                    sink.set_color(text_primary);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "MAC      : {} | Speed: {} Mbps | TCP Sockets: {}",
                        crate::drivers::net::fmt_mac(s.mac),
                        s.speed_mbps,
                        s.active_tcp_sockets
                    );
                    let _ = writeln!(
                        SinkWriter(sink),
                        "IPv4     : {} / {} | GW: {} | DNS: {} (DHCP={})",
                        crate::drivers::net::fmt_ip(s.ip),
                        crate::drivers::net::fmt_ip(s.netmask),
                        crate::drivers::net::fmt_ip(s.gateway),
                        crate::drivers::net::fmt_ip(s.dns),
                        s.dhcp_leased
                    );
                    let g6 = s
                        .ipv6
                        .global_ip
                        .map(|ip| format!("{}/{}", crate::drivers::net::ipv6::fmt_ipv6(ip), s.ipv6.prefix_len))
                        .unwrap_or_else(|| String::from("(unassigned)"));
                    let gw6 = s
                        .ipv6
                        .gateway
                        .map(crate::drivers::net::ipv6::fmt_ipv6)
                        .unwrap_or_else(|| String::from("-"));
                    let d6 = s
                        .ipv6
                        .dns
                        .map(crate::drivers::net::ipv6::fmt_ipv6)
                        .unwrap_or_else(|| String::from("-"));
                    let _ = writeln!(
                        SinkWriter(sink),
                        "IPv6     : {} | Link: {} | Global: {}",
                        if s.ipv6.enabled { "On" } else { "Off" },
                        crate::drivers::net::ipv6::fmt_ipv6(s.ipv6.link_local),
                        g6
                    );
                    let _ = writeln!(
                        SinkWriter(sink),
                        "IPv6 Net : GW: {} | DNS: {} | MTU: {} | NDP: {} | TX6={} RX6={}",
                        gw6,
                        d6,
                        s.ipv6.mtu,
                        s.ipv6.ndp_count,
                        s.ipv6.tx_packets,
                        s.ipv6.rx_packets
                    );
                    let _ = writeln!(
                        SinkWriter(sink),
                        "TLS Trust: {} ({} Root CAs) | Wi-Fi: {} ({}) | TX={} ({} B) RX={} ({} B)",
                        if s.tls_strict_verify { "Strict X.509" } else { "Relaxed" },
                        s.root_ca_count,
                        if s.wifi_enabled { "On" } else { "Off" },
                        s.wifi_ssid,
                        s.tx_packets,
                        s.tx_bytes,
                        s.rx_packets,
                        s.rx_bytes
                    );
                }
            }
        }
        "dhcp" => {
            match crate::drivers::net::run_dhcp() {
                Ok(msg) => {
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "{}", msg);
                }
                Err(e) => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "DHCP error: {}", e);
                }
            }
        }
        "ping" => {
            let target = if rest.is_empty() { "10.0.2.2" } else { rest.trim() };
            let resolved = match crate::drivers::net::parse_ipv4(target) {
                Some(ip) => Ok(ip),
                None => crate::drivers::net::dns::resolve(target).map(|(ip, _, _)| ip),
            };
            match resolved {
                Ok(ip) => match crate::drivers::net::ping(ip) {
                    Ok(ms) => {
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "ICMP reply from {} ({}): time={} ms",
                            target,
                            crate::drivers::net::fmt_ip(ip),
                            ms
                        );
                    }
                    Err(e) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Ping failed ({}): {}", target, e);
                    }
                },
                Err(e) => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "ping '{}': {}", target, e);
                }
            }
        }
        "ping6" => {
            let target = if rest.trim().is_empty() {
                crate::drivers::net::ipv6::snapshot()
                    .gateway
                    .map(crate::drivers::net::ipv6::fmt_ipv6)
                    .unwrap_or_else(|| String::from("fec0::2"))
            } else {
                String::from(rest.trim())
            };
            let resolved = match crate::drivers::net::ipv6::parse_ipv6(&target) {
                Some(ip6) => Ok(ip6),
                None => crate::drivers::net::dns::resolve_aaaa(&target).map(|(ip6, _, _)| ip6),
            };
            match resolved {
                Ok(ip6) => match crate::drivers::net::ipv6::ping6(ip6) {
                    Ok(ms) => {
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "ICMPv6 reply from {} ({}): time={} ms",
                            target,
                            crate::drivers::net::ipv6::fmt_ipv6(ip6),
                            ms
                        );
                    }
                    Err(e) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "ping6 failed ({}): {}", target, e);
                    }
                },
                Err(e) => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "ping6 '{}': {}", target, e);
                }
            }
        }
        "dns" | "nslookup" | "dns6" => {
            let raw_arg = rest.trim();
            let (want_v6, host) = if cmd == "dns6" {
                (true, raw_arg)
            } else if let Some(h) = raw_arg.strip_prefix("-6").map(|s| s.trim()) {
                (true, h)
            } else {
                (false, raw_arg)
            };
            if host.is_empty() {
                sink.set_color(warn_amber);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Usage: dns [-6] <hostname> (e.g. dns example.com | dns -6 example.com)"
                );
            } else if want_v6 {
                match crate::drivers::net::dns::resolve_aaaa(host) {
                    Ok((ip6, cached, rtt)) => {
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "DNS AAAA {} -> {} ({}, {} ms)",
                            host,
                            crate::drivers::net::ipv6::fmt_ipv6(ip6),
                            if cached { "cached" } else { "live" },
                            rtt
                        );
                    }
                    Err(e) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "DNS AAAA error for '{}': {}", host, e);
                    }
                }
            } else {
                match crate::drivers::net::dns::resolve(host) {
                    Ok((ip, cached, rtt)) => {
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "DNS {} -> {} ({}, {} ms)",
                            host,
                            crate::drivers::net::fmt_ip(ip),
                            if cached { "cached" } else { "live" },
                            rtt
                        );
                    }
                    Err(e) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "DNS error for '{}': {}", host, e);
                    }
                }
            }
        }
        "ntp" => {
            let srv = rest.trim();
            let srv_opt = if srv.is_empty() { None } else { Some(srv) };
            match crate::drivers::net::ntp::sync_clock(srv_opt) {
                Ok(res) => {
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "NTP synced via {} -> {:04}-{:02}-{:02} {:02}:{:02}:{:02} (delta={:+}s)",
                        crate::drivers::net::fmt_ip(res.server_ip),
                        res.local_time.year,
                        res.local_time.month,
                        res.local_time.day,
                        res.local_time.hour,
                        res.local_time.minute,
                        res.local_time.second,
                        res.delta_secs
                    );
                }
                Err(e) => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "NTP sync failed: {}", e);
                }
            }
        }
        "curl" | "http" | "https" => {
            let url = rest.trim();
            if url.is_empty() {
                sink.set_color(warn_amber);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Usage: curl <http://...|https://...> (e.g. curl https://example.com)"
                );
            } else {
                match crate::drivers::net::http::get(url) {
                    Ok(resp) => {
                        sink.set_color(ok_green);
                        let tls_lbl = resp.tls_cipher.unwrap_or("Plain HTTP/1.1");
                        let _ = writeln!(
                            SinkWriter(sink),
                            "HTTP {} | {} | IP={} | {} B",
                            resp.status,
                            tls_lbl,
                            crate::drivers::net::fmt_ip(resp.resolved_ip),
                            resp.body.len()
                        );
                        if !resp.peer_cert_cn.is_empty() || resp.tls_cipher.is_some() {
                            sink.set_color(if resp.cert_verified { ok_green } else { dir_cyan });
                            let _ = writeln!(
                                SinkWriter(sink),
                                "TLS Cert : CN='{}' | Verified={} | Root CA='{}'",
                                if resp.peer_cert_cn.is_empty() { "-" } else { &resp.peer_cert_cn },
                                if resp.cert_verified { "YES" } else { "NO" },
                                if resp.verified_root_ca.is_empty() { "-" } else { &resp.verified_root_ca }
                            );
                        }
                        if !resp.content_type.is_empty() {
                            sink.set_color(text_primary);
                            let _ = writeln!(SinkWriter(sink), "Content-Type: {}", resp.content_type);
                        }
                        sink.set_color(text_primary);
                        let preview_len = resp.body.len().min(600);
                        match core::str::from_utf8(&resp.body[..preview_len]) {
                            Ok(txt) => {
                                for ln in txt.lines().take(12) {
                                    let _ = writeln!(SinkWriter(sink), "  {}", ln.trim_end());
                                }
                                if resp.body.len() > preview_len {
                                    let _ = writeln!(
                                        SinkWriter(sink),
                                        "  ... ({} total bytes)",
                                        resp.body.len()
                                    );
                                }
                            }
                            Err(_) => {
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "  [Binary body: {} bytes]",
                                    resp.body.len()
                                );
                            }
                        }
                    }
                    Err(e) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "curl failed: {}", e);
                    }
                }
            }
        }
        "crypto" => {
            let mut parts = rest.split_whitespace();
            let sub = parts.next().unwrap_or("test");
            match sub {
                "test" => {
                    let rep = crate::crypto::run_self_tests();
                    sink.set_color(if rep.all_ok() { ok_green } else { warn_amber });
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Artan OS Crypto Self-Tests (RFC/NIST): {}",
                        if rep.all_ok() { "ALL PASS" } else { "FAILED" }
                    );
                    sink.set_color(text_primary);
                    let _ = writeln!(SinkWriter(sink), "  SHA-256 / SHA-384 / 512  : {}", rep.sha_hkdf);
                    let _ = writeln!(SinkWriter(sink), "  ChaCha20-Poly1305 AEAD   : {}", rep.chacha20_poly1305);
                    let _ = writeln!(SinkWriter(sink), "  AES-128-GCM AEAD         : {}", rep.aes128_gcm);
                    let _ = writeln!(SinkWriter(sink), "  X25519 ECDHE             : {}", rep.x25519);
                    let _ = writeln!(SinkWriter(sink), "  Ed25519 Sign & Verify    : {}", rep.ed25519);
                    let _ = writeln!(SinkWriter(sink), "  RSA-PSS & PKCS#1 v1.5    : {}", rep.rsa_pss);
                    let _ = writeln!(SinkWriter(sink), "  ECDSA P-256 (secp256r1)  : {}", rep.ecdsa_p256);
                    let _ = writeln!(SinkWriter(sink), "  X.509 Chain / SAN / Time : {}", rep.x509);
                }
                "ca" => {
                    let ca_sub = parts.next().unwrap_or("list");
                    match ca_sub {
                        "reload" => {
                            let n = crate::crypto::x509::reload_root_store();
                            sink.set_color(ok_green);
                            let _ = writeln!(
                                SinkWriter(sink),
                                "Reloaded {} trusted Root CA certificate(s) from /System/Security/roots.ca.",
                                n
                            );
                        }
                        _ => {
                            let cas = crate::crypto::x509::list_root_cas();
                            sink.set_color(dir_cyan);
                            let _ = writeln!(
                                SinkWriter(sink),
                                "Artan OS Trusted Root CA Store ({} certificates):",
                                cas.len()
                            );
                            sink.set_color(text_primary);
                            for ca in cas {
                                let tag = if ca.is_custom { "Custom" } else { ca.key_kind };
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "  [{}] {} (until {})",
                                    tag,
                                    ca.subject,
                                    ca.not_after_year
                                );
                            }
                        }
                    }
                }
                "sha256" => {
                    let arg = rest.strip_prefix("sha256").unwrap_or("").trim();
                    if arg.is_empty() {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: crypto sha256 <text | /vfs/path>");
                    } else if arg.starts_with('/') {
                        match fs::read_file(arg) {
                            Ok(bytes) => {
                                let d = crate::crypto::sha256::sha256(&bytes);
                                sink.set_color(ok_green);
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "{}  {} ({} B)",
                                    crate::crypto::hex_encode(&d),
                                    arg,
                                    bytes.len()
                                );
                            }
                            Err(e) => {
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "crypto sha256 '{}': {}", arg, e);
                            }
                        }
                    } else {
                        let d = crate::crypto::sha256::sha256(arg.as_bytes());
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "{}", crate::crypto::hex_encode(&d));
                    }
                }
                "verify" => {
                    if let Some(target) = parts.next() {
                        let resolved = locate_elf_binary(target).unwrap_or_else(|| resolve_path(target));
                        match fs::read_file(&resolved) {
                            Ok(bytes) => match crate::crypto::pkg_sign::verify_artapp_bytes(&bytes) {
                                Ok(st) => {
                                    sink.set_color(if st.is_trusted() { ok_green } else { warn_amber });
                                    let _ = writeln!(
                                        SinkWriter(sink),
                                        "Verify '{}' -> {}",
                                        resolved,
                                        st.short_label()
                                    );
                                }
                                Err(e) => {
                                    sink.set_color(warn_amber);
                                    let _ = writeln!(SinkWriter(sink), "Verify failed '{}': {}", resolved, e);
                                }
                            },
                            Err(e) => {
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "Cannot read '{}': {}", resolved, e);
                            }
                        }
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: crypto verify <path.artapp>");
                    }
                }
                "sign" => {
                    if let Some(target) = parts.next() {
                        let resolved = resolve_path(target);
                        match fs::read_file(&resolved).and_then(|b| {
                            crate::crypto::pkg_sign::sign_artapp_bytes(
                                &b,
                                &crate::crypto::pkg_sign::ARTAN_DEV_SEED,
                            )
                        }) {
                            Ok(signed) => match fs::write_file(&resolved, &signed) {
                                Ok(()) => {
                                    sink.set_color(ok_green);
                                    let _ = writeln!(
                                        SinkWriter(sink),
                                        "Signed '{}' with Artan Official Ed25519 key ({} B)",
                                        resolved,
                                        signed.len()
                                    );
                                }
                                Err(e) => {
                                    sink.set_color(warn_amber);
                                    let _ = writeln!(SinkWriter(sink), "Write failed: {}", e);
                                }
                            },
                            Err(e) => {
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "Sign failed '{}': {}", resolved, e);
                            }
                        }
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: crypto sign <path.artapp>");
                    }
                }
                "keys" => {
                    sink.set_color(dir_cyan);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Artan Official Ed25519: {}",
                        crate::crypto::hex_encode(&crate::crypto::pkg_sign::ARTAN_OFFICIAL_PUBKEY)
                    );
                    let custom = crate::crypto::pkg_sign::list_trusted_keys();
                    sink.set_color(text_primary);
                    if custom.is_empty() {
                        let _ = writeln!(SinkWriter(sink), "Custom trusted keys: (none)");
                    } else {
                        for (lbl, pk) in custom {
                            let _ = writeln!(
                                SinkWriter(sink),
                                "  {:<16} {}",
                                lbl,
                                crate::crypto::hex_encode(&pk)
                            );
                        }
                    }
                }
                "trust" => {
                    if let (Some(lbl), Some(hex)) = (parts.next(), parts.next()) {
                        match crate::crypto::hex_decode_32(hex) {
                            Some(pk) => match crate::crypto::pkg_sign::add_trusted_key(lbl, pk) {
                                Ok(()) => {
                                    sink.set_color(ok_green);
                                    let _ = writeln!(SinkWriter(sink), "Added trusted key '{}'.", lbl);
                                }
                                Err(e) => {
                                    sink.set_color(warn_amber);
                                    let _ = writeln!(SinkWriter(sink), "trust failed: {}", e);
                                }
                            },
                            None => {
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "Invalid 64-hex Ed25519 public key.");
                            }
                        }
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: crypto trust <label> <64-hex-pubkey>");
                    }
                }
                _ => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Usage: crypto <test | sha256 <text|path> | verify <pkg> | sign <pkg> | keys | trust <name> <hex>>"
                    );
                }
            }
        }
        "audio" | "vol" => {
            let mut it = rest.split_whitespace();
            match it.next() {
                None => {
                    let s = crate::drivers::audio::snapshot();
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Audio  : {} | Volume: {}% | Muted: {} | Output: {} (Mode={}, HP={})",
                        s.controller_name,
                        s.volume,
                        s.muted,
                        if s.active_output_is_hp { "Headphones" } else { "Speakers" },
                        s.output_mode.as_str(),
                        if s.hp_plugged { "Plugged" } else { "Unplugged" }
                    );
                    sink.set_color(text_primary);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Backend: {} | DMA={} | Codecs=0x{:04x} (DAC=0x{:02x}, ADC=0x{:02x}, Pin=0x{:02x}) | Frames={}",
                        s.backend.label(),
                        s.dma_ready,
                        s.codec_mask,
                        s.dac_nid,
                        s.adc_nid,
                        s.pin_nid,
                        s.pcm_frames_played
                    );
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Mic    : {} | Vol: {}% | Muted: {} | Recording: {} | DMA={}",
                        if s.mic_present { "Detected" } else { "Software" },
                        s.mic_volume,
                        s.mic_muted,
                        s.mic_recording,
                        s.mic_dma_ready
                    );
                }
                Some("output") | Some("out") => {
                    if let Some(m) = it.next() {
                        let mode = crate::drivers::audio::AudioOutputMode::from_str(m);
                        crate::drivers::audio::set_output_mode(mode);
                        let s = crate::drivers::audio::snapshot();
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Audio output mode: {} (active: {})",
                            s.output_mode.as_str(),
                            if s.active_output_is_hp { "Headphones" } else { "Speakers" }
                        );
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: audio output <auto|speakers|headphones>");
                    }
                }
                Some("mic") => {
                    match it.next() {
                        Some("on") | Some("unmute") => {
                            crate::drivers::audio::set_mic_muted(false);
                            sink.set_color(ok_green);
                            let _ = writeln!(SinkWriter(sink), "Microphone enabled (unmuted).");
                        }
                        Some("off") | Some("mute") => {
                            crate::drivers::audio::set_mic_muted(true);
                            sink.set_color(ok_green);
                            let _ = writeln!(SinkWriter(sink), "Microphone muted.");
                        }
                        Some("vol") | Some("volume") => {
                            if let Some(v) = it.next().and_then(|s| s.parse::<u8>().ok()) {
                                crate::drivers::audio::set_mic_volume(v);
                                sink.set_color(ok_green);
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "Microphone gain: {}%",
                                    crate::drivers::audio::mic_volume()
                                );
                            } else {
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "Usage: audio mic vol <0..100>");
                            }
                        }
                        Some("rec") | Some("start") => {
                            crate::drivers::audio::start_mic_recording();
                            sink.set_color(ok_green);
                            let _ = writeln!(SinkWriter(sink), "Microphone recording started (16kHz mono).");
                        }
                        Some("stop") => {
                            crate::drivers::audio::stop_mic_recording();
                            sink.set_color(ok_green);
                            let _ = writeln!(SinkWriter(sink), "Microphone recording stopped.");
                        }
                        Some("save") => {
                            let target = it.next().map(resolve_path);
                            match crate::drivers::audio::save_mic_recording_wav(target.as_deref()) {
                                Ok((p, sz)) => {
                                    sink.set_color(ok_green);
                                    let _ = writeln!(SinkWriter(sink), "Saved WAV: {} ({} bytes)", p, sz);
                                }
                                Err(e) => {
                                    sink.set_color(warn_amber);
                                    let _ = writeln!(SinkWriter(sink), "Mic save failed: {}", e);
                                }
                            }
                        }
                        _ => {
                            let s = crate::drivers::audio::snapshot();
                            sink.set_color(text_primary);
                            let _ = writeln!(
                                SinkWriter(sink),
                                "Mic: present={} muted={} vol={}% rec={} peak={}%",
                                s.mic_present, s.mic_muted, s.mic_volume, s.mic_recording, s.mic_peak_level
                            );
                        }
                    }
                }
                Some("mixer") => {
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Active Audio Mixer Channels:");
                    sink.set_color(text_primary);
                    for (id, name, vol, muted, active) in crate::drivers::audio::mixer_snapshot() {
                        let _ = writeln!(
                            SinkWriter(sink),
                            "  [{}] {:<20} vol={}% muted={} active={}",
                            id, name, vol, muted, active
                        );
                    }
                }
                Some("appvol") => {
                    let id = it.next().and_then(|s| s.parse::<u32>().ok());
                    let val = it.next();
                    if let (Some(id), Some(v)) = (id, val) {
                        if v.eq_ignore_ascii_case("mute") {
                            let _ = crate::drivers::audio::toggle_channel_muted(id);
                            sink.set_color(ok_green);
                            let _ = writeln!(SinkWriter(sink), "Toggled mute on mixer channel {}.", id);
                        } else if let Ok(pct) = v.parse::<u8>() {
                            let _ = crate::drivers::audio::set_channel_volume(id, pct);
                            sink.set_color(ok_green);
                            let _ = writeln!(SinkWriter(sink), "Mixer channel {} volume set to {}%.", id, pct.min(100));
                        }
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: audio appvol <id> <0..100|mute>");
                    }
                }
                Some("mute") => {
                    let cur = crate::drivers::audio::is_muted();
                    let next = match it.next() {
                        Some(arg) => crate::constants::parse_bool_flag(arg).unwrap_or(!cur),
                        None => !cur,
                    };
                    crate::drivers::audio::set_muted(next);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Audio muted: {}",
                        crate::drivers::audio::is_muted()
                    );
                }
                Some("volume") | Some("vol") => {
                    if let Some(v) = it.next().and_then(|s| s.parse::<u8>().ok()) {
                        crate::drivers::audio::set_volume(v);
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Audio volume: {}%",
                            crate::drivers::audio::volume()
                        );
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: audio volume <0..100>");
                    }
                }
                Some("beep") | Some("chime") => {
                    crate::drivers::audio::play_chime();
                    let s = crate::drivers::audio::snapshot();
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Played Artan chime via {} (total PCM frames: {}).",
                        s.backend.label(),
                        s.pcm_frames_played
                    );
                }
                Some("tone") => {
                    let hz = it.next().and_then(|v| v.parse::<u32>().ok()).unwrap_or(440);
                    let ms = it.next().and_then(|v| v.parse::<u64>().ok()).unwrap_or(150);
                    crate::drivers::audio::play_tone(hz, ms);
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Played {} Hz tone for {} ms.", hz, ms);
                }
                Some("info") | Some("probe") => {
                    if let Some(p) = it.next() {
                        let resolved = resolve_path(p);
                        match crate::audio::probe_audio_vfs(&resolved) {
                            Ok(info) => {
                                sink.set_color(ok_green);
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "{} ({}) | {} Hz {}ch {}-bit | {} kbps | {}.{:03}s | Playable={}",
                                    info.format.as_str(),
                                    info.codec,
                                    info.sample_rate,
                                    info.channels,
                                    info.bits_per_sample,
                                    info.bitrate_kbps,
                                    info.duration_ms / 1000,
                                    info.duration_ms % 1000,
                                    info.playable
                                );
                                if !info.title.is_empty() || !info.artist.is_empty() || !info.album.is_empty() {
                                    sink.set_color(dir_cyan);
                                    let _ = writeln!(
                                        SinkWriter(sink),
                                        "  Tags: Title='{}' | Artist='{}' | Album='{}'",
                                        info.title, info.artist, info.album
                                    );
                                }
                            }
                            Err(err) => {
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "Audio probe failed '{}': {}", resolved, err);
                            }
                        }
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: audio info <path>");
                    }
                }
                Some("formats") => {
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Playable : .wav (PCM 8/16/24/32, Float32, A-Law, u-Law, IMA ADPCM), .flac (Lossless), .aiff/.aif, .au/.snd, .artau, .ogg (Ogg-FLAC)"
                    );
                    sink.set_color(text_primary);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Metadata : .mp3/.mp2 (ID3v2/v1 + Xing/VBRI), .ogg/.oga (Vorbis + Comments), .opus (OpusHead/Tags), .m4a (ISO BMFF), .aac (ADTS)"
                    );
                }
                Some("play") => {
                    if let Some(p) = it.next() {
                        let resolved = resolve_path(p);
                        match crate::audio::play_audio_vfs(&resolved) {
                            Ok((info, frames)) => {
                                sink.set_color(ok_green);
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "Played '{}' [{} / {} | {} Hz {}ch] -> {} PCM frames @ 48 kHz.",
                                    resolved,
                                    info.format.as_str(),
                                    info.codec,
                                    info.sample_rate,
                                    info.channels,
                                    frames
                                );
                            }
                            Err(err) => {
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "Cannot play '{}': {}", resolved, err);
                            }
                        }
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: audio play <path.wav|.flac|.aiff|.au|.artau>");
                    }
                }
                Some(num) => {
                    if let Ok(v) = num.parse::<u8>() {
                        crate::drivers::audio::set_volume(v);
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Audio volume: {}%",
                            crate::drivers::audio::volume()
                        );
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Usage: audio [0..100 | mute | chime | tone <hz> <ms> | info <file> | play <file> | formats]"
                        );
                    }
                }
            }
        }
        "bt" => {
            let mut it = rest.split_whitespace();
            match it.next() {
                None | Some("list") => {
                    let s = crate::drivers::bluetooth::snapshot();
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Bluetooth: {} | Guc={} | Gorunur={} | Eslesmis={}",
                        s.controller_name,
                        s.powered,
                        s.discoverable,
                        s.devices.len()
                    );
                    for d in s.devices {
                        let _ = writeln!(SinkWriter(sink), "  - {} [{}] ({}) bagli={}", d.name, d.address, d.kind, d.connected);
                    }
                }
                Some("on") => {
                    crate::drivers::bluetooth::set_powered(true);
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Bluetooth acildi.");
                }
                Some("off") => {
                    crate::drivers::bluetooth::set_powered(false);
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Bluetooth kapatildi.");
                }
                Some("discoverable") | Some("disc") => {
                    let cur = crate::drivers::bluetooth::snapshot().discoverable;
                    let next = match it.next() {
                        Some(arg) => crate::constants::parse_bool_flag(arg).unwrap_or(!cur),
                        None => !cur,
                    };
                    crate::drivers::bluetooth::set_discoverable(next);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Bluetooth discoverable: {}",
                        if next { "On" } else { "Off" }
                    );
                }
                Some("pair") => {
                    let name = it.next().unwrap_or("Artan-Headset");
                    crate::drivers::bluetooth::pair_device(name, "A4:7A:00:13:C0:01", "Audio");
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Bluetooth aygiti eslestirildi: {}", name);
                }
                Some("autoconnect") => {
                    let cur = crate::drivers::bluetooth::snapshot().auto_reconnect;
                    let next = it
                        .next()
                        .and_then(crate::constants::parse_bool_flag)
                        .unwrap_or(!cur);
                    crate::drivers::bluetooth::set_auto_reconnect(next);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Bluetooth auto-reconnect: {}",
                        if next { "On" } else { "Off" }
                    );
                }
                Some("profile") => {
                    let prof = it.next().unwrap_or("a2dp");
                    crate::drivers::bluetooth::set_audio_profile(prof);
                    let s = crate::drivers::bluetooth::snapshot();
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Bluetooth audio profile: {}", s.audio_profile);
                }
                Some("clear") => {
                    crate::drivers::bluetooth::clear_devices();
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Paired Bluetooth device cache cleared.");
                }
                _ => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "Kullanim: bt [list | on | off | discoverable | pair <ad> | autoconnect | profile <a2dp|hfp> | clear]");
                }
            }
        }
        "battery" | "power" => {
            if rest.is_empty() {
                let s = crate::drivers::battery::snapshot();
                sink.set_color(ok_green);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Guc: {} | Sarj: {}% | ACPI EC={} | AML Bat={} | Profil: {}",
                    if s.ac_online { "AC Adaptor" } else { "Batarya" },
                    s.percent,
                    s.ec_detected,
                    s.has_aml_battery,
                    s.profile.label()
                );
                sink.set_color(text_primary);
                if s.design_cap_mwh > 0 || s.voltage_mv > 0 {
                    let _ = writeln!(
                        SinkWriter(sink),
                        "  AML Battery: {}/{} mWh | {} mV | rate={} mW",
                        s.remaining_cap_mwh,
                        s.design_cap_mwh,
                        s.voltage_mv,
                        s.rate_mw
                    );
                }
                if let Some(dc) = s.temp_decic {
                    let _ = writeln!(
                        SinkWriter(sink),
                        "  Thermal    : {}.{} C ({} ACPI zone(s))",
                        dc / 10,
                        (dc.abs()) % 10,
                        s.thermal_zones
                    );
                } else {
                    let _ = writeln!(
                        SinkWriter(sink),
                        "  ACPI AML   : {} table(s), {} device(s), {} thermal zone(s)",
                        s.acpi_tables,
                        s.acpi_devices,
                        s.thermal_zones
                    );
                }
            } else if let Some(p) = crate::drivers::battery::PowerProfile::from_str(rest) {
                crate::drivers::battery::set_profile(p);
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "Power profile: {}", p.label());
            } else {
                sink.set_color(warn_amber);
                let _ = writeln!(SinkWriter(sink), "Kullanim: power [performance | balanced | powersaver]");
            }
        }
        "acpi" => {
            let a = crate::drivers::acpi_aml::snapshot();
            sink.set_color(dir_cyan);
            let _ = writeln!(
                SinkWriter(sink),
                "ACPI AML Subsystem (PM Profile: {} | EC: 0x{:X}/0x{:X} alive={}):",
                crate::drivers::acpi_aml::pm_profile_label(a.pm_profile),
                a.ec_cmd_port,
                a.ec_data_port,
                a.ec_responding
            );
            for t in &a.tables {
                let sig = core::str::from_utf8(&t.sig).unwrap_or("????");
                sink.set_color(if t.checksum_ok { ok_green } else { warn_amber });
                let _ = writeln!(
                    SinkWriter(sink),
                    "  [TABLE] {} rev={} len={}B OEM='{}' ID='{}' csum={}",
                    sig,
                    t.revision,
                    t.length,
                    t.oem_id,
                    t.oem_table_id,
                    if t.checksum_ok { "OK" } else { "BAD" }
                );
            }
            sink.set_color(text_primary);
            let _ = writeln!(
                SinkWriter(sink),
                "  Discovered: {} device(s), {} thermal zone(s) | Battery(PNP0C0A)={} AC(ACPI0003)={} EC(PNP0C09)={}",
                a.devices.len(),
                a.thermal_zones.len(),
                a.has_aml_battery,
                a.has_aml_ac,
                a.has_aml_ec
            );
            for d in a.devices.iter().filter(|d| !d.hid.is_empty() || !d.methods.is_empty()).take(16) {
                sink.set_color(dir_cyan);
                let _ = writeln!(
                    SinkWriter(sink),
                    "    DEV {:<24} HID={:<10} methods=[{}]",
                    d.path,
                    if d.hid.is_empty() { "-" } else { &d.hid },
                    d.methods.join(",")
                );
            }
        }
        "thermal" => {
            let a = crate::drivers::acpi_aml::snapshot();
            sink.set_color(dir_cyan);
            let _ = writeln!(
                SinkWriter(sink),
                "ACPI Thermal Zones ({} detected):",
                a.thermal_zones.len()
            );
            if a.thermal_zones.is_empty() {
                sink.set_color(text_primary);
                let _ = writeln!(
                    SinkWriter(sink),
                    "  No ACPI ThermalZone objects exported by firmware (standard on QEMU/virtualized boards)."
                );
            } else {
                for tz in &a.thermal_zones {
                    sink.set_color(ok_green);
                    let fmt_t = |o: Option<i32>| match o {
                        Some(dc) => format!("{}.{} C", dc / 10, dc.abs() % 10),
                        None => String::from("N/A"),
                    };
                    let _ = writeln!(
                        SinkWriter(sink),
                        "  {} | _TMP={} | _CRT={} | _PSV={}",
                        tz.path,
                        fmt_t(tz.temp_decic),
                        fmt_t(tz.crit_decic),
                        fmt_t(tz.psv_decic)
                    );
                }
            }
        }
        "display" => {
            let mut it = rest.split_whitespace();
            match it.next() {
                None => {
                    let s = crate::drivers::display::snapshot();
                    let (nw, nh) = crate::drivers::display::native_mode();
                    let topo = crate::drivers::display::topology();
                    let ((x1, y1), (x2, y2)) = topo.monitor_positions(s.width);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Display: {} | {}x{} @{}Hz ({}) | Brightness: {}% | Night Light: {}",
                        s.monitor_name,
                        s.width,
                        s.height,
                        s.refresh_hz,
                        s.pixel_format,
                        s.brightness,
                        s.night_light
                    );
                    sink.set_color(text_primary);
                    let mut modes_str = alloc::string::String::new();
                    for (idx, (mw, mh)) in crate::drivers::display::detected_modes().iter().enumerate() {
                        if idx > 0 {
                            modes_str.push_str(", ");
                        }
                        let _ = write!(modes_str, "{}x{}", mw, mh);
                    }
                    let (lw, lh) = crate::drivers::display::logical_dimensions(s.width, s.height);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Native: {}x{} | Scale: {}% ({}x{} logical) | Backend: {} | Runtime Modeset: {} | Modes: {}",
                        nw,
                        nh,
                        s.scale_pct,
                        lw,
                        lh,
                        s.modeset_backend,
                        if s.supports_modeset { "Supported" } else { "Fixed GOP" },
                        modes_str
                    );
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Topology: layout={} primary={} second={} side={} offy={} mon1={}x{}@{},{} mon2={}x{}@{},{}",
                        topo.layout.as_str(),
                        topo.primary_idx,
                        if topo.secondary_connected { "on" } else { "off" },
                        if topo.secondary_on_left { "left" } else { "right" },
                        topo.secondary_offset_y,
                        s.width,
                        s.height,
                        x1,
                        y1,
                        topo.mon2_w,
                        topo.mon2_h,
                        x2,
                        y2
                    );
                }
                Some("auto") | Some("detect") => {
                    let (nw, nh) = crate::drivers::display::native_mode();
                    if crate::drivers::display::supports_modesetting() {
                        crate::ui::request_display_mode(nw, nh);
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Detected monitor native mode {}x{} — applying...",
                            nw, nh
                        );
                    } else {
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Detected monitor native GOP mode {}x{}.",
                            nw, nh
                        );
                    }
                }
                Some("layout") => {
                    if let Some(m) = it.next().and_then(crate::drivers::display::DisplayLayoutMode::from_str) {
                        crate::drivers::display::set_layout_mode(m);
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "Display layout: {}", m.as_str());
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: display layout <single|extend|mirror>");
                    }
                }
                Some("second") | Some("monitor2") => {
                    let cur = crate::drivers::display::topology().secondary_connected;
                    let next = match it.next() {
                        Some("on") | Some("add") | Some("true") => true,
                        Some("off") | Some("remove") | Some("false") => false,
                        _ => !cur,
                    };
                    crate::drivers::display::set_secondary_connected(next);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Secondary monitor: {}",
                        if next { "Connected" } else { "Disconnected" }
                    );
                }
                Some("arrange") => {
                    let side = it.next().unwrap_or("right");
                    let on_left = side.eq_ignore_ascii_case("left");
                    let off_y = it.next().and_then(|s| s.parse::<i32>().ok()).unwrap_or(0);
                    crate::drivers::display::set_arrangement(on_left, off_y);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Monitor arrangement: Display 2 on {} (offset_y={})",
                        if on_left { "left" } else { "right" },
                        off_y
                    );
                }
                Some("primary") => {
                    let idx = it.next().and_then(|s| s.parse::<u8>().ok()).unwrap_or(1);
                    crate::drivers::display::set_primary_monitor(idx);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Primary display: Display {}",
                        crate::drivers::display::topology().primary_idx
                    );
                }
                Some("mode") | Some("res") | Some("resolution") => {
                    if let Some(arg) = it.next() {
                        let parsed = arg
                            .split_once('x')
                            .or_else(|| arg.split_once('X'))
                            .and_then(|(ws, hs)| {
                                Some((ws.parse::<u32>().ok()?, hs.parse::<u32>().ok()?))
                            });
                        if let Some((w, h)) = parsed {
                            if !crate::drivers::display::supports_modesetting() {
                                sink.set_color(warn_amber);
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "Runtime modesetting unavailable on fixed UEFI GOP adapter."
                                );
                            } else if !(640..=1920).contains(&w)
                                || !(480..=1200).contains(&h)
                                || (w & 1) != 0
                            {
                                sink.set_color(warn_amber);
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "Unsupported mode {}x{}. Try: 1024x768, 1280x720, 1366x768, 1440x900, 1600x900, 1920x1080",
                                    w, h
                                );
                            } else {
                                crate::ui::request_display_mode(w, h);
                                sink.set_color(ok_green);
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "Switching display resolution to {}x{}...",
                                    w, h
                                );
                            }
                        } else {
                            sink.set_color(warn_amber);
                            let _ = writeln!(
                                SinkWriter(sink),
                                "Usage: display mode <1024x768 | 1280x720 | 1366x768 | 1440x900 | 1600x900 | 1920x1080>"
                            );
                        }
                    } else {
                        sink.set_color(text_primary);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Supported modes: 1024x768, 1280x720, 1366x768, 1440x900, 1600x900, 1920x1080"
                        );
                    }
                }
                Some("scale") | Some("dpi") => {
                    if let Some(arg) = it.next() {
                        if let Ok(raw) = arg.trim().trim_end_matches('%').parse::<u16>() {
                            let norm = crate::drivers::display::normalize_scale_pct(raw);
                            crate::ui::request_display_scale(norm);
                            sink.set_color(ok_green);
                            let _ = writeln!(
                                SinkWriter(sink),
                                "Display scaling: {}% ({} DPI)",
                                norm,
                                (96u32 * norm as u32) / 100
                            );
                        } else {
                            sink.set_color(warn_amber);
                            let _ = writeln!(
                                SinkWriter(sink),
                                "Usage: display scale <100 | 125 | 150 | 175 | 200>"
                            );
                        }
                    } else {
                        let cur = crate::drivers::display::scale_pct();
                        sink.set_color(text_primary);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Display scaling: {}% ({} DPI) — options: 100%, 125%, 150%, 175%, 200%",
                            cur,
                            (96u32 * cur as u32) / 100
                        );
                    }
                }
                Some("brightness") | Some("bright") => {
                    if let Some(v) = it.next().and_then(|s| s.parse::<u8>().ok()) {
                        crate::drivers::display::set_brightness(v);
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Brightness: {}%",
                            crate::drivers::display::brightness()
                        );
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: display brightness <40..100>");
                    }
                }
                Some("night") => {
                    let next = !crate::drivers::display::night_light();
                    crate::drivers::display::set_night_light(next);
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Night Light: {}", next);
                }
                _ => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Usage: display [mode <WxH> | scale <100..200> | brightness <40..100> | night]"
                    );
                }
            }
        }
        "gpu" => {
            let list = crate::drivers::gpu::adapters();
            if list.is_empty() {
                sink.set_color(text_primary);
                let _ = writeln!(SinkWriter(sink), "No PCI GPU detected (UEFI GOP active).");
            } else {
                for g in list {
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "{} ({}) [{:04x}:{:04x} rev={}] BAR0=0x{:x} IRQ={} ({})",
                        g.name,
                        g.pci_addr,
                        g.vendor_id,
                        g.device_id,
                        g.revision,
                        g.bar0_phys,
                        g.irq_line,
                        g.backend
                    );
                }
            }
        }
        "storage" => {
            for d in crate::drivers::storage::devices() {
                sink.set_color(ok_green);
                let _ = writeln!(
                    SinkWriter(sink),
                    "[{}] {} ({}) {} MiB | {} | {}",
                    d.kind,
                    d.name,
                    d.pci_addr,
                    d.capacity_mib,
                    d.partition_scheme,
                    d.detail
                );
            }
        }
        "cpuinfo" | "smp" => {
            if cmd == "smp" && rest.trim().eq_ignore_ascii_case("ping") {
                let (acked, expected) = crate::drivers::apic::dispatch_smp_ping();
                sink.set_color(ok_green);
                let _ = writeln!(
                    SinkWriter(sink),
                    "SMP IPI Broadcast: {}/{} AP core(s) acknowledged wakeup IPI (Vector 0xFE).",
                    acked,
                    expected
                );
            }
            let c = crate::drivers::cpu::info();
            let s = crate::drivers::apic::snapshot();
            sink.set_color(ok_green);
            let _ = writeln!(SinkWriter(sink), "CPU     : {} ({})", c.brand, c.vendor);
            sink.set_color(text_primary);
            let _ = writeln!(
                SinkWriter(sink),
                "SMP     : {}/{} core(s) online | APIC IDs: {:?} | Self-Test={}",
                s.online_cores,
                s.total_cores,
                c.apic_ids,
                if s.smp_self_test_ok { "OK" } else { "PARTIAL" }
            );
            let _ = writeln!(
                SinkWriter(sink),
                "IRQ/Clk : {} | BSP=APIC#{} | LAPIC=0x{:x} ({} Hz, {} ticks/10ms) | IOAPIC=0x{:x} ({})",
                if s.apic_active { "Local APIC + I/O APIC" } else { "Legacy 8259A PIC" },
                s.bsp_apic_id,
                c.lapic_base_phys,
                s.lapic_timer_hz,
                s.lapic_ticks_10ms,
                c.ioapic_base_phys,
                if s.ioapic_active { "Active" } else { "Off" }
            );
            let _ = writeln!(
                SinkWriter(sink),
                "HPET    : {} | Base=0x{:x} ({} MHz) | Monotonic={} ms",
                if s.hpet_active { "Active" } else { "Unavailable (PIT fallback)" },
                c.hpet_base_phys,
                s.hpet_freq_mhz,
                crate::drivers::apic::hpet_ns() / 1_000_000
            );
            let _ = writeln!(
                SinkWriter(sink),
                "Flags   : SSE2={} SSE4.2={} AVX={} APIC={} x2APIC={} RDRAND={} HV={}",
                c.has_sse2, c.has_sse42, c.has_avx, c.has_apic, c.has_x2apic, c.has_rdrand, c.has_hypervisor
            );
            let sched_per_cpu = task::per_cpu_sched_stats();
            for p in &s.per_cpu {
                sink.set_color(if p.online { dir_cyan } else { warn_amber });
                let (rq, disp, steals) = sched_per_cpu
                    .iter()
                    .find(|x| x.0 == p.cpu_index)
                    .map(|x| (x.1, x.2, x.3))
                    .unwrap_or((0, 0, 0));
                let _ = writeln!(
                    SinkWriter(sink),
                    "  Core #{} ({}) | APIC ID={} | {} | TimerTicks={} | IPI={} | RQ={} | Disp={} | Steals={}",
                    p.cpu_index,
                    if p.is_bsp { "BSP" } else { "AP " },
                    p.apic_id,
                    if p.online { "ONLINE" } else { "OFFLINE" },
                    p.timer_ticks,
                    p.ipi_jobs,
                    rq,
                    disp,
                    steals
                );
            }
        }
        "vault" => {
            let user = security::active_user().username;
            let args: Vec<&str> = rest.split_whitespace().collect();
            if args.is_empty() || args[0].eq_ignore_ascii_case("status") {
                sink.set_color(dir_cyan);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Home Vault ({}): {}",
                    user,
                    fs::vault::status_summary(&user)
                );
                sink.set_color(text_primary);
                let _ = writeln!(
                    SinkWriter(sink),
                    "  Commands: vault status | vault init <passphrase> | vault unlock <passphrase> | vault lock | vault selftest"
                );
            } else if args[0].eq_ignore_ascii_case("init") && args.len() >= 2 {
                let pass = args[1..].join(" ");
                match fs::vault::init_vault(&user, &pass) {
                    Ok(()) => {
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Initialized & unlocked ChaCha20-Poly1305 Home Vault at /Artan/Users/{}/Vault.",
                            user
                        );
                    }
                    Err(e) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "vault init failed: {}", e);
                    }
                }
            } else if args[0].eq_ignore_ascii_case("unlock") && args.len() >= 2 {
                let pass = args[1..].join(" ");
                match fs::vault::unlock_vault(&user, &pass) {
                    Ok(()) => {
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Home Vault unlocked for '{}' (/Artan/Users/{}/Vault).",
                            user,
                            user
                        );
                    }
                    Err(e) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "vault unlock failed: {}", e);
                    }
                }
            } else if args[0].eq_ignore_ascii_case("lock") {
                fs::vault::lock_vault();
                sink.set_color(ok_green);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Home Vault locked and master key zeroized in memory."
                );
            } else if args[0].eq_ignore_ascii_case("selftest") {
                let ok = fs::vault::self_test();
                sink.set_color(if ok { ok_green } else { warn_amber });
                let _ = writeln!(
                    SinkWriter(sink),
                    "Vault PBKDF2-SHA256 + ChaCha20-Poly1305 AEAD self-test: {}",
                    if ok { "PASS" } else { "FAIL" }
                );
            } else {
                sink.set_color(warn_amber);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Usage: vault [status | init <passphrase> | unlock <passphrase> | lock | selftest]"
                );
            }
        }
        "perm" => {
            let args: Vec<&str> = rest.split_whitespace().collect();
            if args.first().map(|s| s.eq_ignore_ascii_case("list_raw")).unwrap_or(false) {
                for (app, cap, allow) in security::list_runtime_permissions() {
                    let _ = writeln!(
                        SinkWriter(sink),
                        "PERM|{}|{}|{}",
                        app,
                        cap,
                        if allow { 1 } else { 0 }
                    );
                }
            } else if args.is_empty() || args[0].eq_ignore_ascii_case("list") {
                let rules = security::list_runtime_permissions();
                sink.set_color(dir_cyan);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Runtime Permission Overrides ({} rule(s) in {}):",
                    rules.len(),
                    security::PERMISSIONS_CFG_PATH
                );
                if rules.is_empty() {
                    sink.set_color(text_primary);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "  (none) — Usage: perm grant|revoke|prompt <app_id> <cap> | perm reset [app_id]"
                    );
                } else {
                    for (app, cap, allow) in rules {
                        sink.set_color(if allow { ok_green } else { warn_amber });
                        let _ = writeln!(
                            SinkWriter(sink),
                            "  {:<28} {:<12} -> {}",
                            app,
                            cap,
                            if allow { "ALLOW" } else { "DENY" }
                        );
                    }
                }
            } else if args[0].eq_ignore_ascii_case("grant") && args.len() >= 3 {
                if !security::can_write_system() {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "Access denied: administrator privileges required.");
                } else {
                    match security::cap_flag_from_name(args[2]) {
                        Some(flag) => match security::set_runtime_permission(args[1], flag, true) {
                            Ok(()) => {
                                sink.set_color(ok_green);
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "Granted '{}' to '{}' (persisted & applied to live tasks).",
                                    security::cap_name_from_flag(flag),
                                    args[1]
                                );
                            }
                            Err(e) => {
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "perm grant failed: {}", e);
                            }
                        },
                        None => {
                            sink.set_color(warn_amber);
                            let _ = writeln!(SinkWriter(sink), "Unknown capability '{}'.", args[2]);
                        }
                    }
                }
            } else if args[0].eq_ignore_ascii_case("revoke") && args.len() >= 3 {
                if !security::can_write_system() {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "Access denied: administrator privileges required.");
                } else {
                    match security::cap_flag_from_name(args[2]) {
                        Some(flag) => match security::set_runtime_permission(args[1], flag, false) {
                            Ok(()) => {
                                sink.set_color(ok_green);
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "Revoked '{}' for '{}' (persisted & applied to live tasks).",
                                    security::cap_name_from_flag(flag),
                                    args[1]
                                );
                            }
                            Err(e) => {
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "perm revoke failed: {}", e);
                            }
                        },
                        None => {
                            sink.set_color(warn_amber);
                            let _ = writeln!(SinkWriter(sink), "Unknown capability '{}'.", args[2]);
                        }
                    }
                }
            } else if args[0].eq_ignore_ascii_case("prompt") && args.len() >= 3 {
                match security::cap_flag_from_name(args[2]) {
                    Some(flag) => {
                        let queued = security::request_runtime_permission_prompt(
                            args[1],
                            flag,
                            "shell:perm prompt",
                        );
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Runtime permission prompt {} for '{}' ({}).",
                            if queued { "queued on Layer 5" } else { "already pending" },
                            args[1],
                            security::cap_name_from_flag(flag)
                        );
                    }
                    None => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Unknown capability '{}'.", args[2]);
                    }
                }
            } else if args[0].eq_ignore_ascii_case("reset") {
                if !security::can_write_system() {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "Access denied: administrator privileges required.");
                } else {
                    let target = args.get(1).copied();
                    security::reset_runtime_permissions(target);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Reset runtime permissions for {}.",
                        target.unwrap_or("ALL apps")
                    );
                }
            } else {
                sink.set_color(warn_amber);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Usage: perm [list | grant <app_id> <cap> | revoke <app_id> <cap> | prompt <app_id> <cap> | reset [app_id]]"
                );
            }
        }
        "usb" => {
            let list = crate::drivers::usb_xhci::controllers();
            if list.is_empty() {
                sink.set_color(text_primary);
                let _ = writeln!(SinkWriter(sink), "No PCI USB controllers detected.");
            } else {
                for u in list {
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "{} ({}) {} v{}.{:02x} slots={} ports={} connected={} BAR0=0x{:x}",
                        u.kind,
                        u.vendor,
                        u.pci_addr,
                        u.hci_version.0,
                        u.hci_version.1,
                        u.max_slots,
                        u.max_ports,
                        u.connected_ports,
                        u.bar0_phys
                    );
                }
                let hids = crate::drivers::usb_xhci::hid_devices();
                if hids.is_empty() {
                    sink.set_color(text_primary);
                    let _ = writeln!(SinkWriter(sink), "  USB HID: no active HID endpoints bound.");
                } else {
                    for h in hids {
                        sink.set_color(dir_cyan);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "  [HID] {} | port={} slot={} {:04x}:{:04x} ({}, max={}B, pkts={})",
                            h.kind.label(),
                            h.port,
                            h.slot_id,
                            h.vendor_id,
                            h.product_id,
                            h.speed_str,
                            h.max_packet,
                            h.packets
                        );
                    }
                    sink.set_color(text_primary);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "  Total USB HID events processed: {}",
                        crate::drivers::usb_xhci::hid_event_count()
                    );
                }
                let mscs = crate::drivers::usb_xhci::msc_devices();
                for m in &mscs {
                    sink.set_color(if m.active { ok_green } else { warn_amber });
                    let mib = (m.total_sectors.saturating_mul(512)) / (1024 * 1024);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "  [MSC] usb{} '{}' | port={} slot={} {:04x}:{:04x} ({}, {} MiB, {})",
                        m.usb_idx,
                        m.product_name,
                        m.port,
                        m.slot_id,
                        m.vendor_id,
                        m.product_id,
                        m.speed_str,
                        mib,
                        if m.active { "ONLINE" } else { "EJECTED" }
                    );
                }
                let cdevs = crate::drivers::usb_xhci::class_devices();
                for cd in &cdevs {
                    sink.set_color(dir_cyan);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "  [CLASS] {} '{}' | port={} slot={} {:04x}:{:04x} ({})",
                        cd.kind.label(),
                        cd.name,
                        cd.port,
                        cd.slot_id,
                        cd.vendor_id,
                        cd.product_id,
                        cd.speed_str
                    );
                }
            }
        }
        "eject" => {
            let target = rest.trim();
            if target.is_empty() {
                sink.set_color(warn_amber);
                let _ = writeln!(SinkWriter(sink), "Usage: eject <mountpoint | label | usb0>");
            } else {
                match fs::eject_usb_disk(target) {
                    Ok(msg) => {
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "{}", msg);
                    }
                    Err(err) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "eject failed: {}", err);
                    }
                }
            }
        }
        "lspci" => {
            for dev in crate::drivers::pci::enumerate_all() {
                sink.set_color(text_primary);
                let _ = writeln!(
                    SinkWriter(sink),
                    "{:02x}:{:02x}.{} {:04x}:{:04x} {:<16} {:<24} IRQ={}",
                    dev.bus,
                    dev.device,
                    dev.function,
                    dev.vendor_id,
                    dev.device_id,
                    dev.vendor_name(),
                    dev.class_name(),
                    dev.irq_line
                );
            }
        }
        "artapp" => {
            let mut parts = rest.split_whitespace();
            let sub = parts.next().unwrap_or("list");
            match sub {
                "list" => {
                    let apps = task::artapp::installed_apps();
                    sink.set_color(dir_cyan);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Installed .artapp packages ({}):",
                        apps.len()
                    );
                    for a in apps {
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "  {:<16} v{:<6} [{:<10}] {} ({} B) [{}]",
                            a.manifest.name,
                            a.manifest.version,
                            a.manifest.category,
                            a.path,
                            a.file_size,
                            a.signature.short_label()
                        );
                    }
                }
                "list_raw" => {
                    let apps = task::artapp::installed_apps();
                    let clean = |s: &str| s.replace('|', "/").replace('\n', " ").replace('\r', "");
                    for a in apps {
                        if a.manifest.category.eq_ignore_ascii_case("Shell")
                            || a.manifest.category.eq_ignore_ascii_case("CLI")
                            || a.manifest.category.eq_ignore_ascii_case("Diagnostic")
                            || a.manifest.id.eq_ignore_ascii_case("artan.installer")
                            || a.manifest.id.eq_ignore_ascii_case("artan.desktop")
                            || a.manifest.id.eq_ignore_ascii_case("artan.shell")
                        {
                            continue;
                        }
                        let is_crit = if task::artapp::is_system_critical_app(&a.manifest.id) {
                            1
                        } else {
                            0
                        };
                        let rpid = task::running_pid_for_app_id(&a.manifest.id).unwrap_or(0);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "APP|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
                            clean(&a.manifest.id),
                            clean(&a.localized_name()),
                            clean(&a.manifest.version),
                            clean(&a.manifest.category),
                            clean(&a.path),
                            a.file_size,
                            is_crit,
                            rpid,
                            clean(&a.manifest.permissions),
                            clean(&a.localized_description()),
                            clean(a.signature.short_label())
                        );
                    }
                }
                "stop" => {
                    if let Some(app_id) = parts.next() {
                        let n = task::stop_tasks_by_app_id(app_id);
                        sink.set_color(if n > 0 { ok_green } else { text_primary });
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Stopped {} running instance(s) of '{}'.",
                            n,
                            app_id
                        );
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: artapp stop <app_id>");
                    }
                }
                "clear_data" => {
                    if let Some(app_id) = parts.next() {
                        let id = app_id.trim();
                        if id.is_empty() || id.contains('/') || id.contains("..") {
                            sink.set_color(warn_amber);
                            let _ = writeln!(SinkWriter(sink), "Invalid app_id.");
                        } else {
                            let dir = format!("/Data/Apps/{}", id);
                            let removed = clear_dir_tree_recursive(&dir, 0);
                            let _ = fs::create_dir(&dir);
                            let _ = fs::sync();
                            sink.set_color(ok_green);
                            let _ = writeln!(
                                SinkWriter(sink),
                                "Cleared {} data item(s) for '{}' ({}).",
                                removed,
                                id,
                                dir
                            );
                        }
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: artapp clear_data <app_id>");
                    }
                }
                "clear_cache" => {
                    if let Some(app_id) = parts.next() {
                        let id = app_id.trim();
                        if id.is_empty() || id.contains('/') || id.contains("..") {
                            sink.set_color(warn_amber);
                            let _ = writeln!(SinkWriter(sink), "Invalid app_id.");
                        } else {
                            let mut removed = 0usize;
                            removed += clear_dir_tree_recursive(&format!("/Data/Apps/{}/cache", id), 0);
                            removed += clear_dir_tree_recursive(&format!("/Data/Logs/{}", id), 0);
                            let low_id = id.to_ascii_lowercase();
                            if let Ok(entries) = fs::list_dir("/Data/Temp") {
                                for ent in entries {
                                    if ent.name.to_ascii_lowercase().contains(&low_id) {
                                        let p = format!("/Data/Temp/{}", ent.name);
                                        if ent.kind == VfsNodeKind::Directory {
                                            removed += clear_dir_tree_recursive(&p, 0);
                                        }
                                        if fs::remove(&p).is_ok() {
                                            removed += 1;
                                        }
                                    }
                                }
                            }
                            let _ = fs::sync();
                            sink.set_color(ok_green);
                            let _ = writeln!(
                                SinkWriter(sink),
                                "Cleared {} cache/log item(s) for '{}'.",
                                removed,
                                id
                            );
                        }
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: artapp clear_cache <app_id>");
                    }
                }
                "uninstall" => {
                    if let Some(app_id) = parts.next() {
                        match task::artapp::uninstall_artapp(app_id) {
                            Ok(name) => {
                                sink.set_color(ok_green);
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "Uninstalled '{}' ({}).",
                                    name,
                                    app_id
                                );
                            }
                            Err(err) => {
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "artapp uninstall failed: {}", err);
                            }
                        }
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: artapp uninstall <app_id>");
                    }
                }
                "scan" => {
                    let n = task::artapp::scan_installed_apps();
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Rescanned .artapp registry: {} package(s).", n);
                }
                "install" => {
                    if let Some(target) = parts.next() {
                        let resolved = resolve_path(target);
                        match task::artapp::install_artapp_package(&resolved, true) {
                            Ok(dest) => {
                                sink.set_color(ok_green);
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "Installed '{}' -> {} (Start Menu + Desktop updated)",
                                    resolved,
                                    dest
                                );
                            }
                            Err(err) => {
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "artapp install failed: {}", err);
                            }
                        }
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: artapp install <path.artapp>");
                    }
                }
                "info" => {
                    if let Some(target) = parts.next() {
                        let resolved = locate_elf_binary(target).unwrap_or_else(|| resolve_path(target));
                        match task::artapp::inspect_artapp(&resolved) {
                            Ok(insp) => {
                                sink.set_color(dir_cyan);
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "ARTAPP: {} (v{}, {} B, CRC32=0x{:08X} VALID)",
                                    insp.manifest.name,
                                    insp.manifest.version,
                                    insp.header.total_size,
                                    insp.header.payload_crc32
                                );
                                sink.set_color(text_primary);
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "  ID: {} | Category: {} | Author: {}",
                                    insp.manifest.id,
                                    insp.manifest.category,
                                    insp.manifest.author
                                );
                                sink.set_color(if insp.signature.is_trusted() { ok_green } else { warn_amber });
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "  Signature: {}",
                                    insp.signature.short_label()
                                );
                                sink.set_color(text_primary);
                                if let Some((iw, ih)) = insp.icon_info {
                                    let _ = writeln!(SinkWriter(sink), "  Embedded PNG Icon: {}x{}", iw, ih);
                                }
                                for (idx, sec) in insp.sections.iter().enumerate() {
                                    let _ = writeln!(
                                        SinkWriter(sink),
                                        "  Section[{}] {:<9} off={} len={} B crc=0x{:08X}",
                                        idx,
                                        artan_shared::artapp::section_kind_name(sec.kind),
                                        sec.offset,
                                        sec.length,
                                        sec.crc32
                                    );
                                }
                            }
                            Err(err) => {
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "artapp info '{}': {}", resolved, err);
                            }
                        }
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: artapp info <name|path.artapp>");
                    }
                }
                _ => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "Usage: artapp <list|info <pkg>|scan>");
                }
            }
        }
        "drv" | "driver" | "drivers" => {
            let mut parts = rest.split_whitespace();
            let sub = parts.next().unwrap_or("list");
            match sub {
                "list" | "ls" => {
                    sink.set_color(dir_cyan);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Core Ring 0 Boot Drivers: uart, cpu/apic/hpet/smp, pit/rtc, pci, ps2, ahci, nvme, ata_ide, uefi_gop"
                    );
                    let drvs = crate::drivers::artdrv::snapshot_drivers();
                    sink.set_color(dir_cyan);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Modular .artdrv Drivers ({} discovered in /System/Drivers & /Artan/Drivers):",
                        drvs.len()
                    );
                    if drvs.is_empty() {
                        sink.set_color(text_primary);
                        let _ = writeln!(SinkWriter(sink), "  (none found — run 'drv scan')");
                    } else {
                        for d in &drvs {
                            let tier = if d.is_system { "SYS" } else { "3P " };
                            let pid_str = d
                                .pid
                                .map(|p| format!("PID={}", p))
                                .unwrap_or_else(|| String::from("-"));
                            sink.set_color(match d.state {
                                crate::drivers::artdrv::DriverState::Running => ok_green,
                                crate::drivers::artdrv::DriverState::Crashed => warn_amber,
                                _ => text_primary,
                            });
                            let _ = writeln!(
                                SinkWriter(sink),
                                "  [{}] {:<26} v{:<10} {:<8} {:<9} {:<6} [{}]",
                                tier,
                                d.manifest.id,
                                d.manifest.version,
                                artan_shared::artdrv::drv_class::name(d.manifest.class_id),
                                d.state.label(),
                                pid_str,
                                d.signature.short_label()
                            );
                            sink.set_color(text_primary);
                            let dev_label = if d.registered_device.is_empty() {
                                d.manifest.name.as_str()
                            } else {
                                d.registered_device.as_str()
                            };
                            let _ = writeln!(
                                SinkWriter(sink),
                                "        {} | {} | {} ({} B, fw={} B)",
                                dev_label,
                                if d.bus_addr.is_empty() {
                                    d.manifest.bus.as_str()
                                } else {
                                    d.bus_addr.as_str()
                                },
                                d.status_line,
                                d.file_size,
                                d.firmware_bytes
                            );
                            serial_println!(
                                "[DRV LIST] [{}] {} v{} state={} {} dev='{}' status='{}'",
                                tier.trim(),
                                d.manifest.id,
                                d.manifest.version,
                                d.state.label(),
                                pid_str,
                                dev_label,
                                d.status_line
                            );
                        }
                    }
                }
                "scan" => {
                    let n = crate::drivers::artdrv::scan_installed_drivers();
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Rescanned /System/Drivers & /Artan/Drivers: {} .artdrv package(s).",
                        n
                    );
                }
                "info" => {
                    if let Some(target) = parts.next() {
                        let resolved = if target.contains('/') {
                            resolve_path(target)
                        } else {
                            String::from(target)
                        };
                        match crate::drivers::artdrv::inspect_driver(&resolved) {
                            Ok(insp) => {
                                let tier = if (insp.header.flags & artan_shared::artdrv::ARTDRV_FLAG_SYSTEM) != 0 {
                                    "System"
                                } else {
                                    "3rd-Party"
                                };
                                sink.set_color(dir_cyan);
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "ARTDRV: {} (v{}, {}, {} B, CRC32=0x{:08X} VALID)",
                                    insp.manifest.name,
                                    insp.manifest.version,
                                    tier,
                                    insp.header.total_size,
                                    insp.header.payload_crc32
                                );
                                sink.set_color(text_primary);
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "  ID: {} | Vendor: {} | Class: {} | Bus: {} | ABI: v{}",
                                    insp.manifest.id,
                                    insp.manifest.vendor,
                                    artan_shared::artdrv::drv_class::name(insp.manifest.class_id),
                                    insp.manifest.bus,
                                    insp.manifest.api_version
                                );
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "  Grants: pci='{}' mmio_bars=0x{:02X} io_bars=0x{:02X} dma_cap={} KiB io_ranges={} autoload={}",
                                    if insp.manifest.pci_match.is_empty() { "-" } else { insp.manifest.pci_match.as_str() },
                                    insp.manifest.mmio_bars,
                                    insp.manifest.pci_io_bars,
                                    insp.manifest.dma_max_kib,
                                    insp.manifest.io_ports.len(),
                                    insp.manifest.autoload
                                );
                                sink.set_color(if insp.signature.is_trusted() { ok_green } else { warn_amber });
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "  Signature: {}",
                                    insp.signature.short_label()
                                );
                                sink.set_color(text_primary);
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "  Matched PCI devices: {}",
                                    insp.matched_pci.len()
                                );
                                for p in &insp.matched_pci {
                                    let _ = writeln!(
                                        SinkWriter(sink),
                                        "    {:02x}:{:02x}.{} [{:04x}:{:04x}] {} BAR0=0x{:X}",
                                        p.bus, p.device, p.function, p.vendor_id, p.device_id, p.class_name(), p.bar0_phys
                                    );
                                }
                                for (idx, sec) in insp.sections.iter().enumerate() {
                                    let _ = writeln!(
                                        SinkWriter(sink),
                                        "  Section[{}] {:<9} off={} len={} B crc=0x{:08X}",
                                        idx,
                                        artan_shared::artdrv::drv_section::name(sec.kind),
                                        sec.offset,
                                        sec.length,
                                        sec.crc32
                                    );
                                }
                                serial_println!(
                                    "[DRV INFO] {} v{} ({}) sig={} pci_matches={} sections={}",
                                    insp.manifest.id,
                                    insp.manifest.version,
                                    tier,
                                    insp.signature.short_label(),
                                    insp.matched_pci.len(),
                                    insp.sections.len()
                                );
                            }
                            Err(err) => {
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "drv info '{}': {}", resolved, err);
                            }
                        }
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: drv info <id|path.artdrv>");
                    }
                }
                "verify" => {
                    if let Some(target) = parts.next() {
                        let resolved = if target.contains('/') {
                            resolve_path(target)
                        } else {
                            String::from(target)
                        };
                        match crate::drivers::artdrv::inspect_driver(&resolved) {
                            Ok(insp) => {
                                sink.set_color(if insp.signature.is_trusted() { ok_green } else { warn_amber });
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "VERIFIED '{}': CRC32=0x{:08X} OK | Ed25519={}",
                                    insp.manifest.id,
                                    insp.header.payload_crc32,
                                    insp.signature.short_label()
                                );
                                serial_println!(
                                    "[DRV VERIFY] {} CRC32=0x{:08X} sig={}",
                                    insp.manifest.id,
                                    insp.header.payload_crc32,
                                    insp.signature.short_label()
                                );
                            }
                            Err(err) => {
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "drv verify failed: {}", err);
                            }
                        }
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: drv verify <id|path.artdrv>");
                    }
                }
                "load" => {
                    let mut target = String::new();
                    let mut allow_unsigned = false;
                    for tok in parts {
                        if tok.eq_ignore_ascii_case("--allow-unsigned") || tok.eq_ignore_ascii_case("--force") {
                            allow_unsigned = true;
                        } else if target.is_empty() {
                            target = if tok.contains('/') {
                                resolve_path(tok)
                            } else {
                                String::from(tok)
                            };
                        }
                    }
                    if target.is_empty() {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: drv load <id|path.artdrv> [--allow-unsigned]");
                    } else {
                        match crate::drivers::artdrv::load_driver(&target, allow_unsigned) {
                            Ok(pid) => {
                                sink.set_color(ok_green);
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "Loaded .artdrv driver '{}' -> Ring 3 PID={}.",
                                    target,
                                    pid
                                );
                            }
                            Err(err) => {
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "drv load failed: {}", err);
                            }
                        }
                    }
                }
                "unload" => {
                    if let Some(target) = parts.next() {
                        match crate::drivers::artdrv::unload_driver(target) {
                            Ok(()) => {
                                sink.set_color(ok_green);
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "Unloaded driver '{}' and reclaimed MMIO/DMA grants.",
                                    target
                                );
                            }
                            Err(err) => {
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "drv unload failed: {}", err);
                            }
                        }
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: drv unload <driver_id|pid>");
                    }
                }
                "restart" => {
                    if let Some(target) = parts.next() {
                        match crate::drivers::artdrv::restart_driver(target) {
                            Ok(pid) => {
                                sink.set_color(ok_green);
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "Restarted driver service '{}' -> Ring 3 PID={}.",
                                    target,
                                    pid
                                );
                            }
                            Err(err) => {
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "drv restart failed: {}", err);
                            }
                        }
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: drv restart <driver_id|pid>");
                    }
                }
                "install" => {
                    if let Some(target) = parts.next() {
                        let resolved = resolve_path(target);
                        match crate::drivers::artdrv::install_driver(&resolved) {
                            Ok(dest) => {
                                sink.set_color(ok_green);
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "Installed 3rd-party driver '{}' -> {}",
                                    resolved,
                                    dest
                                );
                            }
                            Err(err) => {
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "drv install failed: {}", err);
                            }
                        }
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: drv install <path.artdrv>");
                    }
                }
                _ => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Usage: drv <list | info <id|path> | verify <id|path> | load <id|path> [--allow-unsigned] | unload <id|pid> | restart <id|pid> | install <path> | scan>"
                    );
                }
            }
        }
        "service" | "services" => {
            let mut parts = rest.split_whitespace();
            let sub = parts.next().unwrap_or("list");
            match sub {
                "list" | "ls" | "status" => {
                    let drvs = crate::drivers::artdrv::snapshot_drivers();
                    let shell_lines = crate::ui::shell_svc::format_service_lines();
                    let shell_count = shell_lines.lines().count();
                    sink.set_color(dir_cyan);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Artan System Services ({} total):",
                        drvs.len() + shell_count
                    );
                    for sline in shell_lines.lines() {
                        let sp: Vec<&str> = sline.trim().split('|').collect();
                        if sp.len() >= 9 {
                            sink.set_color(if sp[4] == "Running" { ok_green } else { warn_amber });
                            let spid = if sp[5] == "0" {
                                String::from("-")
                            } else {
                                format!("PID={}", sp[5])
                            };
                            let _ = writeln!(
                                SinkWriter(sink),
                                "  [SYS] {:<26} {:<9} {:<6} {}",
                                sp[0],
                                sp[4],
                                spid,
                                sp[8]
                            );
                        }
                    }
                    for d in &drvs {
                        let pid_str = d
                            .pid
                            .map(|p| format!("PID={}", p))
                            .unwrap_or_else(|| String::from("-"));
                        sink.set_color(match d.state {
                            crate::drivers::artdrv::DriverState::Running => ok_green,
                            crate::drivers::artdrv::DriverState::Crashed => warn_amber,
                            _ => text_primary,
                        });
                        let _ = writeln!(
                            SinkWriter(sink),
                            "  [{}] {:<26} {:<9} {:<6} {}",
                            if d.is_system { "SYS" } else { "3P " },
                            d.manifest.id,
                            d.state.label(),
                            pid_str,
                            d.status_line
                        );
                    }
                }
                "start" => {
                    if let Some(id) = parts.next() {
                        let res = if let Some(r) = crate::ui::shell_svc::start_by_id(id) {
                            r
                        } else {
                            crate::drivers::artdrv::load_driver(id, false)
                        };
                        match res {
                            Ok(pid) => {
                                sink.set_color(ok_green);
                                let _ = writeln!(SinkWriter(sink), "Started service '{}' (PID={}).", id, pid);
                            }
                            Err(e) => {
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "service start failed: {}", e);
                            }
                        }
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: service start <service_id>");
                    }
                }
                "stop" => {
                    if let Some(id) = parts.next() {
                        let res = if let Some(r) = crate::ui::shell_svc::stop_by_id(id) {
                            r
                        } else {
                            crate::drivers::artdrv::unload_driver(id)
                        };
                        match res {
                            Ok(()) => {
                                sink.set_color(ok_green);
                                let _ = writeln!(SinkWriter(sink), "Stopped service '{}'.", id);
                            }
                            Err(e) => {
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "service stop failed: {}", e);
                            }
                        }
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: service stop <service_id|pid>");
                    }
                }
                "restart" => {
                    if let Some(id) = parts.next() {
                        let res = if let Some(r) = crate::ui::shell_svc::restart_by_id(id) {
                            r
                        } else {
                            crate::drivers::artdrv::restart_driver(id)
                        };
                        match res {
                            Ok(pid) => {
                                sink.set_color(ok_green);
                                let _ = writeln!(SinkWriter(sink), "Restarted service '{}' (PID={}).", id, pid);
                            }
                            Err(e) => {
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "service restart failed: {}", e);
                            }
                        }
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: service restart <service_id|pid>");
                    }
                }
                _ => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Usage: service <list | start <id> | stop <id> | restart <id>>"
                    );
                }
            }
        }
        "shell" => {
            let mut it = rest.split_whitespace();
            let first = it.next().unwrap_or("status");
            let (target_panel, action) = match first {
                "panel" | "dock" | "launcher" => (true, it.next().unwrap_or("status")),
                "desktop" => (false, it.next().unwrap_or("status")),
                other => (false, other),
            };
            match action {
                "status" => {
                    sink.set_color(dir_cyan);
                    let _ = writeln!(SinkWriter(sink), "{}", crate::ui::shell_svc::status_summary());
                }
                "start" => {
                    let res = if target_panel {
                        crate::ui::shell_svc::start_panel_shell()
                    } else {
                        crate::ui::shell_svc::start_desktop_shell()
                    };
                    match res {
                        Ok(pid) => {
                            sink.set_color(ok_green);
                            let _ = writeln!(SinkWriter(sink), "Shell started (PID={}).", pid);
                        }
                        Err(e) => {
                            sink.set_color(warn_amber);
                            let _ = writeln!(SinkWriter(sink), "shell start failed: {}", e);
                        }
                    }
                }
                "stop" => {
                    let res = if target_panel {
                        crate::ui::shell_svc::stop_panel_shell()
                    } else {
                        crate::ui::shell_svc::stop_desktop_shell()
                    };
                    match res {
                        Ok(()) => {
                            sink.set_color(ok_green);
                            let _ = writeln!(SinkWriter(sink), "Shell stopped.");
                        }
                        Err(e) => {
                            sink.set_color(warn_amber);
                            let _ = writeln!(SinkWriter(sink), "shell stop failed: {}", e);
                        }
                    }
                }
                "restart" => {
                    let res = if target_panel {
                        crate::ui::shell_svc::restart_panel_shell()
                    } else {
                        crate::ui::shell_svc::restart_desktop_shell()
                    };
                    match res {
                        Ok(pid) => {
                            sink.set_color(ok_green);
                            let _ = writeln!(SinkWriter(sink), "Shell restarted (PID={}).", pid);
                        }
                        Err(e) => {
                            sink.set_color(warn_amber);
                            let _ = writeln!(SinkWriter(sink), "shell restart failed: {}", e);
                        }
                    }
                }
                "crash-test" | "crashtest" => {
                    let sent = if target_panel {
                        crate::ui::shell_svc::send_panel_cmd(artan_shared::shell_cmd::SIMULATE_CRASH)
                    } else {
                        crate::ui::shell_svc::send_shell_cmd(artan_shared::shell_cmd::SIMULATE_CRASH)
                    };
                    if sent {
                        sink.set_color(warn_amber);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "[SHELL] Sent SIMULATE_CRASH to Ring 3 '{}' -> Watchdog will auto-recover without closing windows!",
                            if target_panel { "artan.shell" } else { "artan.desktop" }
                        );
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Target shell service is not currently running.");
                    }
                }
                _ => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Usage: shell [desktop|panel] <status | start | stop | restart | crash-test>"
                    );
                }
            }
        }
        "autostart" => {
            let mut it = rest.split_whitespace();
            match it.next() {
                None | Some("list") => {
                    let entries = task::autostart::load_entries();
                    sink.set_color(dir_cyan);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Autostart Applications ({}, {} entries):",
                        task::autostart::AUTOSTART_CFG_PATH,
                        entries.len()
                    );
                    if entries.is_empty() {
                        sink.set_color(text_primary);
                        let _ = writeln!(SinkWriter(sink), "  (none registered)");
                    } else {
                        for e in &entries {
                            sink.set_color(if e.enabled { ok_green } else { text_primary });
                            let _ = writeln!(
                                SinkWriter(sink),
                                "  [{}] {:<18} {}",
                                if e.enabled { "ON " } else { "OFF" },
                                e.label,
                                e.path
                            );
                        }
                    }
                    sink.set_color(text_primary);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Usage: autostart [list | enable <app> | disable <app> | add <path> [args] | remove <app> | run]"
                    );
                }
                Some("enable") => {
                    let target = it.next().unwrap_or("");
                    match task::autostart::set_enabled(target, true) {
                        Ok(e) => {
                            sink.set_color(ok_green);
                            let _ = writeln!(SinkWriter(sink), "Autostart enabled: {} ({})", e.label, e.path);
                        }
                        Err(err) => {
                            sink.set_color(warn_amber);
                            let _ = writeln!(SinkWriter(sink), "Autostart error: {}", err);
                        }
                    }
                }
                Some("disable") => {
                    let target = it.next().unwrap_or("");
                    match task::autostart::set_enabled(target, false) {
                        Ok(e) => {
                            sink.set_color(ok_green);
                            let _ = writeln!(SinkWriter(sink), "Autostart disabled: {} ({})", e.label, e.path);
                        }
                        Err(err) => {
                            sink.set_color(warn_amber);
                            let _ = writeln!(SinkWriter(sink), "Autostart error: {}", err);
                        }
                    }
                }
                Some("add") => {
                    let path = it.next().unwrap_or("");
                    let extra_args: String = it.collect::<Vec<&str>>().join(" ");
                    let resolved = resolve_path(path);
                    match task::autostart::add_entry(&resolved, &extra_args, None, true) {
                        Ok(e) => {
                            sink.set_color(ok_green);
                            let _ = writeln!(SinkWriter(sink), "Autostart added & enabled: {} ({})", e.label, e.path);
                        }
                        Err(err) => {
                            sink.set_color(warn_amber);
                            let _ = writeln!(SinkWriter(sink), "Autostart error: {}", err);
                        }
                    }
                }
                Some("remove") | Some("rm") => {
                    let target = it.next().unwrap_or("");
                    match task::autostart::remove_entry(target) {
                        Ok(lbl) => {
                            sink.set_color(ok_green);
                            let _ = writeln!(SinkWriter(sink), "Removed autostart entry: {}", lbl);
                        }
                        Err(err) => {
                            sink.set_color(warn_amber);
                            let _ = writeln!(SinkWriter(sink), "Autostart error: {}", err);
                        }
                    }
                }
                Some("run") => {
                    let n = task::autostart::launch_enabled_entries();
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Launched {} enabled autostart app(s).", n);
                }
                _ => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Usage: autostart [list | enable <app> | disable <app> | add <path> [args] | remove <app> | run]"
                    );
                }
            }
        }
        "crashes" => {
            let total = crate::crash::total_app_crashes();
            sink.set_color(dir_cyan);
            let _ = writeln!(
                SinkWriter(sink),
                "Crash Reports ({} captured since boot, dir={}):",
                total,
                crate::crash::CRASH_LOG_DIR
            );
            match fs::list_dir(crate::crash::CRASH_LOG_DIR) {
                Ok(entries) => {
                    let crash_files: Vec<_> = entries
                        .into_iter()
                        .filter(|e| crate::crash::is_crash_log_file(&e.name))
                        .collect();
                    if crash_files.is_empty() {
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "  (no saved crash logs)");
                    } else {
                        for ent in crash_files {
                            sink.set_color(text_primary);
                            let _ = writeln!(
                                SinkWriter(sink),
                                "  {:<32} ({} B)",
                                ent.name,
                                ent.size
                            );
                        }
                    }
                }
                Err(_) => {
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "  (no saved crash logs)");
                }
            }
        }
        "kill" => {
            if let Ok(pid) = rest.trim().parse::<u64>() {
                match task::kill_pid_checked(pid) {
                    task::KillOutcome::Killed => {
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "Terminated Ring 3 PID={}.", pid);
                    }
                    task::KillOutcome::ProtectedService { driver_id, name } => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "[PROTECTED] PID={} ('{}') is a protected system driver service and cannot be killed directly.",
                            pid, name
                        );
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Use 'service stop {}' or 'service restart {}' (or System Monitor -> Services).",
                            driver_id, driver_id
                        );
                    }
                    task::KillOutcome::NotFound => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Cannot terminate PID={} (not a running Ring 3 process).",
                            pid
                        );
                    }
                }
            } else {
                sink.set_color(warn_amber);
                let _ = writeln!(SinkWriter(sink), "Usage: kill <pid>");
            }
        }
        "artsc" => {
            let mut toks = split_args_quoted(rest);
            if toks.is_empty() {
                LAST_EXIT_CODE.store(2, Ordering::Relaxed);
                sink.set_color(warn_amber);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Usage: artsc <script.artsc | name> [args...]  (scripts in /System/Scripts or ~/Scripts)"
                );
            } else {
                let target = toks.remove(0);
                let code = crate::script::run_script_file(&target, &toks, sink);
                LAST_EXIT_CODE.store(code, Ordering::Relaxed);
            }
        }
        "bg" => {
            if rest.is_empty() {
                LAST_EXIT_CODE.store(2, Ordering::Relaxed);
                sink.set_color(warn_amber);
                let _ = writeln!(SinkWriter(sink), "Usage: bg <command | script.artsc>  (or append '&')");
            } else {
                match task::jobs::submit_bg_job(rest) {
                    Ok(jid) => {
                        LAST_EXIT_CODE.store(0, Ordering::Relaxed);
                        sink.set_color(dir_cyan);
                        let _ = writeln!(SinkWriter(sink), "[job #{}] started: {}", jid, rest);
                    }
                    Err(e) => {
                        LAST_EXIT_CODE.store(1, Ordering::Relaxed);
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "bg error: {}", e);
                    }
                }
            }
        }
        "jobs" => {
            let list = task::jobs::list_jobs();
            sink.set_color(dir_cyan);
            let _ = writeln!(SinkWriter(sink), "Background Jobs ({}):", list.len());
            if list.is_empty() {
                sink.set_color(text_primary);
                let _ = writeln!(SinkWriter(sink), "  (no background jobs)");
            } else {
                for j in &list {
                    let dur = if j.finished_ms >= j.started_ms && j.finished_ms > 0 {
                        j.finished_ms - j.started_ms
                    } else {
                        timer::uptime_ms().saturating_sub(j.started_ms)
                    };
                    let extra = match j.state {
                        task::jobs::BgJobState::Done(c) => format!("exit={}", c),
                        other => String::from(other.label()),
                    };
                    sink.set_color(match j.state {
                        task::jobs::BgJobState::Done(0) => ok_green,
                        task::jobs::BgJobState::Running | task::jobs::BgJobState::Queued => dir_cyan,
                        _ => warn_amber,
                    });
                    let _ = writeln!(
                        SinkWriter(sink),
                        "  #{}  [PID {}]  {:<10} {:>6}ms  {}",
                        j.id, j.pid, extra, dur, j.command
                    );
                }
            }
            LAST_EXIT_CODE.store(0, Ordering::Relaxed);
        }
        "joblog" => {
            if let Ok(jid) = rest.trim().trim_start_matches('#').parse::<u32>() {
                match task::jobs::job_output(jid) {
                    Some((cmd, st, out)) => {
                        sink.set_color(dir_cyan);
                        let _ = writeln!(SinkWriter(sink), "=== Job #{} ({}) : {} ===", jid, st.label(), cmd);
                        sink.set_color(text_primary);
                        if out.is_empty() {
                            let _ = writeln!(SinkWriter(sink), "(no output)");
                        } else {
                            sink.write_text(&out);
                            if !out.ends_with('\n') {
                                sink.write_text("\n");
                            }
                        }
                        LAST_EXIT_CODE.store(0, Ordering::Relaxed);
                    }
                    None => {
                        LAST_EXIT_CODE.store(1, Ordering::Relaxed);
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "joblog: job #{} not found", jid);
                    }
                }
            } else {
                LAST_EXIT_CODE.store(2, Ordering::Relaxed);
                sink.set_color(warn_amber);
                let _ = writeln!(SinkWriter(sink), "Usage: joblog <job_id>");
            }
        }
        "jobkill" => {
            if let Ok(jid) = rest.trim().trim_start_matches('#').parse::<u32>() {
                if task::jobs::cancel_job(jid) {
                    LAST_EXIT_CODE.store(0, Ordering::Relaxed);
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Cancelled job #{}.", jid);
                } else {
                    LAST_EXIT_CODE.store(1, Ordering::Relaxed);
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "jobkill: job #{} is not running/queued.", jid);
                }
            } else {
                LAST_EXIT_CODE.store(2, Ordering::Relaxed);
                sink.set_color(warn_amber);
                let _ = writeln!(SinkWriter(sink), "Usage: jobkill <job_id>");
            }
        }
        "artand" => {
            let toks = split_args_quoted(rest);
            let sub = toks.first().map(|s| s.as_str()).unwrap_or("list");
            match sub {
                "status" => {
                    let running = task::artand::is_running();
                    let pid = task::artand::daemon_pid();
                    let tasks = task::artand::list_tasks();
                    let enabled_n = tasks.iter().filter(|t| t.enabled).count();
                    sink.set_color(if running { ok_green } else { warn_amber });
                    let _ = writeln!(
                        SinkWriter(sink),
                        "artand ({}): {} (PID={}) | {}/{} tasks enabled | cfg={}",
                        task::artand::ARTAND_SVC_ID,
                        if running { "Running" } else { "Stopped" },
                        pid,
                        enabled_n,
                        tasks.len(),
                        task::artand::ARTAND_CFG_PATH
                    );
                    LAST_EXIT_CODE.store(0, Ordering::Relaxed);
                }
                "list" => {
                    let tasks = task::artand::list_tasks();
                    sink.set_color(dir_cyan);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Scheduled Tasks ({}, {} entries):",
                        task::artand::ARTAND_CFG_PATH,
                        tasks.len()
                    );
                    for t in &tasks {
                        sink.set_color(if t.enabled { ok_green } else { text_primary });
                        let last = match t.last_exit {
                            Some(c) => format!("runs={} exit={}", t.run_count, c),
                            None => format!("runs={}", t.run_count),
                        };
                        let _ = writeln!(
                            SinkWriter(sink),
                            "  [{}] {:<16} {:<16} {}  ({})",
                            if t.enabled { "ON " } else { "OFF" },
                            t.id,
                            t.schedule,
                            t.command,
                            last
                        );
                    }
                    sink.set_color(text_primary);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Usage: artand <status|list|add <id> <sched> <cmd>|enable <id>|disable <id>|run <id>|remove <id>|log|start|stop|restart>"
                    );
                    LAST_EXIT_CODE.store(0, Ordering::Relaxed);
                }
                "add" => {
                    if toks.len() < 4 {
                        LAST_EXIT_CODE.store(2, Ordering::Relaxed);
                        sink.set_color(warn_amber);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Usage: artand add <id> <@boot|@every 5m|\"*/5 * * * *\"> <command...>"
                        );
                    } else {
                        let cmd_str = toks[3..].join(" ");
                        match task::artand::add_task(&toks[1], &toks[2], &cmd_str, "") {
                            Ok(()) => {
                                LAST_EXIT_CODE.store(0, Ordering::Relaxed);
                                sink.set_color(ok_green);
                                let _ = writeln!(SinkWriter(sink), "Saved scheduled task '{}'.", toks[1]);
                            }
                            Err(e) => {
                                LAST_EXIT_CODE.store(1, Ordering::Relaxed);
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "artand add failed: {}", e);
                            }
                        }
                    }
                }
                "enable" | "disable" => {
                    let en = sub == "enable";
                    if let Some(id) = toks.get(1) {
                        match task::artand::set_task_enabled(id, en) {
                            Ok(()) => {
                                LAST_EXIT_CODE.store(0, Ordering::Relaxed);
                                sink.set_color(ok_green);
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "Task '{}' {}.",
                                    id,
                                    if en { "enabled" } else { "disabled" }
                                );
                            }
                            Err(e) => {
                                LAST_EXIT_CODE.store(1, Ordering::Relaxed);
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "artand: {}", e);
                            }
                        }
                    } else {
                        LAST_EXIT_CODE.store(2, Ordering::Relaxed);
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: artand {} <id>", sub);
                    }
                }
                "remove" | "rm" => {
                    if let Some(id) = toks.get(1) {
                        match task::artand::remove_task(id) {
                            Ok(()) => {
                                LAST_EXIT_CODE.store(0, Ordering::Relaxed);
                                sink.set_color(ok_green);
                                let _ = writeln!(SinkWriter(sink), "Removed scheduled task '{}'.", id);
                            }
                            Err(e) => {
                                LAST_EXIT_CODE.store(1, Ordering::Relaxed);
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "artand: {}", e);
                            }
                        }
                    } else {
                        LAST_EXIT_CODE.store(2, Ordering::Relaxed);
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: artand remove <id>");
                    }
                }
                "run" => {
                    if let Some(id) = toks.get(1) {
                        match task::artand::run_task_now(id) {
                            Ok(code) => {
                                LAST_EXIT_CODE.store(code, Ordering::Relaxed);
                                sink.set_color(if code == 0 { ok_green } else { warn_amber });
                                let _ = writeln!(SinkWriter(sink), "Executed '{}' -> exit={}", id, code);
                            }
                            Err(e) => {
                                LAST_EXIT_CODE.store(1, Ordering::Relaxed);
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "artand: {}", e);
                            }
                        }
                    } else {
                        LAST_EXIT_CODE.store(2, Ordering::Relaxed);
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: artand run <id>");
                    }
                }
                "log" => {
                    let log = task::artand::read_log();
                    if log.trim().is_empty() {
                        sink.set_color(text_primary);
                        let _ = writeln!(SinkWriter(sink), "(artand.log is empty)");
                    } else {
                        let lines: Vec<&str> = log.lines().collect();
                        let start = lines.len().saturating_sub(30);
                        sink.set_color(text_primary);
                        for l in &lines[start..] {
                            let _ = writeln!(SinkWriter(sink), "{}", l);
                        }
                    }
                    LAST_EXIT_CODE.store(0, Ordering::Relaxed);
                }
                "start" => match task::artand::start_daemon() {
                    Ok(pid) => {
                        LAST_EXIT_CODE.store(0, Ordering::Relaxed);
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "Started artand (PID={}).", pid);
                    }
                    Err(e) => {
                        LAST_EXIT_CODE.store(1, Ordering::Relaxed);
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "artand start failed: {}", e);
                    }
                },
                "stop" => match task::artand::stop_daemon() {
                    Ok(()) => {
                        LAST_EXIT_CODE.store(0, Ordering::Relaxed);
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "Stopped artand.");
                    }
                    Err(e) => {
                        LAST_EXIT_CODE.store(1, Ordering::Relaxed);
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "artand stop failed: {}", e);
                    }
                },
                "restart" => match task::artand::restart_daemon() {
                    Ok(pid) => {
                        LAST_EXIT_CODE.store(0, Ordering::Relaxed);
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "Restarted artand (PID={}).", pid);
                    }
                    Err(e) => {
                        LAST_EXIT_CODE.store(1, Ordering::Relaxed);
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "artand restart failed: {}", e);
                    }
                },
                _ => {
                    LAST_EXIT_CODE.store(2, Ordering::Relaxed);
                    sink.set_color(warn_amber);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Usage: artand <status|list|add|enable|disable|run|remove|log|start|stop|restart>"
                    );
                }
            }
        }
        "paths" => {
            let mut it = rest.split_whitespace();
            let sub = it.next().unwrap_or("");
            let arg = rest
                .strip_prefix(sub)
                .map(str::trim)
                .unwrap_or("")
                .trim_matches('"')
                .trim_matches('\'');
            match sub.to_ascii_lowercase().as_str() {
                "" | "list" | "show" => {
                    sink.set_color(dir_cyan);
                    let _ = writeln!(SinkWriter(sink), "PATHS={}", get_paths());
                    sink.set_color(text_primary);
                    for (idx, d) in path_dirs().iter().enumerate() {
                        let status = if fs::dir_exists(d) { "OK" } else { "missing" };
                        let _ = writeln!(SinkWriter(sink), "  [{}] {} ({})", idx + 1, d, status);
                    }
                    LAST_EXIT_CODE.store(0, Ordering::Relaxed);
                }
                "add" => {
                    if arg.is_empty() {
                        LAST_EXIT_CODE.store(2, Ordering::Relaxed);
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: paths add <directory>");
                    } else {
                        let norm = resolve_path(arg);
                        let mut dirs = path_dirs();
                        if !dirs.iter().any(|d| d.eq_ignore_ascii_case(&norm)) {
                            dirs.push(norm.clone());
                            set_paths(&dirs.join(";"));
                        }
                        LAST_EXIT_CODE.store(0, Ordering::Relaxed);
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "PATHS={}", get_paths());
                    }
                }
                "remove" | "rm" => {
                    if arg.is_empty() {
                        LAST_EXIT_CODE.store(2, Ordering::Relaxed);
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: paths remove <directory>");
                    } else {
                        let norm = resolve_path(arg);
                        let dirs: Vec<String> = path_dirs()
                            .into_iter()
                            .filter(|d| !d.eq_ignore_ascii_case(&norm))
                            .collect();
                        set_paths(&dirs.join(";"));
                        LAST_EXIT_CODE.store(0, Ordering::Relaxed);
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "PATHS={}", get_paths());
                    }
                }
                "set" => {
                    if arg.is_empty() {
                        LAST_EXIT_CODE.store(2, Ordering::Relaxed);
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: paths set <dir1;dir2;...>");
                    } else {
                        set_paths(arg);
                        LAST_EXIT_CODE.store(0, Ordering::Relaxed);
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "PATHS={}", get_paths());
                    }
                }
                "reset" => {
                    set_paths("");
                    LAST_EXIT_CODE.store(0, Ordering::Relaxed);
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Reset PATHS={}", get_paths());
                }
                _ => {
                    LAST_EXIT_CODE.store(2, Ordering::Relaxed);
                    sink.set_color(warn_amber);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Usage: paths [show|add <dir>|remove <dir>|set <p1;p2>|reset]"
                    );
                }
            }
        }
        "clear" => {
            sink.clear();
        }
        other => {
            if let Some((resolved, is_script)) = resolve_in_paths(other) {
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
                other
            );
            return None;
        }
    }
    None
}

/// Tokenizes space-separated shell arguments while respecting single/double quotes.
fn split_args_quoted(s: &str) -> Vec<String> {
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
fn parse_tz_spec(spec: &str) -> Option<i16> {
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

fn clear_dir_tree_recursive(dir: &str, depth: usize) -> usize {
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
