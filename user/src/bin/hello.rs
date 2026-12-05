//! # `/Artan/Apps/hello.elf` — Artan OS Ring 3 Greeting Application
//!
//! Standalone ELF64 executable compiled in pure `#![no_std]` Rust and loaded
//! dynamically from VFS (`/Artan/Apps/hello.elf`) into an isolated Ring 3 `CR3`.

#![no_std]
#![no_main]

use libartan::{entry_point, getpid, println, read_file};

entry_point!(main);

/// Entry function invoked by `libartan::_start` with command-line arguments.
fn main(args: &str) -> i32 {
    let pid = getpid();
    let target = if args.trim().is_empty() {
        "Onur"
    } else {
        args.trim()
    };

    // Read localized welcome string from `/System/Languages/tr-TR.txt` via VFS syscall.
    let mut lang_buf = [0u8; 256];
    let welcome_line = if let Some(n) = read_file("/System/Languages/tr-TR.txt", &mut lang_buf) {
        let text = core::str::from_utf8(&lang_buf[..n]).unwrap_or("");
        text.lines()
            .find_map(|l| l.strip_prefix("welcome="))
            .unwrap_or("Artan OS'a Hos Geldiniz!")
    } else {
        "Artan OS'a Hos Geldiniz!"
    };

    println!(
        "[hello.elf PID={}] Merhaba {}! ({})",
        pid, target, welcome_line
    );
    0
}
