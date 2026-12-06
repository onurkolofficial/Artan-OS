//! # Artan OS Persistent User Notes Utility (`/Artan/Apps/note.elf`)
//!
//! Ring 3 user-space application demonstrating persistent disk storage across
//! reboots under `/Artan/Users/notes.txt` using `SYS_GET_DATETIME`, `SYS_READ_FILE`,
//! `SYS_WRITE_FILE`, `SYS_REMOVE`, and `SYS_SYNC`.
//!
//! Usage:
//! - `note`         — Displays all saved notes from `/Artan/Users/notes.txt`.
//! - `note <text>`  — Appends a real-time calendar-stamped note and flushes to SATA disk.
//! - `note clear`   — Deletes `/Artan/Users/notes.txt` from disk.

#![no_std]
#![no_main]

use core::fmt::Write;
use libartan::{
    datetime, entry_point, getpid, print, println, read_file, remove, sync, uptime_ms, write_file,
};

const NOTES_PATH: &str = "/Artan/Users/notes.txt";

/// Small fixed-capacity buffer formatter avoiding user-space heap dependency.
struct StackBuf<'a> {
    buf: &'a mut [u8],
    len: usize,
}

impl<'a> StackBuf<'a> {
    fn new(buf: &'a mut [u8], initial_len: usize) -> Self {
        Self {
            buf,
            len: initial_len,
        }
    }
}

impl Write for StackBuf<'_> {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let bytes = s.as_bytes();
        let avail = self.buf.len().saturating_sub(self.len);
        let take = bytes.len().min(avail);
        self.buf[self.len..self.len + take].copy_from_slice(&bytes[..take]);
        self.len += take;
        Ok(())
    }
}

fn main(args: &str) -> i32 {
    let trimmed = args.trim();
    let pid = getpid();
    let mut file_buf = [0u8; 4096];

    if trimmed.eq_ignore_ascii_case("clear") {
        if remove(NOTES_PATH) {
            let _ = sync();
            println!("[note.elf PID={}] Cleared {}", pid, NOTES_PATH);
        } else {
            println!("[note.elf PID={}] No existing notes to clear.", pid);
        }
        return 0;
    }

    if trimmed.is_empty() {
        match read_file(NOTES_PATH, &mut file_buf) {
            Some(n) if n > 0 => {
                if let Ok(text) = core::str::from_utf8(&file_buf[..n]) {
                    println!("[note.elf PID={}] Saved notes ({} B):", pid, n);
                    print!("{}", text);
                    if !text.ends_with('\n') {
                        println!();
                    }
                }
            }
            _ => {
                println!(
                    "[note.elf PID={}] No notes yet. Run: note <mesaj>",
                    pid
                );
            }
        }
        return 0;
    }

    let existing_len = read_file(NOTES_PATH, &mut file_buf).unwrap_or(0).min(3800);
    let mut writer = StackBuf::new(&mut file_buf, existing_len);
    if let Some(dt) = datetime() {
        let _ = writeln!(
            writer,
            "[{:04}-{:02}-{:02} {:02}:{:02}:{:02}] {}",
            dt.year, dt.month, dt.day, dt.hour, dt.minute, dt.second, trimmed
        );
    } else {
        let _ = writeln!(writer, "[{}ms] {}", uptime_ms(), trimmed);
    }
    let final_len = writer.len;

    match write_file(NOTES_PATH, &file_buf[..final_len]) {
        Some(written) => {
            let _ = sync();
            println!(
                "[note.elf PID={}] Persisted to {} ({} B total)",
                pid, NOTES_PATH, written
            );
            0
        }
        None => {
            println!("[note.elf PID={}] ERROR: Failed to write {}", pid, NOTES_PATH);
            1
        }
    }
}

entry_point!(main);
