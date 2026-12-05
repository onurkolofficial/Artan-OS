//! # Artan OS Interactive Shell (`kernel/src/shell.rs`)
//!
//! Evaluates interactive commands for both the Vitre Desktop Terminal window
//! and headless/fallback consoles via the [`ShellSink`] output trait.
//! Supports native Artan OS directory navigation (`cd`, `pwd`, `ls`, `cat`,
//! `write`, `mkdir`, `rm`, `disk`), Ring 3 ELF64 execution (`run`, `hello`,
//! `sysinfo`, `listdir`), and scheduler/memory diagnostics.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::{self, Write};

use crate::arch::{self, syscall};
use crate::drivers::{ahci, keyboard, timer};
use crate::framebuffer::RgbColor;
use crate::fs::{self, fat, VfsNodeKind};
use crate::memory::{heap, pmm};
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

/// Searches for a Ring 3 ELF64 executable matching `prog` across explicit paths, `/System/Apps`, and `/Artan/Apps`.
fn locate_elf_binary(prog: &str) -> Option<String> {
    if prog.contains('/') || prog.ends_with(".elf") || prog.ends_with(".ELF") {
        let candidate = resolve_path(prog);
        if fs::read_file(&candidate).is_ok() {
            return Some(candidate);
        }
    }

    let sys_candidate = format!("/System/Apps/{}.elf", prog);
    if fs::read_file(&sys_candidate).is_ok() {
        return Some(sys_candidate);
    }

    let artan_candidate = format!("/Artan/Apps/{}.elf", prog);
    if fs::read_file(&artan_candidate).is_ok() {
        return Some(artan_candidate);
    }

    None
}

/// Waits in foreground on `PID 0` while `pid` executes in Ring 3, streaming its console output live.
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

/// Launches a Ring 3 ELF64 program by name or path (`background = true` when `&` suffix is used).
pub fn launch_elf_command(target: &str, raw_args: &str, sink: &mut dyn ShellSink) -> bool {
    let (clean_args, background) = if let Some(stripped) = raw_args.trim_end().strip_suffix('&') {
        (stripped.trim(), true)
    } else {
        (raw_args.trim(), false)
    };

    let elf_path = match locate_elf_binary(target) {
        Some(p) => p,
        None => return false,
    };

    let ok_green = RgbColor::new(63, 185, 80);
    let warn_amber = RgbColor::new(210, 153, 34);

    match task::elf_loader::spawn_elf_from_vfs(&elf_path, clean_args) {
        Ok((pid, entry)) => {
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
                let _ = writeln!(SinkWriter(sink), "Started '{}' in background (PID={})", elf_path, pid);
            } else {
                wait_foreground_process(pid, sink);
            }
        }
        Err(err) => {
            sink.set_color(warn_amber);
            let _ = writeln!(SinkWriter(sink), "exec error ({}): {}", elf_path, err);
        }
    }
    true
}

/// Executes a single command line and writes output to `sink` and COM1 serial.
pub fn execute_command(line: &str, sink: &mut dyn ShellSink) {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return;
    }

    serial_println!("[SHELL] > {}", trimmed);

    let (cmd, rest) = match trimmed.find(' ') {
        Some(idx) => (&trimmed[..idx], trimmed[idx + 1..].trim()),
        None => (trimmed, ""),
    };

    let text_primary = RgbColor::new(230, 237, 243);
    let ok_green = RgbColor::new(63, 185, 80);
    let dir_cyan = RgbColor::new(88, 166, 255);
    let warn_amber = RgbColor::new(210, 153, 34);

    match cmd {
        "help" => {
            sink.set_color(text_primary);
            let _ = writeln!(
                SinkWriter(sink),
                "FS  : ls [p] | cd [p] | pwd | cat <p> | write <p> <t> | mkdir | rm | sync | disk"
            );
            let _ = writeln!(
                SinkWriter(sink),
                "Apps: run <app> | hello [name] | sysinfo | listdir [path] | note [text|clear]"
            );
            let _ = writeln!(
                SinkWriter(sink),
                "Core: tasks | ring3 | ring3fault | spawn | mem | heaptest | uptime | clear"
            );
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
                return;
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
                return;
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
                return;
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
                return;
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
                return;
            }
            let (app, app_args) = match rest.find(' ') {
                Some(idx) => (&rest[..idx], rest[idx + 1..].trim()),
                None => (rest, ""),
            };
            if !launch_elf_command(app, app_args, sink) {
                sink.set_color(warn_amber);
                let _ = writeln!(SinkWriter(sink), "Application not found: '{}'", app);
            }
        }
        "sync" => match fs::sync() {
            Ok(()) => {
                let io = ahci::io_stats();
                sink.set_color(ok_green);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Disk cache flushed (read={}s, written={}s, flushes={})",
                    io.sectors_read, io.sectors_written, io.flushes
                );
            }
            Err(err) => {
                sink.set_color(warn_amber);
                let _ = writeln!(SinkWriter(sink), "sync error: {}", err);
            }
        },
        "disk" => {
            sink.set_color(text_primary);
            let io = ahci::io_stats();
            if let Some(d) = ahci::disk_info() {
                let _ = writeln!(
                    SinkWriter(sink),
                    "AHCI {:02x}:{:02x}.{} [{:04x}:{:04x}] p{} '{}' ({} MiB) | R:{}s W:{}s",
                    d.pci.bus,
                    d.pci.device,
                    d.pci.function,
                    d.pci.vendor_id,
                    d.pci.device_id,
                    d.port_index,
                    d.model,
                    (d.total_sectors * 512) / (1024 * 1024),
                    io.sectors_read,
                    io.sectors_written
                );
            } else {
                let _ = writeln!(SinkWriter(sink), "AHCI: No SATA disk detected.");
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
                "Tasks={} | CtxSw={} | Syscalls={} | Heartbeats={} | Reaped={}",
                st.active_tasks,
                st.context_switches,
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
                    "  PID {:02} [R{}] {:<15} ticks={:<4} {}",
                    t.pid, t.ring, t.name, t.cpu_ticks, state_desc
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
        "ring3" => match task::user::spawn_demo_user_process("user-demo") {
            Ok(pid) => wait_foreground_process(pid, sink),
            Err(err) => {
                sink.set_color(warn_amber);
                let _ = writeln!(SinkWriter(sink), "Failed to spawn Ring 3 process: {}", err);
            }
        },
        "ring3fault" => match task::user::spawn_fault_user_process("user-gp-test") {
            Ok(pid) => wait_foreground_process(pid, sink),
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
        "uptime" => {
            let (secs, tenths) = timer::uptime_parts();
            sink.set_color(text_primary);
            let _ = writeln!(
                SinkWriter(sink),
                "Uptime: {}.{}s ({} ticks @ 100 Hz, {} keyboard IRQs)",
                secs,
                tenths,
                timer::ticks(),
                keyboard::irq_count()
            );
        }
        "clear" => {
            sink.clear();
        }
        other => {
            if !launch_elf_command(other, rest, sink) {
                sink.set_color(warn_amber);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Unknown command or app '{}'. Type 'help'.",
                    other
                );
            }
        }
    }
}
