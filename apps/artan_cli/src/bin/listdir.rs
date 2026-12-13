//! # `/System/Apps/listdir.artapp` — Artan OS Ring 3 Directory Viewer CLI

#![no_std]
#![no_main]

use libartan::{entry_point, getpid, list_dir, print, println};

entry_point!(main);

fn main(args: &str) -> i32 {
    let target = if args.trim().is_empty() {
        "/"
    } else {
        args.trim()
    };

    let mut buf = [0u8; 2048];
    match list_dir(target, &mut buf) {
        Some(len) => {
            println!("[listdir.artapp PID={}] Contents of '{}':", getpid(), target);
            if len == 0 {
                println!("  (empty)");
            } else if let Ok(text) = core::str::from_utf8(&buf[..len]) {
                print!("{}", text);
            }
            0
        }
        None => {
            println!("[listdir.artapp] Directory not found: '{}'", target);
            1
        }
    }
}
