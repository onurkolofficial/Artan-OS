//! # Process, Memory, Shell & Telemetry Syscalls (`kernel/src/arch/syscall/proc.rs`)
//!
//! Handles `SYS_GET_DATETIME`, `SYS_REPORT_CRASH`, `SYS_BRK`, `SYS_SHM_*`,
//! `SYS_GET_SYSINFO`, `SYS_LIST_TASKS`, `SYS_KILL_TASK`, `SYS_SPAWN_APP`,
//! `SYS_EXEC_SHELL`, `SYS_POLL_CONSOLE`, `SYS_INSTALL_APP`, and `SYS_GET_EXEC_PATH`
//! using tightly scoped SMAP copies (`user_mem`).

use alloc::format;
use alloc::string::String;

use artan_shared::SystemInfoSnapshot;

use crate::arch::idt::InterruptFrame;
use crate::drivers::{rtc, timer};

use super::user_mem;
use super::{
    require_cap, total_syscalls, PreemptibleSyscallGuard, SYSCALL_ERR, SYSCALL_ERR_PROTECTED,
    SYS_BRK, SYS_EXEC_SHELL, SYS_GET_DATETIME, SYS_GET_EXEC_PATH, SYS_GET_SYSINFO,
    SYS_INSTALL_APP, SYS_KILL_TASK, SYS_LIST_TASKS, SYS_POLL_CONSOLE, SYS_REPORT_CRASH,
    SYS_SHM_CREATE, SYS_SHM_MAP, SYS_SHM_UNMAP, SYS_SPAWN_APP,
};

pub(super) fn handle(f: &mut InterruptFrame) -> bool {
    let arg0 = f.rdi;
    let arg1 = f.rsi;
    let arg2 = f.rdx;
    let arg3 = f.r10;

    match f.rax {
        SYS_GET_DATETIME => {
            let now = rtc::now_local();
            f.rax = if user_mem::write_user_struct(arg0, &now) {
                0
            } else {
                SYSCALL_ERR
            };
        }
        SYS_REPORT_CRASH => {
            let len = (arg1 as usize).min(512);
            let msg = if len == 0 {
                String::from("Application panicked")
            } else {
                match user_mem::copy_from_user_bytes(arg0, len, 512) {
                    Some(bytes) => String::from(
                        core::str::from_utf8(&bytes)
                            .unwrap_or("Application panicked (invalid UTF-8)"),
                    ),
                    None => {
                        f.rax = SYSCALL_ERR;
                        return true;
                    }
                }
            };
            let (pid, app_name, exec_path, cmdline_args) = crate::task::current_task_meta();
            crate::task::enqueue_console_output(&format!(
                "[CRASH] '{}' (PID={}) reported panic: {}\n",
                app_name, pid, msg
            ));
            crate::crash::record_user_panic(pid, app_name, exec_path, cmdline_args, &msg);
            f.rax = 0;
        }
        SYS_BRK => {
            f.rax = match crate::task::current_task_brk(arg0) {
                Ok(brk) => brk,
                Err(_) => SYSCALL_ERR,
            };
        }
        SYS_SHM_CREATE => {
            let pid = crate::task::current_pid();
            f.rax = match crate::memory::shm::create(pid, arg0 as usize) {
                Ok(id) => id,
                Err(_) => SYSCALL_ERR,
            };
        }
        SYS_SHM_MAP => {
            f.rax = match crate::task::current_task_map_shm(arg0) {
                Ok(vaddr) => vaddr,
                Err(_) => SYSCALL_ERR,
            };
        }
        SYS_SHM_UNMAP => {
            f.rax = match crate::task::current_task_unmap_shm(arg0) {
                Ok(()) => 0,
                Err(_) => SYSCALL_ERR,
            };
        }
        SYS_GET_SYSINFO => {
            let pmm_st = crate::memory::pmm::stats();
            let heap_st = crate::memory::heap::stats();
            let sched_st = crate::task::stats();
            let snap = SystemInfoSnapshot {
                total_ram_kib: (pmm_st.usable_frames as u64) * 4,
                used_ram_kib: (pmm_st.used_frames as u64) * 4,
                heap_total_kib: (heap_st.total_bytes as u64) / 1024,
                heap_used_kib: (heap_st.used_bytes as u64) / 1024,
                heap_allocs: heap_st.active_allocations as u64,
                uptime_ms: timer::ticks() * (1000 / timer::TIMER_HZ),
                context_switches: sched_st.context_switches,
                syscall_count: total_syscalls(),
                active_tasks: sched_st.active_tasks as u32,
                cpu_cores: crate::drivers::cpu::info().logical_cores.max(1) as u32,
                disk_writes: crate::drivers::ahci::io_stats().sectors_written,
                app_crashes: crate::crash::total_app_crashes(),
            };
            f.rax = if user_mem::write_user_struct(arg0, &snap) {
                0
            } else {
                SYSCALL_ERR
            };
        }
        SYS_LIST_TASKS => {
            let cap = (arg1 as usize).min(16 * 1024);
            let mut out = String::new();
            for t in crate::task::snapshot_tasks() {
                let st = match t.state {
                    crate::task::TaskState::Running => "Running",
                    crate::task::TaskState::Ready => "Ready",
                    crate::task::TaskState::Sleeping { .. } => "Sleeping",
                    crate::task::TaskState::Exited(_) => "Exited",
                };
                let kind = if t.ring == 0 {
                    "SYS"
                } else if t.is_service {
                    "SVC"
                } else {
                    "APP"
                };
                out.push_str(&format!(
                    "{}|R{}|{}|{}|{}|{}|{}|{}\n",
                    t.pid, t.ring, t.cpu_ticks, st, t.name, kind, t.mem_kib, t.disk_io_bytes
                ));
            }
            f.rax = user_mem::copy_to_user_bytes(arg0, cap, out.as_bytes())
                .map(|n| n as u64)
                .unwrap_or(SYSCALL_ERR);
        }
        SYS_KILL_TASK => {
            if !require_cap(crate::security::AppCapabilities::PROCESS_CTRL, "SYS_KILL_TASK") {
                f.rax = SYSCALL_ERR;
            } else {
                f.rax = match crate::task::kill_pid_checked(arg0) {
                    crate::task::KillOutcome::Killed => 0,
                    crate::task::KillOutcome::ProtectedService { .. } => SYSCALL_ERR_PROTECTED,
                    crate::task::KillOutcome::NotFound => SYSCALL_ERR,
                };
            }
        }
        SYS_SPAWN_APP => {
            let _irq = PreemptibleSyscallGuard::enter();
            if !require_cap(crate::security::AppCapabilities::PROCESS_CTRL, "SYS_SPAWN_APP") {
                f.rax = SYSCALL_ERR;
                return true;
            }
            let Some(path_str) = user_mem::copy_from_user_string(arg0, arg1 as usize, 256) else {
                f.rax = SYSCALL_ERR;
                return true;
            };
            let args_len = (arg3 as usize).min(256);
            let args_str = if args_len > 0 {
                let Some(ab) = user_mem::copy_from_user_bytes(arg2, args_len, 256) else {
                    f.rax = SYSCALL_ERR;
                    return true;
                };
                String::from(core::str::from_utf8(&ab).unwrap_or(""))
            } else {
                String::new()
            };
            let res = if crate::task::artapp::is_artapp_path(&path_str) {
                crate::task::artapp::spawn_artapp_from_vfs(&path_str, &args_str)
            } else {
                crate::task::elf_loader::spawn_elf_from_vfs(&path_str, &args_str)
            };
            f.rax = match res {
                Ok((pid, _)) => pid,
                Err(_) => SYSCALL_ERR,
            };
        }
        SYS_EXEC_SHELL => {
            let _irq = PreemptibleSyscallGuard::enter();
            if !require_cap(crate::security::AppCapabilities::SHELL_EXEC, "SYS_EXEC_SHELL") {
                f.rax = SYSCALL_ERR;
                return true;
            }
            let _busy = crate::ui::BusyGuard::enter();
            let out_cap = (arg3 as usize).min(16 * 1024);
            let Some(cmd_str) = user_mem::copy_from_user_string(arg0, arg1 as usize, 4096) else {
                f.rax = SYSCALL_ERR;
                return true;
            };
            struct BufSink {
                buf: String,
                cleared: bool,
            }
            impl crate::shell::ShellSink for BufSink {
                fn set_color(&mut self, _fg: crate::framebuffer::RgbColor) {}
                fn write_text(&mut self, s: &str) {
                    if self.buf.len() + s.len() <= 16 * 1024 {
                        self.buf.push_str(s);
                    }
                }
                fn clear(&mut self) {
                    self.buf.clear();
                    self.cleared = true;
                }
            }
            let mut sink = BufSink {
                buf: String::new(),
                cleared: false,
            };
            let _ = crate::shell::execute_command_gui(&cmd_str, &mut sink);
            if sink.cleared && sink.buf.is_empty() {
                sink.buf.push('\x0c'); // Form-feed marker signaling clear to Ring 3 Terminal!
            }
            f.rax = user_mem::copy_to_user_bytes(arg2, out_cap, sink.buf.as_bytes())
                .map(|n| n as u64)
                .unwrap_or(SYSCALL_ERR);
        }
        SYS_POLL_CONSOLE => {
            let cap = (arg1 as usize).min(4096);
            if let Some(msg) = crate::task::take_console_output() {
                f.rax = user_mem::copy_to_user_bytes(arg0, cap, msg.as_bytes())
                    .map(|n| n as u64)
                    .unwrap_or(SYSCALL_ERR);
            } else {
                f.rax = if crate::memory::vmm::is_user_range_accessible(arg0, cap, true) {
                    0
                } else {
                    SYSCALL_ERR
                };
            }
        }
        SYS_INSTALL_APP => {
            let _irq = PreemptibleSyscallGuard::enter();
            if !require_cap(
                crate::security::AppCapabilities::STORAGE_APPS,
                "SYS_INSTALL_APP",
            ) {
                f.rax = SYSCALL_ERR;
                return true;
            }
            let _busy = crate::ui::BusyGuard::enter();
            let path_len = (arg1 as usize).min(256);
            if path_len == 0 {
                f.rax = SYSCALL_ERR;
                return true;
            }
            let Some(path_str) = user_mem::copy_from_user_string(arg0, path_len, 256) else {
                f.rax = SYSCALL_ERR;
                return true;
            };
            let create_shortcut = (arg2 & 1) != 0;
            f.rax = match crate::task::artapp::install_artapp_package(&path_str, create_shortcut) {
                Ok(_) => 0,
                Err(_) => SYSCALL_ERR,
            };
        }
        SYS_GET_EXEC_PATH => {
            let cap = (arg1 as usize).min(256);
            if cap == 0 {
                f.rax = SYSCALL_ERR;
                return true;
            }
            let (_, _, exec_path, _) = crate::task::current_task_meta();
            f.rax = user_mem::copy_to_user_bytes(arg0, cap, exec_path.as_bytes())
                .map(|n| n as u64)
                .unwrap_or(SYSCALL_ERR);
        }
        _ => return false,
    }
    true
}
