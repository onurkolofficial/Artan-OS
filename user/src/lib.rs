//! # Artan OS User-Space Runtime & Standard Library (`libartan`)
//!
//! Minimal `#![no_std]` foundation for Ring 3 ELF64 executables running on
//! Artan OS (`CPL = 3`). Wraps the `x86_64` `syscall` ABI (`artan_shared::syscall`)
//! into idiomatic Rust functions, provides `print!` / `println!` macros, and
//! defines the `entry_point!` macro supplying `_start` and `#[panic_handler]`.

#![no_std]

use core::fmt;

pub use artan_shared::syscall::{
    SYSCALL_ERR, SYS_EXIT, SYS_GETPID, SYS_GET_DATETIME, SYS_LIST_DIR, SYS_MKDIR, SYS_READ_FILE,
    SYS_REMOVE, SYS_SLEEP_MS, SYS_SYNC, SYS_UPTIME_MS, SYS_WRITE, SYS_WRITE_FILE, SYS_YIELD,
};
pub use artan_shared::RtcDateTime;

/// Invokes a 0-argument Artan OS system call (`rax = num`).
#[inline]
pub fn syscall0(num: u64) -> u64 {
    let ret: u64;
    unsafe {
        core::arch::asm!(
            "syscall",
            inlateout("rax") num => ret,
            lateout("rcx") _,
            lateout("r11") _,
            options(nostack, preserves_flags)
        );
    }
    ret
}

/// Invokes a 1-argument Artan OS system call (`rax = num, rdi = a0`).
#[inline]
pub fn syscall1(num: u64, a0: u64) -> u64 {
    let ret: u64;
    unsafe {
        core::arch::asm!(
            "syscall",
            inlateout("rax") num => ret,
            in("rdi") a0,
            lateout("rcx") _,
            lateout("r11") _,
            options(nostack, preserves_flags)
        );
    }
    ret
}

/// Invokes a 2-argument Artan OS system call (`rax = num, rdi = a0, rsi = a1`).
#[inline]
pub fn syscall2(num: u64, a0: u64, a1: u64) -> u64 {
    let ret: u64;
    unsafe {
        core::arch::asm!(
            "syscall",
            inlateout("rax") num => ret,
            in("rdi") a0,
            in("rsi") a1,
            lateout("rcx") _,
            lateout("r11") _,
            options(nostack, preserves_flags)
        );
    }
    ret
}

/// Invokes a 4-argument Artan OS system call (`rdi = a0, rsi = a1, rdx = a2, r10 = a3`).
#[inline]
pub fn syscall4(num: u64, a0: u64, a1: u64, a2: u64, a3: u64) -> u64 {
    let ret: u64;
    unsafe {
        core::arch::asm!(
            "syscall",
            inlateout("rax") num => ret,
            in("rdi") a0,
            in("rsi") a1,
            in("rdx") a2,
            in("r10") a3,
            lateout("rcx") _,
            lateout("r11") _,
            options(nostack, preserves_flags)
        );
    }
    ret
}

/// Writes UTF-8 string `s` to the Artan OS console via `SYS_WRITE`.
pub fn write_str(s: &str) {
    let bytes = s.as_bytes();
    let mut offset = 0usize;
    while offset < bytes.len() {
        let chunk = (bytes.len() - offset).min(256);
        let _ = syscall2(
            SYS_WRITE,
            unsafe { bytes.as_ptr().add(offset) } as u64,
            chunk as u64,
        );
        offset += chunk;
    }
}

/// Yields the calling process's remaining time slice via `SYS_YIELD`.
#[inline]
pub fn yield_now() {
    let _ = syscall0(SYS_YIELD);
}

/// Sleeps the calling process for `ms` milliseconds via `SYS_SLEEP_MS`.
#[inline]
pub fn sleep_ms(ms: u64) {
    let _ = syscall1(SYS_SLEEP_MS, ms);
}

/// Returns the calling process's `PID` via `SYS_GETPID`.
#[inline]
pub fn getpid() -> u64 {
    syscall0(SYS_GETPID)
}

/// Returns monotonic system uptime in milliseconds via `SYS_UPTIME_MS`.
#[inline]
pub fn uptime_ms() -> u64 {
    syscall0(SYS_UPTIME_MS)
}

/// Reads up to `out_buf.len()` bytes from `path` in the Artan OS VFS via `SYS_READ_FILE`.
pub fn read_file(path: &str, out_buf: &mut [u8]) -> Option<usize> {
    let res = syscall4(
        SYS_READ_FILE,
        path.as_ptr() as u64,
        path.len() as u64,
        out_buf.as_mut_ptr() as u64,
        out_buf.len() as u64,
    );
    if res == SYSCALL_ERR {
        None
    } else {
        Some(res as usize)
    }
}

/// Writes `data` to `path` inside Artan OS's writable VFS (`/Data/*`, `/Artan/*`) via `SYS_WRITE_FILE`.
pub fn write_file(path: &str, data: &[u8]) -> Option<usize> {
    let res = syscall4(
        SYS_WRITE_FILE,
        path.as_ptr() as u64,
        path.len() as u64,
        data.as_ptr() as u64,
        data.len() as u64,
    );
    if res == SYSCALL_ERR {
        None
    } else {
        Some(res as usize)
    }
}

/// Formats the directory listing of `path` into `out_buf` via `SYS_LIST_DIR`.
pub fn list_dir(path: &str, out_buf: &mut [u8]) -> Option<usize> {
    let res = syscall4(
        SYS_LIST_DIR,
        path.as_ptr() as u64,
        path.len() as u64,
        out_buf.as_mut_ptr() as u64,
        out_buf.len() as u64,
    );
    if res == SYSCALL_ERR {
        None
    } else {
        Some(res as usize)
    }
}

/// Creates a directory at `path` via `SYS_MKDIR`.
pub fn create_dir(path: &str) -> bool {
    syscall2(SYS_MKDIR, path.as_ptr() as u64, path.len() as u64) == 0
}

/// Removes a file or empty directory at `path` via `SYS_REMOVE`.
pub fn remove(path: &str) -> bool {
    syscall2(SYS_REMOVE, path.as_ptr() as u64, path.len() as u64) == 0
}

/// Flushes persistent storage caches to disk via `SYS_SYNC`.
pub fn sync() -> bool {
    syscall0(SYS_SYNC) == 0
}

/// Queries the current local wall-clock date and time via `SYS_GET_DATETIME`.
pub fn datetime() -> Option<RtcDateTime> {
    let mut dt = RtcDateTime {
        year: 2026,
        month: 1,
        day: 1,
        hour: 0,
        minute: 0,
        second: 0,
        weekday: 4,
        tz_offset_mins: 0,
        _pad: 0,
    };
    if syscall1(SYS_GET_DATETIME, (&mut dt as *mut RtcDateTime) as u64) == 0 {
        Some(dt)
    } else {
        None
    }
}

/// Terminates the calling Ring 3 process with `exit_code` via `SYS_EXIT`.
pub fn exit(exit_code: i32) -> ! {
    let _ = syscall1(SYS_EXIT, exit_code as i64 as u64);
    loop {
        core::hint::spin_loop();
    }
}

/// Stateless formatted console writer backed by [`write_str`].
pub struct ConsoleOut;

impl fmt::Write for ConsoleOut {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        write_str(s);
        Ok(())
    }
}

/// Prints formatted text to the Artan OS console from Ring 3.
#[macro_export]
macro_rules! print {
    ($($arg:tt)*) => {{
        use core::fmt::Write;
        let _ = write!($crate::ConsoleOut, $($arg)*);
    }};
}

/// Prints a line of formatted text to the Artan OS console from Ring 3.
#[macro_export]
macro_rules! println {
    () => {
        $crate::print!("\n");
    };
    ($($arg:tt)*) => {{
        use core::fmt::Write;
        let _ = write!($crate::ConsoleOut, $($arg)*);
        let _ = write!($crate::ConsoleOut, "\n");
    }};
}

/// Declares the ELF64 `_start` entry point and panic handler for an Artan OS Ring 3 binary.
///
/// The user entry function must match `fn main(args: &str) -> i32`.
#[macro_export]
macro_rules! entry_point {
    ($main_fn:path) => {
        #[link_section = ".text._start"]
        #[no_mangle]
        pub extern "sysv64" fn _start(arg_ptr: *const u8, arg_len: usize) -> ! {
            let args = if arg_ptr.is_null() || arg_len == 0 {
                ""
            } else {
                let raw = unsafe { core::slice::from_raw_parts(arg_ptr, arg_len) };
                core::str::from_utf8(raw).unwrap_or("")
            };
            let code: i32 = $main_fn(args);
            $crate::exit(code);
        }

        #[panic_handler]
        fn panic(info: &core::panic::PanicInfo) -> ! {
            $crate::println!("[User Panic] {}", info);
            $crate::exit(-1);
        }
    };
}
