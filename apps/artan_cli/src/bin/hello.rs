//! # `/Artan/Apps/hello.artapp` — Artan OS Ring 3 Greeting Utility
//!
//! Standalone Ring 3 executable packaged as `.artapp` and compiled in pure
//! `#![no_std]` Rust using unified `sdk/libartan`.

#![no_std]
#![no_main]

use libartan::{entry_point, getpid, println, read_file};

entry_point!(main);

fn main(args: &str) -> i32 {
    let pid = getpid();
    let target = if args.trim().is_empty() {
        "Onur"
    } else {
        args.trim()
    };

    let mut lang_buf = [0u8; 256];
    let welcome_line = if let Some(n) = read_file("/System/Languages/en-US.txt", &mut lang_buf) {
        let text = core::str::from_utf8(&lang_buf[..n]).unwrap_or("");
        text.lines()
            .find_map(|l| l.strip_prefix("welcome="))
            .map(str::trim)
            .unwrap_or("Welcome to Artan OS!")
    } else {
        "Welcome to Artan OS!"
    };

    println!(
        "[hello.artapp PID={}] Hello {}! ({})",
        pid, target, welcome_line
    );
    0
}
