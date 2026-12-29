//! # Artan OS Interactive 2-Column & Detailed Help Catalog (`kernel/src/help.rs`)
//!
//! Provides:
//! - Crisp 2-column `\t`-aligned overview (`help`, `?`, `help <topic>`) covering
//!   Artan Script (`.artsc`) commands, Core Apps, Files & Storage, Jobs & Packages,
//!   Desktop & UI, System/Security, and Hardware/Network.
//! - Rich per-command, per-script-command, and per-core-app detailed help via
//!   `help <name>`, `? <name>`, `<name> help`, `<name> -?`, `<name> /?`, `<name> ?`,
//!   `<name> --help`, and `<name> -h`.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::framebuffer::RgbColor;
use crate::fs::{self, VfsNodeKind};
use crate::shell::{self, ShellSink};

/// Returns `true` if `rest` is an unquoted postfix help flag (`help`, `-?`, `/?`, `?`, `--help`, `-h`).
pub fn is_help_flag(rest: &str) -> bool {
    let t = rest.trim();
    t.eq_ignore_ascii_case("help")
        || t == "-?"
        || t == "/?"
        || t == "?"
        || t.eq_ignore_ascii_case("--help")
        || t.eq_ignore_ascii_case("-h")
}

/// Unified entry point for `help [arg]` and `? [arg]`.
/// Checks category topics first, then exact command / script-command / core-app details.
pub fn dispatch_help(raw_arg: &str, sink: &mut dyn ShellSink) -> i32 {
    let q = raw_arg.trim();
    if q.is_empty() {
        print_overview("", sink);
        return 0;
    }
    let low = q.to_ascii_lowercase();
    if is_topic(&low) {
        print_overview(&low, sink);
        return 0;
    }
    if print_detail(&low, sink) {
        return 0;
    }
    sink.set_color(RgbColor::new(210, 153, 34));
    sink.write_text(&format!(
        "No help topic, command, or app named '{}'.\n\
         Try: help [script|core|fs|apps|ui|sys|hw]  or  ? <command|app>\n",
        q
    ));
    1
}

fn is_topic(low: &str) -> bool {
    matches!(
        low,
        "script"
            | "artsc"
            | "lang"
            | "core"
            | "coreapp"
            | "core_app"
            | "gui"
            | "fs"
            | "files"
            | "disk"
            | "apps"
            | "app"
            | "jobs"
            | "artapp"
            | "ui"
            | "desktop"
            | "panel"
            | "sys"
            | "system"
            | "users"
            | "hw"
            | "hardware"
            | "net"
    )
}

fn write_two_col(section: &str, pairs: &[(&str, &str)], sink: &mut dyn ShellSink) {
    sink.set_color(RgbColor::new(88, 166, 255));
    sink.write_text(section);
    sink.write_text("\n");
    sink.set_color(RgbColor::new(230, 237, 243));
    for &(left, right) in pairs {
        if right.is_empty() {
            sink.write_text(&format!("  {}\n", left));
        } else {
            sink.write_text(&format!("  {}\t{}\n", left, right));
        }
    }
}

fn write_two_col_owned(section: &str, items: &[(String, String)], sink: &mut dyn ShellSink) {
    if items.is_empty() {
        return;
    }
    sink.set_color(RgbColor::new(88, 166, 255));
    sink.write_text(section);
    sink.write_text("\n");
    sink.set_color(RgbColor::new(230, 237, 243));
    let mut i = 0;
    while i < items.len() {
        let (ref ln, ref ld) = items[i];
        let left = format!("{} - {}", ln, ld);
        if i + 1 < items.len() {
            let (ref rn, ref rd) = items[i + 1];
            let right = format!("{} - {}", rn, rd);
            sink.write_text(&format!("  {}\t{}\n", left, right));
        } else {
            sink.write_text(&format!("  {}\n", left));
        }
        i += 2;
    }
}

fn truncate_summary(s: &str, max_chars: usize) -> String {
    let mut out = String::new();
    let mut count = 0usize;
    for ch in s.trim().chars() {
        if count + 1 >= max_chars {
            out.push_str("..");
            return out;
        }
        out.push(ch);
        count += 1;
    }
    out
}

fn parse_script_help_headers(src: &str) -> (String, String, String, Vec<String>) {
    let mut summary = String::new();
    let mut usage = String::new();
    let mut details = String::new();
    let mut examples: Vec<String> = Vec::new();
    for line in src.lines().take(24) {
        let t = line.trim();
        if t.is_empty() || t.starts_with("#!") {
            continue;
        }
        let Some(comment) = t.strip_prefix('#') else {
            break;
        };
        let c = comment.trim();
        if let Some(v) = c.strip_prefix("@help_summary:") {
            summary = String::from(v.trim());
        } else if let Some(v) = c.strip_prefix("@help_usage:") {
            usage = String::from(v.trim());
        } else if let Some(v) = c.strip_prefix("@help_details:") {
            details = String::from(v.trim());
        } else if let Some(v) = c.strip_prefix("@help_examples:") {
            examples = v
                .split('|')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect();
        }
    }
    (summary, usage, details, examples)
}

fn discover_path_scripts() -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = Vec::new();
    for dir in shell::path_dirs() {
        let Ok(entries) = fs::list_dir(&dir) else {
            continue;
        };
        let prefix = if dir == "/" {
            String::new()
        } else {
            String::from(dir.trim_end_matches('/'))
        };
        for ent in entries {
            if ent.kind == VfsNodeKind::Directory {
                continue;
            }
            let low = ent.name.to_ascii_lowercase();
            if !low.ends_with(".artsc") {
                continue;
            }
            let stem = &ent.name[..ent.name.len().saturating_sub(6)];
            if stem.is_empty() || found.iter().any(|(n, _)| n.eq_ignore_ascii_case(stem)) {
                continue;
            }
            let full = format!("{}/{}", prefix, ent.name);
            let mut summary = String::from("Artan Script (.artsc)");
            if let Ok(bytes) = fs::read_file(&full) {
                if let Ok(src) = core::str::from_utf8(&bytes) {
                    let (s, _, _, _) = parse_script_help_headers(src);
                    if !s.is_empty() {
                        summary = truncate_summary(&s, 30);
                    }
                }
            }
            found.push((String::from(stem), summary));
        }
    }
    found.sort_by(|a, b| a.0.to_ascii_lowercase().cmp(&b.0.to_ascii_lowercase()));
    found
}

/// Prints the 2-column command, script, and dynamically discovered app overview (all or filtered by `topic`).
pub fn print_overview(topic: &str, sink: &mut dyn ShellSink) {
    let show_all = topic.is_empty();
    let show_script = show_all || matches!(topic, "script" | "artsc" | "lang");
    let show_core = show_all || matches!(topic, "core" | "coreapp" | "core_app" | "gui");
    let show_fs = show_all || matches!(topic, "fs" | "files" | "disk");
    let show_apps = show_all || matches!(topic, "apps" | "app" | "jobs" | "artapp");
    let show_ui = show_all || matches!(topic, "ui" | "desktop" | "panel");
    let show_sys = show_all || matches!(topic, "sys" | "system" | "users");
    let show_hw = show_all || matches!(topic, "hw" | "hardware" | "net");

    if show_all {
        sink.set_color(RgbColor::new(88, 166, 255));
        sink.write_text(
            "Artan OS Shell & Script Help — topics: help <script|core|fs|apps|ui|sys|hw>\n",
        );
        sink.set_color(RgbColor::new(230, 237, 243));
        sink.write_text(
            "Details: help <cmd|app>  |  ? <cmd|app>  |  <cmd> help  |  <cmd> -?  |  <cmd> /?  |  <cmd> ?\n",
        );
    }

    if show_script {
        write_two_col(
            "[Artan Script (.artsc)]",
            &[
                ("set / let <k>=<v> - Assign variable", "unset <k> - Remove variable"),
                ("vars - List session & built-in vars", "echo / print <msg> - Print expanded"),
                ("if / elif / else / end - Branching", "for <v> in <list|a..b> - For loop"),
                ("while <cond> ... end - While loop", "break / continue - Loop control"),
                ("fn <name> ... end - Define function", "return / exit [n] - Exit status"),
                ("source / . <file> - Run in session", "read_file / write_file - File I/O"),
                ("sleep <ms> - Delay execution", "notify <t>|<m> - Desktop toast"),
                ("$((expr)) - Integer arithmetic", "$(cmd) - Command substitution"),
                ("&& / || / ; - Command chaining", "artsc <file> [args] - Run .artsc"),
            ],
            sink,
        );
    }

    if show_core {
        let mut app_items: Vec<(String, String)> = crate::task::artapp::installed_apps()
            .into_iter()
            .map(|app| {
                let cmd_name = if !app.manifest.entry.is_empty() {
                    app.manifest.entry.clone()
                } else {
                    String::from(app.manifest.id.rsplit('.').next().unwrap_or(&app.manifest.id))
                };
                let raw_desc = if !app.manifest.help_summary.is_empty() {
                    app.manifest.help_summary.as_str()
                } else {
                    app.manifest.description.as_str()
                };
                (cmd_name, truncate_summary(raw_desc, 28))
            })
            .collect();
        app_items.sort_by(|a, b| a.0.to_ascii_lowercase().cmp(&b.0.to_ascii_lowercase()));
        app_items.dedup_by(|a, b| a.0.eq_ignore_ascii_case(&b.0));
        write_two_col_owned("[Apps ($PATHS)]", &app_items, sink);
    }

    if show_fs {
        write_two_col(
            "[Files & Storage]",
            &[
                ("ls [path] - List directory", "cd [path] - Change directory"),
                ("pwd - Print working directory", "cat <path> - Print text file"),
                ("write <path> <txt> - Write file", "mkdir <path> - Create directory"),
                ("rm <path> - Remove file or dir", "stat <path> - File metadata"),
                ("mount / unmount - Manage volumes", "mkfs afs - Format AFS image"),
                ("chmod / chown - POSIX permissions", "ln -s - Symbolic link"),
                ("sync - Flush disk caches", "disk - Storage overview"),
                ("fsck - Audit/repair filesystem", "eject <vol> - Safe USB eject"),
            ],
            sink,
        );
    }

    if show_apps {
        write_two_col(
            "[Paths, Jobs & Packages]",
            &[
                ("paths [add|rm|set] - Search $PATHS", "open <app> - Launch app/file"),
                ("run <path> - Run .artapp/ELF64", "bg <cmd> / <cmd> & - Background"),
                ("jobs - List background jobs", "joblog <id> - Show job output"),
                ("jobkill <id> - Cancel job", "artand - Scheduled task daemon"),
                ("artapp - Package manager", "autostart - Session startup apps"),
                ("wm - Open desktop windows", "tasks - Running tasks & PIDs"),
                ("kill <pid> - Terminate task", "crashes - Saved crash reports"),
            ],
            sink,
        );
        let script_items = discover_path_scripts();
        write_two_col_owned("[Scripts ($PATHS)]", &script_items, sink);
    }

    if show_ui {
        write_two_col(
            "[Desktop & UI]",
            &[
                ("theme [dark|light] - Color theme", "panel <top|bottom|both> - Layout"),
                ("fx [blur|alpha] - Glass effects", "anim [on|off] - UI animations"),
                ("ws [1..4] - Virtual workspaces", "snap <zone> - Snap window"),
                ("clip - System clipboard", "screenshot / capture - PNG shot"),
                ("record - Screen video (.avi)", "font - Switch TrueType font"),
                ("start / calendar / quick - Popups", "perf - Compositor FPS stats"),
            ],
            sink,
        );
    }

    if show_sys {
        write_two_col(
            "[System, Time & Security]",
            &[
                ("date / tz / datefmt - Clock", "kbd [trq|trf|us] - Keyboard"),
                ("lang - .artloc languages", "ver / uname - OS version"),
                ("whoami / users - User accounts", "su / sudo - Elevate privileges"),
                ("useradd / userdel / passwd - Users", "vault - Encrypted AFS vault"),
                ("perm - Runtime permissions", "secinfo / caps - Security info"),
                ("session / lock / logout - Session", "recovery / backup - Recovery & Reset"),
                ("os-detector / os -find - Scan OSes", "mem / uptime / clear - Diagnostics"),
                ("dmesg / klog - Kernel log buffer", "selftest - Kernel self-tests"),
                ("reboot / shutdown - Power", ""),
            ],
            sink,
        );
    }

    if show_hw {
        write_two_col(
            "[Hardware & Network]",
            &[
                ("net / dhcp / ping - IPv4/IPv6", "dns / ntp - DNS & SNTP sync"),
                ("curl <url> - HTTP & TLS 1.3", "crypto - Hash & Ed25519 tools"),
                ("audio - Volume & HDA mixer", "bt - Bluetooth controller"),
                ("battery / power / thermal - ACPI", "display - Brightness & modes"),
                ("cpuinfo / gpu / storage - Inventory", "usb / lspci - PCI & USB bus"),
                ("drv - .artdrv driver manager", "service - System services"),
                ("location / gps - GNSS location", "acpi - ACPI AML evaluator"),
            ],
            sink,
        );
    }
}

struct HelpEntry {
    name: &'static str,
    category: &'static str,
    summary: &'static str,
    usage: &'static str,
    details: &'static str,
    examples: &'static [&'static str],
}

fn emit_entry(e: &HelpEntry, sink: &mut dyn ShellSink) {
    sink.set_color(RgbColor::new(88, 166, 255));
    sink.write_text(&format!("[HELP: {}] ({})\n", e.name, e.category));
    sink.set_color(RgbColor::new(230, 237, 243));
    sink.write_text(&format!("  Summary  : {}\n", e.summary));
    sink.write_text(&format!("  Usage    : {}\n", e.usage));
    if !e.details.is_empty() {
        sink.write_text(&format!("  Details  : {}\n", e.details));
    }
    if !e.examples.is_empty() {
        sink.set_color(RgbColor::new(63, 185, 80));
        sink.write_text("  Examples :\n");
        sink.set_color(RgbColor::new(230, 237, 243));
        for ex in e.examples {
            sink.write_text(&format!("    {}\n", ex));
        }
    }
}

fn emit_dynamic_entry(
    name: &str,
    category: &str,
    summary: &str,
    usage: &str,
    details: &str,
    examples: &[String],
    sink: &mut dyn ShellSink,
) {
    sink.set_color(RgbColor::new(88, 166, 255));
    sink.write_text(&format!("[HELP: {}] ({})\n", name, category));
    sink.set_color(RgbColor::new(230, 237, 243));
    sink.write_text(&format!("  Summary  : {}\n", summary));
    sink.write_text(&format!("  Usage    : {}\n", usage));
    if !details.is_empty() {
        sink.write_text(&format!("  Details  : {}\n", details));
    }
    if !examples.is_empty() {
        sink.set_color(RgbColor::new(63, 185, 80));
        sink.write_text("  Examples :\n");
        sink.set_color(RgbColor::new(230, 237, 243));
        for ex in examples {
            sink.write_text(&format!("    {}\n", ex));
        }
    }
}

fn emit_installed_app_help(query: &str, sink: &mut dyn ShellSink) -> bool {
    let apps = crate::task::artapp::installed_apps();
    for app in &apps {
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
        if app.manifest.entry.eq_ignore_ascii_case(query)
            || short_id.eq_ignore_ascii_case(query)
            || app.manifest.id.eq_ignore_ascii_case(query)
            || (!stem.is_empty() && stem.eq_ignore_ascii_case(query))
        {
            let cmd = if !app.manifest.entry.is_empty() {
                app.manifest.entry.as_str()
            } else {
                short_id
            };
            let cat = format!("App — {}", app.manifest.category);
            let summary = if !app.manifest.help_summary.is_empty() {
                app.manifest.help_summary.as_str()
            } else {
                app.manifest.description.as_str()
            };
            let default_usage = format!("{}  |  open {}", cmd, cmd);
            let usage = if !app.manifest.help_usage.is_empty() {
                app.manifest.help_usage.as_str()
            } else {
                default_usage.as_str()
            };
            let details = if !app.manifest.help_details.is_empty() {
                format!(
                    "App ID: {} | Package: {} | {}",
                    app.manifest.id, app.path, app.manifest.help_details
                )
            } else {
                format!(
                    "App ID: {} | Package: {} | Version: {}",
                    app.manifest.id, app.path, app.manifest.version
                )
            };
            let examples: Vec<String> = if !app.manifest.help_examples.is_empty() {
                app.manifest.help_examples.clone()
            } else {
                alloc::vec![String::from(cmd), format!("open {}", cmd)]
            };
            emit_dynamic_entry(cmd, &cat, summary, usage, &details, &examples, sink);
            return true;
        }
    }
    false
}

fn emit_script_help(query: &str, sink: &mut dyn ShellSink) -> bool {
    let Some(path) = crate::script::resolve_script_path(query) else {
        return false;
    };
    let Ok(bytes) = fs::read_file(&path) else {
        return false;
    };
    let Ok(src) = core::str::from_utf8(&bytes) else {
        return false;
    };
    let (mut summary, mut usage, mut details, mut examples) = parse_script_help_headers(src);
    let stem = path
        .rsplit('/')
        .next()
        .unwrap_or(query)
        .strip_suffix(".artsc")
        .or_else(|| path.rsplit('/').next().unwrap_or(query).strip_suffix(".ARTSC"))
        .unwrap_or(query);
    if summary.is_empty() {
        summary = format!("Artan Script ({})", path);
    }
    if usage.is_empty() {
        usage = format!("{} [args...]  |  artsc {}", stem, path);
    }
    if details.is_empty() {
        details = format!("Script Path: {} (resolved via $PATHS).", path);
    } else {
        details = format!("Script Path: {} | {}", path, details);
    }
    if examples.is_empty() {
        examples.push(String::from(stem));
    }
    emit_dynamic_entry(stem, "Artan Script", &summary, &usage, &details, &examples, sink);
    true
}

/// Prints detailed help for a script command, dynamically installed app, `.artsc` script, or shell command.
pub fn print_detail(raw_query: &str, sink: &mut dyn ShellSink) -> bool {
    let q = raw_query.trim().to_ascii_lowercase();
    let canonical = match q.as_str() {
        // Aliases
        "let" => "set",
        "elif" | "else" | "end" => "if",
        "break" | "continue" => "for",
        "return" | "exit" => "fn",
        "print" => "echo",
        "." => "source",
        "calc" => "calculator",
        "files" | "fm" => "filemanager",
        "ps" => "tasks",
        "cron" => "artand",
        "gps" => "location",
        "ring3fault" => "crashtest",
        "uname" => "ver",
        "screenshot" => "capture",
        "tz" | "datefmt" => "date",
        "unmount" => "mount",
        "chown" => "chmod",
        "userdel" | "passwd" | "useradd" => "users",
        "su" | "sudo" => "whoami",
        "lock" | "logout" | "switchuser" => "session",
        "power" | "thermal" => "battery",
        "dhcp" | "ping" | "ping6" => "net",
        "dns" | "ntp" => "net",
        "gpu" | "storage" | "usb" | "lspci" => "cpuinfo",
        "klog" => "dmesg",
        "os" | "os-detect" | "osprober" => "os-detector",
        "$paths" | "path" => "paths",
        "?" => "help",
        other => other,
    };

    if let Some(entry) = lookup_entry(canonical) {
        emit_entry(entry, sink);
        return true;
    }
    if emit_installed_app_help(canonical, sink) {
        return true;
    }
    if emit_script_help(canonical, sink) {
        return true;
    }
    false
}

fn lookup_entry(name: &str) -> Option<&'static HelpEntry> {
    HELP_ENTRIES.iter().find(|e| e.name == name)
}

static HELP_ENTRIES: &[HelpEntry] = &[
    // =========================================================================
    // 1. Artan Script (.artsc) Commands & Constructs
    // =========================================================================
    HelpEntry {
        name: "set",
        category: "Script Command",
        summary: "Assigns a variable in the active Terminal session or .artsc script (alias: let).",
        usage: "set <name> = <value>  |  let <name> = <expr>",
        details: "Supports \"$var\", \"${var}\", pure-integer $((expr)), $(cmd) substitution, and 'literal' quotes. Running 'set' alone lists variables.",
        examples: &[
            "set user = \"Artan\"",
            "let sum = $((10 + 5 * 2))",
            "set files = $(ls /System/Scripts)",
        ],
    },
    HelpEntry {
        name: "unset",
        category: "Script Command",
        summary: "Removes a user-defined variable from the active script or Terminal session.",
        usage: "unset <name>",
        details: "Built-in read-only variables ($USER, $CWD, $DATE, $?) are unaffected.",
        examples: &["unset user", "unset sum"],
    },
    HelpEntry {
        name: "vars",
        category: "Script Command",
        summary: "Lists all session variables, interactive functions, and runtime built-in variables.",
        usage: "vars",
        details: "Displays user variables alongside $?, $CWD, $USER, $HOME, $OS_VERSION, $DATE, $TIME, $THEME, and $UPTIME_MS.",
        examples: &["vars", "set a = 42 && vars"],
    },
    HelpEntry {
        name: "echo",
        category: "Script Command",
        summary: "Prints expanded text to the console (alias: print omits trailing newline).",
        usage: "echo [text...]  |  print [text...]",
        details: "Expands $var, ${var}, $((arith)), and $(cmd) unless wrapped in single quotes '...'.",
        examples: &[
            "echo \"Hello $USER ($OS_VERSION)\"",
            "echo \"2 + 3 * 4 = $((2 + 3 * 4))\"",
            "echo 'Literal $USER'",
        ],
    },
    HelpEntry {
        name: "if",
        category: "Script Command",
        summary: "Conditional branching block (if / elif / else / end).",
        usage: "if <cond> ... [elif <cond> ...] [else ...] end",
        details: "Conditions: exists/isdir/isfile <path>, empty/nonempty <v>, <a> contains/eq/ne <b>, integer == != < <= > >=, not <cond>, ok <cmd>. In Terminal, typing 'if ...' opens multi-line '... ' prompt until 'end'.",
        examples: &[
            "if exists /System/Scripts/hello.artsc",
            "  echo \"Found!\"",
            "end",
        ],
    },
    HelpEntry {
        name: "for",
        category: "Script Command",
        summary: "Iterates over space-separated items or integer ranges (supports break & continue).",
        usage: "for <var> in <item1 item2 ... | start..end | start..=end> ... end",
        details: "Ranges use pure checked integers (max 1,000 iterations per range, 10,000 steps per script).",
        examples: &[
            "for i in 1..=5",
            "  echo \"Item $i\"",
            "end",
        ],
    },
    HelpEntry {
        name: "while",
        category: "Script Command",
        summary: "Repeats a block while a condition evaluates to true (supports break & continue).",
        usage: "while <cond> ... end",
        details: "Protected by MAX_STEPS = 10,000 so runaway loops cannot freeze the kernel.",
        examples: &[
            "set n = 0",
            "while $n < 3",
            "  set n = $((n + 1))",
            "end",
        ],
    },
    HelpEntry {
        name: "fn",
        category: "Script Command",
        summary: "Defines a reusable script or interactive session function (with return & exit).",
        usage: "fn <name> ... [return [code]] ... end",
        details: "Receives arguments in $1..$9, $#, $@. Functions defined in Terminal persist for the session and appear in 'vars'.",
        examples: &[
            "fn greet",
            "  echo \"Hi $1!\"",
            "  return 0",
            "end",
            "greet Artan",
        ],
    },
    HelpEntry {
        name: "source",
        category: "Script Command",
        summary: "Executes a .artsc script in the current Terminal session scope (alias: .).",
        usage: "source <script.artsc | name> [args...]  |  . <script.artsc>",
        details: "Unlike 'artsc', variables and functions defined inside the sourced file persist in the calling session.",
        examples: &["source /System/Scripts/hello.artsc", ". my_env.artsc"],
    },
    HelpEntry {
        name: "read_file",
        category: "Script Command",
        summary: "Reads a UTF-8 VFS file directly into a script or session variable.",
        usage: "read_file <path> into <var>",
        details: "Sets $? = 0 on success or 1 if the file cannot be read.",
        examples: &["read_file /Boot/boot.cfg into cfg && echo $cfg"],
    },
    HelpEntry {
        name: "write_file",
        category: "Script Command",
        summary: "Writes expanded text to a VFS file and flushes storage.",
        usage: "write_file <path> <text...>",
        details: "Sets $? = 0 on success or 1 on permission/storage failure.",
        examples: &["write_file /Data/Temp/note.txt \"Saved at $TIME\""],
    },
    HelpEntry {
        name: "sleep",
        category: "Script Command",
        summary: "Pauses script execution for a specified number of milliseconds.",
        usage: "sleep <ms>",
        details: "Clamped to 0..=5000 ms for interactive safety.",
        examples: &["sleep 500 && echo \"Done\""],
    },
    HelpEntry {
        name: "notify",
        category: "Script Command",
        summary: "Sends a desktop toast notification or manages Do-Not-Disturb.",
        usage: "notify <title> | <message>  |  notify [dnd|clear|toggle]",
        details: "Displays a live frosted-glass toast card in Artan Shell.",
        examples: &["notify \"Backup\" | \"Completed at $TIME\""],
    },
    HelpEntry {
        name: "artsc",
        category: "Script Command",
        summary: "Executes a standalone .artsc Artan Script file in an isolated scope.",
        usage: "artsc <script.artsc | name> [args...]",
        details: "Searches explicit path and all directories listed in $PATHS in order. Double-clicking .artsc in Files/Desktop runs it in Terminal.",
        examples: &[
            "artsc /System/Scripts/hello.artsc Onur",
            "artsc sysinfo",
            "artsc /System/Scripts/hello.artsc &",
        ],
    },
    HelpEntry {
        name: "paths",
        category: "Shell Command",
        summary: "Displays or modifies the global semicolon-separated $PATHS search list.",
        usage: "paths [show | add <dir> | remove <dir> | set <dir1;dir2;...> | reset]",
        details: "Apps (.artapp/.elf) and scripts (.artsc) located in $PATHS execute directly by short name. Also readable/writable as $PATHS (e.g. set PATHS = \"$PATHS;/MyApps\").",
        examples: &[
            "paths",
            "echo $PATHS",
            "paths add /Artan/Users/artan/Apps",
            "paths reset",
        ],
    },
    HelpEntry {
        name: "bg",
        category: "Script Command",
        summary: "Runs a shell command or .artsc script asynchronously in the background.",
        usage: "bg <command>  |  <command> &",
        details: "Dispatches onto the preemptible artan_bg_worker kernel thread (max 32 tracked jobs) and notifies Terminal upon completion.",
        examples: &["bg sysinfo", "artsc /System/Scripts/hello.artsc &"],
    },
    HelpEntry {
        name: "jobs",
        category: "Script Command",
        summary: "Lists active, queued, and completed background jobs with exit codes.",
        usage: "jobs",
        details: "Use 'joblog <id>' to inspect buffered stdout and 'jobkill <id>' to cancel.",
        examples: &["jobs"],
    },
    HelpEntry {
        name: "joblog",
        category: "Script Command",
        summary: "Displays captured standard output of a background job.",
        usage: "joblog <job_id>",
        details: "Stores up to 8 KiB of stdout per job.",
        examples: &["joblog 1"],
    },
    HelpEntry {
        name: "jobkill",
        category: "Script Command",
        summary: "Cancels a queued or running background job.",
        usage: "jobkill <job_id>",
        details: "Marks the job Cancelled so it does not emit a completion banner.",
        examples: &["jobkill 1"],
    },
    HelpEntry {
        name: "artand",
        category: "Script Command",
        summary: "Controls the protected scheduled task & cron daemon (artan.svc.artand).",
        usage: "artand <status|list|add|enable|disable|run|remove|log|start|stop|restart>",
        details: "Config: /Data/System/artand.cfg | Log: /Data/Logs/System/artand.log | Schedules: @boot, @every <N>s|m|h, or 5-field RTC cron. Also manageable in System Monitor -> Services.",
        examples: &[
            "artand list",
            "artand add check \"@every 10m\" /System/Scripts/sysinfo.artsc",
            "artand run temp_cleanup",
        ],
    },
    // =========================================================================
    // 2. Built-in Shell Commands (Apps & .artsc scripts resolve dynamically!)
    // =========================================================================
    HelpEntry {
        name: "help",
        category: "Shell Command",
        summary: "Displays 2-column command overview or detailed help for any command/app.",
        usage: "help [topic|cmd|app]  |  ? [topic|cmd|app]  |  <cmd> help|-?|/?|?",
        details: "Topics: script, core, fs, apps, ui, sys, hw.",
        examples: &["help", "help script", "? notepad", "artand -?", "ls /?"],
    },
    HelpEntry {
        name: "ls",
        category: "Shell Command",
        summary: "Lists files and directories in a VFS path.",
        usage: "ls [path]",
        details: "Supports pipes & redirection (e.g. ls /System/Scripts | grep .artsc).",
        examples: &["ls", "ls /System/Scripts", "ls /System/Apps | wc"],
    },
    HelpEntry {
        name: "cd",
        category: "Shell Command",
        summary: "Changes the shell's active working directory ($CWD).",
        usage: "cd [path]",
        details: "Supports relative paths, '.', '..', and '/' root.",
        examples: &["cd /System/Scripts", "cd .."],
    },
    HelpEntry {
        name: "pwd",
        category: "Shell Command",
        summary: "Prints the current working directory.",
        usage: "pwd",
        details: "Mirrored in script variable $CWD.",
        examples: &["pwd"],
    },
    HelpEntry {
        name: "cat",
        category: "Shell Command",
        summary: "Prints the contents of a UTF-8 file to stdout.",
        usage: "cat <path>",
        details: "Combine with pipes: grep, head, tail, wc, sort, uniq.",
        examples: &["cat /System/Scripts/hello.artsc", "cat /Data/System/artand.cfg | head 10"],
    },
    HelpEntry {
        name: "write",
        category: "Shell Command",
        summary: "Writes plain text directly to a VFS file.",
        usage: "write <path> <text...>",
        details: "Flushes storage immediately via fs::sync().",
        examples: &["write /Data/Temp/test.txt Hello Artan"],
    },
    HelpEntry {
        name: "mkdir",
        category: "Shell Command",
        summary: "Creates a new directory on AFS or mounted writable volumes.",
        usage: "mkdir <path>",
        details: "Supports relative and absolute VFS paths.",
        examples: &["mkdir /Data/Temp/work"],
    },
    HelpEntry {
        name: "rm",
        category: "Shell Command",
        summary: "Removes a file or directory from VFS.",
        usage: "rm <path>",
        details: "Protected system paths require elevation.",
        examples: &["rm /Data/Temp/test.txt"],
    },
    HelpEntry {
        name: "stat",
        category: "Shell Command",
        summary: "Displays filesystem type, inode, size, POSIX mode, owner & symlink target.",
        usage: "stat <path>",
        details: "Works across AFS, FAT16/32, ext4, and NTFS volumes.",
        examples: &["stat /System/Scripts/sysinfo.artsc"],
    },
    HelpEntry {
        name: "mount",
        category: "Shell Command",
        summary: "Lists mounted volumes or mounts/unmounts AFS, FAT32, NTFS, ext4 images.",
        usage: "mount [list | <img_path> <mountpoint>]  |  unmount <mountpoint>",
        details: "USB Mass Storage devices auto-mount under /Volumes/<label>.",
        examples: &["mount list", "unmount /Volumes/USB0"],
    },
    HelpEntry {
        name: "mkfs",
        category: "Shell Command",
        summary: "Formats a new journaled native Artan File System (AFS) disk image.",
        usage: "mkfs afs <img_path> [size_kib] [label]",
        details: "Creates WAL journal, superblock, bitmap & root inode.",
        examples: &["mkfs afs /Data/Temp/vol.img 1024 MYVOL"],
    },
    HelpEntry {
        name: "chmod",
        category: "Shell Command",
        summary: "Changes POSIX permissions (chmod) or owner (chown) on AFS/ext4 paths.",
        usage: "chmod <octal> <path>  |  chown <user> <path>",
        details: "Standard 3-digit octal mode (e.g. 644, 755).",
        examples: &["chmod 755 /System/Scripts/hello.artsc"],
    },
    HelpEntry {
        name: "ln",
        category: "Shell Command",
        summary: "Creates a symbolic link on AFS or ext4 volumes.",
        usage: "ln -s <target> <link_path>",
        details: "Resolved transparently by VFS stat/read/open.",
        examples: &["ln -s /System/Scripts/hello.artsc /Data/Temp/hi.artsc"],
    },
    HelpEntry {
        name: "sync",
        category: "Shell Command",
        summary: "Flushes dirty filesystem caches and AFS journals to disk.",
        usage: "sync",
        details: "Ensures persistent AHCI/NVMe writes are committed.",
        examples: &["sync"],
    },
    HelpEntry {
        name: "disk",
        category: "Shell Command",
        summary: "Displays storage controller and root AFS volume statistics.",
        usage: "disk",
        details: "Shows capacity, free space, block driver, and mount status.",
        examples: &["disk"],
    },
    HelpEntry {
        name: "fsck",
        category: "Shell Command",
        summary: "Audits and optionally repairs AFS or FAT16/32 filesystems.",
        usage: "fsck [repair | afs <mountpoint|img>]",
        details: "Verifies superblock, journal replay, inodes, and extent allocation.",
        examples: &["fsck", "fsck repair"],
    },
    HelpEntry {
        name: "eject",
        category: "Shell Command",
        summary: "Safely syncs and unmounts a hot-plug USB Mass Storage volume.",
        usage: "eject <mountpoint_or_label>",
        details: "Flushes SCSI SYNCHRONIZE CACHE(10) before detaching.",
        examples: &["eject /Volumes/USB0"],
    },
    HelpEntry {
        name: "open",
        category: "Shell Command",
        summary: "Launches a registered system GUI application by short name.",
        usage: "open <app_name>",
        details: "Examples: terminal, filemanager, settings, monitor, notepad, calculator, photos, video, media, camera, clock, archive, devices, uikit.",
        examples: &["open settings", "open notepad"],
    },
    HelpEntry {
        name: "run",
        category: "Shell Command",
        summary: "Executes a Ring 3 .artapp package or ELF64 binary with optional arguments.",
        usage: "run <path_or_name> [args...]",
        details: "Searches explicit path, /Artan/Apps, and /System/Apps.",
        examples: &["run /System/Apps/notepad.artapp /System/Scripts/hello.artsc"],
    },
    HelpEntry {
        name: "artapp",
        category: "Shell Command",
        summary: "Manages installed .artapp application packages.",
        usage: "artapp <list | info <id> | install <path> | scan>",
        details: "Validates CRC32 container checksums, manifest fields & capabilities.",
        examples: &["artapp list", "artapp info artan.terminal"],
    },
    HelpEntry {
        name: "autostart",
        category: "Shell Command",
        summary: "Manages session startup applications in /Data/System/autostart.cfg.",
        usage: "autostart [list | enable <app> | disable <app> | add <path> | remove <app> | run]",
        details: "Also configurable from System Monitor -> Startup.",
        examples: &["autostart list", "autostart enable terminal"],
    },
    HelpEntry {
        name: "wm",
        category: "Shell Command",
        summary: "Lists all currently open desktop windows, handles, and focus state.",
        usage: "wm",
        details: "Shows window ID, title, geometry, workspace, and owning PID.",
        examples: &["wm"],
    },
    HelpEntry {
        name: "tasks",
        category: "Shell Command",
        summary: "Lists all active Ring 0 threads and Ring 3 processes (alias: ps).",
        usage: "tasks  |  ps",
        details: "Shows PID, Ring, CPU ticks, memory KiB, service flag, and task name.",
        examples: &["tasks", "tasks | grep artand"],
    },
    HelpEntry {
        name: "kill",
        category: "Shell Command",
        summary: "Terminates a non-protected Ring 3 process by PID.",
        usage: "kill <pid>",
        details: "Protected [SVC] drivers, shells, and artand reject direct kill; use 'service stop' or System Monitor -> Services.",
        examples: &["kill 18"],
    },
    HelpEntry {
        name: "crashes",
        category: "Shell Command",
        summary: "Lists saved application crash dumps under /Data/Logs/System/.",
        usage: "crashes",
        details: "Inspect individual crash logs with 'cat /Data/Logs/System/<file>'.",
        examples: &["crashes"],
    },
    HelpEntry {
        name: "theme",
        category: "Shell Command",
        summary: "Switches the system light/dark color theme live across all windows.",
        usage: "theme [dark | light | toggle]",
        details: "Persists to /System/ui/Themes/artan-ui.cfg and broadcasts onThemeChanged.",
        examples: &["theme toggle", "theme dark"],
    },
    HelpEntry {
        name: "panel",
        category: "Shell Command",
        summary: "Configures Artan Shell top/bottom panels, floating style & dock behavior.",
        usage: "panel <top|bottom|both | float on|off | dock icon|title | dockwidth full|content | dockalign left|center|right>",
        details: "Applies live to artan.shell and persists across reboots.",
        examples: &["panel both", "panel float on", "panel dock title"],
    },
    HelpEntry {
        name: "fx",
        category: "Shell Command",
        summary: "Adjusts frosted-glass blur radius and window translucency.",
        usage: "fx [blur <0..12> | alpha <120..255> | reset]",
        details: "Affects Ring 0 compositor and Ring 3 translucent windows & context menus.",
        examples: &["fx blur 6", "fx reset"],
    },
    HelpEntry {
        name: "anim",
        category: "Shell Command",
        summary: "Controls Artan UI integer animation engine speed or on/off state.",
        usage: "anim [on | off | slow | fast]",
        details: "Affects window transitions, popups, tooltips, and OSD.",
        examples: &["anim fast", "anim off"],
    },
    HelpEntry {
        name: "perf",
        category: "Shell Command",
        summary: "Shows compositor frame-rate, dirty-rect efficiency & timing telemetry.",
        usage: "perf [dirty <on|off>]",
        details: "Useful for benchmarking display throughput in QEMU or bare metal.",
        examples: &["perf"],
    },
    HelpEntry {
        name: "ws",
        category: "Shell Command",
        summary: "Switches virtual workspaces (1..4) or moves the focused window.",
        usage: "ws [<1..4> | move <1..4>]",
        details: "Synced live with the Panel workspace capsule.",
        examples: &["ws 2", "ws move 1"],
    },
    HelpEntry {
        name: "snap",
        category: "Shell Command",
        summary: "Snaps the focused window to a screen zone or pins it on top.",
        usage: "snap <left | right | tl | tr | bl | br | max | center | pin>",
        details: "Matches the interactive CSD SnapFlyout tiles.",
        examples: &["snap left", "snap max"],
    },
    HelpEntry {
        name: "clip",
        category: "Shell Command",
        summary: "Inspects, sets, or clears the system clipboard.",
        usage: "clip [set <text...> | clear]",
        details: "Shared seamlessly across Ring 0 and all Ring 3 apps.",
        examples: &["clip", "clip set Hello World"],
    },
    HelpEntry {
        name: "record",
        category: "Shell Command",
        summary: "Starts or stops background MJPEG AVI screen video recording.",
        usage: "record [start [full|region] [fps] | stop]",
        details: "Saves recordings into ~/Videos/.",
        examples: &["record start full 15", "record stop"],
    },
    HelpEntry {
        name: "font",
        category: "Shell Command",
        summary: "Lists or switches active system TrueType fonts (/System/Fonts/*.ttf).",
        usage: "font [list | next | prev | set <name>]",
        details: "Broadcasts onFontChanged live to all open applications.",
        examples: &["font list", "font next"],
    },
    HelpEntry {
        name: "start",
        category: "Shell Command",
        summary: "Toggles desktop shell overlays (start menu, calendar, quick settings).",
        usage: "start  |  calendar  |  quick",
        details: "Dispatches overlay toggle commands to artan.shell.",
        examples: &["start", "quick"],
    },
    HelpEntry {
        name: "date",
        category: "Shell Command",
        summary: "Shows local RTC date/time or configures timezone & date format.",
        usage: "date  |  tz <+H|-H|+H:MM>  |  datefmt <dmy|ymd|mdy>",
        details: "Synced immediately with the Panel clock.",
        examples: &["date", "tz +3", "datefmt ymd"],
    },
    HelpEntry {
        name: "kbd",
        category: "Shell Command",
        summary: "Switches active PS/2 & USB HID keyboard layout.",
        usage: "kbd [trq | trf | us]",
        details: "Supports Turkish Q, Turkish F, and US English layouts.",
        examples: &["kbd trq", "kbd us"],
    },
    HelpEntry {
        name: "lang",
        category: "Shell Command",
        summary: "Manages system .artloc localization catalogs (/System/Languages).",
        usage: "lang [list | next | set <code> | tr <key>]",
        details: "100% EN/TR key parity across kernel UI and all applications.",
        examples: &["lang list", "lang set tr-TR", "lang tr common.edit"],
    },
    HelpEntry {
        name: "ver",
        category: "Shell Command",
        summary: "Displays Artan OS version, kernel build & architecture (alias: uname).",
        usage: "ver  |  uname",
        details: "Also available in scripts as $OS_VERSION.",
        examples: &["ver"],
    },
    HelpEntry {
        name: "whoami",
        category: "Shell Command",
        summary: "Prints active user identity, or elevates via su / sudo.",
        usage: "whoami  |  su [user]  |  sudo <cmd>",
        details: "Authenticated via salted PBKDF2-HMAC-SHA256 user hashes.",
        examples: &["whoami", "sudo fsck"],
    },
    HelpEntry {
        name: "users",
        category: "Shell Command",
        summary: "Lists or manages local user accounts (useradd, userdel, passwd).",
        usage: "users  |  useradd <name> <pass> [admin]  |  userdel <name>  |  passwd <user>",
        details: "Passwords are redacted automatically from serial logs.",
        examples: &["users"],
    },
    HelpEntry {
        name: "vault",
        category: "Shell Command",
        summary: "Manages the ChaCha20-Poly1305 encrypted AFS Home Vault (/Artan/Users/<u >/Vault).",
        usage: "vault <status | init | unlock | lock | passwd | rekey>",
        details: "Auto-zeroizes session key on screen lock or sign-out.",
        examples: &["vault status"],
    },
    HelpEntry {
        name: "perm",
        category: "Shell Command",
        summary: "Inspects or manages per-app runtime permission grants (/Data/System/permissions.cfg).",
        usage: "perm [list | grant <app> <cap> | deny <app> <cap> | reset <app>]",
        details: "Backed by interactive Layer 5 runtime permission prompts.",
        examples: &["perm list"],
    },
    HelpEntry {
        name: "secinfo",
        category: "Shell Command",
        summary: "Displays ASLR, W^X, SMEP/SMAP, guard pages & task capability masks.",
        usage: "secinfo  |  caps [pid]",
        details: "Audits hardware memory isolation across Ring 0 and Ring 3.",
        examples: &["secinfo", "caps 13"],
    },
    HelpEntry {
        name: "session",
        category: "Shell Command",
        summary: "Controls desktop session lock, sign-out, user switching & boot login.",
        usage: "session [status | lock | logout | switch | bootlogin <on|off>]",
        details: "Aliases: lock, logout, switchuser.",
        examples: &["session status", "lock"],
    },
    HelpEntry {
        name: "recovery",
        category: "Shell Command",
        summary: "Manages Safe Mode, Recovery Mode, system repair & offline boot verification.",
        usage: "recovery [status | enter | verify | repair | safe-once | boot-once | normal]",
        details: "Also accessible via F8 (Safe Mode) / F9 (Recovery) during boot splash.",
        examples: &["recovery status", "recovery repair"],
    },
    HelpEntry {
        name: "backup",
        category: "Shell Command",
        summary: "Manages hidden ARTAN_RECOVERY restore points, system repair & factory reset.",
        usage: "backup <status [--raw] | list [--raw] | create [system|full] [name] | delete <id> | restore <id> [--reboot|--now] | factory-reset [soft|full] [--reboot|--now] | repair | cancel>",
        details: "Operates on the kernel-internal hidden ARTAN_RECOVERY AFS partition (invisible to /Volumes & File Manager). Heavy restore/reset operations run offline on reboot in Ring 0.",
        examples: &[
            "backup status",
            "backup create system BeforeUpdate",
            "backup list",
            "backup restore snap_20261230_001500 --reboot",
            "backup factory-reset soft --reboot",
        ],
    },
    HelpEntry {
        name: "update",
        category: "Shell Command",
        summary: "Checks, downloads, verifies (Ed25519), and installs signed .artupd OTA system updates.",
        usage: "update <status [--raw] | check [--raw] | download | stage <path> | install [--reboot|--now] | cancel | config [url|channel|auto-backup|auto-check] | history [--raw]>",
        details: "Fetches signed manifests from Cloud Run/HTTPS servers, streams .artupd packages directly to disk, creates an automatic pre-update ARTAN_RECOVERY snapshot, and installs offline on reboot with rollback protection.",
        examples: &[
            "update status",
            "update check",
            "update download",
            "update install --reboot",
            "update config url https://updates.artanos.org",
            "update history",
        ],
    },
    HelpEntry {
        name: "store",
        category: "Shell Command",
        summary: "Artan OS Application Store & Developer Portal client (install, publish, developer pages).",
        usage: "store <status | config url <url> | list | search <q> | info <id> | install <id> | uninstall <id> | devs | dev-page <handle> | dev <register|login|logout|me|profile|apps|publish|unpublish>>",
        details: "Connects to Artan Cloud (Cloud Run / HTTPS), verifies SHA-256 & Ed25519 signatures on .artapp downloads, installs to /Artan/Apps/, and lets developers authenticate & publish .artapp packages directly.",
        examples: &[
            "store list",
            "store dev register onurdev onur@artanos.org Secret1234 OnurStudio",
            "store dev publish /Artan/Users/artan/my_app.artapp My App",
            "store dev-page onurdev",
            "store install artan.calculator",
        ],
    },
    HelpEntry {
        name: "bootscreen",
        category: "Shell Command",
        summary: "Previews Boot, Live Install/Try, OS Selector & Welcome screens or inspects boot flags.",
        usage: "bootscreen [preview | welcome | update | live | os-selector | status | stage-update [ver]]",
        details: "Renders native splash, 2-card Live Welcome, and real-data OS Selector previews (with [F5] Rescan).",
        examples: &["bootscreen live", "bootscreen os-selector", "bootscreen status"],
    },
    HelpEntry {
        name: "os-detector",
        category: "Shell Command",
        summary: "Scans disks & ESPs for installed operating systems and syncs UEFI Boot Manager (alias: os -find).",
        usage: "os-detector <scan|-find | list | sync | add <name> <efi> [kind] | remove <idx|path> | config [...] | status | preview>",
        details: "Validates PE32+ UEFI loaders across FAT ESPs, fingerprints NTFS/ext4/AFS OS roots, manages /Data/System/os_entries.cfg, and syncs \\Boot\\os_entries.cfg & \\Boot\\boot.cfg for artan-boot.",
        examples: &[
            "os -find",
            "os-detector list",
            "os-detector sync",
            "os-detector add \"Arch Linux\" \\EFI\\arch\\grubx64.efi linux",
            "os-detector config menu always timeout 8",
        ],
    },
    HelpEntry {
        name: "mem",
        category: "Shell Command",
        summary: "Shows PMM physical frames and kernel heap memory usage.",
        usage: "mem",
        details: "Reports free/used MiB and heap allocator stats.",
        examples: &["mem"],
    },
    HelpEntry {
        name: "dmesg",
        category: "Shell Command",
        summary: "Displays the in-memory 64 KiB timestamped kernel log ring buffer (alias: klog).",
        usage: "dmesg [N | -n N | stats | clear]",
        details: "Retains full kernel boot and runtime diagnostics even without a COM1 serial console.",
        examples: &["dmesg", "dmesg 20", "dmesg stats", "dmesg | grep SMP"],
    },
    HelpEntry {
        name: "selftest",
        category: "Shell Command",
        summary: "Runs on-demand Crypto, AFS, Artan Vault, and Script Engine self-tests.",
        usage: "selftest",
        details: "Deferred from fast boot by default (enable at boot via /Data/System/boot_selftest.cfg).",
        examples: &["selftest"],
    },
    HelpEntry {
        name: "uptime",
        category: "Shell Command",
        summary: "Prints monotonic system uptime since UEFI handoff.",
        usage: "uptime",
        details: "Also exposed to scripts as $UPTIME_MS.",
        examples: &["uptime"],
    },
    HelpEntry {
        name: "clear",
        category: "Shell Command",
        summary: "Clears the active Terminal output buffer.",
        usage: "clear",
        details: "Also available via the Clear button or right-click menu in Terminal.",
        examples: &["clear"],
    },
    HelpEntry {
        name: "reboot",
        category: "Shell Command",
        summary: "Flushes all volumes and reboots the machine cleanly.",
        usage: "reboot",
        details: "Uses ACPI reset / keyboard controller fallback after fs::sync().",
        examples: &["reboot"],
    },
    HelpEntry {
        name: "shutdown",
        category: "Shell Command",
        summary: "Flushes all volumes and powers off the machine cleanly.",
        usage: "shutdown",
        details: "Displays shutdown splash and executes ACPI S5 power-off.",
        examples: &["shutdown"],
    },
    HelpEntry {
        name: "net",
        category: "Shell Command",
        summary: "Displays IPv4/IPv6 network status, DHCP, DNS, SNTP & ICMP ping.",
        usage: "net  |  dhcp  |  ping <host>  |  ping6 <host>  |  dns <host>  |  ntp [server]",
        details: "Supports VirtIO-Net, Intel e1000, RTL81xx, dual-stack DNS & SLAAC IPv6.",
        examples: &["net", "ping 10.0.2.2", "dns example.com"],
    },
    HelpEntry {
        name: "curl",
        category: "Shell Command",
        summary: "Fetches HTTP/1.1 or TLS 1.3 HTTPS resources with X.509 Root CA verification.",
        usage: "curl <http://... | https://...>",
        details: "Pure-Rust TLS 1.3 (X25519, ChaCha20-Poly1305, AES-128-GCM, RSA-PSS, ECDSA P-256).",
        examples: &["curl https://example.com"],
    },
    HelpEntry {
        name: "crypto",
        category: "Shell Command",
        summary: "Runs pure-Rust SHA-256/512, AEAD, and Ed25519 signing/verification tools.",
        usage: "crypto <test | sha256 <text> | keys | trust | verify <path>>",
        details: "Used by .artdrv driver signature verification and AFS Home Vault.",
        examples: &["crypto test", "crypto sha256 artan"],
    },
    HelpEntry {
        name: "audio",
        category: "Shell Command",
        summary: "Controls Intel HDA / AC'97 master volume, mute, outputs & microphone.",
        usage: "audio [0..100 | mute on|off | status]",
        details: "Powered by audio_hda.artdrv and 8-channel PCM mixer.",
        examples: &["audio 75", "audio mute off"],
    },
    HelpEntry {
        name: "bt",
        category: "Shell Command",
        summary: "Controls the Bluetooth adapter service (bluetooth.artdrv).",
        usage: "bt [status | on | off | scan]",
        details: "Synced with Quick Settings Bluetooth tile and System Settings.",
        examples: &["bt status", "bt scan"],
    },
    HelpEntry {
        name: "battery",
        category: "Shell Command",
        summary: "Displays ACPI battery, thermal & power profile telemetry.",
        usage: "battery [profile]  |  power  |  thermal",
        details: "Evaluates real ACPI AML (_BIF/_BST/_PSR/_TMP) when available.",
        examples: &["battery", "thermal"],
    },
    HelpEntry {
        name: "display",
        category: "Shell Command",
        summary: "Adjusts display brightness, night light, resolution & scaling.",
        usage: "display [status | brightness <10..100> | night <on|off>]",
        details: "Backed by display_modeset.artdrv.",
        examples: &["display status", "display brightness 80"],
    },
    HelpEntry {
        name: "cpuinfo",
        category: "Shell Command",
        summary: "Inspects CPU, GPU, storage, USB & PCI bus hardware inventory.",
        usage: "cpuinfo  |  gpu  |  storage  |  usb  |  lspci",
        details: "Matches the hardware overview shown in Device Manager.",
        examples: &["cpuinfo", "lspci", "usb"],
    },
    HelpEntry {
        name: "drv",
        category: "Shell Command",
        summary: "Manages modular Ring 3 .artdrv drivers (Ed25519 verified).",
        usage: "drv <list | info <id> | verify <path> | load <id> | unload <id> | restart <id> | scan>",
        details: "System drivers reside in /System/Drivers; 3rd-party in /Artan/Drivers.",
        examples: &["drv list", "drv info artan.drv.usb_xhci"],
    },
    HelpEntry {
        name: "service",
        category: "Shell Command",
        summary: "Lists and controls protected [SVC] system services (shells, artand, drivers).",
        usage: "service <list | start <id> | stop <id> | restart <id>>",
        details: "Mirrors System Monitor -> Services tab (includes artan.svc.artand).",
        examples: &["service list", "service restart artan.svc.artand"],
    },
    HelpEntry {
        name: "location",
        category: "Shell Command",
        summary: "Controls GNSS/GPS location service & per-app privacy (alias: gps).",
        usage: "location [status | on | off | city <name> | fix]",
        details: "Backed by SYS_LOCATION_OP (57) and /Data/System/location_perms.cfg.",
        examples: &["location status", "location on"],
    },
    HelpEntry {
        name: "acpi",
        category: "Shell Command",
        summary: "Inspects parsed ACPI tables (DSDT/SSDT/ECDT) and AML telemetry.",
        usage: "acpi",
        details: "Displays evaluated battery, AC adapter, and thermal zone objects.",
        examples: &["acpi"],
    },
];
