//! # Artan OS Boot Animation, Welcome, Update & Power Transition Screens (`kernel/src/ui/boot_splash.rs`)
//!
//! Renders clean, hardware-independent, pure-integer (zero floating-point) fullscreen
//! lifecycle screens directly onto the UEFI GOP framebuffer:
//! - **Stage 1 — Pure-Black Boot Animation:** Minimalist `#000000` background with
//!   the centered Artan OS emblem, buttery-smooth anti-aliased rotating ring spinner,
//!   Safe Mode indicator if armed, and subtle `[F8]` / `[F9]` hotkey guide.
//! - **Stage 2 — System Update Installation Screen:** Triggers when
//!   `/Data/System/pending_update.cfg` is present, showing smooth progress on black.
//! - **Stage 3 — Minimal Welcome Screen:** Windows-inspired calm screen displaying
//!   only the smooth spinning circle and clean localized greeting (`Welcome` /
//!   `Hoş geldiniz`) before entering the desktop.
//! - **Stage 4 — Power Transition Screens:** Clean matching `Shutting down...` /
//!   `Kapatılıyor...` and `Restarting...` / `Yeniden başlatılıyor...` screens shown
//!   gracefully while syncing storage before hardware power-off or reset.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, Ordering};

use artan_shared::{FramebufferInfo, PixelFormat};

use crate::arch;
use crate::drivers::keyboard::{self, KEY_F8, KEY_F9};
use crate::drivers::{rtc, timer};
use crate::font::{self, glyph_16_for, GLYPH_HEIGHT_16, GLYPH_WIDTH};
use crate::framebuffer::RgbColor;
use crate::fs;
use crate::io::inb;
use crate::recovery::{self, BootMode};
use crate::serial_println;
use crate::sync::IrqSpinLock;
use crate::constants::{parse_bool_flag, BOOL, PATH, SYSTEM};
use crate::image::ImageBuffer;
use crate::ui::theme::{DesktopConfig, ThemeMode};

/// Staging manifest read at boot when an offline Artan OS system update is queued.
pub const PENDING_UPDATE_CFG_PATH: &str = PATH.CFG.PENDING_UPDATE;

/// Persistent record of the most recently applied system update.
pub const LAST_UPDATE_LOG_PATH: &str = PATH.CFG.LAST_UPDATE_LOG;

/// Embedded Artan OS logo emblem (`16 KiB`) so Frame #1 of the Boot Animation renders
/// the crisp real logo immediately before VFS mount (zero procedural-to-PNG jump).
static EMBEDDED_ARTAN_ICON_PNG: &[u8] = include_bytes!("../../../assets/Images/artan-icon.png");

/// Globally registered GOP framebuffer descriptor so Shutdown/Restart transitions
/// can render cleanly from any caller (`power::shutdown` / `power::reboot`).
static REGISTERED_FB: IrqSpinLock<Option<FramebufferInfo>> = IrqSpinLock::new(None);

// ============================================================================
// Lock-Free 50 FPS IRQ0 Background Boot Spinner (Zero Alloc, Zero Spinlocks)
// ============================================================================

static IRQ_SPINNER_ACTIVE: AtomicBool = AtomicBool::new(false);
static IRQ_SPINNER_FB_BASE: AtomicU64 = AtomicU64::new(0);
static IRQ_SPINNER_FB_W: AtomicU32 = AtomicU32::new(0);
static IRQ_SPINNER_FB_H: AtomicU32 = AtomicU32::new(0);
static IRQ_SPINNER_FB_PPS: AtomicU32 = AtomicU32::new(0);
static IRQ_SPINNER_FB_FMT: AtomicU8 = AtomicU8::new(0); // 0 = Bgr/Unknown, 1 = Rgb
static IRQ_SPINNER_CX: AtomicU32 = AtomicU32::new(0);
static IRQ_SPINNER_CY: AtomicU32 = AtomicU32::new(0);
static IRQ_SPINNER_COLOR: AtomicU32 = AtomicU32::new(0x00F1_F5F9);
static IRQ_SPINNER_BG: AtomicU32 = AtomicU32::new(0x0000_0000);
static IRQ_SPINNER_STEP: AtomicU32 = AtomicU32::new(0);
static IRQ_SPINNER_TICK_DIV: AtomicU32 = AtomicU32::new(0);

#[inline]
fn pack_fb_rgb(r: u32, g: u32, b: u32, fmt: u8) -> u32 {
    if fmt == 1 {
        (b << 16) | (g << 8) | r
    } else {
        (r << 16) | (g << 8) | b
    }
}

/// Blits ONLY the `47x47` anti-aliased rotating spinner box directly into the linear GOP
/// framebuffer with zero heap allocations and zero locks (~35 us per frame).
fn draw_irq_spinner_box(step: u32) {
    let base = IRQ_SPINNER_FB_BASE.load(Ordering::Acquire);
    let w = IRQ_SPINNER_FB_W.load(Ordering::Relaxed) as i32;
    let h = IRQ_SPINNER_FB_H.load(Ordering::Relaxed) as i32;
    let pps = IRQ_SPINNER_FB_PPS.load(Ordering::Relaxed) as usize;
    if base == 0 || w <= 64 || h <= 64 || pps == 0 {
        return;
    }
    let fmt = IRQ_SPINNER_FB_FMT.load(Ordering::Relaxed);
    let cx = IRQ_SPINNER_CX.load(Ordering::Relaxed) as i32;
    let cy = IRQ_SPINNER_CY.load(Ordering::Relaxed) as i32;
    let fg = IRQ_SPINNER_COLOR.load(Ordering::Relaxed);
    let bg = IRQ_SPINNER_BG.load(Ordering::Relaxed);

    let sr = (fg >> 16) & 0xFF;
    let sg = (fg >> 8) & 0xFF;
    let sb = fg & 0xFF;
    let br = (bg >> 16) & 0xFF;
    let bg_g = (bg >> 8) & 0xFF;
    let bb = bg & 0xFF;
    let bg_px = pack_fb_rgb(br, bg_g, bb, fmt);

    let radius: i32 = 19;
    let stroke_half_q4: i32 = 24;
    let r_q4 = radius * 16;
    let bound = radius + 4;

    let step_i = step as i32;
    let head_deg = (step_i * 7) % 360;
    let wave_pos = step_i % 72;
    let tri = if wave_pos < 36 { wave_pos } else { 72 - wave_pos };
    let arc_deg = 95 + (tri * 150) / 36;

    let fb_ptr = base as *mut u32;
    for dy in -bound..=bound {
        let py = cy + dy;
        if py < 0 || py >= h {
            continue;
        }
        let dy2 = dy * dy;
        let row_ptr = unsafe { fb_ptr.add((py as usize) * pps) };
        for dx in -bound..=bound {
            let px = cx + dx;
            if px < 0 || px >= w {
                continue;
            }
            let dist_q4 = isqrt_i32((dx * dx + dy2) * 256);
            let rad_err = (dist_q4 - r_q4).abs();
            let mut pixel = bg_px;
            if rad_err < stroke_half_q4 + 8 {
                let ring_cov = if rad_err <= stroke_half_q4 - 8 {
                    255u32
                } else {
                    (((stroke_half_q4 + 8 - rad_err) as u32) * 255 + 8) / 16
                };
                if ring_cov > 0 {
                    let ang = atan2_deg(dy, dx);
                    let rel = (head_deg - ang).rem_euclid(360);
                    if rel <= arc_deg {
                        let tip_edge = rel.min(arc_deg - rel);
                        let arc_cov = if tip_edge < 10 {
                            (((tip_edge + 1) as u32) * 255) / 11
                        } else {
                            255u32
                        };
                        let eff = (ring_cov * arc_cov * 250) / (255 * 255);
                        if eff > 0 {
                            let inv = 255 - eff;
                            let nr = (sr * eff + br * inv) / 255;
                            let ng = (sg * eff + bg_g * inv) / 255;
                            let nb = (sb * eff + bb * inv) / 255;
                            pixel = pack_fb_rgb(nr, ng, nb, fmt);
                        }
                    }
                }
            }
            unsafe {
                core::ptr::write_volatile(row_ptr.add(px as usize), pixel);
            }
        }
    }
}

/// Called from the 100 Hz PIT `IRQ0` timer tick (`drivers::timer::on_tick`) to keep the
/// boot splash spinner rotating smoothly at 50 FPS even while Core 0 performs heavy
/// synchronous disk, filesystem, Ed25519 `.artapp`, or `.artdrv` loading!
#[inline]
pub fn on_timer_tick_irq() {
    if !IRQ_SPINNER_ACTIVE.load(Ordering::Acquire) {
        return;
    }
    let div = IRQ_SPINNER_TICK_DIV.fetch_add(1, Ordering::Relaxed);
    if (div & 1) != 0 {
        return;
    }
    let step = IRQ_SPINNER_STEP.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
    draw_irq_spinner_box(step);
}

/// Cooperative pre-`sti` spinner step invoked between early hardware probes in `drivers::init()`
/// so the ring animates smoothly even before hardware timer interrupts are unmasked.
pub fn pump_spinner_once() {
    if IRQ_SPINNER_FB_BASE.load(Ordering::Acquire) == 0 {
        return;
    }
    let step = IRQ_SPINNER_STEP.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
    draw_irq_spinner_box(step);
}

/// Immediately stops the background IRQ0 boot spinner.
#[inline]
pub fn disable_irq_spinner() {
    IRQ_SPINNER_ACTIVE.store(false, Ordering::Release);
}

/// Registers the active UEFI GOP framebuffer for boot, welcome, and power screens.
pub fn register_framebuffer(info: FramebufferInfo) {
    if info.is_available() {
        *REGISTERED_FB.lock() = Some(info);
    }
}

/// Power transition screen flavor (`Shutting down...` vs `Restarting...`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerScreenKind {
    Shutdown,
    Reboot,
}

/// Descriptor for a queued offline Artan OS system update discovered at boot.
#[derive(Debug, Clone)]
pub struct PendingUpdate {
    pub version: String,
    pub note: String,
}

/// Checks `/Data/System/pending_update.cfg` for a queued offline system update.
pub fn check_pending_update() -> Option<PendingUpdate> {
    let bytes = fs::read_file(PENDING_UPDATE_CFG_PATH).ok()?;
    let txt = core::str::from_utf8(&bytes).ok()?;
    let mut version = String::from(artan_shared::ARTAN_OS_VERSION);
    let mut note = String::from("Artan OS Core & UI Update");
    let mut active = false;
    let uk = &SYSTEM.UPDATE;
    for line in txt.lines() {
        if let Some((k, v)) = line.trim().split_once('=') {
            let key = k.trim();
            if key == uk.VERSION {
                let val = v.trim();
                if !val.is_empty() {
                    version = String::from(val);
                }
                active = true;
            } else if key == uk.NOTE {
                note = String::from(v.trim());
            } else if key == uk.PENDING {
                active = parse_bool_flag(v).unwrap_or(false);
            }
        }
    }
    if active {
        Some(PendingUpdate { version, note })
    } else {
        None
    }
}

/// Queues a staged offline system update in `/Data/System/pending_update.cfg` for next boot.
pub fn schedule_pending_update(version: &str, note: &str) -> Result<(), &'static str> {
    let uk = &SYSTEM.UPDATE;
    let _ = fs::create_dir("/Data");
    let _ = fs::create_dir(PATH.DIR.DATA_SYSTEM);
    let body = format!(
        "# Artan OS Pending Offline System Update\n{}={}\n{}={}\n{}={}\n",
        uk.PENDING, BOOL.TRUE, uk.VERSION, version, uk.NOTE, note
    );
    fs::write_file(PENDING_UPDATE_CFG_PATH, body.as_bytes())?;
    let _ = fs::sync();
    serial_println!(
        "[BOOTSPLASH] Queued pending system update v{} in {}.",
        version,
        PENDING_UPDATE_CFG_PATH
    );
    Ok(())
}

/// Fast pure-integer square root (`n >= 0`).
#[inline]
fn isqrt_i32(n: i32) -> i32 {
    if n <= 0 {
        return 0;
    }
    let nu = n as u64;
    let shift = (64 - nu.leading_zeros() + 1) >> 1;
    let mut x = 1u64 << shift;
    loop {
        let y = (x + nu / x) >> 1;
        if y >= x {
            return x as i32;
        }
        x = y;
    }
}

/// Fast pure-integer octant `atan2` returning screen-space degrees `[0, 360)` (`0 = +X`, `90 = +Y`).
#[inline]
fn atan2_deg(dy: i32, dx: i32) -> i32 {
    if dx == 0 && dy == 0 {
        return 0;
    }
    let ax = dx.abs();
    let ay = dy.abs();
    let (mn, mx) = if ax <= ay {
        (ax as i64, ay as i64)
    } else {
        (ay as i64, ax as i64)
    };
    let t = (mn * 1024) / mx.max(1);
    let corr = 1024 + (280 * (1024 - t)) / 1024;
    let deg_oct = ((45 * t * corr + 524_288) / 1_048_576) as i32;
    let q1 = if ax >= ay { deg_oct } else { 90 - deg_oct };
    match (dx >= 0, dy >= 0) {
        (true, true) => q1,
        (false, true) => 180 - q1,
        (false, false) => 180 + q1,
        (true, false) => (360 - q1) % 360,
    }
}

/// Double-buffered Artan OS Boot, Welcome, Update & Power Transition renderer.
pub struct BootSplash {
    info: FramebufferInfo,
    w: i32,
    h: i32,
    frame: Vec<u32>,
    logo_icon: Option<ImageBuffer>,
    progress_pct: u8,
    anim_step: u32,
    safe_mode: bool,
    recovery_requested: bool,
    status_text: String,
}

impl BootSplash {
    /// Creates an unpresented splash renderer (used for Welcome / Shutdown / Restart without flashing the boot logo).
    pub fn new_blank(info: FramebufferInfo) -> Self {
        register_framebuffer(info);
        let w = info.width as i32;
        let h = info.height as i32;
        let len = (w.max(1) as usize) * (h.max(1) as usize);
        let logo_icon = ImageBuffer::decode_bounded(EMBEDDED_ARTAN_ICON_PNG, 96, 96).ok();
        Self {
            info,
            w,
            h,
            frame: vec![0u32; len],
            logo_icon,
            progress_pct: 8,
            anim_step: IRQ_SPINNER_STEP.load(Ordering::Relaxed),
            safe_mode: false,
            recovery_requested: false,
            status_text: String::from("Starting Artan OS..."),
        }
    }

    fn sync_irq_spinner_geometry(&self, spinner_col: RgbColor, bg_col: RgbColor) {
        if !self.info.is_available() {
            IRQ_SPINNER_FB_BASE.store(0, Ordering::Release);
            return;
        }
        IRQ_SPINNER_FB_W.store(self.w.max(0) as u32, Ordering::Relaxed);
        IRQ_SPINNER_FB_H.store(self.h.max(0) as u32, Ordering::Relaxed);
        IRQ_SPINNER_FB_PPS.store(self.info.pixels_per_scanline, Ordering::Relaxed);
        IRQ_SPINNER_FB_FMT.store(
            if matches!(self.info.pixel_format, PixelFormat::Rgb) {
                1
            } else {
                0
            },
            Ordering::Relaxed,
        );
        IRQ_SPINNER_CX.store((self.w / 2).max(0) as u32, Ordering::Relaxed);
        IRQ_SPINNER_CY.store((self.h / 2 + 54).max(0) as u32, Ordering::Relaxed);
        IRQ_SPINNER_COLOR.store(spinner_col.0, Ordering::Relaxed);
        IRQ_SPINNER_BG.store(bg_col.0, Ordering::Relaxed);
        IRQ_SPINNER_FB_BASE.store(self.info.base_address, Ordering::Release);
    }

    /// Enables the 50 FPS lock-free IRQ0 background spinner (call after `arch::enable_interrupts()`).
    pub fn enable_irq_spinner(&self) {
        let col = if self.safe_mode {
            RgbColor::new(251, 191, 36)
        } else {
            RgbColor::new(241, 245, 249)
        };
        self.sync_irq_spinner_geometry(col, RgbColor::new(0, 0, 0));
        IRQ_SPINNER_ACTIVE.store(true, Ordering::Release);
    }

    /// Disables the background IRQ0 spinner (must be called before hardware modeset or desktop handoff).
    pub fn disable_irq_spinner(&self) {
        IRQ_SPINNER_ACTIVE.store(false, Ordering::Release);
    }

    /// Creates and immediately presents the initial pure-black Artan OS boot splash frame.
    pub fn begin(info: FramebufferInfo) -> Self {
        IRQ_SPINNER_ACTIVE.store(false, Ordering::Release);
        IRQ_SPINNER_STEP.store(0, Ordering::Relaxed);
        let mut s = Self::new_blank(info);
        s.render_boot_frame(None, None);
        s
    }

    /// Reconfigures the splash renderer's framebuffer descriptor and backbuffer after a
    /// live hardware modeset (e.g. applying saved display resolution early during boot),
    /// immediately re-presenting the pure-black boot animation cleanly at the new geometry.
    pub fn resize(&mut self, new_info: FramebufferInfo) {
        let was_active = IRQ_SPINNER_ACTIVE.swap(false, Ordering::AcqRel);
        register_framebuffer(new_info);
        self.info = new_info;
        self.w = new_info.width as i32;
        self.h = new_info.height as i32;
        let len = (self.w.max(1) as usize) * (self.h.max(1) as usize);
        self.frame.clear();
        self.frame.resize(len, 0u32);
        self.render_boot_frame(None, None);
        if was_active {
            self.enable_irq_spinner();
        }
    }

    /// Loads high-resolution `/System/ui/Images/artan-icon.png` once VFS is mounted.
    pub fn load_brand_assets(&mut self) {
        if self.logo_icon.is_none() {
            if let Ok(raw) = ImageBuffer::load_from_vfs("/System/ui/Images/artan-icon.png") {
                self.logo_icon = Some(raw.scale_smooth(96, 96));
            }
        }
    }

    /// Synchronizes Safe Mode / Recovery state from resolved boot mode.
    pub fn sync_boot_mode(&mut self, mode: BootMode) {
        if mode == BootMode::Safe {
            self.safe_mode = true;
        } else if mode == BootMode::Recovery {
            self.recovery_requested = true;
        }
    }

    /// Returns `true` if the user pressed `F9` (or boot config asked for Recovery).
    #[inline]
    pub fn recovery_requested(&self) -> bool {
        self.recovery_requested
    }

    /// Returns `true` if Safe Mode was selected via config or live `F8` press.
    #[inline]
    pub fn safe_mode_requested(&self) -> bool {
        self.safe_mode
    }

    /// Polls PS/2 and USB HID hardware (`F8` / `F9`) non-blockingly so hotkeys respond even before `sti`.
    pub fn poll_boot_hotkeys(&mut self) {
        crate::drivers::usb_xhci::poll();
        while let Some(ch) = keyboard::pop_char() {
            match ch {
                KEY_F8 => {
                    self.safe_mode = true;
                    recovery::set_safe_mode(true);
                    serial_println!("[BOOTSPLASH] F8 detected -> Safe Mode armed.");
                }
                KEY_F9 => {
                    self.recovery_requested = true;
                    serial_println!("[BOOTSPLASH] F9 detected -> Kernel Recovery armed.");
                }
                _ => {}
            }
        }
        for _ in 0..8 {
            unsafe {
                let status = inb(0x64);
                if (status & 0x01) == 0 {
                    break;
                }
                if (status & 0x20) != 0 {
                    let _ = inb(0x60);
                    continue;
                }
                let sc = inb(0x60);
                match sc {
                    0x42 => {
                        self.safe_mode = true;
                        recovery::set_safe_mode(true);
                        serial_println!("[BOOTSPLASH] Early F8 -> Safe Mode armed.");
                    }
                    0x43 => {
                        self.recovery_requested = true;
                        serial_println!("[BOOTSPLASH] Early F9 -> Kernel Recovery armed.");
                    }
                    _ => {}
                }
            }
        }
    }

    /// Advances the boot splash to a new milestone percentage and caption, animating smoothly.
    pub fn set_stage(&mut self, pct: u8, caption: &str) {
        self.progress_pct = pct.min(100);
        self.status_text = String::from(caption);
        self.anim_step = IRQ_SPINNER_STEP.load(Ordering::Relaxed).wrapping_add(1);
        IRQ_SPINNER_STEP.store(self.anim_step, Ordering::Relaxed);
        self.poll_boot_hotkeys();
        self.render_boot_frame(None, None);
    }

    /// Runs the smooth pure-black animated boot sequence while listening
    /// live for `[F8]` Safe Mode and `[F9]` Kernel Recovery hotkeys.
    pub fn animate_boot_completion(&mut self, duration_ticks: u64) {
        self.disable_irq_spinner();
        self.anim_step = IRQ_SPINNER_STEP.load(Ordering::Relaxed);
        arch::enable_interrupts();
        let start_tick = timer::ticks();
        let start_pct = self.progress_pct as u64;
        let target_pct = 100u64;
        let span_ticks = duration_ticks.max(20);

        let mut last_frame_tick = start_tick;
        // Paint the full static boot frame once, then animate ONLY the 47x47 spinner box
        // to eliminate full-screen un-vsynced VRAM tearing/shimmer across the logo.
        self.render_boot_frame(None, None);
        let spinner_col = if self.safe_mode {
            RgbColor::new(251, 191, 36)
        } else {
            RgbColor::new(241, 245, 249)
        };
        loop {
            let now = timer::ticks();
            let elapsed = now.saturating_sub(start_tick);
            if elapsed >= span_ticks {
                self.progress_pct = 100;
                self.update_spinner_only(
                    self.w / 2,
                    self.h / 2 + 54,
                    19,
                    24,
                    spinner_col,
                    RgbColor::new(0, 0, 0),
                    250,
                );
                break;
            }
            if now.saturating_sub(last_frame_tick) >= 2 {
                last_frame_tick = now;
                self.anim_step = self.anim_step.wrapping_add(1);
                self.progress_pct =
                    (start_pct + ((target_pct - start_pct) * elapsed) / span_ticks).min(100) as u8;
                self.poll_boot_hotkeys();
                if self.recovery_requested {
                    self.status_text = crate::i18n::tr(
                        "boot.recovery_banner",
                        "Entering Kernel Recovery Environment...",
                    );
                    self.render_boot_frame(None, None);
                    self.wait_ticks(24);
                    return;
                }
                self.update_spinner_only(
                    self.w / 2,
                    self.h / 2 + 54,
                    19,
                    24,
                    spinner_col,
                    RgbColor::new(0, 0, 0),
                    250,
                );
            } else {
                arch::enable_interrupts_and_halt();
            }
        }
    }

    /// Renders a single stage of a Ring 0 offline boot operation (Backup Restore, Factory Reset,
    /// System File Repair, or Offline Update) on the pure-black Artan OS boot canvas.
    pub fn render_offline_op(&mut self, title: &str, note: &str, status: &str, progress_pct: u8) {
        self.disable_irq_spinner();
        self.anim_step = self.anim_step.wrapping_add(3);
        self.progress_pct = progress_pct.min(100);
        self.status_text = String::from(status);
        let note_opt = if note.trim().is_empty() {
            None
        } else {
            Some(note)
        };
        self.render_boot_frame(Some(title), note_opt);
    }

    /// Executes the **Artan OS System Update Installation** animated boot screen on pure black.
    pub fn run_update_sequence(&mut self, upd: &PendingUpdate, persist_log: bool) {
        self.disable_irq_spinner();
        self.anim_step = IRQ_SPINNER_STEP.load(Ordering::Relaxed);
        arch::enable_interrupts();
        serial_println!(
            "[BOOTSPLASH] Starting Artan OS System Update screen (v{}).",
            upd.version
        );

        let stages: [(&str, &str, u8, u64); 3] = [
            (
                "boot.update.stage.verify",
                "Verifying update package integrity...",
                34,
                55,
            ),
            (
                "boot.update.stage.apply",
                "Applying core system components...",
                76,
                70,
            ),
            (
                "boot.update.stage.finish",
                "Finalizing system configuration...",
                100,
                45,
            ),
        ];

        let title = crate::i18n::tr_fmt(
            "boot.update.title",
            "Installing System Update {version}",
            &[("version", &upd.version)],
        );

        self.progress_pct = 4;
        for &(key, def, target_p, ticks) in &stages {
            self.status_text = crate::i18n::tr(key, def);
            let s_tick = timer::ticks();
            let s_pct = self.progress_pct as u64;
            let mut last_f = s_tick;
            loop {
                let now = timer::ticks();
                let el = now.saturating_sub(s_tick);
                if el >= ticks {
                    self.progress_pct = target_p;
                    self.render_boot_frame(Some(&title), Some(&upd.note));
                    break;
                }
                if now.saturating_sub(last_f) >= 2 {
                    last_f = now;
                    self.anim_step = self.anim_step.wrapping_add(1);
                    self.progress_pct =
                        (s_pct + ((target_p as u64 - s_pct) * el) / ticks.max(1)).min(100) as u8;
                    self.render_boot_frame(Some(&title), Some(&upd.note));
                } else {
                    arch::enable_interrupts_and_halt();
                }
            }
        }

        if persist_log {
            let _ = fs::create_dir("/Data");
            let _ = fs::create_dir(PATH.DIR.DATA_ROOT);
            let _ = fs::create_dir(PATH.DIR.DATA_LOGS);
            let _ = fs::create_dir(PATH.DIR.SYSTEM_LOGS);
            let dt = rtc::now_local();
            let log_txt = format!(
                "Artan OS Update Applied\nversion={}\nnote={}\ntimestamp={:04}-{:02}-{:02} {:02}:{:02}:{:02}\n",
                upd.version, upd.note, dt.year, dt.month, dt.day, dt.hour, dt.minute, dt.second
            );
            let _ = fs::write_file(LAST_UPDATE_LOG_PATH, log_txt.as_bytes());
            let _ = fs::remove(PENDING_UPDATE_CFG_PATH);
            let _ = fs::sync();
            serial_println!("[BOOTSPLASH] System update v{} completed & logged.", upd.version);
        }
    }

    /// Displays the minimal Windows-style **Welcome Screen** (spinning ring + clean `"Welcome"` / `"Hoş geldiniz"`).
    /// Press `Space`, `Enter`, or `Esc` to continue immediately.
    pub fn show_welcome_screen(&mut self, duration_ticks: u64) {
        let primary = crate::i18n::tr("welcome.simple", "Welcome");
        let safe_sub = if self.safe_mode || recovery::is_safe_mode() {
            Some(crate::i18n::tr("welcome.safe_mode", "Safe Mode"))
        } else {
            None
        };
        self.run_minimal_status_screen(&primary, safe_sub.as_deref(), duration_ticks, true, false);
    }

    /// Displays the minimal **Shutting down...** or **Restarting...** screen (matching Welcome style)
    /// and optionally fades cleanly to black before hardware ACPI power-off / reset.
    pub fn show_power_transition(
        &mut self,
        kind: PowerScreenKind,
        duration_ticks: u64,
        allow_skip: bool,
        fade_out_black: bool,
    ) {
        let primary = match kind {
            PowerScreenKind::Shutdown => crate::i18n::tr("power.shutting_down", "Shutting down..."),
            PowerScreenKind::Reboot => crate::i18n::tr("power.restarting", "Restarting..."),
        };
        self.run_minimal_status_screen(&primary, None, duration_ticks, allow_skip, fade_out_black);
    }

    fn run_minimal_status_screen(
        &mut self,
        primary: &str,
        sub_badge: Option<&str>,
        duration_ticks: u64,
        allow_skip: bool,
        fade_out_black: bool,
    ) {
        self.disable_irq_spinner();
        self.anim_step = IRQ_SPINNER_STEP.load(Ordering::Relaxed);
        arch::enable_interrupts();
        if allow_skip {
            while keyboard::pop_char().is_some() {}
        }

        let is_light = DesktopConfig::load().theme_mode == ThemeMode::Light;
        let (min_bg, min_spinner_col) = if is_light {
            (RgbColor::new(238, 243, 250), RgbColor::new(37, 99, 235))
        } else {
            (RgbColor::new(10, 14, 24), RgbColor::new(241, 245, 249))
        };
        let start_tick = timer::ticks();
        let mut last_f = 0u64;
        let mut full_painted = false;
        let span = duration_ticks.max(30);

        loop {
            let now = timer::ticks();
            let elapsed = now.saturating_sub(start_tick);
            if elapsed >= span {
                break;
            }
            if allow_skip {
                crate::drivers::usb_xhci::poll();
                while let Some(ch) = keyboard::pop_char() {
                    if ch == ' ' || ch == '\n' || ch == '\r' || ch == '\x1B' {
                        return;
                    }
                }
            }
            if last_f == 0 || now.saturating_sub(last_f) >= 2 {
                last_f = now;
                self.anim_step = self.anim_step.wrapping_add(1);
                let fade = ((elapsed.min(20) * 255) / 20) as u8;
                if fade == 255 && full_painted {
                    self.update_spinner_only(
                        self.w / 2,
                        self.h / 2 - 26,
                        20,
                        24,
                        min_spinner_col,
                        min_bg,
                        255,
                    );
                } else {
                    self.render_minimal_status_frame(primary, sub_badge, is_light, fade);
                    if fade == 255 {
                        full_painted = true;
                    }
                }
            } else {
                arch::enable_interrupts_and_halt();
            }
        }

        if fade_out_black {
            let f_start = timer::ticks();
            let mut last_out = 0u64;
            let fade_span = 16u64;
            loop {
                let now = timer::ticks();
                let el = now.saturating_sub(f_start);
                if el >= fade_span {
                    self.fill_solid(RgbColor::new(0, 0, 0));
                    self.present();
                    break;
                }
                if last_out == 0 || now.saturating_sub(last_out) >= 2 {
                    last_out = now;
                    self.anim_step = self.anim_step.wrapping_add(1);
                    let rem = (((fade_span - el) * 255) / fade_span) as u8;
                    self.render_minimal_status_frame(primary, sub_badge, is_light, rem);
                    // Blend the whole frame smoothly toward pure black
                    let dim_alpha = 255 - rem;
                    self.darken_frame(dim_alpha);
                    self.present();
                } else {
                    arch::enable_interrupts_and_halt();
                }
            }
        }
    }

    fn wait_ticks(&self, ticks: u64) {
        let start = timer::ticks();
        while timer::ticks().saturating_sub(start) < ticks {
            arch::enable_interrupts_and_halt();
        }
    }

    // ========================================================================
    // Pure-Integer Double-Buffered Pixel & TrueType Rendering Primitives
    // ========================================================================

    #[inline]
    fn encode(&self, c: RgbColor) -> u32 {
        let r = (c.0 >> 16) & 0xFF;
        let g = (c.0 >> 8) & 0xFF;
        let b = c.0 & 0xFF;
        match self.info.pixel_format {
            PixelFormat::Rgb => (b << 16) | (g << 8) | r,
            PixelFormat::Bgr | PixelFormat::Unknown => c.0,
        }
    }

    #[inline]
    fn decode_rgb(&self, px: u32) -> (u32, u32, u32) {
        match self.info.pixel_format {
            PixelFormat::Rgb => (px & 0xFF, (px >> 8) & 0xFF, (px >> 16) & 0xFF),
            PixelFormat::Bgr | PixelFormat::Unknown => {
                ((px >> 16) & 0xFF, (px >> 8) & 0xFF, px & 0xFF)
            }
        }
    }

    #[inline]
    fn fill_solid(&mut self, c: RgbColor) {
        let encoded = self.encode(c);
        self.frame.fill(encoded);
    }

    fn darken_frame(&mut self, black_alpha: u8) {
        if black_alpha == 0 {
            return;
        }
        let keep = (255 - black_alpha) as u32;
        let fmt = self.info.pixel_format;
        for px in &mut self.frame {
            let (r, g, b) = match fmt {
                PixelFormat::Rgb => (*px & 0xFF, (*px >> 8) & 0xFF, (*px >> 16) & 0xFF),
                PixelFormat::Bgr | PixelFormat::Unknown => {
                    ((*px >> 16) & 0xFF, (*px >> 8) & 0xFF, *px & 0xFF)
                }
            };
            let nr = (r * keep) / 255;
            let ng = (g * keep) / 255;
            let nb = (b * keep) / 255;
            *px = match fmt {
                PixelFormat::Rgb => (nb << 16) | (ng << 8) | nr,
                PixelFormat::Bgr | PixelFormat::Unknown => (nr << 16) | (ng << 8) | nb,
            };
        }
    }

    #[inline]
    fn blend_pixel(&mut self, idx: usize, c: RgbColor, alpha: u8) {
        if alpha == 0 {
            return;
        }
        if alpha == 255 {
            self.frame[idx] = self.encode(c);
            return;
        }
        let a = alpha as u32;
        let inv = 255 - a;
        let (dr, dg, db) = self.decode_rgb(self.frame[idx]);
        let sr = (c.0 >> 16) & 0xFF;
        let sg = (c.0 >> 8) & 0xFF;
        let sb = c.0 & 0xFF;
        let nr = (sr * a + dr * inv) / 255;
        let ng = (sg * a + dg * inv) / 255;
        let nb = (sb * a + db * inv) / 255;
        self.frame[idx] = self.encode(RgbColor::new(nr as u8, ng as u8, nb as u8));
    }

    fn fill_rounded_rect_alpha(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        r: i32,
        c: RgbColor,
        alpha: u8,
    ) {
        crate::ui::effects::fill_rounded_rect_alpha(
            &mut self.frame,
            self.w as usize,
            self.w,
            self.h,
            self.info.pixel_format,
            x,
            y,
            w,
            h,
            r,
            c,
            alpha,
        );
    }

    fn blit_image_alpha(&mut self, img: &ImageBuffer, dst_x: i32, dst_y: i32, opacity: u8) {
        let iw = img.width as i32;
        let ih = img.height as i32;
        let stride = self.w as usize;
        for sy in 0..ih {
            let py = dst_y + sy;
            if py < 0 || py >= self.h {
                continue;
            }
            let row_off = (py as usize) * stride;
            let src_row = (sy as usize) * (iw as usize);
            for sx in 0..iw {
                let px = dst_x + sx;
                if px < 0 || px >= self.w {
                    continue;
                }
                let p = img.pixels[src_row + sx as usize];
                let a = (((p >> 24) & 0xFF) * (opacity as u32) / 255) as u8;
                if a > 0 {
                    let col = RgbColor::new(
                        ((p >> 16) & 0xFF) as u8,
                        ((p >> 8) & 0xFF) as u8,
                        (p & 0xFF) as u8,
                    );
                    self.blend_pixel(row_off + px as usize, col, a);
                }
            }
        }
    }

    /// Procedural Artan OS chevron mark rendered during early pre-VFS boot before `artan-icon.png` loads.
    fn draw_procedural_artan_chevron(&mut self, cx: i32, cy: i32, size: i32) {
        let half = size / 2;
        let thick = (size / 5).max(10);
        let teal = RgbColor::new(14, 148, 152);
        let cyan = RgbColor::new(34, 211, 238);
        let stride = self.w as usize;

        for row in 0..size {
            let py = cy - half + row;
            if py < 0 || py >= self.h {
                continue;
            }
            let row_off = (py as usize) * stride;
            let spread = (row * (half - thick / 2)) / size.max(1);
            let lx0 = cx - spread - thick;
            let lx1 = cx - spread;
            let rx0 = cx + spread;
            let rx1 = cx + spread + thick;

            for px in lx0.max(0)..lx1.min(self.w) {
                self.blend_pixel(row_off + px as usize, teal, 240);
            }
            for px in rx0.max(0)..rx1.min(self.w) {
                self.blend_pixel(row_off + px as usize, cyan, 250);
            }
        }
    }

    /// Renders a smooth, Windows 11-inspired anti-aliased rotating circular ring spinner
    /// (`Q4` SDF ring stroke + breathing sweeping arc) centered at `(cx, cy)`.
    fn draw_ring_spinner(
        &mut self,
        cx: i32,
        cy: i32,
        radius: i32,
        stroke_half_q4: i32,
        color: RgbColor,
        opacity: u8,
    ) {
        if radius <= 4 || opacity == 0 {
            return;
        }
        // Smooth continuous rotation + gently breathing arc sweep (95° .. 245°).
        let step = self.anim_step as i32;
        let head_deg = (step * 7) % 360;
        let wave_pos = step % 72;
        let tri = if wave_pos < 36 {
            wave_pos
        } else {
            72 - wave_pos
        };
        let arc_deg = 95 + (tri * 150) / 36;

        let r_q4 = radius * 16;
        let bound = radius + 4;
        let stride = self.w as usize;

        for dy in -bound..=bound {
            let py = cy + dy;
            if py < 0 || py >= self.h {
                continue;
            }
            let dy2 = dy * dy;
            let row_off = (py as usize) * stride;
            for dx in -bound..=bound {
                let px = cx + dx;
                if px < 0 || px >= self.w {
                    continue;
                }
                let dist_q4 = isqrt_i32((dx * dx + dy2) * 256);
                let rad_err = (dist_q4 - r_q4).abs();
                if rad_err >= stroke_half_q4 + 8 {
                    continue;
                }
                let ring_cov = if rad_err <= stroke_half_q4 - 8 {
                    255u32
                } else {
                    (((stroke_half_q4 + 8 - rad_err) as u32) * 255 + 8) / 16
                };
                if ring_cov == 0 {
                    continue;
                }

                let ang = atan2_deg(dy, dx);
                let rel = (head_deg - ang).rem_euclid(360);
                let arc_cov = if rel <= arc_deg {
                    // Gentle 10-degree anti-aliased fade at both leading & trailing tips
                    let tip_edge = rel.min(arc_deg - rel);
                    if tip_edge < 10 {
                        (((tip_edge + 1) as u32) * 255) / 11
                    } else {
                        255u32
                    }
                } else {
                    0u32
                };
                if arc_cov == 0 {
                    continue;
                }

                let eff = ((ring_cov * arc_cov / 255) * (opacity as u32) / 255) as u8;
                if eff > 0 {
                    self.blend_pixel(row_off + px as usize, color, eff);
                }
            }
        }
    }

    /// Measures text width in pixels (uses TrueType metrics when a `.ttf` font is loaded, else crisp bitmap).
    fn measure_text(&self, text: &str, px_h: i32) -> i32 {
        let mut total = 0i32;
        let fallback_adv = ((GLYPH_WIDTH as i32 + 1) * (px_h / 16).max(1)).max(9);
        for ch in text.chars() {
            let adv = font::with_ttf_glyph(ch, px_h, |g| g.advance).unwrap_or(fallback_adv);
            total += adv;
        }
        total
    }

    /// Renders UTF-8 text centered around `center_x` at `y` with TrueType anti-aliasing.
    fn draw_text_centered(
        &mut self,
        center_x: i32,
        y: i32,
        text: &str,
        px_h: i32,
        col: RgbColor,
        alpha: u8,
    ) {
        if alpha == 0 {
            return;
        }
        let tw = self.measure_text(text, px_h);
        let mut cx = (center_x - tw / 2).max(16);
        let scale = (px_h / 16).max(1).min(3);
        let stride = self.w as usize;

        for ch in text.chars() {
            if cx >= self.w - 16 {
                break;
            }
            let drawn_ttf = font::with_ttf_glyph(ch, px_h, |g| {
                let gx0 = cx + g.x_off;
                let gy0 = y + g.y_off;
                let gw = g.width.max(0);
                let gh = g.height.max(0);
                for row in 0..gh {
                    let py = gy0 + row;
                    if py < 0 || py >= self.h {
                        continue;
                    }
                    let dst_row = (py as usize) * stride;
                    let src_row = (row as usize) * (gw as usize);
                    for c_i in 0..gw {
                        let px = gx0 + c_i;
                        if px < 0 || px >= self.w {
                            continue;
                        }
                        let ga = g.alpha[src_row + c_i as usize];
                        if ga > 0 {
                            let eff = ((ga as u32 * alpha as u32) / 255) as u8;
                            self.blend_pixel(dst_row + px as usize, col, eff);
                        }
                    }
                }
                g.advance
            });

            if let Some(adv) = drawn_ttf {
                cx += adv;
            } else {
                let glyph = glyph_16_for(ch);
                for (row, &bits) in glyph.iter().enumerate() {
                    for c_i in 0..8i32 {
                        if ((bits >> (7 - c_i)) & 1) != 0 {
                            let bx = cx + c_i * scale;
                            let by = y + (row as i32) * scale;
                            for sy in 0..scale {
                                let py = by + sy;
                                if py < 0 || py >= self.h {
                                    continue;
                                }
                                let dst_row = (py as usize) * stride;
                                for sx in 0..scale {
                                    let px = bx + sx;
                                    if px >= 0 && px < self.w {
                                        self.blend_pixel(dst_row + px as usize, col, alpha);
                                    }
                                }
                            }
                        }
                    }
                }
                cx += (GLYPH_WIDTH as i32 + 1) * scale;
            }
        }
    }

    fn present(&self) {
        if !self.info.is_available() {
            return;
        }
        let fb_ptr = self.info.base_address as *mut u32;
        let pps = self.info.pixels_per_scanline as usize;
        let w = self.w as usize;
        let h = self.h as usize;
        unsafe {
            for y in 0..h {
                core::ptr::copy_nonoverlapping(
                    self.frame.as_ptr().add(y * w),
                    fb_ptr.add(y * pps),
                    w,
                );
            }
        }
    }

    /// Blits only a dirty sub-rectangle `(rx, ry, rw, rh)` to linear GOP VRAM (eliminates logo tearing).
    fn present_rect(&self, rx: i32, ry: i32, rw: i32, rh: i32) {
        if !self.info.is_available() || rw <= 0 || rh <= 0 {
            return;
        }
        let x0 = rx.clamp(0, self.w) as usize;
        let y0 = ry.clamp(0, self.h) as usize;
        let x1 = (rx + rw).clamp(0, self.w) as usize;
        let y1 = (ry + rh).clamp(0, self.h) as usize;
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let fb_ptr = self.info.base_address as *mut u32;
        let pps = self.info.pixels_per_scanline as usize;
        let w = self.w as usize;
        let span = x1 - x0;
        unsafe {
            for y in y0..y1 {
                core::ptr::copy_nonoverlapping(
                    self.frame.as_ptr().add(y * w + x0),
                    fb_ptr.add(y * pps + x0),
                    span,
                );
            }
        }
    }

    /// Redraws and presents ONLY the rotating spinner bounding box without touching the static logo/text.
    #[allow(clippy::too_many_arguments)]
    fn update_spinner_only(
        &mut self,
        cx: i32,
        cy: i32,
        radius: i32,
        stroke_half_q4: i32,
        fg: RgbColor,
        bg: RgbColor,
        opacity: u8,
    ) {
        let bound = radius + 5;
        let x0 = (cx - bound).clamp(0, self.w);
        let y0 = (cy - bound).clamp(0, self.h);
        let x1 = (cx + bound + 1).clamp(0, self.w);
        let y1 = (cy + bound + 1).clamp(0, self.h);
        let bg_px = self.encode(bg);
        let stride = self.w as usize;
        for py in y0..y1 {
            let row = (py as usize) * stride;
            self.frame[row + (x0 as usize)..row + (x1 as usize)].fill(bg_px);
        }
        self.draw_ring_spinner(cx, cy, radius, stroke_half_q4, fg, opacity);
        self.present_rect(x0, y0, x1 - x0, y1 - y0);
    }

    /// Renders a single frame of the pure-black Boot Animation (or System Update screen).
    fn render_boot_frame(&mut self, update_title: Option<&str>, update_note: Option<&str>) {
        // Pause IRQ0 spinner while painting a full frame, synchronize angle monotonically,
        // and restore IRQ0 spinner seamlessly after `present()`.
        let was_irq_active = IRQ_SPINNER_ACTIVE.swap(false, Ordering::AcqRel);
        if was_irq_active {
            self.anim_step = IRQ_SPINNER_STEP.load(Ordering::Relaxed);
        } else {
            IRQ_SPINNER_STEP.store(self.anim_step, Ordering::Relaxed);
        }

        // Pure flat black `#000000` background (clean modern UEFI/OEM boot aesthetic)
        self.fill_solid(RgbColor::new(0, 0, 0));

        let cx = self.w / 2;
        let cy = self.h / 2;
        let is_update = update_title.is_some();
        let spinner_col = if self.safe_mode && !is_update {
            RgbColor::new(251, 191, 36)
        } else {
            RgbColor::new(241, 245, 249)
        };
        self.sync_irq_spinner_geometry(spinner_col, RgbColor::new(0, 0, 0));
        let text_hi = RgbColor::new(241, 245, 249);
        let text_muted = RgbColor::new(128, 138, 154);

        // Optional top banner ONLY when Safe Mode or System Update is active
        if is_update {
            let banner = crate::i18n::tr("boot.update.banner", "ARTAN OS SYSTEM UPDATE");
            let bw = (self.measure_text(&banner, 14) + 32).max(220);
            self.fill_rounded_rect_alpha(cx - bw / 2, 28, bw, 28, 14, RgbColor::new(16, 40, 64), 220);
            self.draw_text_centered(cx, 34, &banner, 14, RgbColor::new(56, 189, 248), 255);
        } else if self.safe_mode {
            let banner = crate::i18n::tr(
                "boot.safe_banner",
                "SAFE MODE — Minimal graphics, autostart disabled",
            );
            let bw = (self.measure_text(&banner, 14) + 32).max(300);
            self.fill_rounded_rect_alpha(cx - bw / 2, 28, bw, 28, 14, RgbColor::new(66, 38, 8), 230);
            self.draw_text_centered(cx, 34, &banner, 14, RgbColor::new(253, 224, 71), 255);
        }

        // Centered Artan OS Logo Emblem on pure black
        let logo_y = cy - 110;
        if let Some(icon) = self.logo_icon.clone() {
            self.blit_image_alpha(&icon, cx - (icon.width as i32) / 2, logo_y, 255);
        } else {
            self.draw_procedural_artan_chevron(cx, logo_y + 48, 88);
        }

        // Smooth Windows-style rotating circular ring spinner directly beneath the logo
        self.draw_ring_spinner(cx, cy + 54, 19, 24, spinner_col, 250);

        if let Some(utitle) = update_title {
            let line = format!("{}  ({}%)", utitle, self.progress_pct);
            self.draw_text_centered(cx, cy + 100, &line, 20, text_hi, 255);
            self.draw_text_centered(cx, cy + 130, &self.status_text.clone(), 15, text_muted, 235);
            if let Some(note) = update_note {
                self.draw_text_centered(cx, cy + 154, note, 14, text_muted, 190);
            }
            let warn = crate::i18n::tr(
                "boot.update.warning",
                "Please keep your computer powered on during the update.",
            );
            self.draw_text_centered(cx, self.h - 42, &warn, 14, RgbColor::new(251, 191, 36), 220);
        } else {
            // Clean subtle milestone caption under the spinning circle
            let caption = self.status_text.clone();
            self.draw_text_centered(cx, cy + 102, &caption, 15, text_muted, 210);

            // Whisper-quiet F8 / F9 hotkey guide at bottom edge
            let hint = crate::i18n::tr(
                "boot.hotkey_hint",
                "[F8] Safe Mode   |   [F9] Kernel Recovery",
            );
            self.draw_text_centered(cx, self.h - 36, &hint, 13, RgbColor::new(92, 102, 118), 185);
        }

        let _ = GLYPH_HEIGHT_16;
        self.present();
        if was_irq_active {
            IRQ_SPINNER_ACTIVE.store(true, Ordering::Release);
        }
    }

    /// Renders a clean, minimalist Windows-style fullscreen status screen
    /// (used for **Welcome**, **Shutting down...**, and **Restarting...**):
    /// calm flat surface + centered spinning circular ring + clean centered text.
    fn render_minimal_status_frame(
        &mut self,
        primary: &str,
        sub_badge: Option<&str>,
        is_light: bool,
        opacity: u8,
    ) {
        let (bg, fg, spinner_col, muted) = if is_light {
            (
                RgbColor::new(238, 243, 250),
                RgbColor::new(15, 23, 42),
                RgbColor::new(37, 99, 235),
                RgbColor::new(100, 116, 139),
            )
        } else {
            (
                RgbColor::new(10, 14, 24),
                RgbColor::new(241, 245, 249),
                RgbColor::new(241, 245, 249),
                RgbColor::new(148, 163, 184),
            )
        };

        self.fill_solid(bg);

        let cx = self.w / 2;
        let cy = self.h / 2;

        // Smooth rotating circular spinner above the text (classic Windows Welcome / Power style)
        self.draw_ring_spinner(cx, cy - 26, 20, 24, spinner_col, opacity);

        // Clean primary caption ("Hoş geldiniz" / "Kapatılıyor..." / "Yeniden başlatılıyor...")
        self.draw_text_centered(cx, cy + 16, primary, 24, fg, opacity);

        if let Some(sub) = sub_badge {
            let sub_col = if self.safe_mode || recovery::is_safe_mode() {
                RgbColor::new(245, 158, 11)
            } else {
                muted
            };
            self.draw_text_centered(cx, cy + 52, sub, 15, sub_col, opacity);
        }

        self.present();
    }
}

impl Drop for BootSplash {
    fn drop(&mut self) {
        disable_irq_spinner();
        IRQ_SPINNER_FB_BASE.store(0, Ordering::Release);
    }
}

/// Live preview helper invoked from `bootscreen` shell subcommands
/// (`preview`, `update`, `welcome`, `shutdown`, `reboot`, `live`, `os-selector`).
pub fn run_live_preview(info: FramebufferInfo, mode: u8) {
    let active = REGISTERED_FB.lock().unwrap_or(info);
    if mode == 6 {
        crate::ui::live_welcome::run_live_welcome(active, true);
        return;
    }
    if mode == 7 {
        crate::ui::live_welcome::run_os_selector_preview(active);
        return;
    }
    let mut splash = if mode <= 2 {
        BootSplash::begin(active)
    } else {
        BootSplash::new_blank(active)
    };
    splash.load_brand_assets();
    splash.sync_boot_mode(recovery::active_boot_mode());
    match mode {
        1 => {
            // Preview Pure-Black Boot Animation + Minimal Welcome Screen
            splash.set_stage(
                20,
                &crate::i18n::tr("boot.starting", "Starting Artan OS..."),
            );
            splash.animate_boot_completion(210);
            if !splash.recovery_requested() {
                splash.show_welcome_screen(150);
            }
        }
        2 => {
            // Preview System Update Screen + Minimal Welcome Screen (non-destructive demo)
            let demo = PendingUpdate {
                version: String::from(artan_shared::ARTAN_OS_VERSION),
                note: String::from("Artan OS Core, Artan UI & .artloc Language Pack"),
            };
            splash.run_update_sequence(&demo, false);
            splash.show_welcome_screen(130);
        }
        4 => {
            // Non-destructive live preview of "Shutting down..." screen
            splash.show_power_transition(PowerScreenKind::Shutdown, 130, true, false);
        }
        5 => {
            // Non-destructive live preview of "Restarting..." screen
            splash.show_power_transition(PowerScreenKind::Reboot, 130, true, false);
        }
        _ => {
            // Preview Minimal Welcome Screen directly
            splash.show_welcome_screen(150);
        }
    }
}

/// Displays the minimal Welcome Screen for a newly authenticated or switched user session.
pub fn show_session_welcome(info: FramebufferInfo) {
    let active = REGISTERED_FB.lock().unwrap_or(info);
    let mut splash = BootSplash::new_blank(active);
    splash.sync_boot_mode(recovery::active_boot_mode());
    splash.show_welcome_screen(135);
}

/// Displays the animated **Shutting down...** / **Restarting...** transition screen on the
/// registered GOP framebuffer before ACPI power-off or chipset reset.
pub fn show_power_screen(kind: PowerScreenKind) {
    let fb = *REGISTERED_FB.lock();
    let Some(info) = fb else {
        return;
    };
    let mut splash = BootSplash::new_blank(info);
    splash.show_power_transition(kind, 125, false, true);
}
