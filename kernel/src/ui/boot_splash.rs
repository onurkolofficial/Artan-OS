//! # Artan OS Boot Animation, System Update Staging & Welcome Screen (`kernel/src/ui/boot_splash.rs`)
//!
//! Renders the pre-desktop boot experience directly onto the UEFI GOP framebuffer
//! using pure integer math (zero floating-point) and a cached radial-glow backdrop:
//! - **Stage 1 — Early & Live Boot Animation:** Displays the Artan OS emblem
//!   (procedural chevron pre-VFS -> smooth-scaled `/System/ui/Images/artan-icon.png`
//!   post-VFS), an 8-dot orbital spinner, shimmering progress bar, live boot
//!   milestone captions, Safe Mode banner, and interactive `[F8] Safe Mode` /
//!   `[F9] Kernel Recovery` hotkeys.
//! - **Stage 2 — System Update Installation Screen (Future-Ready Hook):**
//!   Automatically triggers when `/Data/System/pending_update.cfg` is present,
//!   displaying multi-step update installation progress and persisting
//!   `/Data/Logs/last_update.log`.
//! - **Stage 3 — Welcome Greeting Screen:** Smooth Artan 1.0 frosted card with
//!   glowing user avatar, TrueType `.ttf` localized greeting (`Welcome, {user}` /
//!   `Hoş Geldiniz, {user}`), Safe Mode badge if active, and live RTC date/time
//!   before handing off seamlessly to the Artan UI Desktop.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use artan_shared::{FramebufferInfo, PixelFormat};

use crate::arch;
use crate::drivers::keyboard::{self, KEY_F8, KEY_F9};
use crate::drivers::{rtc, timer};
use crate::font::{self, glyph_16_for, GLYPH_HEIGHT_16, GLYPH_WIDTH};
use crate::framebuffer::RgbColor;
use crate::fs;
use crate::io::inb;
use crate::recovery::{self, BootMode};
use crate::security;
use crate::serial_println;
use crate::ui::image::ImageBuffer;

/// Staging manifest read at boot when an offline Artan OS system update is queued.
pub const PENDING_UPDATE_CFG_PATH: &str = "/Data/System/pending_update.cfg";

/// Persistent record of the most recently applied system update.
pub const LAST_UPDATE_LOG_PATH: &str = "/Data/Logs/last_update.log";

/// 32-step integer unit circle `(dx, dy)` at radius `16` px for the orbital boot spinner.
const ORBIT_32: [(i32, i32); 32] = [
    (16, 0), (16, 3), (15, 6), (13, 9), (11, 11), (9, 13), (6, 15), (3, 16),
    (0, 16), (-3, 16), (-6, 15), (-9, 13), (-11, 11), (-13, 9), (-15, 6), (-16, 3),
    (-16, 0), (-16, -3), (-15, -6), (-13, -9), (-11, -11), (-9, -13), (-6, -15), (-3, -16),
    (0, -16), (3, -16), (6, -15), (9, -13), (11, -11), (13, -9), (15, -6), (16, -3),
];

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
    let mut version = String::from("1.1.0");
    let mut note = String::from("Artan OS Core & UI Update");
    let mut active = false;
    for line in txt.lines() {
        if let Some((k, v)) = line.trim().split_once('=') {
            match k.trim() {
                "version" => {
                    let val = v.trim();
                    if !val.is_empty() {
                        version = String::from(val);
                    }
                    active = true;
                }
                "note" => note = String::from(v.trim()),
                "pending" => {
                    active = v.trim().eq_ignore_ascii_case("true") || v.trim() == "1";
                }
                _ => {}
            }
        }
    }
    if active {
        Some(PendingUpdate { version, note })
    } else {
        None
    }
}

/// Queues a simulated/staged offline system update in `/Data/System/pending_update.cfg` for next boot.
pub fn schedule_pending_update(version: &str, note: &str) -> Result<(), &'static str> {
    let _ = fs::create_dir("/Data");
    let _ = fs::create_dir("/Data/System");
    let body = format!(
        "# Artan OS Pending Offline System Update\npending=true\nversion={}\nnote={}\n",
        version, note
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

/// Double-buffered Artan OS Boot Splash & Welcome Screen renderer.
pub struct BootSplash {
    info: FramebufferInfo,
    w: i32,
    h: i32,
    bg_cache: Vec<u32>,
    bg_is_safe: bool,
    frame: Vec<u32>,
    logo_icon: Option<ImageBuffer>,
    progress_pct: u8,
    phase_idx: usize,
    safe_mode: bool,
    recovery_requested: bool,
    status_text: String,
}

impl BootSplash {
    /// Creates and immediately presents the initial early-boot Artan OS splash frame.
    pub fn begin(info: FramebufferInfo) -> Self {
        let w = info.width as i32;
        let h = info.height as i32;
        let len = (w.max(1) as usize) * (h.max(1) as usize);
        let mut s = Self {
            info,
            w,
            h,
            bg_cache: vec![0u32; len],
            bg_is_safe: false,
            frame: vec![0u32; len],
            logo_icon: None,
            progress_pct: 8,
            phase_idx: 0,
            safe_mode: false,
            recovery_requested: false,
            status_text: String::from("Starting Artan OS..."),
        };
        s.rebuild_backdrop(false);
        s.render_boot_frame(None, None);
        s
    }

    /// Loads high-resolution `/System/ui/Images/artan-icon.png` once VFS is mounted.
    pub fn load_brand_assets(&mut self) {
        if self.logo_icon.is_none() {
            if let Ok(raw) = ImageBuffer::load_from_vfs("/System/ui/Images/artan-icon.png") {
                self.logo_icon = Some(raw.scale_smooth(92, 92));
            }
        }
    }

    /// Synchronizes Safe Mode / Recovery state from resolved boot mode.
    pub fn sync_boot_mode(&mut self, mode: BootMode) {
        if mode == BootMode::Safe {
            self.safe_mode = true;
            if !self.bg_is_safe {
                self.rebuild_backdrop(true);
            }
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

    /// Polls PS/2 hardware (`F8` / `F9`) non-blockingly so hotkeys respond even before `sti`.
    pub fn poll_boot_hotkeys(&mut self) {
        // Check interrupt-driven keyboard ring buffer first (active when `sti` is enabled).
        while let Some(ch) = keyboard::pop_char() {
            match ch {
                KEY_F8 => {
                    self.safe_mode = true;
                    recovery::set_safe_mode(true);
                    if !self.bg_is_safe {
                        self.rebuild_backdrop(true);
                    }
                    serial_println!("[BOOTSPLASH] F8 detected -> Safe Mode armed.");
                }
                KEY_F9 => {
                    self.recovery_requested = true;
                    serial_println!("[BOOTSPLASH] F9 detected -> Kernel Recovery armed.");
                }
                _ => {}
            }
        }
        // Also inspect raw 8042 PS/2 buffer safely when interrupts are still disabled at early boot.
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
                        if !self.bg_is_safe {
                            self.rebuild_backdrop(true);
                        }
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
        self.phase_idx = (self.phase_idx + 2) % ORBIT_32.len();
        self.poll_boot_hotkeys();
        self.render_boot_frame(None, None);
    }

    /// Runs the smooth animated boot completion sequence (~0.9s, interrupt-paced via PIT 100 Hz)
    /// while listening live for `[F8]` Safe Mode and `[F9]` Kernel Recovery hotkeys!
    pub fn animate_boot_completion(&mut self, duration_ticks: u64) {
        arch::enable_interrupts();
        let start_tick = timer::ticks();
        let start_pct = self.progress_pct as u64;
        let target_pct = 100u64;
        let span_ticks = duration_ticks.max(10);

        let mut last_frame_tick = start_tick;
        loop {
            let now = timer::ticks();
            let elapsed = now.saturating_sub(start_tick);
            if elapsed >= span_ticks {
                self.progress_pct = 100;
                self.render_boot_frame(None, None);
                break;
            }
            if now.saturating_sub(last_frame_tick) >= 3 {
                last_frame_tick = now;
                self.phase_idx = (self.phase_idx + 1) % ORBIT_32.len();
                self.progress_pct =
                    (start_pct + ((target_pct - start_pct) * elapsed) / span_ticks).min(100) as u8;
                self.poll_boot_hotkeys();
                if self.recovery_requested {
                    self.status_text = crate::i18n::tr(
                        "boot.recovery_banner",
                        "Entering Kernel Recovery Environment...",
                    );
                    self.render_boot_frame(None, None);
                    self.wait_ticks(20);
                    return;
                }
                self.render_boot_frame(None, None);
            } else {
                arch::enable_interrupts_and_halt();
            }
        }
    }

    /// Executes the future-ready **Artan OS System Update Installation** animated boot screen.
    pub fn run_update_sequence(&mut self, upd: &PendingUpdate, persist_log: bool) {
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
                42,
            ),
            (
                "boot.update.stage.apply",
                "Applying core system components...",
                76,
                54,
            ),
            (
                "boot.update.stage.finish",
                "Finalizing system configuration...",
                100,
                38,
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
                if now.saturating_sub(last_f) >= 3 {
                    last_f = now;
                    self.phase_idx = (self.phase_idx + 1) % ORBIT_32.len();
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
            let _ = fs::create_dir("/Data/Logs");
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

    /// Displays the frosted **Artan OS Welcome Greeting Screen** (`Welcome, {user}` / `Hoş Geldiniz, {user}`)
    /// with active user avatar, Safe Mode status, RTC clock, and orbital spinner.
    ///
    /// Press `Space` or `Enter` to skip immediately; otherwise finishes gracefully after `duration_ticks`.
    pub fn show_welcome_screen(&mut self, duration_ticks: u64) {
        arch::enable_interrupts();
        while keyboard::pop_char().is_some() {}

        let user = security::active_user();
        let initial = user
            .display_name
            .chars()
            .next()
            .or_else(|| user.username.chars().next())
            .unwrap_or('A')
            .to_ascii_uppercase();
        let greeting = crate::i18n::tr_fmt(
            "welcome.greeting",
            "Welcome, {user}",
            &[("user", &user.display_name)],
        );
        let subtitle = if self.safe_mode || recovery::is_safe_mode() {
            crate::i18n::tr(
                "welcome.subtitle.safe",
                "Safe Mode active — Autostart & heavy effects disabled",
            )
        } else {
            crate::i18n::tr("welcome.subtitle.normal", "Preparing your Artan OS workspace...")
        };
        let hint = crate::i18n::tr("welcome.hint", "Press Space or Enter to continue immediately");

        let start_tick = timer::ticks();
        let mut last_f = 0u64;
        loop {
            let now = timer::ticks();
            let elapsed = now.saturating_sub(start_tick);
            if elapsed >= duration_ticks {
                break;
            }
            while let Some(ch) = keyboard::pop_char() {
                if ch == ' ' || ch == '\n' || ch == '\r' || ch == '\x1B' {
                    return;
                }
            }
            if last_f == 0 || now.saturating_sub(last_f) >= 3 {
                last_f = now;
                self.phase_idx = (self.phase_idx + 1) % ORBIT_32.len();
                // Gentle fade-in opacity over first 18 ticks (`180 ms`).
                let fade = ((elapsed.min(18) * 255) / 18) as u8;
                self.render_welcome_frame(initial, &greeting, &subtitle, &hint, fade);
            } else {
                arch::enable_interrupts_and_halt();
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

    /// Pre-renders the deep obsidian-to-midnight vertical gradient + centered radial ambient aura once.
    fn rebuild_backdrop(&mut self, safe_tint: bool) {
        self.bg_is_safe = safe_tint;
        let w = self.w;
        let h = self.h;
        let cx = w / 2;
        let cy = h / 2 - 44;
        let max_r2: i64 = 380 * 380;

        for y in 0..h {
            let base_r = 6 + ((y * 5) / h.max(1));
            let base_g = 10 + ((y * 8) / h.max(1));
            let base_b = 20 + ((y * 12) / h.max(1));
            let dy = (y - cy) as i64;
            let dy2 = dy * dy;
            let row_off = (y as usize) * (w as usize);

            for x in 0..w {
                let dx = (x - cx) as i64;
                let d2 = dx * dx + dy2;
                let (mut r, mut g, mut b) = (base_r, base_g, base_b);
                if d2 < max_r2 {
                    // Smooth quadratic radial ambient glow (`0..255`).
                    let t = ((max_r2 - d2) * 255) / max_r2;
                    let glow = ((t * t) / 255) as i32;
                    if safe_tint {
                        r += (glow * 34) / 255;
                        g += (glow * 22) / 255;
                        b += (glow * 6) / 255;
                    } else {
                        r += (glow * 8) / 255;
                        g += (glow * 36) / 255;
                        b += (glow * 56) / 255;
                    }
                }
                self.bg_cache[row_off + x as usize] = self.encode(RgbColor::new(
                    r.clamp(0, 255) as u8,
                    g.clamp(0, 255) as u8,
                    b.clamp(0, 255) as u8,
                ));
            }
        }
    }

    fn fill_rounded_rect_alpha(&mut self, x: i32, y: i32, w: i32, h: i32, r: i32, c: RgbColor, alpha: u8) {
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

    fn stroke_rounded_rect_alpha(&mut self, x: i32, y: i32, w: i32, h: i32, r: i32, c: RgbColor, alpha: u8) {
        crate::ui::effects::stroke_rounded_glass_border(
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
            0,
        );
    }

    fn fill_circle_alpha(&mut self, cx: i32, cy: i32, rad: i32, c: RgbColor, alpha: u8) {
        if rad <= 0 || alpha == 0 {
            return;
        }
        let r2 = rad * rad;
        let stride = self.w as usize;
        for dy in -rad..=rad {
            let py = cy + dy;
            if py < 0 || py >= self.h {
                continue;
            }
            let row_off = (py as usize) * stride;
            for dx in -rad..=rad {
                let px = cx + dx;
                if px >= 0 && px < self.w && dx * dx + dy * dy <= r2 {
                    self.blend_pixel(row_off + px as usize, c, alpha);
                }
            }
        }
    }

    fn stroke_circle_alpha(&mut self, cx: i32, cy: i32, rad: i32, c: RgbColor, alpha: u8) {
        if rad <= 1 || alpha == 0 {
            return;
        }
        let r_out2 = rad * rad;
        let r_in2 = (rad - 2).max(0) * (rad - 2).max(0);
        let stride = self.w as usize;
        for dy in -rad..=rad {
            let py = cy + dy;
            if py < 0 || py >= self.h {
                continue;
            }
            let row_off = (py as usize) * stride;
            for dx in -rad..=rad {
                let px = cx + dx;
                let d2 = dx * dx + dy * dy;
                if px >= 0 && px < self.w && d2 <= r_out2 && d2 >= r_in2 {
                    self.blend_pixel(row_off + px as usize, c, alpha);
                }
            }
        }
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
                    let col = RgbColor::new(((p >> 16) & 0xFF) as u8, ((p >> 8) & 0xFF) as u8, (p & 0xFF) as u8);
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
            // Left and right sloping legs of the iconic Artan `^` chevron.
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

    /// Draws an 8-dot orbital loading ring around `(cx, cy)`.
    fn draw_orbital_spinner(&mut self, cx: i32, cy: i32, accent: RgbColor) {
        for dot in 0..8usize {
            let idx = (self.phase_idx + ORBIT_32.len() - dot * 3) % ORBIT_32.len();
            let (dx, dy) = ORBIT_32[idx];
            let alpha = match dot {
                0 => 255,
                1 => 210,
                2 => 165,
                3 => 125,
                4 => 90,
                5 => 62,
                6 => 40,
                _ => 24,
            };
            let rad = if dot <= 1 { 3 } else { 2 };
            self.fill_circle_alpha(cx + dx, cy + dy, rad, accent, alpha);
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

    /// Renders UTF-8 text centered around `center_x` at `y` with TrueType anti-aliasing (or crisp bitmap fallback).
    fn draw_text_centered(&mut self, center_x: i32, y: i32, text: &str, px_h: i32, col: RgbColor, alpha: u8) {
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

    /// Renders a single frame of the Boot Animation (or System Update screen when `update_title` is `Some`).
    fn render_boot_frame(&mut self, update_title: Option<&str>, update_note: Option<&str>) {
        self.frame.copy_from_slice(&self.bg_cache);

        let cx = self.w / 2;
        let cy = self.h / 2;
        let is_update = update_title.is_some();
        let accent = if self.safe_mode && !is_update {
            RgbColor::new(245, 158, 11)
        } else {
            RgbColor::new(56, 189, 248)
        };
        let text_hi = RgbColor::new(241, 245, 249);
        let text_muted = RgbColor::new(148, 163, 184);

        // Top mode banner pill (Update / Safe Mode / Recovery armed)
        if is_update {
            let banner = crate::i18n::tr("boot.update.banner", "ARTAN OS SYSTEM UPDATE");
            let bw = (self.measure_text(&banner, 15) + 36).max(240);
            self.fill_rounded_rect_alpha(cx - bw / 2, 28, bw, 30, 15, RgbColor::new(14, 52, 86), 220);
            self.stroke_rounded_rect_alpha(cx - bw / 2, 28, bw, 30, 15, accent, 235);
            self.draw_text_centered(cx, 35, &banner, 15, accent, 255);
        } else if self.safe_mode {
            let banner = crate::i18n::tr(
                "boot.safe_banner",
                "SAFE MODE — Minimal graphics, autostart disabled",
            );
            let bw = (self.measure_text(&banner, 15) + 36).max(320);
            self.fill_rounded_rect_alpha(cx - bw / 2, 28, bw, 30, 15, RgbColor::new(72, 42, 8), 230);
            self.stroke_rounded_rect_alpha(cx - bw / 2, 28, bw, 30, 15, accent, 240);
            self.draw_text_centered(cx, 35, &banner, 15, RgbColor::new(253, 224, 71), 255);
        }

        // Centered Artan OS Logo Emblem
        let logo_y = cy - 128;
        if let Some(icon) = self.logo_icon.clone() {
            self.blit_image_alpha(&icon, cx - (icon.width as i32) / 2, logo_y, 255);
        } else {
            self.draw_procedural_artan_chevron(cx, logo_y + 46, 84);
        }

        // Brand title or Update heading
        if let Some(utitle) = update_title {
            self.draw_text_centered(cx, cy - 16, utitle, 24, text_hi, 255);
            if let Some(note) = update_note {
                self.draw_text_centered(cx, cy + 16, note, 15, text_muted, 235);
            }
        } else {
            self.draw_text_centered(cx, cy - 16, "Artan OS", 30, text_hi, 255);
        }

        // Animated 8-dot orbital spinner
        self.draw_orbital_spinner(cx, cy + 56, accent);

        // Sleek rounded progress bar (`360x6`) + animated specular shimmer
        let bar_w = 360;
        let bar_h = 6;
        let bar_x = cx - bar_w / 2;
        let bar_y = cy + 96;
        self.fill_rounded_rect_alpha(bar_x, bar_y, bar_w, bar_h, 3, RgbColor::new(26, 38, 60), 230);
        let fill_w = ((bar_w * (self.progress_pct as i32)) / 100).clamp(0, bar_w);
        if fill_w > 0 {
            self.fill_rounded_rect_alpha(bar_x, bar_y, fill_w, bar_h, 3, accent, 245);
            // Traveling highlight pulse inside the filled progress bar
            if fill_w > 24 {
                let shim_x = bar_x + (((self.phase_idx as i32) * fill_w) / ORBIT_32.len() as i32);
                let sw = 24.min(bar_x + fill_w - shim_x);
                if sw > 2 {
                    self.fill_rounded_rect_alpha(shim_x, bar_y, sw, bar_h, 3, RgbColor::new(224, 247, 255), 140);
                }
            }
        }

        // Live milestone status caption + percentage
        let status_line = if is_update {
            format!("{}  ({}%)", self.status_text, self.progress_pct)
        } else {
            self.status_text.clone()
        };
        self.draw_text_centered(cx, bar_y + 18, &status_line, 15, text_muted, 245);

        // Bottom strip: Update warning OR interactive F8/F9 hotkey guide
        let foot_y = self.h - 46;
        if is_update {
            let warn = crate::i18n::tr(
                "boot.update.warning",
                "Please keep your computer powered on during the update.",
            );
            self.draw_text_centered(cx, foot_y, &warn, 15, RgbColor::new(251, 191, 36), 235);
        } else {
            let hint = crate::i18n::tr(
                "boot.hotkey_hint",
                "[F8] Safe Mode   |   [F9] Kernel Recovery",
            );
            let hw = (self.measure_text(&hint, 14) + 32).max(280);
            self.fill_rounded_rect_alpha(cx - hw / 2, foot_y - 6, hw, 28, 14, RgbColor::new(15, 23, 42), 195);
            self.stroke_rounded_rect_alpha(cx - hw / 2, foot_y - 6, hw, 28, 14, RgbColor::new(51, 65, 85), 165);
            self.draw_text_centered(cx, foot_y, &hint, 14, text_muted, 230);
        }

        self.present();
    }

    /// Renders a single frame of the frosted **Welcome Greeting Screen**.
    fn render_welcome_frame(
        &mut self,
        initial: char,
        greeting: &str,
        subtitle: &str,
        hint: &str,
        opacity: u8,
    ) {
        self.frame.copy_from_slice(&self.bg_cache);

        let cx = self.w / 2;
        let cy = self.h / 2;
        let is_safe = self.safe_mode || recovery::is_safe_mode();
        let accent = if is_safe {
            RgbColor::new(245, 158, 11)
        } else {
            RgbColor::new(56, 189, 248)
        };
        let text_hi = RgbColor::new(248, 250, 252);
        let text_muted = RgbColor::new(148, 163, 184);

        // Frosted Artan 1.0 Welcome Card
        let card_w = 500;
        let card_h = 264;
        let card_x = cx - card_w / 2;
        let card_y = cy - card_h / 2 - 10;

        let card_alpha = ((208u32 * opacity as u32) / 255) as u8;
        let border_alpha = ((175u32 * opacity as u32) / 255) as u8;
        self.fill_rounded_rect_alpha(card_x, card_y, card_w, card_h, 18, RgbColor::new(16, 24, 42), card_alpha);
        self.stroke_rounded_rect_alpha(card_x, card_y, card_w, card_h, 18, accent, border_alpha);

        // Circular user avatar badge with subtle outer glow ring
        let av_y = card_y + 58;
        self.fill_circle_alpha(cx, av_y, 38, accent, ((36u32 * opacity as u32) / 255) as u8);
        self.fill_circle_alpha(cx, av_y, 32, RgbColor::new(24, 36, 62), ((240u32 * opacity as u32) / 255) as u8);
        self.stroke_circle_alpha(cx, av_y, 33, accent, ((220u32 * opacity as u32) / 255) as u8);

        let mut ibuf = [0u8; 4];
        let istr = initial.encode_utf8(&mut ibuf);
        self.draw_text_centered(cx, av_y - 14, istr, 28, accent, opacity);

        // Large localized Welcome Greeting
        self.draw_text_centered(cx, card_y + 108, greeting, 24, text_hi, opacity);

        // Subtitle (Safe Mode highlighted in warm amber, normal in soft slate)
        let sub_col = if is_safe {
            RgbColor::new(253, 224, 71)
        } else {
            text_muted
        };
        self.draw_text_centered(cx, card_y + 144, subtitle, 15, sub_col, opacity);

        // Orbital spinner inside the card
        self.draw_orbital_spinner(cx, card_y + 194, accent);

        // Live RTC Clock + Locale info pill inside card bottom
        let dt = rtc::now_local();
        let meta = format!(
            "{:02}:{:02}  •  {:02}.{:02}.{:04}  •  {}",
            dt.hour,
            dt.minute,
            dt.day,
            dt.month,
            dt.year,
            crate::i18n::active_code()
        );
        self.draw_text_centered(cx, card_y + card_h - 32, &meta, 14, text_muted, opacity);

        // Small Safe Mode badge in top-right if active
        if is_safe {
            let sb = crate::i18n::tr("recovery.safe_badge", "SAFE MODE");
            let sw = self.measure_text(&sb, 14) + 28;
            self.fill_rounded_rect_alpha(self.w - sw - 20, 18, sw, 26, 13, RgbColor::new(72, 42, 8), opacity);
            self.stroke_rounded_rect_alpha(self.w - sw - 20, 18, sw, 26, 13, accent, opacity);
            self.draw_text_centered(self.w - sw / 2 - 20, 24, &sb, 14, RgbColor::new(253, 224, 71), opacity);
        }

        // Bottom skip hint
        self.draw_text_centered(cx, self.h - 42, hint, 14, text_muted, ((185u32 * opacity as u32) / 255) as u8);

        let _ = GLYPH_HEIGHT_16;
        self.present();
    }
}

/// Live preview helper invoked from `bootscreen preview` / `bootscreen update` shell commands.
pub fn run_live_preview(info: FramebufferInfo, mode: u8) {
    let mut splash = BootSplash::begin(info);
    splash.load_brand_assets();
    splash.sync_boot_mode(recovery::active_boot_mode());
    match mode {
        1 => {
            // Preview Boot Animation + Welcome Screen
            splash.set_stage(
                25,
                &crate::i18n::tr("boot.stage.sys", "Loading fonts & localization..."),
            );
            splash.animate_boot_completion(75);
            if !splash.recovery_requested() {
                splash.show_welcome_screen(150);
            }
        }
        2 => {
            // Preview System Update Screen + Welcome Screen (non-destructive demo)
            let demo = PendingUpdate {
                version: String::from("1.1.0"),
                note: String::from("Artan OS Core, Artan UI & .artloc Language Pack"),
            };
            splash.run_update_sequence(&demo, false);
            splash.show_welcome_screen(140);
        }
        _ => {
            // Preview Welcome Screen directly
            splash.show_welcome_screen(160);
        }
    }
}

/// Displays the frosted Welcome Greeting Screen for a newly authenticated or switched user session.
pub fn show_session_welcome(info: FramebufferInfo) {
    let mut splash = BootSplash::begin(info);
    splash.load_brand_assets();
    splash.sync_boot_mode(recovery::active_boot_mode());
    splash.show_welcome_screen(115);
}
