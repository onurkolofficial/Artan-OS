//! # `/Artan/Apps/crashtest.artapp` — Artan OS Crash Isolation Test Utility
//!
//! Ring 3 (`CPL = 3`) diagnostic binary that intentionally triggers selectable
//! faults to verify Artan OS's hardware crash isolation, `SYS_REPORT_CRASH`
//! panic reporting, persistent `/Data/Logs/crashes/*.log` generation, and the
//! graphical Artan 1.0 Crash Feedback Dialog without harming the kernel or desktop.
//!
//! Usage:
//! - `crashtest pf`    (default) — dereference unmapped address `0xDEAD_BEE0` (`#PF`)
//! - `crashtest div0`  — integer divide by zero (`#DE`)
//! - `crashtest ud`    — invalid opcode `ud2` (`#UD`)
//! - `crashtest panic` — Rust `panic!()` reported via `SYS_REPORT_CRASH`

#![no_std]
#![no_main]

use libartan as artan;

artan::entry_point!(main);

fn main(args: &str) -> i32 {
    let mode = args.trim();
    let pid = artan::getpid();
    artan::println!(
        "[crashtest] PID={} running intentional fault mode='{}'",
        pid,
        if mode.is_empty() { "pf" } else { mode }
    );

    match mode {
        "panic" => {
            panic!("Intentional Ring 3 panic verification (crashtest)");
        }
        "div0" => unsafe {
            let zero: u64 = 0;
            core::arch::asm!(
                "xor edx, edx",
                "mov eax, 1",
                "div rcx",
                in("rcx") zero,
                options(noreturn)
            );
        },
        "ud" => unsafe {
            core::arch::asm!("ud2", options(noreturn));
        },
        _ => unsafe {
            core::arch::asm!(
                "mov rax, [rax]",
                in("rax") 0x0000_0000_DEAD_BEE0u64,
                options(noreturn)
            );
        },
    }
}
