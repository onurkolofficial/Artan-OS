//! # `/Artan/Apps/hello.artapp` — Artan OS Ring 3 Greeting Utility
//!
//! Standalone Ring 3 executable packaged as `.artapp` and compiled in pure
//! `#![no_std]` Rust using unified `sdk/libartan` and `.artloc` system localization.

#![no_std]
#![no_main]

use libartan::locale::{active_locale, tr_sys};
use libartan::{entry_point, getpid, println};

entry_point!(main);

fn main(args: &str) -> i32 {
    let pid = getpid();
    let target = if args.trim().is_empty() {
        "Onur"
    } else {
        args.trim()
    };

    let locale = active_locale();
    let welcome_line = tr_sys("common.welcome", "Welcome to Artan OS!");

    println!(
        "[hello.artapp PID={} locale={}] Hello {}! ({})",
        pid, locale, target, welcome_line
    );
    0
}
