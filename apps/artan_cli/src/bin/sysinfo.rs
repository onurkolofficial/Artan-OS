//! # `/System/Apps/sysinfo.artapp` — Artan OS Ring 3 System Inspector CLI

#![no_std]
#![no_main]

use core::fmt::Write;
use libartan::{datetime, entry_point, getpid, println, read_file, uptime_ms, write_file};

entry_point!(main);

struct BufStr<const N: usize> {
    buf: [u8; N],
    len: usize,
}

impl<const N: usize> BufStr<N> {
    const fn new() -> Self {
        Self { buf: [0; N], len: 0 }
    }
    fn as_bytes(&self) -> &[u8] {
        &self.buf[..self.len]
    }
}

impl<const N: usize> Write for BufStr<N> {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        for &b in s.as_bytes() {
            if self.len < N {
                self.buf[self.len] = b;
                self.len += 1;
            }
        }
        Ok(())
    }
}

fn main(_args: &str) -> i32 {
    let pid = getpid();
    let up_ms = uptime_ms();

    let mut theme_buf = [0u8; 256];
    let theme_name = if let Some(n) = read_file("/System/ui/Themes/artan-ui.cfg", &mut theme_buf) {
        let s = core::str::from_utf8(&theme_buf[..n]).unwrap_or("");
        s.lines()
            .find_map(|l| l.strip_prefix("theme="))
            .unwrap_or("Unknown")
    } else {
        "Unavailable"
    };

    if let Some(dt) = datetime() {
        println!(
            "[sysinfo.artapp v{} PID={}] {:04}-{:02}-{:02} {:02}:{:02}:{:02} | Uptime={}ms | Theme='{}'",
            libartan::ARTAN_OS_VERSION,
            pid,
            dt.year,
            dt.month,
            dt.day,
            dt.hour,
            dt.minute,
            dt.second,
            up_ms,
            theme_name
        );
    } else {
        println!(
            "[sysinfo.artapp v{} PID={}] Uptime={}ms | Theme='{}'",
            libartan::ARTAN_OS_VERSION,
            pid,
            up_ms,
            theme_name
        );
    }

    let mut stamp = BufStr::<160>::new();
    if let Some(dt) = datetime() {
        let _ = writeln!(
            stamp,
            "last_sysinfo_pid={}\ntimestamp={:04}-{:02}-{:02} {:02}:{:02}:{:02}\nuptime_ms={}",
            pid, dt.year, dt.month, dt.day, dt.hour, dt.minute, dt.second, up_ms
        );
    } else {
        let _ = writeln!(stamp, "last_sysinfo_pid={}\nuptime_ms={}", pid, up_ms);
    }
    if write_file("/Data/Temp/last_sysinfo.txt", stamp.as_bytes()).is_some() {
        println!("[sysinfo.artapp] Saved report to /Data/Temp/last_sysinfo.txt");
    }

    0
}
