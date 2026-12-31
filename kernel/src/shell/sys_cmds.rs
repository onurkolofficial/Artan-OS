//! # System, Security, Session, Package & Job Shell Commands (`kernel/src/shell/sys_cmds.rs`)

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;
use core::sync::atomic::Ordering;

use crate::arch::syscall;
use crate::drivers::{keyboard, mouse, rtc, timer};
use crate::framebuffer::RgbColor;
use crate::fs::{self, VfsNodeKind};
use crate::security;
use crate::serial_println;
use crate::task;
use crate::ui;

use super::{
    clear_dir_tree_recursive, get_paths, launch_elf_internal, locate_elf_binary, parse_tz_spec,
    path_dirs, resolve_path, set_paths, split_args_quoted, wait_foreground_process, ShellSink,
    SinkWriter, LAST_EXIT_CODE,
};

pub(super) fn try_exec(
    cmd: &str,
    rest: &str,
    sink: &mut dyn ShellSink,
    blocking_fg: bool,
) -> Option<Option<u64>> {
    let _ = blocking_fg;
    let text_primary = RgbColor::new(230, 237, 243);
    let ok_green = RgbColor::new(63, 185, 80);
    let dir_cyan = RgbColor::new(88, 166, 255);
    let warn_amber = RgbColor::new(210, 153, 34);
    let _ = (text_primary, ok_green, dir_cyan, warn_amber);

    match cmd {
        "help" | "?" => {
            let code = crate::help::dispatch_help(rest, sink);
            LAST_EXIT_CODE.store(code, Ordering::Relaxed);
        }
        "run" | "exec" => {
            if rest.is_empty() {
                sink.set_color(warn_amber);
                let _ = writeln!(SinkWriter(sink), "Usage: run <app_or_path> [args]");
                return Some(None);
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
            return Some(pid);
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
            if uname.is_empty()
                || uname.eq_ignore_ascii_case("root")
                || uname.eq_ignore_ascii_case("admin")
            {
                if crate::security::is_admin_active() {
                    LAST_EXIT_CODE.store(0, Ordering::Relaxed);
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Administrator privileges active (#).");
                } else if !pass.is_empty() {
                    match crate::security::elevate(pass) {
                        Ok(()) => {
                            LAST_EXIT_CODE.store(0, Ordering::Relaxed);
                            sink.set_color(ok_green);
                            let _ = writeln!(
                                SinkWriter(sink),
                                "Elevated to Administrator privileges (#)."
                            );
                        }
                        Err(e) => {
                            LAST_EXIT_CODE.store(1, Ordering::Relaxed);
                            sink.set_color(warn_amber);
                            let _ = writeln!(SinkWriter(sink), "Elevation denied: {}", e);
                        }
                    }
                } else {
                    LAST_EXIT_CODE.store(1, Ordering::Relaxed);
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "Usage: su [username] [password]");
                }
            } else {
                match crate::security::login(uname, pass) {
                    Ok(u) => {
                        LAST_EXIT_CODE.store(0, Ordering::Relaxed);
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
                        LAST_EXIT_CODE.store(1, Ordering::Relaxed);
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Login failed: {}", e);
                    }
                }
            }
        }
        "sudo" | "admin" => {
            let trimmed_rest = rest.trim();
            if trimmed_rest.eq_ignore_ascii_case("drop") || trimmed_rest.eq_ignore_ascii_case("off")
            {
                crate::security::drop_elevation();
                LAST_EXIT_CODE.store(0, Ordering::Relaxed);
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "Dropped temporary Administrator elevation.");
            } else if trimmed_rest.is_empty() {
                ui::request_dialog(ui::dialog::DialogRequest::AdminAuth {
                    tag: String::from("admin_elevate"),
                    title: crate::i18n::tr("uac.title", "Administrator Authentication"),
                    prompt: crate::i18n::tr(
                        "uac.elevate_prompt",
                        "Grant administrator privileges to the current session?",
                    ),
                    app_name: String::from("Artan Shell (sudo)"),
                });
            } else if let Some(after_p) = trimmed_rest.strip_prefix("-p ") {
                let (pass, sub_cmd) = match after_p.trim().split_once(' ') {
                    Some((p, c)) => (p.trim(), c.trim()),
                    None => (after_p.trim(), ""),
                };
                match crate::security::elevate(pass) {
                    Ok(()) => {
                        if sub_cmd.is_empty() {
                            LAST_EXIT_CODE.store(0, Ordering::Relaxed);
                            sink.set_color(ok_green);
                            let _ = writeln!(
                                SinkWriter(sink),
                                "Elevated to Administrator privileges (#)."
                            );
                        } else {
                            let code = crate::shell::execute_command_with_status(sub_cmd, sink);
                            LAST_EXIT_CODE.store(code, Ordering::Relaxed);
                        }
                    }
                    Err(e) => {
                        LAST_EXIT_CODE.store(1, Ordering::Relaxed);
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Elevation denied: {}", e);
                    }
                }
            } else if crate::security::is_admin_active() {
                let code = crate::shell::execute_command_with_status(trimmed_rest, sink);
                LAST_EXIT_CODE.store(code, Ordering::Relaxed);
            } else {
                LAST_EXIT_CODE.store(1, Ordering::Relaxed);
                sink.set_color(warn_amber);
                let _ = writeln!(
                    SinkWriter(sink),
                    "sudo: administrator privileges required (use 'sudo -p <password> <cmd>' or elevate in Terminal)."
                );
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
                    return Some(Some(pid));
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
                return Some(None);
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
                    match crate::recovery::set_boot_mode_cfg(crate::recovery::BootMode::Safe, true) {
                        Ok(()) => {
                            sink.set_color(ok_green);
                            let _ = writeln!(
                                SinkWriter(sink),
                                "Next boot scheduled for Safe Boot Mode (one-shot; subsequent reboots return to Normal)."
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
                "repair" => match crate::backup::repair_system_from_factory() {
                    Ok(lines) => {
                        for (tone, line) in lines {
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
                    Err(e) => {
                        sink.set_color(RgbColor::new(248, 113, 113));
                        let _ = writeln!(SinkWriter(sink), "Error: {}", e);
                    }
                },
                _ => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Usage: recovery <enter|status|verify|repair|reset-ui|boot-once|safe-once|safe|normal>"
                    );
                }
            }
        }
        "backup" => {
            let args: Vec<&str> = rest.split_whitespace().collect();
            let sub = args.first().copied().unwrap_or("status");
            let is_raw = args.iter().any(|a| *a == "--raw");
            let do_now = args.iter().any(|a| *a == "--now");
            let do_reboot = args.iter().any(|a| *a == "--reboot");

            if sub.eq_ignore_ascii_case("status") {
                let st = crate::backup::recovery_status();
                if is_raw {
                    sink.set_color(text_primary);
                    let _ = writeln!(SinkWriter(sink), "mounted={}", st.mounted);
                    let _ = writeln!(SinkWriter(sink), "label={}", st.label);
                    let _ = writeln!(SinkWriter(sink), "source={}", st.source);
                    let _ = writeln!(SinkWriter(sink), "total_bytes={}", st.total_bytes);
                    let _ = writeln!(SinkWriter(sink), "free_bytes={}", st.free_bytes);
                    let _ = writeln!(SinkWriter(sink), "used_bytes={}", st.used_bytes);
                    let _ = writeln!(SinkWriter(sink), "factory_present={}", st.factory.present);
                    let _ = writeln!(SinkWriter(sink), "factory_version={}", st.factory.version);
                    let _ = writeln!(SinkWriter(sink), "factory_files={}", st.factory.files);
                    let _ = writeln!(SinkWriter(sink), "factory_bytes={}", st.factory.bytes);
                    let _ = writeln!(SinkWriter(sink), "snapshot_count={}", st.snapshot_count);
                    if let Some(ref op) = st.pending_op {
                        let _ = writeln!(SinkWriter(sink), "pending_op={}", op.kind.as_str());
                        let _ = writeln!(SinkWriter(sink), "pending_target={}", op.target);
                        let _ = writeln!(SinkWriter(sink), "pending_note={}", op.note);
                        let _ = writeln!(SinkWriter(sink), "pending_at={}", op.requested_at);
                    } else {
                        let _ = writeln!(SinkWriter(sink), "pending_op=none");
                    }
                } else if st.mounted {
                    sink.set_color(dir_cyan);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Artan OS Hidden Recovery Partition ('{}', {})",
                        st.label,
                        st.source
                    );
                    sink.set_color(text_primary);
                    if !st.summary.is_empty() {
                        let _ = writeln!(SinkWriter(sink), "  Volume        : {}", st.summary);
                    }
                    let _ = writeln!(
                        SinkWriter(sink),
                        "  Capacity      : {} MiB used / {} MiB total ({} MiB free)",
                        st.used_bytes / (1024 * 1024),
                        st.total_bytes / (1024 * 1024),
                        st.free_bytes / (1024 * 1024)
                    );
                    let _ = writeln!(
                        SinkWriter(sink),
                        "  Factory Image : {} (v{}, {} files, {} KiB)",
                        if st.factory.present { "Ready" } else { "Missing" },
                        st.factory.version,
                        st.factory.files,
                        st.factory.bytes / 1024
                    );
                    let _ = writeln!(
                        SinkWriter(sink),
                        "  Restore Points: {}",
                        st.snapshot_count
                    );
                    if let Some(ref op) = st.pending_op {
                        sink.set_color(warn_amber);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "  Pending Op    : {} (target='{}', scheduled {})",
                            op.kind.as_str(),
                            op.target,
                            op.requested_at
                        );
                    }
                } else {
                    sink.set_color(warn_amber);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Hidden recovery partition (ARTAN_RECOVERY) is not mounted."
                    );
                }
            } else if sub.eq_ignore_ascii_case("list") {
                let snaps = crate::backup::list_snapshots();
                if is_raw {
                    sink.set_color(text_primary);
                    for s in &snaps {
                        let _ = writeln!(
                            SinkWriter(sink),
                            "{}|{}|{}|{}|{}|{}|{}",
                            s.id,
                            s.name,
                            s.scope.as_str(),
                            s.created,
                            s.os_version,
                            s.file_count,
                            s.total_bytes
                        );
                    }
                } else if snaps.is_empty() {
                    sink.set_color(text_primary);
                    let _ = writeln!(SinkWriter(sink), "No system restore points saved yet.");
                } else {
                    sink.set_color(dir_cyan);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Saved System Restore Points ({}):",
                        snaps.len()
                    );
                    sink.set_color(text_primary);
                    for s in &snaps {
                        let _ = writeln!(
                            SinkWriter(sink),
                            "  {:<22} [{:<6}] {:<19} ({} files, {} KiB)  {}",
                            s.id,
                            s.scope.as_str(),
                            s.created,
                            s.file_count,
                            s.total_bytes / 1024,
                            s.name
                        );
                    }
                }
            } else if sub.eq_ignore_ascii_case("create") {
                let (scope, name_slice) = if args.len() >= 2
                    && (args[1].eq_ignore_ascii_case("system")
                        || args[1].eq_ignore_ascii_case("full"))
                {
                    (crate::backup::BackupScope::from_str(args[1]), &args[2..])
                } else {
                    (
                        crate::backup::BackupScope::SystemConfig,
                        if args.len() >= 2 { &args[1..] } else { &[] },
                    )
                };
                let name = name_slice.join(" ");
                match crate::backup::create_snapshot(&name, scope) {
                    Ok(info) => {
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Created restore point '{}' ('{}', scope={}, {} files, {} KiB).",
                            info.id,
                            info.name,
                            info.scope.as_str(),
                            info.file_count,
                            info.total_bytes / 1024
                        );
                    }
                    Err(e) => {
                        sink.set_color(RgbColor::new(248, 113, 113));
                        let _ = writeln!(SinkWriter(sink), "backup create failed: {}", e);
                    }
                }
            } else if sub.eq_ignore_ascii_case("delete") || sub.eq_ignore_ascii_case("rm") {
                if let Some(&raw_id) = args.get(1) {
                    let resolved_id = if raw_id.eq_ignore_ascii_case("latest") {
                        crate::backup::list_snapshots()
                            .into_iter()
                            .next()
                            .map(|s| s.id)
                            .unwrap_or_default()
                    } else {
                        String::from(raw_id)
                    };
                    match crate::backup::delete_snapshot(&resolved_id) {
                        Ok(()) => {
                            sink.set_color(ok_green);
                            let _ = writeln!(SinkWriter(sink), "Deleted restore point '{}'.", resolved_id);
                        }
                        Err(e) => {
                            sink.set_color(RgbColor::new(248, 113, 113));
                            let _ = writeln!(SinkWriter(sink), "backup delete failed: {}", e);
                        }
                    }
                } else {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "Usage: backup delete <snapshot_id|latest>");
                }
            } else if sub.eq_ignore_ascii_case("restore") {
                let raw_target = args
                    .iter()
                    .skip(1)
                    .find(|a| !a.starts_with("--"))
                    .copied()
                    .unwrap_or("");
                let target_id_owned = if raw_target.eq_ignore_ascii_case("latest") {
                    crate::backup::list_snapshots()
                        .into_iter()
                        .next()
                        .map(|s| s.id)
                        .unwrap_or_default()
                } else {
                    String::from(raw_target)
                };
                let target_id = target_id_owned.as_str();
                if target_id.is_empty() {
                    sink.set_color(warn_amber);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Usage: backup restore <snapshot_id> [--reboot | --now]"
                    );
                } else if do_now {
                    match crate::backup::restore_snapshot_now(target_id) {
                        Ok(lines) => {
                            for (tone, line) in lines {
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
                        Err(e) => {
                            sink.set_color(RgbColor::new(248, 113, 113));
                            let _ = writeln!(SinkWriter(sink), "backup restore failed: {}", e);
                        }
                    }
                } else {
                    let note = format!("Restore point {}", target_id);
                    match crate::backup::schedule_pending_op(
                        crate::backup::PendingOpKind::RestoreSnapshot,
                        target_id,
                        &note,
                    ) {
                        Ok(()) => {
                            sink.set_color(ok_green);
                            let _ = writeln!(
                                SinkWriter(sink),
                                "Scheduled offline restore of '{}' for next boot.",
                                target_id
                            );
                            if do_reboot {
                                let _ = fs::sync();
                                crate::arch::power::reboot_immediate();
                            }
                        }
                        Err(e) => {
                            sink.set_color(RgbColor::new(248, 113, 113));
                            let _ = writeln!(SinkWriter(sink), "backup restore failed: {}", e);
                        }
                    }
                }
            } else if sub.eq_ignore_ascii_case("factory-reset")
                || sub.eq_ignore_ascii_case("reset")
            {
                let full_mode = args.iter().any(|a| a.eq_ignore_ascii_case("full"));
                let keep_users = !full_mode;
                if do_now {
                    match crate::backup::factory_reset_now(keep_users) {
                        Ok(lines) => {
                            for (tone, line) in lines {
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
                        Err(e) => {
                            sink.set_color(RgbColor::new(248, 113, 113));
                            let _ = writeln!(SinkWriter(sink), "factory-reset failed: {}", e);
                        }
                    }
                } else {
                    let (kind, note) = if keep_users {
                        (
                            crate::backup::PendingOpKind::FactoryResetSoft,
                            "Factory Reset (Keep Personal Files)",
                        )
                    } else {
                        (
                            crate::backup::PendingOpKind::FactoryResetFull,
                            "Full Factory Reset (Erase All Data)",
                        )
                    };
                    match crate::backup::schedule_pending_op(kind, "", note) {
                        Ok(()) => {
                            sink.set_color(ok_green);
                            let _ = writeln!(
                                SinkWriter(sink),
                                "Scheduled offline '{}' for next boot.",
                                note
                            );
                            if do_reboot {
                                let _ = fs::sync();
                                crate::arch::power::reboot_immediate();
                            }
                        }
                        Err(e) => {
                            sink.set_color(RgbColor::new(248, 113, 113));
                            let _ = writeln!(SinkWriter(sink), "factory-reset failed: {}", e);
                        }
                    }
                }
            } else if sub.eq_ignore_ascii_case("repair") {
                if do_reboot {
                    match crate::backup::schedule_pending_op(
                        crate::backup::PendingOpKind::RepairSystemFiles,
                        "",
                        "Repair System Files from Factory Image",
                    ) {
                        Ok(()) => {
                            sink.set_color(ok_green);
                            let _ = writeln!(
                                SinkWriter(sink),
                                "Scheduled offline system file repair; rebooting..."
                            );
                            let _ = fs::sync();
                            crate::arch::power::reboot_immediate();
                        }
                        Err(e) => {
                            sink.set_color(RgbColor::new(248, 113, 113));
                            let _ = writeln!(SinkWriter(sink), "backup repair failed: {}", e);
                        }
                    }
                } else {
                    match crate::backup::repair_system_from_factory() {
                        Ok(lines) => {
                            for (tone, line) in lines {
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
                        Err(e) => {
                            sink.set_color(RgbColor::new(248, 113, 113));
                            let _ = writeln!(SinkWriter(sink), "backup repair failed: {}", e);
                        }
                    }
                }
            } else if sub.eq_ignore_ascii_case("cancel") {
                match crate::backup::clear_pending_op() {
                    Ok(()) => {
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "Cleared pending offline operation.");
                    }
                    Err(e) => {
                        sink.set_color(RgbColor::new(248, 113, 113));
                        let _ = writeln!(SinkWriter(sink), "backup cancel failed: {}", e);
                    }
                }
            } else {
                sink.set_color(warn_amber);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Usage: backup <status [--raw] | list [--raw] | create [system|full] [name] | delete <id> | restore <id> [--reboot|--now] | factory-reset [soft|full] [--reboot|--now] | repair [--reboot] | cancel>"
                );
            }
        }
        "update" => {
            let args: Vec<&str> = rest.split_whitespace().collect();
            let sub = args.first().copied().unwrap_or("status");
            let is_raw = args.iter().any(|a| *a == "--raw");
            let do_now = args.iter().any(|a| *a == "--now");
            let do_reboot = args.iter().any(|a| *a == "--reboot");

            if sub.eq_ignore_ascii_case("status") {
                let st = crate::update::status();
                if is_raw {
                    sink.set_color(text_primary);
                    let _ = writeln!(SinkWriter(sink), "current_version={}", st.current_version);
                    let _ = writeln!(SinkWriter(sink), "server_url={}", st.config.server_url);
                    let _ = writeln!(SinkWriter(sink), "channel={}", st.config.channel);
                    let _ = writeln!(SinkWriter(sink), "auto_check={}", st.config.auto_check);
                    let _ = writeln!(SinkWriter(sink), "auto_backup={}", st.config.auto_backup);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "pending_op={}",
                        if st.pending_boot_op { "system_update" } else { "none" }
                    );
                    let _ = writeln!(SinkWriter(sink), "dl_active={}", st.progress.active);
                    let _ = writeln!(SinkWriter(sink), "dl_bytes={}", st.progress.bytes_received);
                    let _ = writeln!(SinkWriter(sink), "dl_total={}", st.progress.total_bytes);
                    let _ = writeln!(SinkWriter(sink), "dl_pct={}", st.progress.pct);
                    if let Some(ref chk) = st.last_check {
                        let _ = writeln!(SinkWriter(sink), "latest_version={}", chk.version);
                        let _ = writeln!(SinkWriter(sink), "update_available={}", chk.update_available);
                        let _ = writeln!(SinkWriter(sink), "compatible={}", chk.compatible);
                        let _ = writeln!(SinkWriter(sink), "summary={}", chk.summary);
                        let _ = writeln!(SinkWriter(sink), "notes={}", chk.notes);
                        let _ = writeln!(SinkWriter(sink), "released_at={}", chk.released_at);
                        let _ = writeln!(SinkWriter(sink), "package_size={}", chk.package_size);
                        let _ = writeln!(SinkWriter(sink), "signature={}", chk.signature_label);
                    } else {
                        let _ = writeln!(SinkWriter(sink), "latest_version=");
                        let _ = writeln!(SinkWriter(sink), "update_available=false");
                    }
                    if let Some(ref staged) = st.staged {
                        let _ = writeln!(SinkWriter(sink), "staged_present=true");
                        let _ = writeln!(SinkWriter(sink), "staged_version={}", staged.version);
                        let _ = writeln!(SinkWriter(sink), "staged_files={}", staged.file_count);
                        let _ = writeln!(SinkWriter(sink), "staged_bytes={}", staged.total_bytes);
                        let _ = writeln!(SinkWriter(sink), "staged_signature={}", staged.signature_label);
                        let _ = writeln!(SinkWriter(sink), "staged_kernel={}", staged.includes_kernel);
                        let _ = writeln!(SinkWriter(sink), "staged_path={}", staged.pkg_path);
                    } else {
                        let _ = writeln!(SinkWriter(sink), "staged_present=false");
                    }
                } else {
                    sink.set_color(dir_cyan);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Artan OS System Update (current v{})",
                        st.current_version
                    );
                    sink.set_color(text_primary);
                    let _ = writeln!(SinkWriter(sink), "  Server URL    : {}", st.config.server_url);
                    let _ = writeln!(SinkWriter(sink), "  Channel       : {}", st.config.channel);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "  Auto Check    : {} | Pre-Update Backup: {}",
                        if st.config.auto_check { "on" } else { "off" },
                        if st.config.auto_backup { "on" } else { "off" }
                    );
                    if let Some(ref chk) = st.last_check {
                        let _ = writeln!(
                            SinkWriter(sink),
                            "  Last Check    : v{} (available={}, {})",
                            chk.version, chk.update_available, chk.signature_label
                        );
                    }
                    if let Some(ref staged) = st.staged {
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "  Staged Pkg    : v{} ({} files, {} B, {}, queued={})",
                            staged.version,
                            staged.file_count,
                            staged.total_bytes,
                            staged.signature_label,
                            st.pending_boot_op
                        );
                    }
                }
            } else if sub.eq_ignore_ascii_case("check") {
                match crate::update::check_for_updates() {
                    Ok(info) => {
                        if is_raw {
                            sink.set_color(text_primary);
                            let _ = writeln!(SinkWriter(sink), "version={}", info.version);
                            let _ = writeln!(SinkWriter(sink), "min_version={}", info.min_version);
                            let _ = writeln!(SinkWriter(sink), "channel={}", info.channel);
                            let _ = writeln!(SinkWriter(sink), "released_at={}", info.released_at);
                            let _ = writeln!(SinkWriter(sink), "package_url={}", info.package_url);
                            let _ = writeln!(SinkWriter(sink), "package_size={}", info.package_size);
                            let _ = writeln!(SinkWriter(sink), "package_sha256={}", info.package_sha256);
                            let _ = writeln!(SinkWriter(sink), "includes_kernel={}", info.includes_kernel);
                            let _ = writeln!(SinkWriter(sink), "summary={}", info.summary);
                            let _ = writeln!(SinkWriter(sink), "notes={}", info.notes);
                            let _ = writeln!(SinkWriter(sink), "signature={}", info.signature_label);
                            let _ = writeln!(SinkWriter(sink), "update_available={}", info.update_available);
                            let _ = writeln!(SinkWriter(sink), "compatible={}", info.compatible);
                        } else if info.update_available {
                            sink.set_color(ok_green);
                            let _ = writeln!(
                                SinkWriter(sink),
                                "Update available: Artan OS v{} ({}, {} B, {})",
                                info.version,
                                info.channel,
                                info.package_size,
                                info.signature_label
                            );
                            sink.set_color(text_primary);
                            if !info.summary.is_empty() {
                                let _ = writeln!(SinkWriter(sink), "  Summary : {}", info.summary);
                            }
                            if !info.notes.is_empty() {
                                let _ = writeln!(SinkWriter(sink), "  Notes   : {}", info.notes);
                            }
                            let _ = writeln!(
                                SinkWriter(sink),
                                "  Run 'update download' then 'update install --reboot'."
                            );
                        } else {
                            sink.set_color(ok_green);
                            let _ = writeln!(
                                SinkWriter(sink),
                                "Artan OS is up to date (latest v{}, {}).",
                                info.version, info.signature_label
                            );
                        }
                    }
                    Err(e) => {
                        sink.set_color(RgbColor::new(248, 113, 113));
                        let _ = writeln!(SinkWriter(sink), "update check failed: {}", e);
                    }
                }
            } else if sub.eq_ignore_ascii_case("download") {
                match crate::update::download_update() {
                    Ok(staged) => {
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Downloaded & verified Artan OS v{} ({} files, {} B, sha256={}..., {}).",
                            staged.version,
                            staged.file_count,
                            staged.total_bytes,
                            &staged.sha256[..staged.sha256.len().min(16)],
                            staged.signature_label
                        );
                    }
                    Err(e) => {
                        sink.set_color(RgbColor::new(248, 113, 113));
                        let _ = writeln!(SinkWriter(sink), "update download failed: {}", e);
                    }
                }
            } else if sub.eq_ignore_ascii_case("stage") {
                let path = args.get(1).copied().unwrap_or("");
                if path.is_empty() {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "Usage: update stage <vfs_path.artupd>");
                } else {
                    match crate::update::stage_local_package(path) {
                        Ok(staged) => {
                            sink.set_color(ok_green);
                            let _ = writeln!(
                                SinkWriter(sink),
                                "Staged local update v{} ({} files, {}).",
                                staged.version, staged.file_count, staged.signature_label
                            );
                        }
                        Err(e) => {
                            sink.set_color(RgbColor::new(248, 113, 113));
                            let _ = writeln!(SinkWriter(sink), "update stage failed: {}", e);
                        }
                    }
                }
            } else if sub.eq_ignore_ascii_case("install") {
                if do_now {
                    match crate::update::apply_staged_update_now(
                        crate::update::STAGED_PKG_PATH,
                        None,
                    ) {
                        Ok(lines) => {
                            for (tone, line) in lines {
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
                        Err(e) => {
                            sink.set_color(RgbColor::new(248, 113, 113));
                            let _ = writeln!(SinkWriter(sink), "update install failed: {}", e);
                        }
                    }
                } else {
                    match crate::update::schedule_staged_install(do_reboot) {
                        Ok(ver) => {
                            sink.set_color(ok_green);
                            let _ = writeln!(
                                SinkWriter(sink),
                                "Scheduled offline installation of Artan OS v{} for next boot.",
                                ver
                            );
                        }
                        Err(e) => {
                            sink.set_color(RgbColor::new(248, 113, 113));
                            let _ = writeln!(SinkWriter(sink), "update install failed: {}", e);
                        }
                    }
                }
            } else if sub.eq_ignore_ascii_case("cancel") {
                match crate::update::cancel_staged_update() {
                    Ok(()) => {
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "Canceled staged system update.");
                    }
                    Err(e) => {
                        sink.set_color(RgbColor::new(248, 113, 113));
                        let _ = writeln!(SinkWriter(sink), "update cancel failed: {}", e);
                    }
                }
            } else if sub.eq_ignore_ascii_case("config") {
                let mut cfg = crate::update::load_config();
                let key = args.get(1).copied().unwrap_or("");
                let val = args.get(2).copied().unwrap_or("");
                if key.is_empty() {
                    sink.set_color(text_primary);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "server_url={} channel={} auto_check={} auto_backup={}",
                        cfg.server_url, cfg.channel, cfg.auto_check, cfg.auto_backup
                    );
                } else {
                    let mut changed = true;
                    if key.eq_ignore_ascii_case("url") && !val.is_empty() {
                        cfg.server_url = String::from(val);
                    } else if key.eq_ignore_ascii_case("channel")
                        && (val.eq_ignore_ascii_case("stable") || val.eq_ignore_ascii_case("beta"))
                    {
                        cfg.channel = String::from(val);
                    } else if key.eq_ignore_ascii_case("auto-backup") && !val.is_empty() {
                        cfg.auto_backup = val.eq_ignore_ascii_case("on")
                            || val.eq_ignore_ascii_case("true")
                            || val == "1";
                    } else if key.eq_ignore_ascii_case("auto-check") && !val.is_empty() {
                        cfg.auto_check = val.eq_ignore_ascii_case("on")
                            || val.eq_ignore_ascii_case("true")
                            || val == "1";
                    } else {
                        changed = false;
                    }
                    if !changed {
                        sink.set_color(warn_amber);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Usage: update config [url <https://...> | channel <stable|beta> | auto-backup <on|off> | auto-check <on|off>]"
                        );
                    } else {
                        match crate::update::save_config(&cfg) {
                            Ok(()) => {
                                sink.set_color(ok_green);
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "Updated OTA config: url={} channel={} auto_check={} auto_backup={}",
                                    cfg.server_url, cfg.channel, cfg.auto_check, cfg.auto_backup
                                );
                            }
                            Err(e) => {
                                sink.set_color(RgbColor::new(248, 113, 113));
                                let _ = writeln!(SinkWriter(sink), "update config failed: {}", e);
                            }
                        }
                    }
                }
            } else if sub.eq_ignore_ascii_case("history") {
                let hist = crate::update::list_history();
                if is_raw {
                    sink.set_color(text_primary);
                    for h in &hist {
                        let _ = writeln!(
                            SinkWriter(sink),
                            "{}|{}|{}|{}|{}|{}",
                            h.timestamp,
                            h.from_version,
                            h.to_version,
                            h.channel,
                            h.file_count,
                            h.summary
                        );
                    }
                } else if hist.is_empty() {
                    sink.set_color(text_primary);
                    let _ = writeln!(SinkWriter(sink), "No system updates applied yet.");
                } else {
                    sink.set_color(dir_cyan);
                    let _ = writeln!(SinkWriter(sink), "System Update History ({}):", hist.len());
                    sink.set_color(text_primary);
                    for h in &hist {
                        let _ = writeln!(
                            SinkWriter(sink),
                            "  {}  {} -> {} [{}] ({} files)  {}",
                            h.timestamp,
                            h.from_version,
                            h.to_version,
                            h.channel,
                            h.file_count,
                            h.summary
                        );
                    }
                }
            } else {
                sink.set_color(warn_amber);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Usage: update <status [--raw] | check [--raw] | download | stage <path> | install [--reboot|--now] | cancel | config [...] | history [--raw]>"
                );
            }
        }
        "store" => {
            let args: Vec<&str> = rest.split_whitespace().collect();
            let sub = args.first().copied().unwrap_or("status");
            let is_raw = args.iter().any(|a| *a == "--raw");

            if sub.eq_ignore_ascii_case("status") {
                let cfg = crate::store::load_config();
                let sess = crate::store::load_dev_session();
                let is_github = crate::store::is_static_host(&cfg.server_url);
                if is_raw {
                    sink.set_color(text_primary);
                    let _ = writeln!(SinkWriter(sink), "server_url={}", cfg.server_url);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "server_mode={}",
                        if is_github { "github" } else { "server" }
                    );
                    let _ = writeln!(SinkWriter(sink), "dev_logged_in={}", sess.logged_in);
                    let _ = writeln!(SinkWriter(sink), "dev_handle={}", sess.handle);
                    let _ = writeln!(SinkWriter(sink), "dev_name={}", sess.display_name);
                    let _ = writeln!(SinkWriter(sink), "dev_email={}", sess.email);
                    let _ = writeln!(SinkWriter(sink), "dev_verified={}", sess.verified);
                } else {
                    sink.set_color(dir_cyan);
                    let _ = writeln!(SinkWriter(sink), "Artan OS Application Store");
                    sink.set_color(text_primary);
                    let _ = writeln!(SinkWriter(sink), "  Server URL : {}", cfg.server_url);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "  Mode       : {}",
                        if is_github {
                            "GitHub Static Repository"
                        } else {
                            "Artan Cloud Server"
                        }
                    );
                    if sess.logged_in {
                        let _ = writeln!(
                            SinkWriter(sink),
                            "  Developer  : {} (@{}, {})",
                            sess.display_name, sess.handle, sess.email
                        );
                    } else {
                        let _ = writeln!(SinkWriter(sink), "  Developer  : Not signed in");
                    }
                }
            } else if sub.eq_ignore_ascii_case("config") {
                let mut cfg = crate::store::load_config();
                let key = args.get(1).copied().unwrap_or("");
                let val = args.get(2).copied().unwrap_or("");
                if key.eq_ignore_ascii_case("url") && !val.is_empty() {
                    cfg.server_url = String::from(val);
                    match crate::store::save_config(&cfg) {
                        Ok(()) => {
                            sink.set_color(ok_green);
                            let _ = writeln!(SinkWriter(sink), "Store server URL updated -> {}", cfg.server_url);
                        }
                        Err(e) => {
                            sink.set_color(RgbColor::new(248, 113, 113));
                            let _ = writeln!(SinkWriter(sink), "store config failed: {}", e);
                        }
                    }
                } else {
                    sink.set_color(text_primary);
                    let _ = writeln!(SinkWriter(sink), "server_url={}", cfg.server_url);
                }
            } else if sub.eq_ignore_ascii_case("list") || sub.eq_ignore_ascii_case("search") {
                let mut q = String::new();
                let mut cat = String::new();
                let mut dev = String::new();
                let mut free_words: Vec<&str> = Vec::new();
                for &tok in args.iter().skip(1) {
                    if tok == "--raw" {
                        continue;
                    }
                    if let Some(v) = tok.strip_prefix("cat=").or_else(|| tok.strip_prefix("category=")) {
                        cat = String::from(v);
                    } else if let Some(v) = tok.strip_prefix("dev=").or_else(|| tok.strip_prefix("developer=")) {
                        dev = String::from(v);
                    } else if let Some(v) = tok.strip_prefix("q=") {
                        q = String::from(v);
                    } else {
                        free_words.push(tok);
                    }
                }
                if q.is_empty() && !free_words.is_empty() {
                    q = free_words.join(" ");
                }
                match crate::store::fetch_catalog(&q, &cat, &dev) {
                    Ok(apps) => {
                        if is_raw {
                            sink.set_color(text_primary);
                            for a in &apps {
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "APP|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
                                    a.app_id,
                                    a.name,
                                    a.version,
                                    a.category,
                                    a.dev_handle,
                                    a.dev_name,
                                    if a.dev_verified { 1 } else { 0 },
                                    a.downloads,
                                    a.size,
                                    a.sig_status,
                                    a.installed_version,
                                    if a.update_available { 1 } else { 0 },
                                    a.summary
                                );
                            }
                        } else if apps.is_empty() {
                            sink.set_color(text_primary);
                            let _ = writeln!(SinkWriter(sink), "No matching applications in Store.");
                        } else {
                            sink.set_color(dir_cyan);
                            let _ = writeln!(SinkWriter(sink), "Artan Store Catalog ({} apps):", apps.len());
                            sink.set_color(text_primary);
                            for a in &apps {
                                let inst = if a.update_available {
                                    " [UPDATE]"
                                } else if !a.installed_version.is_empty() {
                                    " [INSTALLED]"
                                } else {
                                    ""
                                };
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "  {:<22} v{:<10} {:<12} @{} ({} dls){} — {}",
                                    a.app_id, a.version, a.category, a.dev_handle, a.downloads, inst, a.name
                                );
                            }
                        }
                    }
                    Err(e) => {
                        sink.set_color(RgbColor::new(248, 113, 113));
                        let _ = writeln!(SinkWriter(sink), "store list failed: {}", e);
                    }
                }
            } else if sub.eq_ignore_ascii_case("info") {
                let app_id = args.iter().skip(1).find(|a| !a.starts_with("--")).copied().unwrap_or("");
                if app_id.is_empty() {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "Usage: store info [--raw] <app_id>");
                } else {
                    match crate::store::fetch_app_detail(app_id) {
                        Ok(d) => {
                            if is_raw {
                                sink.set_color(text_primary);
                                let _ = writeln!(SinkWriter(sink), "app_id={}", d.app_id);
                                let _ = writeln!(SinkWriter(sink), "name={}", d.name);
                                let _ = writeln!(SinkWriter(sink), "version={}", d.version);
                                let _ = writeln!(SinkWriter(sink), "category={}", d.category);
                                let _ = writeln!(SinkWriter(sink), "summary={}", d.summary);
                                let _ = writeln!(SinkWriter(sink), "description={}", d.description);
                                let _ = writeln!(SinkWriter(sink), "changelog={}", d.changelog);
                                let _ = writeln!(SinkWriter(sink), "min_os_version={}", d.min_os_version);
                                let _ = writeln!(SinkWriter(sink), "permissions={}", d.permissions);
                                let _ = writeln!(SinkWriter(sink), "website={}", d.website);
                                let _ = writeln!(SinkWriter(sink), "developer_handle={}", d.dev_handle);
                                let _ = writeln!(SinkWriter(sink), "developer_name={}", d.dev_name);
                                let _ = writeln!(SinkWriter(sink), "developer_verified={}", if d.dev_verified { 1 } else { 0 });
                                let _ = writeln!(SinkWriter(sink), "package_size={}", d.package_size);
                                let _ = writeln!(SinkWriter(sink), "signature_status={}", d.signature_status);
                                let _ = writeln!(SinkWriter(sink), "downloads={}", d.downloads);
                                let _ = writeln!(SinkWriter(sink), "has_icon={}", if d.has_icon { 1 } else { 0 });
                                let _ = writeln!(SinkWriter(sink), "updated_at={}", d.updated_at);
                                let _ = writeln!(SinkWriter(sink), "installed_version={}", d.installed_version);
                                let _ = writeln!(SinkWriter(sink), "update_available={}", if d.update_available { 1 } else { 0 });
                                for r in &d.releases {
                                    let _ = writeln!(
                                        SinkWriter(sink),
                                        "RELEASE|{}|{}|{}|{}",
                                        r.version, r.size, r.released_at, r.changelog
                                    );
                                }
                            } else {
                                sink.set_color(dir_cyan);
                                let _ = writeln!(SinkWriter(sink), "{} ({}) v{}", d.name, d.app_id, d.version);
                                sink.set_color(text_primary);
                                let _ = writeln!(SinkWriter(sink), "  Developer : {} (@{})", d.dev_name, d.dev_handle);
                                let _ = writeln!(SinkWriter(sink), "  Category  : {} | Size: {} B | Downloads: {}", d.category, d.package_size, d.downloads);
                                let _ = writeln!(SinkWriter(sink), "  Signature : {}", d.signature_status);
                                let _ = writeln!(SinkWriter(sink), "  Summary   : {}", d.summary);
                            }
                        }
                        Err(e) => {
                            sink.set_color(RgbColor::new(248, 113, 113));
                            let _ = writeln!(SinkWriter(sink), "store info failed: {}", e);
                        }
                    }
                }
            } else if sub.eq_ignore_ascii_case("install") {
                let app_id = args.iter().skip(1).find(|a| !a.starts_with("--")).copied().unwrap_or("");
                let no_shortcut = args.iter().any(|a| *a == "--no-shortcut");
                if app_id.is_empty() {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "Usage: store install <app_id> [--no-shortcut]");
                } else {
                    match crate::store::install_store_app(app_id, !no_shortcut) {
                        Ok((dest, ver, sig)) => {
                            sink.set_color(ok_green);
                            let _ = writeln!(
                                SinkWriter(sink),
                                "Installed '{}' v{} -> {} ({}).",
                                app_id, ver, dest, sig
                            );
                        }
                        Err(e) => {
                            sink.set_color(RgbColor::new(248, 113, 113));
                            let _ = writeln!(SinkWriter(sink), "store install failed: {}", e);
                        }
                    }
                }
            } else if sub.eq_ignore_ascii_case("uninstall") {
                let app_id = args.iter().skip(1).find(|a| !a.starts_with("--")).copied().unwrap_or("");
                if app_id.is_empty() {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "Usage: store uninstall <app_id>");
                } else {
                    match crate::store::uninstall_store_app(app_id) {
                        Ok(name) => {
                            sink.set_color(ok_green);
                            let _ = writeln!(SinkWriter(sink), "Uninstalled '{}'.", name);
                        }
                        Err(e) => {
                            sink.set_color(RgbColor::new(248, 113, 113));
                            let _ = writeln!(SinkWriter(sink), "store uninstall failed: {}", e);
                        }
                    }
                }
            } else if sub.eq_ignore_ascii_case("devs") {
                match crate::store::fetch_developers() {
                    Ok(devs) => {
                        if is_raw {
                            sink.set_color(text_primary);
                            for d in &devs {
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "DEV|{}|{}|{}|{}|{}|{}|{}|{}",
                                    d.handle,
                                    d.display_name,
                                    if d.verified { 1 } else { 0 },
                                    d.country,
                                    d.app_count,
                                    d.total_downloads,
                                    d.bio,
                                    d.website
                                );
                            }
                        } else {
                            sink.set_color(dir_cyan);
                            let _ = writeln!(SinkWriter(sink), "Artan Store Developers ({}):", devs.len());
                            sink.set_color(text_primary);
                            for d in &devs {
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "  @{:<18} {} ({} apps, {} downloads)",
                                    d.handle, d.display_name, d.app_count, d.total_downloads
                                );
                            }
                        }
                    }
                    Err(e) => {
                        sink.set_color(RgbColor::new(248, 113, 113));
                        let _ = writeln!(SinkWriter(sink), "store devs failed: {}", e);
                    }
                }
            } else if sub.eq_ignore_ascii_case("dev-page") {
                let handle = args.iter().skip(1).find(|a| !a.starts_with("--")).copied().unwrap_or("");
                if handle.is_empty() {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "Usage: store dev-page [--raw] <handle>");
                } else {
                    match crate::store::fetch_developer_page(handle) {
                        Ok(p) => {
                            if is_raw {
                                sink.set_color(text_primary);
                                let _ = writeln!(SinkWriter(sink), "handle={}", p.handle);
                                let _ = writeln!(SinkWriter(sink), "display_name={}", p.display_name);
                                let _ = writeln!(SinkWriter(sink), "verified={}", if p.verified { 1 } else { 0 });
                                let _ = writeln!(SinkWriter(sink), "bio={}", p.bio);
                                let _ = writeln!(SinkWriter(sink), "website={}", p.website);
                                let _ = writeln!(SinkWriter(sink), "country={}", p.country);
                                let _ = writeln!(SinkWriter(sink), "ed25519_pubkey={}", p.ed25519_pubkey);
                                let _ = writeln!(SinkWriter(sink), "created_at={}", p.created_at);
                                let _ = writeln!(SinkWriter(sink), "app_count={}", p.app_count);
                                let _ = writeln!(SinkWriter(sink), "total_downloads={}", p.total_downloads);
                                for a in &p.apps {
                                    let _ = writeln!(
                                        SinkWriter(sink),
                                        "APP|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
                                        a.app_id,
                                        a.name,
                                        a.version,
                                        a.category,
                                        a.dev_handle,
                                        a.dev_name,
                                        if a.dev_verified { 1 } else { 0 },
                                        a.downloads,
                                        a.size,
                                        a.sig_status,
                                        a.installed_version,
                                        if a.update_available { 1 } else { 0 },
                                        a.summary
                                    );
                                }
                            } else {
                                sink.set_color(dir_cyan);
                                let _ = writeln!(SinkWriter(sink), "{} (@{})", p.display_name, p.handle);
                                sink.set_color(text_primary);
                                if !p.bio.is_empty() {
                                    let _ = writeln!(SinkWriter(sink), "  Bio   : {}", p.bio);
                                }
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "  Stats : {} app(s), {} total downloads",
                                    p.app_count, p.total_downloads
                                );
                                for a in &p.apps {
                                    let _ = writeln!(SinkWriter(sink), "    - {} v{} ({})", a.name, a.version, a.app_id);
                                }
                            }
                        }
                        Err(e) => {
                            sink.set_color(RgbColor::new(248, 113, 113));
                            let _ = writeln!(SinkWriter(sink), "store dev-page failed: {}", e);
                        }
                    }
                }
            } else if sub.eq_ignore_ascii_case("dev") {
                let dsub = args.get(1).copied().unwrap_or("status");
                if dsub.eq_ignore_ascii_case("status") {
                    let s = crate::store::load_dev_session();
                    sink.set_color(text_primary);
                    if is_raw {
                        let _ = writeln!(SinkWriter(sink), "logged_in={}", s.logged_in);
                        let _ = writeln!(SinkWriter(sink), "handle={}", s.handle);
                        let _ = writeln!(SinkWriter(sink), "display_name={}", s.display_name);
                        let _ = writeln!(SinkWriter(sink), "email={}", s.email);
                        let _ = writeln!(SinkWriter(sink), "verified={}", s.verified);
                    } else if s.logged_in {
                        let _ = writeln!(SinkWriter(sink), "Signed in as {} (@{}, {}).", s.display_name, s.handle, s.email);
                    } else {
                        let _ = writeln!(SinkWriter(sink), "Not signed in to a developer account.");
                    }
                } else if dsub.eq_ignore_ascii_case("register") {
                    let handle = args.get(2).copied().unwrap_or("");
                    let email = args.get(3).copied().unwrap_or("");
                    let password = args.get(4).copied().unwrap_or("");
                    let dname = if args.len() > 5 {
                        args[5..].join(" ")
                    } else {
                        String::from(handle)
                    };
                    if handle.is_empty() || email.is_empty() || password.is_empty() {
                        sink.set_color(warn_amber);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Usage: store dev register <handle> <email> <password> [display_name]"
                        );
                    } else {
                        match crate::store::dev_register(handle, &dname, email, password, "", "", "") {
                            Ok(s) => {
                                sink.set_color(ok_green);
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "Registered & signed in as {} (@{}).",
                                    s.display_name, s.handle
                                );
                            }
                            Err(e) => {
                                sink.set_color(RgbColor::new(248, 113, 113));
                                let _ = writeln!(SinkWriter(sink), "store dev register failed: {}", e);
                            }
                        }
                    }
                } else if dsub.eq_ignore_ascii_case("login") {
                    let ident = args.get(2).copied().unwrap_or("");
                    let pw = args.get(3).copied().unwrap_or("");
                    if ident.is_empty() || pw.is_empty() {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: store dev login <handle|email> <password>");
                    } else {
                        match crate::store::dev_login(ident, pw) {
                            Ok(s) => {
                                sink.set_color(ok_green);
                                let _ = writeln!(SinkWriter(sink), "Signed in as {} (@{}).", s.display_name, s.handle);
                            }
                            Err(e) => {
                                sink.set_color(RgbColor::new(248, 113, 113));
                                let _ = writeln!(SinkWriter(sink), "store dev login failed: {}", e);
                            }
                        }
                    }
                } else if dsub.eq_ignore_ascii_case("logout") {
                    let _ = crate::store::dev_logout();
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Developer signed out.");
                } else if dsub.eq_ignore_ascii_case("me") {
                    match crate::store::dev_me() {
                        Ok(p) => {
                            sink.set_color(text_primary);
                            if is_raw {
                                let _ = writeln!(SinkWriter(sink), "handle={}", p.handle);
                                let _ = writeln!(SinkWriter(sink), "display_name={}", p.display_name);
                                let _ = writeln!(SinkWriter(sink), "email={}", p.email);
                                let _ = writeln!(SinkWriter(sink), "verified={}", if p.verified { 1 } else { 0 });
                                let _ = writeln!(SinkWriter(sink), "bio={}", p.bio);
                                let _ = writeln!(SinkWriter(sink), "website={}", p.website);
                                let _ = writeln!(SinkWriter(sink), "country={}", p.country);
                                let _ = writeln!(SinkWriter(sink), "ed25519_pubkey={}", p.ed25519_pubkey);
                                let _ = writeln!(SinkWriter(sink), "app_count={}", p.app_count);
                                let _ = writeln!(SinkWriter(sink), "total_downloads={}", p.total_downloads);
                            } else {
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "{} (@{}, {}) — {} apps, {} downloads",
                                    p.display_name, p.handle, p.email, p.app_count, p.total_downloads
                                );
                            }
                        }
                        Err(e) => {
                            sink.set_color(RgbColor::new(248, 113, 113));
                            let _ = writeln!(SinkWriter(sink), "store dev me failed: {}", e);
                        }
                    }
                } else if dsub.eq_ignore_ascii_case("profile") {
                    let field = args.get(2).copied().unwrap_or("");
                    let value = if args.len() > 3 { args[3..].join(" ") } else { String::new() };
                    let res = if field.eq_ignore_ascii_case("name") {
                        crate::store::dev_update_profile(Some(&value), None, None, None, None)
                    } else if field.eq_ignore_ascii_case("bio") {
                        crate::store::dev_update_profile(None, Some(&value), None, None, None)
                    } else if field.eq_ignore_ascii_case("website") {
                        crate::store::dev_update_profile(None, None, Some(&value), None, None)
                    } else if field.eq_ignore_ascii_case("country") {
                        crate::store::dev_update_profile(None, None, None, Some(&value), None)
                    } else if field.eq_ignore_ascii_case("pubkey") {
                        crate::store::dev_update_profile(None, None, None, None, Some(&value))
                    } else {
                        Err(String::from("Usage: store dev profile <name|bio|website|country|pubkey> <value>"))
                    };
                    match res {
                        Ok(p) => {
                            sink.set_color(ok_green);
                            let _ = writeln!(SinkWriter(sink), "Updated developer profile for '@{}'.", p.handle);
                        }
                        Err(e) => {
                            sink.set_color(RgbColor::new(248, 113, 113));
                            let _ = writeln!(SinkWriter(sink), "store dev profile failed: {}", e);
                        }
                    }
                } else if dsub.eq_ignore_ascii_case("apps") {
                    match crate::store::dev_my_apps() {
                        Ok(apps) => {
                            if is_raw {
                                sink.set_color(text_primary);
                                for a in &apps {
                                    let _ = writeln!(
                                        SinkWriter(sink),
                                        "APP|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
                                        a.app_id,
                                        a.name,
                                        a.version,
                                        a.category,
                                        a.dev_handle,
                                        a.dev_name,
                                        if a.dev_verified { 1 } else { 0 },
                                        a.downloads,
                                        a.size,
                                        a.sig_status,
                                        if a.published { 1 } else { 0 },
                                        a.summary
                                    );
                                }
                            } else {
                                sink.set_color(dir_cyan);
                                let _ = writeln!(SinkWriter(sink), "My Developer Apps ({}):", apps.len());
                                sink.set_color(text_primary);
                                for a in &apps {
                                    let _ = writeln!(
                                        SinkWriter(sink),
                                        "  {:<22} v{:<10} [{}] ({} dls) {}",
                                        a.app_id,
                                        a.version,
                                        if a.published { "Published" } else { "Unlisted" },
                                        a.downloads,
                                        a.name
                                    );
                                }
                            }
                        }
                        Err(e) => {
                            sink.set_color(RgbColor::new(248, 113, 113));
                            let _ = writeln!(SinkWriter(sink), "store dev apps failed: {}", e);
                        }
                    }
                } else if dsub.eq_ignore_ascii_case("publish") {
                    let vfs_path = args.get(2).copied().unwrap_or("");
                    let summary = if args.len() > 3 { args[3..].join(" ") } else { String::new() };
                    if vfs_path.is_empty() {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: store dev publish <vfs_path.artapp> [summary...]");
                    } else {
                        match crate::store::dev_publish_app(vfs_path, &summary, "", "", "") {
                            Ok((app_id, ver, sig)) => {
                                sink.set_color(ok_green);
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "Published '{}' v{} ({}).",
                                    app_id, ver, sig
                                );
                            }
                            Err(e) => {
                                sink.set_color(RgbColor::new(248, 113, 113));
                                let _ = writeln!(SinkWriter(sink), "store dev publish failed: {}", e);
                            }
                        }
                    }
                } else if dsub.eq_ignore_ascii_case("unpublish") {
                    let app_id = args.get(2).copied().unwrap_or("");
                    if app_id.is_empty() {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: store dev unpublish <app_id>");
                    } else {
                        match crate::store::dev_unpublish_app(app_id) {
                            Ok(()) => {
                                sink.set_color(ok_green);
                                let _ = writeln!(SinkWriter(sink), "Unpublished '{}'.", app_id);
                            }
                            Err(e) => {
                                sink.set_color(RgbColor::new(248, 113, 113));
                                let _ = writeln!(SinkWriter(sink), "store dev unpublish failed: {}", e);
                            }
                        }
                    }
                } else {
                    sink.set_color(warn_amber);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Usage: store dev <status|register|login|logout|me|profile|apps|publish|unpublish>"
                    );
                }
            } else {
                sink.set_color(warn_amber);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Usage: store <status|config|list|search|info|install|uninstall|devs|dev-page|dev>"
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
                let _ = writeln!(SinkWriter(sink), "Usage: bg [--raw] <command | script.artsc>  (or append '&')");
            } else if let Some(raw_cmd) = rest.strip_prefix("--raw ") {
                match task::jobs::submit_bg_job_silent(raw_cmd.trim()) {
                    Ok(jid) => {
                        LAST_EXIT_CODE.store(0, Ordering::Relaxed);
                        sink.set_color(text_primary);
                        let _ = writeln!(SinkWriter(sink), "JOB_ID={}", jid);
                    }
                    Err(e) => {
                        LAST_EXIT_CODE.store(1, Ordering::Relaxed);
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "bg error: {}", e);
                    }
                }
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
        "jobpoll" => {
            if let Ok(jid) = rest.trim().trim_start_matches('#').parse::<u32>() {
                sink.set_color(text_primary);
                match task::jobs::poll_job_consume(jid) {
                    Some((task::jobs::BgJobState::Queued | task::jobs::BgJobState::Running, _)) => {
                        let _ = writeln!(SinkWriter(sink), "STATE=RUNNING");
                    }
                    Some((task::jobs::BgJobState::Done(code), Some(out))) => {
                        let _ = writeln!(SinkWriter(sink), "STATE=DONE");
                        let _ = writeln!(SinkWriter(sink), "EXIT={}", code);
                        if !out.is_empty() {
                            sink.write_text(&out);
                            if !out.ends_with('\n') {
                                sink.write_text("\n");
                            }
                        }
                    }
                    Some((task::jobs::BgJobState::Cancelled, _)) => {
                        let _ = writeln!(SinkWriter(sink), "STATE=CANCELLED");
                    }
                    _ => {
                        let _ = writeln!(SinkWriter(sink), "STATE=MISSING");
                    }
                }
                LAST_EXIT_CODE.store(0, Ordering::Relaxed);
            } else {
                LAST_EXIT_CODE.store(2, Ordering::Relaxed);
                let _ = writeln!(SinkWriter(sink), "STATE=MISSING");
            }
        }
        "jobcancel" => {
            if let Ok(jid) = rest.trim().trim_start_matches('#').parse::<u32>() {
                if task::jobs::cancel_job(jid) {
                    let _ = writeln!(SinkWriter(sink), "OK");
                } else {
                    let _ = writeln!(SinkWriter(sink), "NOT_FOUND");
                }
                LAST_EXIT_CODE.store(0, Ordering::Relaxed);
            } else {
                LAST_EXIT_CODE.store(2, Ordering::Relaxed);
                let _ = writeln!(SinkWriter(sink), "NOT_FOUND");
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
        "os-detector" | "os-detect" | "osprober" | "os" => {
            let tokens = split_args_quoted(rest);
            let default_sub = if cmd.eq_ignore_ascii_case("os") {
                "list"
            } else {
                "scan"
            };
            let raw_sub = tokens.first().map(|s| s.as_str()).unwrap_or(default_sub);
            let sub = raw_sub.trim_start_matches('-').to_ascii_lowercase();

            match sub.as_str() {
                "scan" | "find" | "s" | "detect" | "rescan" => {
                    let report = crate::os_detector::scan_all();
                    print_os_detector_table(&report, sink, true);
                    LAST_EXIT_CODE.store(0, Ordering::Relaxed);
                }
                "list" | "l" | "ls" | "show" => {
                    let report = crate::os_detector::cached_or_scan();
                    print_os_detector_table(&report, sink, false);
                    LAST_EXIT_CODE.store(0, Ordering::Relaxed);
                }
                "sync" | "update" | "update-boot" => match crate::os_detector::sync_to_esp() {
                    Ok(msg) => {
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "{}", msg);
                        LAST_EXIT_CODE.store(0, Ordering::Relaxed);
                    }
                    Err(e) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "os-detector sync error: {}", e);
                        LAST_EXIT_CODE.store(1, Ordering::Relaxed);
                    }
                },
                "add" => {
                    if tokens.len() < 3 {
                        sink.set_color(warn_amber);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Usage: os-detector add \"<Name>\" <\\EFI\\path\\loader.efi> [windows|linux|macos|bsd|other]"
                        );
                        LAST_EXIT_CODE.store(2, Ordering::Relaxed);
                    } else {
                        let name = &tokens[1];
                        let path = &tokens[2];
                        let kind = tokens.get(3).map(|s| s.as_str()).unwrap_or("");
                        match crate::os_detector::add_manual_entry(name, path, kind) {
                            Ok(entry) => {
                                sink.set_color(ok_green);
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "Added manual OS entry '{}' ({}, kind={}, pe32+={}). Run 'os-detector sync' to update UEFI ESP.",
                                    entry.name,
                                    entry.boot_path,
                                    entry.kind.label(),
                                    if entry.pe_verified { "verified" } else { "unverified" }
                                );
                                LAST_EXIT_CODE.store(0, Ordering::Relaxed);
                            }
                            Err(e) => {
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "os-detector add error: {}", e);
                                LAST_EXIT_CODE.store(1, Ordering::Relaxed);
                            }
                        }
                    }
                }
                "remove" | "rm" | "del" | "delete" => {
                    if tokens.len() < 2 {
                        sink.set_color(warn_amber);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Usage: os-detector remove <index | efi_path | name>"
                        );
                        LAST_EXIT_CODE.store(2, Ordering::Relaxed);
                    } else {
                        match crate::os_detector::remove_manual_entry(&tokens[1]) {
                            Ok(removed) => {
                                sink.set_color(ok_green);
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "Removed manual OS entry: {}. Run 'os-detector sync' to update UEFI ESP.",
                                    removed
                                );
                                LAST_EXIT_CODE.store(0, Ordering::Relaxed);
                            }
                            Err(e) => {
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "os-detector remove error: {}", e);
                                LAST_EXIT_CODE.store(1, Ordering::Relaxed);
                            }
                        }
                    }
                }
                "config" | "cfg" => {
                    if tokens.len() <= 1 {
                        let cfg = crate::os_detector::read_boot_cfg();
                        sink.set_color(dir_cyan);
                        let _ = writeln!(SinkWriter(sink), "UEFI Operating System Selector Config (\\Boot\\boot.cfg):");
                        sink.set_color(text_primary);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "  ESP Config Path : {}",
                            cfg.esp_path.as_deref().unwrap_or("(no mounted ESP — Live/RAM)")
                        );
                        let _ = writeln!(SinkWriter(sink), "  boot_menu       : {}", cfg.menu_mode);
                        let _ = writeln!(SinkWriter(sink), "  boot_timeout    : {}s", cfg.timeout_secs);
                        let _ = writeln!(SinkWriter(sink), "  boot_lang       : {}", cfg.lang);
                        let _ = writeln!(SinkWriter(sink), "  boot_default    : #{}", cfg.default_index);
                        LAST_EXIT_CODE.store(0, Ordering::Relaxed);
                    } else {
                        let mut menu_mode: Option<&str> = None;
                        let mut timeout: Option<u32> = None;
                        let mut lang: Option<&str> = None;
                        let mut default_idx: Option<usize> = None;
                        let mut i = 1usize;
                        let mut bad = false;
                        while i < tokens.len() {
                            let k = tokens[i].trim_start_matches('-').to_ascii_lowercase();
                            match k.as_str() {
                                "auto" | "always" | "never" => {
                                    menu_mode = Some(tokens[i].as_str());
                                    i += 1;
                                }
                                "menu" | "boot_menu" => {
                                    if let Some(v) = tokens.get(i + 1) {
                                        menu_mode = Some(v.as_str());
                                        i += 2;
                                    } else {
                                        bad = true;
                                        break;
                                    }
                                }
                                "timeout" | "boot_timeout" => {
                                    if let Some(v) = tokens.get(i + 1).and_then(|s| s.parse::<u32>().ok()) {
                                        timeout = Some(v);
                                        i += 2;
                                    } else {
                                        bad = true;
                                        break;
                                    }
                                }
                                "lang" | "boot_lang" => {
                                    if let Some(v) = tokens.get(i + 1) {
                                        lang = Some(v.as_str());
                                        i += 2;
                                    } else {
                                        bad = true;
                                        break;
                                    }
                                }
                                "default" | "boot_default" => {
                                    if let Some(v) = tokens.get(i + 1).and_then(|s| s.parse::<usize>().ok()) {
                                        default_idx = Some(v);
                                        i += 2;
                                    } else {
                                        bad = true;
                                        break;
                                    }
                                }
                                _ => {
                                    bad = true;
                                    break;
                                }
                            }
                        }
                        if bad {
                            sink.set_color(warn_amber);
                            let _ = writeln!(
                                SinkWriter(sink),
                                "Usage: os-detector config [menu <auto|always|never>] [timeout <0..60>] [lang <tr|en>] [default <idx>]"
                            );
                            LAST_EXIT_CODE.store(2, Ordering::Relaxed);
                        } else {
                            match crate::os_detector::update_boot_cfg(menu_mode, timeout, lang, default_idx) {
                                Ok(cfg) => {
                                    sink.set_color(ok_green);
                                    let _ = writeln!(
                                        SinkWriter(sink),
                                        "Updated {}: boot_menu={} boot_timeout={}s boot_lang={} boot_default=#{}",
                                        cfg.esp_path.as_deref().unwrap_or("\\Boot\\boot.cfg"),
                                        cfg.menu_mode,
                                        cfg.timeout_secs,
                                        cfg.lang,
                                        cfg.default_index
                                    );
                                    LAST_EXIT_CODE.store(0, Ordering::Relaxed);
                                }
                                Err(e) => {
                                    sink.set_color(warn_amber);
                                    let _ = writeln!(SinkWriter(sink), "os-detector config error: {}", e);
                                    LAST_EXIT_CODE.store(1, Ordering::Relaxed);
                                }
                            }
                        }
                    }
                }
                "status" => {
                    let report = crate::os_detector::cached_or_scan();
                    let cfg = crate::os_detector::read_boot_cfg();
                    sink.set_color(dir_cyan);
                    let _ = writeln!(SinkWriter(sink), "Artan OS Detector Status:");
                    sink.set_color(text_primary);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "  Installed on Storage : {}",
                        crate::ui::live_welcome::is_system_installed()
                    );
                    let _ = writeln!(
                        SinkWriter(sink),
                        "  Active UEFI ESP      : {}",
                        report.active_esp_mount.as_deref().unwrap_or("(none mounted)")
                    );
                    let _ = writeln!(
                        SinkWriter(sink),
                        "  Partitions Scanned   : {} ({} ESP)",
                        report.partitions_scanned,
                        report.esp_partitions_scanned
                    );
                    let _ = writeln!(
                        SinkWriter(sink),
                        "  Detected OS Entries  : {} total ({} external, {} UEFI-bootable)",
                        report.entries.len(),
                        report.external_count(),
                        report.uefi_external_count()
                    );
                    let _ = writeln!(
                        SinkWriter(sink),
                        "  Boot Manager Policy  : boot_menu={} | timeout={}s | lang={} | default=#{}",
                        cfg.menu_mode,
                        cfg.timeout_secs,
                        cfg.lang,
                        cfg.default_index
                    );
                    LAST_EXIT_CODE.store(0, Ordering::Relaxed);
                }
                "preview" | "gui" | "menu" | "selector" => {
                    sink.set_color(dir_cyan);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Launching interactive Operating System Selector (real detected entries)..."
                    );
                    crate::ui::request_bootscreen_preview(7);
                    LAST_EXIT_CODE.store(0, Ordering::Relaxed);
                }
                _ => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Usage: os-detector <scan|-find | list | sync | add <name> <efi> [kind] | remove <idx|path> | config [...] | status | preview>"
                    );
                    let _ = writeln!(
                        SinkWriter(sink),
                        "       Alias: os -find | os -list | os sync | os add ... | os config | os status | os preview"
                    );
                    LAST_EXIT_CODE.store(2, Ordering::Relaxed);
                }
            }
        }
        "clear" => {
            sink.clear();
        }
        _ => return None,
    }
    Some(None)
}

fn print_os_detector_table(
    report: &crate::os_detector::OsScanReport,
    sink: &mut dyn ShellSink,
    fresh_scan: bool,
) {
    let dir_cyan = RgbColor::new(88, 166, 255);
    let text_primary = RgbColor::new(230, 237, 243);
    let ok_green = RgbColor::new(63, 185, 80);
    let warn_amber = RgbColor::new(210, 153, 34);

    sink.set_color(dir_cyan);
    let _ = writeln!(
        SinkWriter(sink),
        "Artan OS Detector — {} ({} partition(s) scanned, {} ESP):",
        if fresh_scan {
            "Live Multi-Disk Scan"
        } else {
            "Detected Operating Systems"
        },
        report.partitions_scanned,
        report.esp_partitions_scanned
    );
    sink.set_color(text_primary);
    let _ = writeln!(
        SinkWriter(sink),
        "  {:<3} {:<24} {:<8} {:<8} {:<18} {:<34} {}",
        "#", "Name", "Type", "Mode", "Partition", "Boot / Root Path", "Status"
    );
    let _ = writeln!(
        SinkWriter(sink),
        "  -------------------------------------------------------------------------------------------------------"
    );
    for (idx, e) in report.entries.iter().enumerate() {
        let status = if idx == 0 {
            "Default"
        } else if e.uefi_bootable && e.pe_verified {
            "PE32+ OK"
        } else if e.uefi_bootable {
            "Unverified"
        } else {
            "Root Only"
        };
        let _ = writeln!(
            SinkWriter(sink),
            "  {:<3} {:<24} {:<8} {:<8} {:<18} {:<34} {}",
            idx,
            e.name,
            e.kind.label(),
            e.source.display_label(),
            e.partition,
            e.boot_path,
            status
        );
    }
    if report.external_count() == 0 {
        sink.set_color(warn_amber);
        let _ = writeln!(
            SinkWriter(sink),
            "No external operating systems detected. Add manually with: os-detector add \"<Name>\" <\\EFI\\...\\loader.efi> [kind]"
        );
    } else {
        sink.set_color(ok_green);
        let _ = writeln!(
            SinkWriter(sink),
            "Found {} external OS(es) ({} UEFI-bootable). Run 'os-detector sync' to update UEFI Boot Manager.",
            report.external_count(),
            report.uefi_external_count()
        );
    }
}
