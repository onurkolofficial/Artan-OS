//! # Two-Tier Crash Protection & Feedback Subsystem (`kernel/src/crash.rs`)
//!
//! Protects Artan OS across both privilege levels (Phase 14B):
//! - **Tier 1 (Ring 0 Kernel Recovery Screen):** Zero-allocation, lock-free direct
//!   GOP framebuffer recovery UI shown on fatal kernel panics or Ring 0 CPU exceptions,
//!   with COM1 serial diagnostics and direct PS/2 `[R] Reboot` / `[S] Power Off`.
//! - **Tier 2 (Ring 3 Application Crash Isolation & Feedback):** Captures Ring 3 CPU
//!   exceptions (`#PF`, `#GP`, `#DE`, `#UD`, etc.) and Rust `panic!` reports submitted
//!   via `SYS_REPORT_CRASH`, queues them lock-safely for the `PID 0` desktop loop,
//!   persists structured crash logs to `/Data/Logs/crashes/`, and triggers the Artan
//!   Crash Feedback Dialog with **Restart** and **Close** actions.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::{self, Write};
use core::panic::PanicInfo;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use artan_shared::{FramebufferInfo, PixelFormat};

use crate::arch::idt::InterruptFrame;
use crate::arch::power;
use crate::drivers::{rtc, timer};
use crate::font::{glyph_16_for, GLYPH_HEIGHT_16, GLYPH_WIDTH};
use crate::framebuffer::RgbColor;
use crate::fs;
use crate::io::inb;
use crate::serial_println;
use crate::sync::IrqSpinLock;

/// Directory where system & Ring 3 crash dumps (`crash*`) are persisted on SATA/FAT storage.
pub const CRASH_LOG_DIR: &str = crate::constants::PATH.DIR.SYSTEM_LOGS;

/// Returns `true` when `filename` matches the canonical `crash*` crash dump naming convention.
#[inline]
pub fn is_crash_log_file(filename: &str) -> bool {
    filename.len() >= 5 && filename[..5].eq_ignore_ascii_case("crash")
}

/// Maximum queued Ring 3 crash reports waiting for UI display.
const MAX_PENDING_CRASHES: usize = 8;

/// Static copy of `BootInfo::framebuffer` written once at early boot (lock-free read on Ring 0 fatal trap).
static mut KERNEL_FB: Option<FramebufferInfo> = None;

/// Re-entrancy guard preventing recursive kernel panic screen draws.
static IN_KERNEL_PANIC: AtomicBool = AtomicBool::new(false);

/// Total number of isolated Ring 3 application crashes captured since boot.
static TOTAL_APP_CRASHES: AtomicU64 = AtomicU64::new(0);

/// Classification of an isolated Ring 3 application failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum CrashKind {
    CpuException,
    RustPanic,
}

impl CrashKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::CpuException => "Hardware Exception",
            Self::RustPanic => "Application Panic",
        }
    }
}

/// Structured crash record for a Ring 3 application, consumed by `PID 0` to persist logs and display UI feedback.
#[derive(Debug, Clone)]
pub struct CrashReport {
    pub pid: u64,
    pub app_name: String,
    pub exec_path: String,
    pub cmdline_args: String,
    pub kind: CrashKind,
    pub reason: String,
    pub detail: String,
    pub registers: String,
    pub uptime_ticks: u64,
    pub log_path: Option<String>,
}

static PENDING_CRASHES: IrqSpinLock<Vec<CrashReport>> = IrqSpinLock::new(Vec::new());

/// Registers the UEFI GOP framebuffer during early `kernel_main` so Ring 0 traps can render a Recovery Screen.
pub fn register_framebuffer(fb: FramebufferInfo) {
    unsafe {
        KERNEL_FB = Some(fb);
    }
}

/// Returns total isolated Ring 3 application crashes observed since boot.
#[allow(dead_code)]
pub fn total_app_crashes() -> u64 {
    TOTAL_APP_CRASHES.load(Ordering::Relaxed)
}

// ============================================================================
// Tier 2: Ring 3 Application Crash Recording & Persistence
// ============================================================================

/// Enqueues a Ring 3 CPU exception (`#PF`, `#GP`, `#DE`, `#UD`, ...) for desktop crash reporting.
///
/// Safe to call from `kill_faulting_user_task`: performs no VFS/disk I/O inside the ISR.
pub fn record_user_exception(
    pid: u64,
    app_name: String,
    exec_path: String,
    cmdline_args: String,
    exc_name: &str,
    frame: &InterruptFrame,
    cr2: u64,
) {
    TOTAL_APP_CRASHES.fetch_add(1, Ordering::Relaxed);
    let ticks = timer::ticks();

    let detail = if frame.vector == 14 {
        format!(
            "RIP=0x{:08X}  CR2=0x{:08X}  ERR=0x{:X}",
            frame.rip, cr2, frame.error_code
        )
    } else {
        format!(
            "RIP=0x{:08X}  VEC={}  ERR=0x{:X}",
            frame.rip, frame.vector, frame.error_code
        )
    };

    let registers = format!(
        "RIP=0x{:016X}  RSP=0x{:016X}  RBP=0x{:016X}\n\
         RAX=0x{:016X}  RBX=0x{:016X}  RCX=0x{:016X}  RDX=0x{:016X}\n\
         RSI=0x{:016X}  RDI=0x{:016X}  RFLAGS=0x{:016X}  CR2=0x{:016X}",
        frame.rip,
        frame.rsp,
        frame.rbp,
        frame.rax,
        frame.rbx,
        frame.rcx,
        frame.rdx,
        frame.rsi,
        frame.rdi,
        frame.rflags,
        cr2
    );

    let report = CrashReport {
        pid,
        app_name,
        exec_path,
        cmdline_args,
        kind: CrashKind::CpuException,
        reason: String::from(exc_name),
        detail,
        registers,
        uptime_ticks: ticks,
        log_path: None,
    };

    enqueue_report(report);
}

/// Enqueues a structured Ring 3 Rust `panic!` report received via `SYS_REPORT_CRASH`.
pub fn record_user_panic(
    pid: u64,
    app_name: String,
    exec_path: String,
    cmdline_args: String,
    message: &str,
) {
    TOTAL_APP_CRASHES.fetch_add(1, Ordering::Relaxed);
    let ticks = timer::ticks();

    let clean_msg = message.trim();
    let summary = if clean_msg.is_empty() {
        String::from("Unhandled application panic")
    } else {
        String::from(clean_msg)
    };

    serial_println!(
        "[CRASH] Ring 3 panic in '{}' (PID={}): {}",
        app_name,
        pid,
        summary
    );

    let report = CrashReport {
        pid,
        app_name,
        exec_path,
        cmdline_args,
        kind: CrashKind::RustPanic,
        reason: String::from("Application Panic"),
        detail: summary,
        registers: String::new(),
        uptime_ticks: ticks,
        log_path: None,
    };

    enqueue_report(report);
}

fn enqueue_report(report: CrashReport) {
    let mut q = PENDING_CRASHES.lock();
    if q.len() >= MAX_PENDING_CRASHES {
        q.remove(0);
    }
    q.push(report);
}

/// Polls the next pending Ring 3 crash report from `PID 0`, persists a structured crash log
/// under `/Data/Logs/crashes/`, and returns the enriched [`CrashReport`] for the UI dialog.
pub fn poll_pending_crash() -> Option<CrashReport> {
    let mut report = {
        let mut q = PENDING_CRASHES.lock();
        if q.is_empty() {
            return None;
        }
        q.remove(0)
    };

    if let Some(path) = persist_crash_log(&report) {
        serial_println!("[CRASH] Saved crash report to '{}'.", path);
        report.log_path = Some(path);
    }

    Some(report)
}

/// Derives a clean `{app.id}` folder name for `/Data/Logs/{app.id}/log.txt` from a crash report.
fn resolve_crash_app_id(report: &CrashReport) -> Option<String> {
    if !report.exec_path.is_empty() {
        if let Some(pkg) = crate::task::artapp::installed_apps()
            .into_iter()
            .find(|p| p.path.eq_ignore_ascii_case(&report.exec_path))
        {
            if !pkg.manifest.id.is_empty() {
                return Some(pkg.manifest.id);
            }
        }
        let fname = report.exec_path.rsplit('/').next().unwrap_or("");
        let stem = fname
            .strip_suffix(".artapp")
            .or_else(|| fname.strip_suffix(".ARTAPP"))
            .or_else(|| fname.strip_suffix(".elf"))
            .or_else(|| fname.strip_suffix(".ELF"))
            .unwrap_or(fname);
        if !stem.is_empty() {
            return Some(format!("artan.{}", stem.to_ascii_lowercase()));
        }
    }
    None
}

/// Appends a single timestamped crash entry to `/Data/Logs/{app.id}/log.txt`.
fn append_app_crash_log(app_id: &str, dt: &rtc::RtcDateTime, report: &CrashReport, sys_log_path: &str) {
    let logs_root = crate::constants::PATH.DIR.DATA_LOGS;
    let app_log_dir = format!("{}/{}", logs_root, app_id);
    let app_log_path = format!("{}/log.txt", app_log_dir);
    let _ = fs::create_dir(crate::constants::PATH.DIR.DATA_ROOT);
    let _ = fs::create_dir(logs_root);
    let _ = fs::create_dir(&app_log_dir);

    let mut content = fs::read_file(&app_log_path)
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
        .unwrap_or_default();
    if content.len() > 24 * 1024 {
        let trim_at = content.len() - 16 * 1024;
        if let Some(nl) = content[trim_at..].find('\n') {
            content = String::from(&content[trim_at + nl + 1..]);
        } else {
            content.clear();
        }
    }
    let _ = writeln!(
        content,
        "[{:04}-{:02}-{:02} {:02}:{:02}:{:02}] [CRASH] PID={} {} — {} ({}) [dump: {}]",
        dt.year,
        dt.month,
        dt.day,
        dt.hour,
        dt.minute,
        dt.second,
        report.pid,
        report.kind.as_str(),
        report.reason,
        report.detail,
        sys_log_path
    );
    let _ = fs::write_file(&app_log_path, content.as_bytes());
}

/// Writes a structured crash report file to `/Data/Logs/System/crash_pid<N>_<ticks>.log`
/// and appends a summary line to `/Data/Logs/{app.id}/log.txt`.
fn persist_crash_log(report: &CrashReport) -> Option<String> {
    let _ = fs::create_dir(crate::constants::PATH.DIR.DATA_ROOT);
    let _ = fs::create_dir(crate::constants::PATH.DIR.DATA_LOGS);
    let _ = fs::create_dir(CRASH_LOG_DIR);

    let dt = rtc::now_local();
    let filename = format!(
        "{}/crash_pid{}_{}.log",
        CRASH_LOG_DIR, report.pid, report.uptime_ticks
    );

    let mut body = String::new();
    let _ = writeln!(body, "=== Artan OS Application Crash Report ===");
    let _ = writeln!(
        body,
        "Timestamp : {:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        dt.year, dt.month, dt.day, dt.hour, dt.minute, dt.second
    );
    let _ = writeln!(body, "Uptime    : {} ms", report.uptime_ticks * 10);
    let _ = writeln!(body, "App Name  : {}", report.app_name);
    let _ = writeln!(body, "PID       : {}", report.pid);
    if !report.exec_path.is_empty() {
        let _ = writeln!(body, "Binary    : {}", report.exec_path);
    }
    if !report.cmdline_args.is_empty() {
        let _ = writeln!(body, "Arguments : {}", report.cmdline_args);
    }
    let _ = writeln!(body, "Kind      : {}", report.kind.as_str());
    let _ = writeln!(body, "Reason    : {}", report.reason);
    let _ = writeln!(body, "Detail    : {}", report.detail);
    if !report.registers.is_empty() {
        let _ = writeln!(body, "\n--- CPU Registers ---");
        let _ = writeln!(body, "{}", report.registers);
    }
    let _ = writeln!(body, "=========================================");

    match fs::write_file(&filename, body.as_bytes()) {
        Ok(()) => {
            if let Some(app_id) = resolve_crash_app_id(report) {
                append_app_crash_log(&app_id, &dt, report, &filename);
            }
            let _ = fs::sync();
            Some(filename)
        }
        Err(err) => {
            serial_println!("[CRASH] Warning: could not persist '{}': {}", filename, err);
            None
        }
    }
}

// ============================================================================
// Tier 1: Zero-Alloc, Lock-Free Ring 0 Kernel Recovery Screen
// ============================================================================

/// Fixed-capacity stack string buffer (`impl core::fmt::Write`) with zero heap allocation.
struct StackBuf<const N: usize> {
    buf: [u8; N],
    len: usize,
}

impl<const N: usize> StackBuf<N> {
    const fn new() -> Self {
        Self {
            buf: [0u8; N],
            len: 0,
        }
    }

    fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }
}

impl<const N: usize> fmt::Write for StackBuf<N> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let bytes = s.as_bytes();
        let avail = N.saturating_sub(self.len);
        let mut take = bytes.len().min(avail);
        // Avoid splitting a multi-byte UTF-8 codepoint at buffer end.
        while take > 0 && !s.is_char_boundary(take) {
            take -= 1;
        }
        self.buf[self.len..self.len + take].copy_from_slice(&bytes[..take]);
        self.len += take;
        Ok(())
    }
}

/// Direct lock-free GOP VRAM painter for the Tier 1 Kernel Recovery Screen.
struct DirectFb {
    info: FramebufferInfo,
}

impl DirectFb {
    fn from_registered() -> Option<Self> {
        let info = unsafe { KERNEL_FB }?;
        if !info.is_available() || info.pixel_format == PixelFormat::Unknown {
            return None;
        }
        Some(Self { info })
    }

    #[inline]
    fn width(&self) -> usize {
        self.info.width as usize
    }

    #[inline]
    fn height(&self) -> usize {
        self.info.height as usize
    }

    fn fill_rect(&self, x: usize, y: usize, w: usize, h: usize, color: RgbColor) {
        let max_x = (x.saturating_add(w)).min(self.width());
        let max_y = (y.saturating_add(h)).min(self.height());
        let encoded = color.encode(self.info.pixel_format);
        let stride = self.info.pixels_per_scanline as usize;
        let ptr = self.info.base_address as *mut u32;

        for py in y..max_y {
            let row_base = py * stride;
            for px in x..max_x {
                let off = row_base + px;
                if off * 4 + 4 <= self.info.size_bytes {
                    unsafe {
                        ptr.add(off).write_volatile(encoded);
                    }
                }
            }
        }
    }

    fn stroke_rect(&self, x: usize, y: usize, w: usize, h: usize, color: RgbColor) {
        if w < 2 || h < 2 {
            return;
        }
        self.fill_rect(x, y, w, 1, color);
        self.fill_rect(x, y + h - 1, w, 1, color);
        self.fill_rect(x, y, 1, h, color);
        self.fill_rect(x + w - 1, y, 1, h, color);
    }

    fn draw_char_16(&self, x: usize, y: usize, ch: char, fg: RgbColor, scale: usize) {
        let glyph = glyph_16_for(ch);
        let encoded = fg.encode(self.info.pixel_format);
        let stride = self.info.pixels_per_scanline as usize;
        let ptr = self.info.base_address as *mut u32;
        let max_w = self.width();
        let max_h = self.height();

        for (row, &bits) in glyph.iter().enumerate() {
            if bits == 0 {
                continue;
            }
            for col in 0..GLYPH_WIDTH {
                if ((bits >> (7 - col)) & 1) == 0 {
                    continue;
                }
                for sy in 0..scale {
                    let py = y + row * scale + sy;
                    if py >= max_h {
                        continue;
                    }
                    let row_base = py * stride;
                    for sx in 0..scale {
                        let px = x + col * scale + sx;
                        if px >= max_w {
                            continue;
                        }
                        let off = row_base + px;
                        if off * 4 + 4 <= self.info.size_bytes {
                            unsafe {
                                ptr.add(off).write_volatile(encoded);
                            }
                        }
                    }
                }
            }
        }
    }

    fn draw_text(&self, mut x: usize, y: usize, text: &str, fg: RgbColor, scale: usize) {
        let adv = (GLYPH_WIDTH + 1) * scale;
        let max_x = self.width();
        for ch in text.chars() {
            if x + adv > max_x {
                break;
            }
            if ch != ' ' {
                self.draw_char_16(x, y, ch, fg, scale);
            }
            x += adv;
        }
    }

    fn draw_wrapped(
        &self,
        x: usize,
        mut y: usize,
        max_w: usize,
        max_lines: usize,
        text: &str,
        fg: RgbColor,
    ) -> usize {
        let char_w = GLYPH_WIDTH + 1;
        let max_cols = (max_w / char_w).max(16);
        let line_h = GLYPH_HEIGHT_16 + 4;
        let mut lines_drawn = 0usize;

        for raw_line in text.lines() {
            let mut col = 0usize;
            let mut cx = x;
            for ch in raw_line.chars() {
                if lines_drawn >= max_lines {
                    return y;
                }
                if col >= max_cols {
                    y += line_h;
                    cx = x;
                    col = 0;
                    lines_drawn += 1;
                    if lines_drawn >= max_lines {
                        return y;
                    }
                }
                if ch != ' ' {
                    self.draw_char_16(cx, y, ch, fg, 1);
                }
                cx += char_w;
                col += 1;
            }
            y += line_h;
            lines_drawn += 1;
        }
        y
    }
}

fn draw_recovery_shell(title: &str, subtitle: &str, body_lines: &[&str]) {
    let Some(fb) = DirectFb::from_registered() else {
        return;
    };

    let bg = RgbColor::new(11, 16, 32);
    let card_bg = RgbColor::new(19, 27, 46);
    let card_border = RgbColor::new(51, 65, 85);
    let crimson = RgbColor::new(239, 68, 68);
    let text_hi = RgbColor::new(241, 245, 249);
    let text_muted = RgbColor::new(148, 163, 184);
    let accent = RgbColor::new(56, 189, 248);

    let sw = fb.width();
    let sh = fb.height();
    fb.fill_rect(0, 0, sw, sh, bg);
    fb.fill_rect(0, 0, sw, 6, crimson);

    let card_w = sw.saturating_sub(80).min(1080);
    let card_h = sh.saturating_sub(64).min(620);
    let cx = (sw.saturating_sub(card_w)) / 2;
    let cy = (sh.saturating_sub(card_h)) / 2;

    fb.fill_rect(cx, cy, card_w, card_h, card_bg);
    fb.stroke_rect(cx, cy, card_w, card_h, card_border);
    fb.fill_rect(cx, cy, 5, card_h, crimson);

    // Header badge & title
    fb.fill_rect(cx + 28, cy + 28, 36, 36, crimson);
    fb.draw_char_16(cx + 38, cy + 30, '!', text_hi, 2);
    fb.draw_text(cx + 78, cy + 24, title, text_hi, 2);
    fb.draw_text(cx + 78, cy + 62, subtitle, text_muted, 1);

    fb.fill_rect(cx + 28, cy + 92, card_w.saturating_sub(56), 1, card_border);

    let mut y = cy + 112;
    let text_max_w = card_w.saturating_sub(64);
    for (idx, line) in body_lines.iter().enumerate() {
        if line.is_empty() {
            y += 10;
            continue;
        }
        let col = if idx == 0 { accent } else { text_hi };
        y = fb.draw_wrapped(cx + 32, y, text_max_w, 16, line, col);
        if y + 56 >= cy + card_h {
            break;
        }
    }

    // Footer action bar
    let footer_y = cy + card_h - 54;
    fb.fill_rect(cx + 28, footer_y - 12, card_w.saturating_sub(56), 1, card_border);
    fb.draw_text(
        cx + 32,
        footer_y,
        "[R] Reboot System    [S] Power Off    (Full trace sent to COM1 serial)",
        accent,
        1,
    );
}

/// Polls raw PS/2 port `0x64`/`0x60` for `[R]` (Reboot) or `[S]` (Shutdown) with interrupts off.
fn recovery_wait_loop() -> ! {
    loop {
        unsafe {
            let status = inb(0x64);
            // Output buffer full (bit 0) and NOT mouse data (bit 5 == 0).
            if (status & 0x01) != 0 && (status & 0x20) == 0 {
                let scancode = inb(0x60);
                match scancode {
                    0x13 => power::reboot_immediate(),   // 'R' key
                    0x1F => power::shutdown_immediate(), // 'S' key
                    _ => {}
                }
            }
            core::hint::spin_loop();
        }
    }
}

#[inline]
fn read_cr3() -> u64 {
    let cr3: u64;
    unsafe {
        core::arch::asm!("mov {}, cr3", out(reg) cr3, options(nomem, nostack, preserves_flags));
    }
    cr3
}

#[inline]
fn read_rbp() -> u64 {
    let rbp: u64;
    unsafe {
        core::arch::asm!("mov {}, rbp", out(reg) rbp, options(nomem, nostack, preserves_flags));
    }
    rbp
}

/// Zero-allocation, lock-free validated Ring 0 `RBP` frame-pointer stack backtrace walker.
/// Probes every frame address via `vmm::is_mapped_lockfree` before dereferencing so it never
/// triggers a nested page fault on unmapped guard pages or corrupted frame pointers.
fn collect_kernel_backtrace(start_rbp: u64, out: &mut [u64; 8]) -> usize {
    let mut rbp = start_rbp;
    let mut count = 0usize;

    while count < out.len() {
        if rbp < 0xFFFF_8000_0000_0000 || (rbp & 7) != 0 {
            break;
        }
        let Some(ret_addr_ptr) = rbp.checked_add(8) else {
            break;
        };
        if rbp.checked_add(16).is_none() {
            break;
        }
        if !crate::memory::vmm::is_mapped_lockfree(rbp)
            || !crate::memory::vmm::is_mapped_lockfree(ret_addr_ptr)
        {
            break;
        }

        let next_rbp = unsafe { *(rbp as *const u64) };
        let ret_rip = unsafe { *(ret_addr_ptr as *const u64) };
        if ret_rip >= 0xFFFF_8000_0000_0000 {
            out[count] = ret_rip;
            count += 1;
        }
        if next_rbp <= rbp || next_rbp.saturating_sub(rbp) > 256 * 1024 {
            break;
        }
        rbp = next_rbp;
    }

    count
}

fn format_backtrace(frames: &[u64], count: usize, buf: &mut StackBuf<320>) {
    let _ = write!(buf, "Backtrace (RBP):");
    if count == 0 {
        let _ = write!(buf, " <unavailable>");
        return;
    }
    for (i, &rip) in frames[..count].iter().enumerate() {
        if i % 4 == 0 {
            let _ = write!(buf, "\n  ");
        } else {
            let _ = write!(buf, "  ");
        }
        let _ = write!(buf, "#{}=0x{:016X}", i, rip);
    }
}

/// Renders the zero-alloc Ring 0 Kernel Recovery Screen for a Rust `#[panic_handler]` panic and awaits `[R]`/`[S]`.
pub fn show_kernel_panic_screen(info: &PanicInfo) -> ! {
    unsafe {
        core::arch::asm!("cli", options(nomem, nostack, preserves_flags));
    }

    if IN_KERNEL_PANIC.swap(true, Ordering::SeqCst) {
        loop {
            unsafe {
                core::arch::asm!("cli; hlt", options(nomem, nostack, preserves_flags));
            }
        }
    }

    // Halt all sibling SMP cores immediately so no AP writes to VRAM or memory mid-panic.
    crate::drivers::apic::halt_other_cpus();

    let mut bt = [0u64; 8];
    let bt_len = collect_kernel_backtrace(read_rbp(), &mut bt);
    let mut bt_buf = StackBuf::<320>::new();
    format_backtrace(&bt, bt_len, &mut bt_buf);
    if bt_len > 0 {
        crate::serial_panic_println!("[KERNEL] {}", bt_buf.as_str());
    }

    let mut loc_buf = StackBuf::<160>::new();
    if let Some(loc) = info.location() {
        let _ = write!(
            loc_buf,
            "Location : {}:{}:{}",
            loc.file(),
            loc.line(),
            loc.column()
        );
    } else {
        let _ = write!(loc_buf, "Location : <unknown>");
    }

    let mut msg_buf = StackBuf::<512>::new();
    let _ = write!(msg_buf, "Message  : {}", info.message());

    let mut meta_buf = StackBuf::<160>::new();
    let _ = write!(
        meta_buf,
        "CPU #{}   Active PID: {}   CR3: 0x{:016X}   Uptime: {} ms",
        crate::drivers::apic::current_cpu_index(),
        crate::task::current_pid(),
        read_cr3(),
        timer::ticks() * 10
    );

    draw_recovery_shell(
        "ARTAN OS - KERNEL RECOVERY",
        "A fatal Ring 0 kernel panic occurred. All sibling cores halted safely.",
        &[
            "ERROR TYPE: KERNEL_PANIC (Ring 0)",
            meta_buf.as_str(),
            loc_buf.as_str(),
            "",
            msg_buf.as_str(),
            "",
            bt_buf.as_str(),
        ],
    );

    recovery_wait_loop();
}

/// Renders the zero-alloc Ring 0 Kernel Recovery Screen for an unhandled Ring 0 CPU exception and awaits `[R]`/`[S]`.
pub fn show_kernel_exception_screen(exc_name: &str, f: &InterruptFrame, cr2: u64) -> ! {
    unsafe {
        core::arch::asm!("cli", options(nomem, nostack, preserves_flags));
    }

    if IN_KERNEL_PANIC.swap(true, Ordering::SeqCst) {
        loop {
            unsafe {
                core::arch::asm!("cli; hlt", options(nomem, nostack, preserves_flags));
            }
        }
    }

    // Halt all sibling SMP cores immediately so no AP writes to VRAM or memory mid-exception.
    crate::drivers::apic::halt_other_cpus();

    let cr3 = read_cr3();
    let mut bt = [0u64; 8];
    let bt_len = collect_kernel_backtrace(f.rbp, &mut bt);
    let mut bt_buf = StackBuf::<320>::new();
    format_backtrace(&bt, bt_len, &mut bt_buf);
    if bt_len > 0 {
        crate::serial_panic_println!("[KERNEL] {}", bt_buf.as_str());
    }

    let mut err_buf = StackBuf::<160>::new();
    let _ = write!(
        err_buf,
        "EXCEPTION: {} (vec={}, err=0x{:X}, CPU #{}, PID={})",
        exc_name,
        f.vector,
        f.error_code,
        crate::drivers::apic::current_cpu_index(),
        crate::task::current_pid()
    );

    let mut reg1 = StackBuf::<160>::new();
    let _ = write!(
        reg1,
        "RIP=0x{:016X}  CS =0x{:04X}  RFLAGS=0x{:016X}",
        f.rip, f.cs, f.rflags
    );

    let mut reg2 = StackBuf::<160>::new();
    let _ = write!(
        reg2,
        "RSP=0x{:016X}  SS =0x{:04X}  RBP   =0x{:016X}",
        f.rsp, f.ss, f.rbp
    );

    let mut reg3 = StackBuf::<160>::new();
    let _ = write!(
        reg3,
        "RAX=0x{:016X}  RBX=0x{:016X}  RCX=0x{:016X}  RDX=0x{:016X}",
        f.rax, f.rbx, f.rcx, f.rdx
    );

    let mut reg4 = StackBuf::<160>::new();
    let _ = write!(
        reg4,
        "RSI=0x{:016X}  RDI=0x{:016X}  R8 =0x{:016X}  R9 =0x{:016X}",
        f.rsi, f.rdi, f.r8, f.r9
    );

    let mut reg5 = StackBuf::<160>::new();
    let _ = write!(
        reg5,
        "R10=0x{:016X}  R11=0x{:016X}  R12=0x{:016X}  R13=0x{:016X}",
        f.r10, f.r11, f.r12, f.r13
    );

    let mut reg6 = StackBuf::<160>::new();
    let _ = write!(
        reg6,
        "R14=0x{:016X}  R15=0x{:016X}  CR2=0x{:016X}  CR3=0x{:016X}",
        f.r14, f.r15, cr2, cr3
    );

    let mut meta_buf = StackBuf::<128>::new();
    let _ = write!(meta_buf, "Uptime: {} ms", timer::ticks() * 10);

    draw_recovery_shell(
        "ARTAN OS - KERNEL RECOVERY",
        "A fatal Ring 0 CPU exception occurred. All sibling cores halted safely.",
        &[
            err_buf.as_str(),
            meta_buf.as_str(),
            "",
            reg1.as_str(),
            reg2.as_str(),
            reg3.as_str(),
            reg4.as_str(),
            reg5.as_str(),
            reg6.as_str(),
            "",
            bt_buf.as_str(),
        ],
    );

    recovery_wait_loop();
}
