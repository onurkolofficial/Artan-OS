//! # Live / Uninstalled Welcome Choice Screen & OS Selector Preview (`kernel/src/ui/live_welcome.rs`)
//!
//! Displays a modern, mouse- and keyboard-enabled, double-buffered two-card choice screen
//! (**"Install Artan OS" / "Artan OS'u Yükle"** and **"Try Artan OS" / "Artan OS'u Dene"**)
//! whenever Artan OS is booted from Live ISO / USB removable media or is not yet installed
//! onto internal storage (`/Data/System/installed.cfg` absent).
//!
//! When Artan OS is installed on internal storage (and not booted from USB/Live ISO),
//! this screen is skipped completely with zero boot delay.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, Ordering};

use artan_shared::{boot_flags, FramebufferInfo, PixelFormat};

use crate::arch::{self, power};
use crate::constants::PATH;
use crate::drivers::keyboard::{self, KEY_DOWN, KEY_F5, KEY_LEFT, KEY_RIGHT, KEY_UP};
use crate::drivers::{mouse, timer, usb_xhci};
use crate::font::{self, glyph_16_for, GLYPH_WIDTH};
use crate::framebuffer::RgbColor;
use crate::fs;
use crate::image::ImageBuffer;
use crate::serial_println;

static EMBEDDED_ARTAN_ICON_PNG: &[u8] = include_bytes!("../../../assets/Images/artan-icon.png");

static BOOT_FLAGS_SNAPSHOT: AtomicU32 = AtomicU32::new(0);
static OTHER_OS_COUNT_SNAPSHOT: AtomicU32 = AtomicU32::new(0);

/// Records the `BootInfo` boot environment flags and discovered external OS count at early boot.
pub fn record_boot_info(flags: u32, other_os_count: u32) {
    BOOT_FLAGS_SNAPSHOT.store(flags, Ordering::Release);
    OTHER_OS_COUNT_SNAPSHOT.store(other_os_count, Ordering::Release);
}

/// Returns the raw [`artan_shared::boot_flags`] bitmask passed by `artan-boot`.
#[inline]
pub fn boot_flags() -> u32 {
    BOOT_FLAGS_SNAPSHOT.load(Ordering::Acquire)
}

/// Returns the number of external operating systems discovered by `artan-boot` or `os-detector`.
#[inline]
pub fn other_os_count() -> u32 {
    OTHER_OS_COUNT_SNAPSHOT.load(Ordering::Acquire)
}

/// Updates the cached external operating system count after a live `os-detector` scan.
#[inline]
pub fn set_detected_other_os_count(count: u32) {
    OTHER_OS_COUNT_SNAPSHOT.store(count, Ordering::Release);
}

/// Returns `true` when booted from USB or removable media.
#[inline]
pub fn is_usb_boot() -> bool {
    (boot_flags() & boot_flags::USB_MEDIA) != 0
}

/// Returns `true` when booted from a Live ISO image or running on the Live RAM disk.
#[inline]
pub fn is_live_iso_boot() -> bool {
    (boot_flags() & boot_flags::LIVE_ISO) != 0 || crate::drivers::ahci::is_live_ram_disk()
}

/// Returns `true` when Artan OS is installed onto internal non-removable storage.
pub fn is_system_installed() -> bool {
    if is_usb_boot() || is_live_iso_boot() {
        return false;
    }
    fs::read_file(PATH.CFG.INSTALLED).is_ok()
}

/// Returns `true` when the pre-desktop 2-card **"Install / Try Artan OS"** screen should be shown.
pub fn should_show_live_welcome() -> bool {
    !is_system_installed()
}

// ============================================================================
// Pure-Integer Double-Buffered Canvas (Artan Sans TTF + Rounded Glass Cards)
// ============================================================================

struct WelcomeCanvas {
    info: FramebufferInfo,
    w: i32,
    h: i32,
    bg_cache: Vec<u32>,
    frame: Vec<u32>,
    logo: Option<ImageBuffer>,
}

impl WelcomeCanvas {
    fn new(info: FramebufferInfo) -> Self {
        let w = info.width.max(640) as i32;
        let h = info.height.max(480) as i32;
        let pixels = (w as usize).saturating_mul(h as usize);
        let logo = ImageBuffer::decode_bounded(EMBEDDED_ARTAN_ICON_PNG, 54, 54).ok();

        let mut canvas = Self {
            info,
            w,
            h,
            bg_cache: vec![0u32; pixels],
            frame: vec![0u32; pixels],
            logo,
        };
        canvas.build_atmospheric_bg();
        canvas
    }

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

    fn build_atmospheric_bg(&mut self) {
        let w = self.w;
        let h = self.h.max(1);
        let cx1 = w / 3;
        let cy1 = h / 2 - 40;
        let cx2 = (w * 2) / 3;
        let cy2 = h / 2 + 20;
        let r_max2 = ((w / 2) as i64).saturating_mul((w / 2) as i64).max(1);

        for y in 0..h {
            let base_r = 8 + (y * 6) / h;
            let base_g = 13 + (y * 10) / h;
            let base_b = 26 + (y * 16) / h;
            let dy1 = (y - cy1) as i64;
            let dy2 = (y - cy2) as i64;
            let row_off = (y as usize) * (w as usize);
            for x in 0..w {
                let dx1 = (x - cx1) as i64;
                let dx2 = (x - cx2) as i64;
                let d1 = dx1 * dx1 + dy1 * dy1;
                let d2 = dx2 * dx2 + dy2 * dy2;

                let glow1 = if d1 < r_max2 {
                    (((r_max2 - d1) * 26) / r_max2) as i32
                } else {
                    0
                };
                let glow2 = if d2 < r_max2 {
                    (((r_max2 - d2) * 22) / r_max2) as i32
                } else {
                    0
                };

                let r = (base_r + glow1 / 4).min(255) as u8;
                let g = (base_g + glow1 / 2 + glow2 / 2).min(255) as u8;
                let b = (base_b + glow1 + glow2).min(255) as u8;
                self.bg_cache[row_off + x as usize] = self.encode(RgbColor::new(r, g, b));
            }
        }
    }

    fn reset_to_bg(&mut self) {
        self.frame.copy_from_slice(&self.bg_cache);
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

    #[inline]
    fn put_px(&mut self, x: i32, y: i32, c: RgbColor, alpha: u8) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return;
        }
        let idx = (y as usize) * (self.w as usize) + (x as usize);
        self.blend_pixel(idx, c, alpha);
    }

    fn fill_rect_alpha(&mut self, x: i32, y: i32, w: i32, h: i32, c: RgbColor, alpha: u8) {
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x + w).min(self.w);
        let y1 = (y + h).min(self.h);
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let sw = self.w as usize;
        for py in y0..y1 {
            let row = (py as usize) * sw;
            for px in x0..x1 {
                self.blend_pixel(row + px as usize, c, alpha);
            }
        }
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

    fn stroke_rounded_rect(&mut self, x: i32, y: i32, w: i32, h: i32, r: i32, c: RgbColor, alpha: u8) {
        if w < 2 || h < 2 {
            return;
        }
        let rad = r.min(w / 2).min(h / 2).max(0);
        self.fill_rect_alpha(x + rad, y, w - rad * 2, 1, c, alpha);
        self.fill_rect_alpha(x + rad, y + h - 1, w - rad * 2, 1, c, alpha);
        self.fill_rect_alpha(x, y + rad, 1, h - rad * 2, c, alpha);
        self.fill_rect_alpha(x + w - 1, y + rad, 1, h - rad * 2, c, alpha);
        let r2 = rad * rad;
        for dy in 0..rad {
            let cy = rad - 1 - dy;
            let mut inset = 0i32;
            while inset < rad && (rad - 1 - inset) * (rad - 1 - inset) + cy * cy > r2 {
                inset += 1;
            }
            self.put_px(x + inset, y + dy, c, alpha);
            self.put_px(x + w - 1 - inset, y + dy, c, alpha);
            self.put_px(x + inset, y + h - 1 - dy, c, alpha);
            self.put_px(x + w - 1 - inset, y + h - 1 - dy, c, alpha);
        }
    }

    fn blit_logo_centered(&mut self, cx: i32, y: i32) {
        let Some(img) = self.logo.clone() else {
            return;
        };
        let iw = img.width as i32;
        let ih = img.height as i32;
        let dst_x = cx - iw / 2;
        let stride = self.w as usize;
        for sy in 0..ih {
            let py = y + sy;
            if py < 0 || py >= self.h {
                continue;
            }
            let dst_row = (py as usize) * stride;
            let src_row = (sy as usize) * (iw as usize);
            for sx in 0..iw {
                let px = dst_x + sx;
                if px < 0 || px >= self.w {
                    continue;
                }
                let p = img.pixels[src_row + sx as usize];
                let a = ((p >> 24) & 0xFF) as u8;
                if a > 0 {
                    let col = RgbColor::new(
                        ((p >> 16) & 0xFF) as u8,
                        ((p >> 8) & 0xFF) as u8,
                        (p & 0xFF) as u8,
                    );
                    self.blend_pixel(dst_row + px as usize, col, a);
                }
            }
        }
    }

    fn measure_text(&self, text: &str, px_h: i32) -> i32 {
        let mut total = 0i32;
        let fallback_adv = ((GLYPH_WIDTH as i32 + 1) * (px_h / 16).max(1)).max(9);
        for ch in text.chars() {
            let adv = font::with_ttf_glyph(ch, px_h, |g| g.advance).unwrap_or(fallback_adv);
            total += adv;
        }
        total
    }

    fn draw_text(&mut self, mut x: i32, y: i32, text: &str, px_h: i32, col: RgbColor, alpha: u8) {
        let scale = (px_h / 16).max(1).min(3);
        let stride = self.w as usize;
        for ch in text.chars() {
            if x >= self.w - 12 {
                break;
            }
            let drawn = font::with_ttf_glyph(ch, px_h, |g| {
                let gx0 = x + g.x_off;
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
            if let Some(adv) = drawn {
                x += adv;
            } else {
                let glyph = glyph_16_for(ch);
                for (row, &bits) in glyph.iter().enumerate() {
                    for c_i in 0..8i32 {
                        if ((bits >> (7 - c_i)) & 1) != 0 {
                            self.fill_rect_alpha(
                                x + c_i * scale,
                                y + (row as i32) * scale,
                                scale,
                                scale,
                                col,
                                alpha,
                            );
                        }
                    }
                }
                x += (GLYPH_WIDTH as i32 + 1) * scale;
            }
        }
    }

    fn draw_text_centered(&mut self, cx: i32, y: i32, text: &str, px_h: i32, col: RgbColor, alpha: u8) {
        let tw = self.measure_text(text, px_h);
        self.draw_text((cx - tw / 2).max(12), y, text, px_h, col, alpha);
    }

    /// Word-wraps `text` cleanly inside `max_w` and draws each line centered at `cx`.
    fn draw_wrapped_centered(
        &mut self,
        cx: i32,
        mut y: i32,
        max_w: i32,
        text: &str,
        px_h: i32,
        line_gap: i32,
        col: RgbColor,
        alpha: u8,
    ) -> i32 {
        let mut line = String::new();
        for word in text.split_whitespace() {
            let cand = if line.is_empty() {
                String::from(word)
            } else {
                let mut s = line.clone();
                s.push(' ');
                s.push_str(word);
                s
            };
            if !line.is_empty() && self.measure_text(&cand, px_h) > max_w {
                self.draw_text_centered(cx, y, &line, px_h, col, alpha);
                y += px_h + line_gap;
                line = String::from(word);
            } else {
                line = cand;
            }
        }
        if !line.is_empty() {
            self.draw_text_centered(cx, y, &line, px_h, col, alpha);
            y += px_h + line_gap;
        }
        y
    }

    /// Draws a crisp vector "Install onto Disk" emblem (drive bay + downward arrow).
    fn draw_install_icon(&mut self, cx: i32, cy: i32, accent: RgbColor) {
        // Vertical arrow shaft
        self.fill_rounded_rect_alpha(cx - 2, cy - 16, 4, 18, 2, accent, 255);
        // Arrowhead (downward triangle)
        for row in 0..9 {
            let hw = 8 - row;
            self.fill_rect_alpha(cx - hw, cy - 1 + row, hw * 2 + 1, 1, accent, 255);
        }
        // Storage drive base box
        self.stroke_rounded_rect(cx - 18, cy + 10, 36, 12, 4, accent, 255);
        self.stroke_rounded_rect(cx - 17, cy + 11, 34, 10, 3, accent, 220);
        // Drive LED dot
        self.fill_rounded_rect_alpha(cx + 9, cy + 14, 4, 4, 2, RgbColor::new(52, 211, 153), 255);
    }

    /// Draws a crisp vector "Try Live Desktop" emblem (monitor + play triangle).
    fn draw_try_icon(&mut self, cx: i32, cy: i32, accent: RgbColor) {
        // Monitor bezel
        self.stroke_rounded_rect(cx - 20, cy - 16, 40, 26, 5, accent, 255);
        self.stroke_rounded_rect(cx - 19, cy - 15, 38, 24, 4, accent, 220);
        // Stand neck + base
        self.fill_rect_alpha(cx - 3, cy + 10, 6, 6, accent, 230);
        self.fill_rounded_rect_alpha(cx - 11, cy + 16, 22, 3, 1, accent, 255);
        // Centered play triangle inside monitor
        for dy in -6..=6i32 {
            let span = (7 - dy.abs()).max(1) * 2 - 1;
            self.fill_rect_alpha(cx - 4, cy - 3 + dy, span, 1, RgbColor::new(241, 245, 249), 245);
        }
    }

    fn draw_cursor(&mut self, mx: i32, my: i32) {
        const ARROW: [&str; 16] = [
            "X...............",
            "XX..............",
            "XOX.............",
            "XOOX............",
            "XOOOX...........",
            "XOOOOX..........",
            "XOOOOOX.........",
            "XOOOOOOX........",
            "XOOOOOOOX.......",
            "XOOOOOOOOX......",
            "XOOOOOXXXXX.....",
            "XOOXOOX.........",
            "XOX.XOOX........",
            "XX..XOOX........",
            "X....XOOX.......",
            ".....XXXX.......",
        ];
        let outline = RgbColor::new(8, 12, 22);
        let fill = RgbColor::new(248, 250, 252);
        for (ry, row) in ARROW.iter().enumerate() {
            for (rx, b) in row.bytes().enumerate() {
                match b {
                    b'X' => self.put_px(mx + rx as i32, my + ry as i32, outline, 255),
                    b'O' => self.put_px(mx + rx as i32, my + ry as i32, fill, 255),
                    _ => {}
                }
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
}

#[inline]
fn rect_contains(r: (i32, i32, i32, i32), x: i32, y: i32) -> bool {
    x >= r.0 && y >= r.1 && x < r.0 + r.2 && y < r.1 + r.3
}

/// Runs the interactive, mouse- and keyboard-enabled 2-card **"Install / Try Artan OS"** screen.
///
/// - When `preview_mode == false`: runs during pre-desktop boot whenever Artan OS is not installed
///   or booted from Live ISO / USB media.
/// - When `preview_mode == true`: runs via `bootscreen live` without shutting down or rebooting.
pub fn run_live_welcome(fb_info: FramebufferInfo, preview_mode: bool) {
    if !fb_info.is_available() {
        return;
    }

    serial_println!(
        "[LIVE-WELCOME] Entering Live/Uninstalled Welcome Screen (preview={}, usb={}, live_iso={}, installed={}).",
        preview_mode,
        is_usb_boot(),
        is_live_iso_boot(),
        is_system_installed()
    );

    crate::ui::boot_splash::disable_irq_spinner();
    arch::enable_interrupts();
    while keyboard::pop_char().is_some() {}

    let mut canvas = WelcomeCanvas::new(fb_info);
    mouse::set_bounds(canvas.w as u32, canvas.h as u32);
    let m0 = mouse::state();
    let mut mx = if m0.x == 0 && m0.y == 0 { canvas.w / 2 } else { m0.x };
    let mut my = if m0.x == 0 && m0.y == 0 { canvas.h / 2 } else { m0.y };
    let mut prev_left = m0.left;

    // 0 = Install Artan OS (left card), 1 = Try Artan OS (right card)
    let mut selected: usize = 1;
    let mut show_install_modal = false;
    let mut modal_btn_focus: usize = 1; // 0 = Back, 1 = Try Artan OS
    let mut dirty = true;

    let gap = 32;
    let card_w = ((canvas.w - 160 - gap) / 2).clamp(280, 380);
    let card_h = (canvas.h - 280).clamp(260, 330);
    let total_w = card_w * 2 + gap;
    let start_x = (canvas.w - total_w) / 2;
    let cards_y = ((canvas.h - card_h) / 2 + 24).max(176);

    let install_rect = (start_x, cards_y, card_w, card_h);
    let try_rect = (start_x + card_w + gap, cards_y, card_w, card_h);
    let lang_rect = (canvas.w - 118, 24, 88, 32);

    let footer_y = canvas.h - 56;
    let btn_off_rect = (canvas.w - 154, footer_y, 124, 34);
    let btn_reb_rect = (canvas.w - 306, footer_y, 142, 34);
    let btn_close_preview = (canvas.w - 194, footer_y, 164, 34);

    let modal_w = 500.min(canvas.w - 80);
    let modal_h = 236;
    let modal_x = (canvas.w - modal_w) / 2;
    let modal_y = (canvas.h - modal_h) / 2;
    let modal_back_rect = (modal_x + 36, modal_y + modal_h - 58, 176, 38);
    let modal_try_rect = (modal_x + modal_w - 236, modal_y + modal_h - 58, 200, 38);

    loop {
        usb_xhci::poll();
        let ms = mouse::state();
        let moved = ms.x != mx || ms.y != my;
        let clicked = ms.left && !prev_left;
        prev_left = ms.left;
        if moved {
            mx = ms.x.clamp(0, canvas.w - 1);
            my = ms.y.clamp(0, canvas.h - 1);
            dirty = true;
        }

        if moved || clicked {
            if show_install_modal {
                if rect_contains(modal_back_rect, mx, my) {
                    modal_btn_focus = 0;
                    if clicked {
                        show_install_modal = false;
                        dirty = true;
                    }
                } else if rect_contains(modal_try_rect, mx, my) {
                    modal_btn_focus = 1;
                    if clicked {
                        serial_println!("[LIVE-WELCOME] User chose 'Try Artan OS' from installer notice.");
                        return;
                    }
                }
            } else {
                if rect_contains(install_rect, mx, my) {
                    if selected != 0 {
                        selected = 0;
                        dirty = true;
                    }
                    if clicked {
                        show_install_modal = true;
                        dirty = true;
                    }
                } else if rect_contains(try_rect, mx, my) {
                    if selected != 1 {
                        selected = 1;
                        dirty = true;
                    }
                    if clicked {
                        serial_println!("[LIVE-WELCOME] User selected 'Try Artan OS' -> entering live session.");
                        return;
                    }
                } else if clicked && rect_contains(lang_rect, mx, my) {
                    let next_code = if crate::i18n::active_code().eq_ignore_ascii_case("tr-TR") {
                        "en-US"
                    } else {
                        "tr-TR"
                    };
                    let _ = crate::i18n::set_locale(next_code);
                    dirty = true;
                } else if clicked && preview_mode && rect_contains(btn_close_preview, mx, my) {
                    return;
                } else if clicked && !preview_mode && rect_contains(btn_reb_rect, mx, my) {
                    let _ = fs::sync();
                    power::reboot_immediate();
                } else if clicked && !preview_mode && rect_contains(btn_off_rect, mx, my) {
                    let _ = fs::sync();
                    power::shutdown_immediate();
                }
            }
        }

        while let Some(ch) = keyboard::pop_char() {
            dirty = true;
            if show_install_modal {
                match ch {
                    '\x1B' => show_install_modal = false,
                    KEY_LEFT | KEY_RIGHT | '\t' => modal_btn_focus = 1 - modal_btn_focus,
                    '\n' | '\r' | ' ' => {
                        if modal_btn_focus == 0 {
                            show_install_modal = false;
                        } else {
                            return;
                        }
                    }
                    _ => {}
                }
            } else {
                match ch {
                    KEY_LEFT => selected = 0,
                    KEY_RIGHT => selected = 1,
                    '\t' => selected = 1 - selected,
                    '1' => {
                        selected = 0;
                        show_install_modal = true;
                    }
                    '2' => {
                        serial_println!("[LIVE-WELCOME] User pressed [2] 'Try Artan OS'.");
                        return;
                    }
                    '\n' | '\r' | ' ' => {
                        if selected == 0 {
                            show_install_modal = true;
                        } else {
                            serial_println!("[LIVE-WELCOME] User confirmed 'Try Artan OS'.");
                            return;
                        }
                    }
                    'l' | 'L' => {
                        let next_code = if crate::i18n::active_code().eq_ignore_ascii_case("tr-TR") {
                            "en-US"
                        } else {
                            "tr-TR"
                        };
                        let _ = crate::i18n::set_locale(next_code);
                    }
                    'r' | 'R' if !preview_mode => {
                        let _ = fs::sync();
                        power::reboot_immediate();
                    }
                    's' | 'S' if !preview_mode => {
                        let _ = fs::sync();
                        power::shutdown_immediate();
                    }
                    '\x1B' if preview_mode => return,
                    _ => {}
                }
            }
        }

        if dirty {
            canvas.reset_to_bg();

            let text_hi = RgbColor::new(241, 245, 249);
            let text_muted = RgbColor::new(148, 163, 184);
            let sky = RgbColor::new(56, 189, 248);
            let cyan = RgbColor::new(34, 211, 238);
            let card_bg = RgbColor::new(18, 27, 45);
            let card_bg_sel = RgbColor::new(24, 38, 64);
            let border_idle = RgbColor::new(48, 66, 98);
            let pill_bg = RgbColor::new(22, 33, 54);
            let danger = RgbColor::new(239, 68, 68);

            // Top Brand Header
            canvas.blit_logo_centered(canvas.w / 2, 34);
            let title = crate::i18n::tr("live.welcome.title", "Welcome to Artan OS");
            let subtitle = crate::i18n::tr(
                "live.welcome.subtitle",
                "Choose whether to install Artan OS onto your drive or try the live desktop.",
            );
            canvas.draw_text_centered(canvas.w / 2, 98, &title, 28, text_hi, 255);
            canvas.draw_text_centered(canvas.w / 2, 134, &subtitle, 15, text_muted, 240);

            // Top-right TR | EN language switcher pill
            let is_tr = crate::i18n::active_code().eq_ignore_ascii_case("tr-TR");
            let lang_hov = rect_contains(lang_rect, mx, my);
            canvas.fill_rounded_rect_alpha(
                lang_rect.0,
                lang_rect.1,
                lang_rect.2,
                lang_rect.3,
                10,
                if lang_hov { card_bg_sel } else { pill_bg },
                235,
            );
            canvas.stroke_rounded_rect(
                lang_rect.0,
                lang_rect.1,
                lang_rect.2,
                lang_rect.3,
                10,
                if lang_hov { sky } else { border_idle },
                245,
            );
            canvas.draw_text_centered(
                lang_rect.0 + lang_rect.2 / 2,
                lang_rect.1 + 8,
                if is_tr { "TR | en" } else { "tr | EN" },
                14,
                sky,
                255,
            );

            // Left Card: Install Artan OS
            let inst_sel = selected == 0 && !show_install_modal;
            let inst_hov = rect_contains(install_rect, mx, my) && !show_install_modal;
            canvas.fill_rounded_rect_alpha(
                install_rect.0,
                install_rect.1,
                install_rect.2,
                install_rect.3,
                18,
                if inst_sel || inst_hov { card_bg_sel } else { card_bg },
                235,
            );
            canvas.stroke_rounded_rect(
                install_rect.0,
                install_rect.1,
                install_rect.2,
                install_rect.3,
                18,
                if inst_sel || inst_hov { sky } else { border_idle },
                255,
            );
            if inst_sel || inst_hov {
                canvas.stroke_rounded_rect(
                    install_rect.0 + 1,
                    install_rect.1 + 1,
                    install_rect.2 - 2,
                    install_rect.3 - 2,
                    17,
                    sky,
                    110,
                );
            }
            let icx = install_rect.0 + install_rect.2 / 2;
            canvas.fill_rounded_rect_alpha(icx - 36, install_rect.1 + 32, 72, 72, 20, RgbColor::new(14, 46, 76), 245);
            canvas.stroke_rounded_rect(icx - 36, install_rect.1 + 32, 72, 72, 20, sky, 175);
            canvas.draw_install_icon(icx, install_rect.1 + 66, sky);

            let inst_title = crate::i18n::tr("live.install.title", "Install Artan OS");
            let inst_desc = crate::i18n::tr(
                "live.install.desc",
                "Permanently install Artan OS onto your computer's internal storage drive.",
            );
            let inst_cta = crate::i18n::tr("live.install.cta", "Install");
            canvas.draw_text_centered(icx, install_rect.1 + 124, &inst_title, 21, text_hi, 255);
            canvas.draw_wrapped_centered(
                icx,
                install_rect.1 + 160,
                install_rect.2 - 52,
                &inst_desc,
                14,
                5,
                text_muted,
                235,
            );
            let inst_btn_w = 156;
            let inst_btn_y = install_rect.1 + install_rect.3 - 62;
            canvas.fill_rounded_rect_alpha(
                icx - inst_btn_w / 2,
                inst_btn_y,
                inst_btn_w,
                38,
                12,
                if inst_sel || inst_hov { sky } else { RgbColor::new(31, 64, 108) },
                255,
            );
            canvas.draw_text_centered(
                icx,
                inst_btn_y + 10,
                &inst_cta,
                15,
                if inst_sel || inst_hov { RgbColor::new(9, 14, 26) } else { text_hi },
                255,
            );

            // Right Card: Try Artan OS
            let try_sel = selected == 1 && !show_install_modal;
            let try_hov = rect_contains(try_rect, mx, my) && !show_install_modal;
            canvas.fill_rounded_rect_alpha(
                try_rect.0,
                try_rect.1,
                try_rect.2,
                try_rect.3,
                18,
                if try_sel || try_hov { card_bg_sel } else { card_bg },
                235,
            );
            canvas.stroke_rounded_rect(
                try_rect.0,
                try_rect.1,
                try_rect.2,
                try_rect.3,
                18,
                if try_sel || try_hov { cyan } else { border_idle },
                255,
            );
            if try_sel || try_hov {
                canvas.stroke_rounded_rect(
                    try_rect.0 + 1,
                    try_rect.1 + 1,
                    try_rect.2 - 2,
                    try_rect.3 - 2,
                    17,
                    cyan,
                    110,
                );
            }
            let tcx = try_rect.0 + try_rect.2 / 2;
            canvas.fill_rounded_rect_alpha(tcx - 36, try_rect.1 + 32, 72, 72, 20, RgbColor::new(14, 54, 66), 245);
            canvas.stroke_rounded_rect(tcx - 36, try_rect.1 + 32, 72, 72, 20, cyan, 175);
            canvas.draw_try_icon(tcx, try_rect.1 + 66, cyan);

            let try_title = crate::i18n::tr("live.try.title", "Try Artan OS");
            let try_desc = crate::i18n::tr(
                "live.try.desc",
                "Explore the full live Artan UI desktop without modifying your drive.",
            );
            let try_cta = crate::i18n::tr("live.try.cta", "Try Now");
            canvas.draw_text_centered(tcx, try_rect.1 + 124, &try_title, 21, text_hi, 255);
            canvas.draw_wrapped_centered(
                tcx,
                try_rect.1 + 160,
                try_rect.2 - 52,
                &try_desc,
                14,
                5,
                text_muted,
                235,
            );
            let try_btn_w = 156;
            let try_btn_y = try_rect.1 + try_rect.3 - 62;
            canvas.fill_rounded_rect_alpha(
                tcx - try_btn_w / 2,
                try_btn_y,
                try_btn_w,
                38,
                12,
                if try_sel || try_hov { cyan } else { RgbColor::new(24, 68, 86) },
                255,
            );
            canvas.draw_text_centered(
                tcx,
                try_btn_y + 10,
                &try_cta,
                15,
                if try_sel || try_hov { RgbColor::new(9, 14, 26) } else { text_hi },
                255,
            );

            // Bottom status bar (left media pill, center hint, right power / close preview buttons)
            let media_lbl = if preview_mode {
                crate::i18n::tr("live.media.preview", "Preview Mode")
            } else if is_usb_boot() {
                crate::i18n::tr("live.media.usb", "USB Live Media")
            } else if is_live_iso_boot() {
                crate::i18n::tr("live.media.iso", "Live ISO Session")
            } else {
                crate::i18n::tr("live.media.uninstalled", "Not Installed")
            };
            canvas.fill_rounded_rect_alpha(28, footer_y, 174, 34, 10, pill_bg, 220);
            canvas.stroke_rounded_rect(28, footer_y, 174, 34, 10, border_idle, 220);
            canvas.draw_text_centered(28 + 87, footer_y + 9, &media_lbl, 13, sky, 245);

            if preview_mode {
                let close_hov = rect_contains(btn_close_preview, mx, my);
                let close_lbl = crate::i18n::tr("live.preview.close", "[Esc] Close Preview");
                canvas.fill_rounded_rect_alpha(
                    btn_close_preview.0,
                    btn_close_preview.1,
                    btn_close_preview.2,
                    btn_close_preview.3,
                    10,
                    if close_hov { card_bg_sel } else { pill_bg },
                    235,
                );
                canvas.stroke_rounded_rect(
                    btn_close_preview.0,
                    btn_close_preview.1,
                    btn_close_preview.2,
                    btn_close_preview.3,
                    10,
                    if close_hov { sky } else { border_idle },
                    245,
                );
                canvas.draw_text_centered(
                    btn_close_preview.0 + btn_close_preview.2 / 2,
                    btn_close_preview.1 + 9,
                    &close_lbl,
                    13,
                    text_hi,
                    255,
                );
            } else {
                let reb_hov = rect_contains(btn_reb_rect, mx, my);
                let off_hov = rect_contains(btn_off_rect, mx, my);
                let reb_lbl = crate::i18n::tr("live.action.reboot", "[R] Reboot");
                let off_lbl = crate::i18n::tr("live.action.poweroff", "[S] Power Off");

                canvas.fill_rounded_rect_alpha(
                    btn_reb_rect.0,
                    btn_reb_rect.1,
                    btn_reb_rect.2,
                    btn_reb_rect.3,
                    10,
                    if reb_hov { card_bg_sel } else { pill_bg },
                    235,
                );
                canvas.stroke_rounded_rect(
                    btn_reb_rect.0,
                    btn_reb_rect.1,
                    btn_reb_rect.2,
                    btn_reb_rect.3,
                    10,
                    if reb_hov { sky } else { border_idle },
                    245,
                );
                canvas.draw_text_centered(
                    btn_reb_rect.0 + btn_reb_rect.2 / 2,
                    btn_reb_rect.1 + 9,
                    &reb_lbl,
                    13,
                    text_hi,
                    255,
                );

                canvas.fill_rounded_rect_alpha(
                    btn_off_rect.0,
                    btn_off_rect.1,
                    btn_off_rect.2,
                    btn_off_rect.3,
                    10,
                    if off_hov { RgbColor::new(62, 24, 30) } else { pill_bg },
                    235,
                );
                canvas.stroke_rounded_rect(
                    btn_off_rect.0,
                    btn_off_rect.1,
                    btn_off_rect.2,
                    btn_off_rect.3,
                    10,
                    if off_hov { danger } else { border_idle },
                    245,
                );
                canvas.draw_text_centered(
                    btn_off_rect.0 + btn_off_rect.2 / 2,
                    btn_off_rect.1 + 9,
                    &off_lbl,
                    13,
                    if off_hov { danger } else { text_hi },
                    255,
                );
            }

            // Optional Installer Placeholder Modal Overlay
            if show_install_modal {
                canvas.fill_rect_alpha(0, 0, canvas.w, canvas.h, RgbColor::new(4, 7, 15), 165);
                canvas.fill_rounded_rect_alpha(modal_x, modal_y, modal_w, modal_h, 18, RgbColor::new(19, 29, 49), 250);
                canvas.stroke_rounded_rect(modal_x, modal_y, modal_w, modal_h, 18, sky, 245);

                let m_title = crate::i18n::tr("live.modal.title", "Artan OS Installer");
                let m_body = crate::i18n::tr(
                    "live.modal.body",
                    "The guided disk installer will be crafted in the next milestone. You can continue into the full live desktop with 'Try Artan OS'.",
                );
                let m_back = crate::i18n::tr("live.modal.back", "Back");
                let m_try = crate::i18n::tr("live.try.title", "Try Artan OS");

                canvas.draw_text_centered(modal_x + modal_w / 2, modal_y + 28, &m_title, 22, text_hi, 255);
                canvas.draw_wrapped_centered(
                    modal_x + modal_w / 2,
                    modal_y + 74,
                    modal_w - 64,
                    &m_body,
                    15,
                    6,
                    text_muted,
                    245,
                );

                let back_hi = modal_btn_focus == 0 || rect_contains(modal_back_rect, mx, my);
                let try_hi = modal_btn_focus == 1 || rect_contains(modal_try_rect, mx, my);

                canvas.fill_rounded_rect_alpha(
                    modal_back_rect.0,
                    modal_back_rect.1,
                    modal_back_rect.2,
                    modal_back_rect.3,
                    10,
                    if back_hi { card_bg_sel } else { pill_bg },
                    245,
                );
                canvas.stroke_rounded_rect(
                    modal_back_rect.0,
                    modal_back_rect.1,
                    modal_back_rect.2,
                    modal_back_rect.3,
                    10,
                    if back_hi { sky } else { border_idle },
                    255,
                );
                canvas.draw_text_centered(
                    modal_back_rect.0 + modal_back_rect.2 / 2,
                    modal_back_rect.1 + 10,
                    &m_back,
                    15,
                    text_hi,
                    255,
                );

                canvas.fill_rounded_rect_alpha(
                    modal_try_rect.0,
                    modal_try_rect.1,
                    modal_try_rect.2,
                    modal_try_rect.3,
                    10,
                    if try_hi { cyan } else { RgbColor::new(24, 68, 86) },
                    255,
                );
                canvas.draw_text_centered(
                    modal_try_rect.0 + modal_try_rect.2 / 2,
                    modal_try_rect.1 + 10,
                    &m_try,
                    15,
                    if try_hi { RgbColor::new(9, 14, 26) } else { text_hi },
                    255,
                );
            }

            canvas.draw_cursor(mx, my);
            canvas.present();
            dirty = false;
        } else {
            arch::enable_interrupts_and_halt();
        }
    }
}

/// Interactive in-desktop **Artan OS Operating System Selector** (`bootscreen os-selector` / `os-detector preview`),
/// displaying strictly real operating systems discovered by [`crate::os_detector`] with live `[F5] Rescan`.
pub fn run_os_selector_preview(fb_info: FramebufferInfo) {
    if !fb_info.is_available() {
        return;
    }
    crate::ui::boot_splash::disable_irq_spinner();
    arch::enable_interrupts();
    while keyboard::pop_char().is_some() {}

    let mut canvas = WelcomeCanvas::new(fb_info);
    mouse::set_bounds(canvas.w as u32, canvas.h as u32);
    let m0 = mouse::state();
    let mut mx = if m0.x == 0 && m0.y == 0 { canvas.w / 2 } else { m0.x };
    let mut my = if m0.x == 0 && m0.y == 0 { canvas.h / 2 } else { m0.y };
    let mut prev_left = m0.left;

    let mut report = crate::os_detector::cached_or_scan();
    let mut selected: usize = 0;
    let mut rescan_notice: Option<String> = None;
    let mut dirty = true;
    let start_tick = timer::ticks();
    let mut countdown_active = true;
    let mut last_sec = 10u64;

    let card_w = (canvas.w - 160).clamp(520, 760);
    let card_x = (canvas.w - card_w) / 2;
    let list_y = 172;
    let row_h = 68;
    let lang_rect = (canvas.w - 118, 24, 88, 32);
    let rescan_rect = (canvas.w - 278, 24, 150, 32);

    loop {
        let visible_rows = report.entries.len().clamp(1, 6);
        let list_h = (visible_rows as i32) * row_h + 16;
        let close_rect = (canvas.w / 2 - 96, list_y + list_h + 56, 192, 38);

        usb_xhci::poll();
        let ms = mouse::state();
        let moved = ms.x != mx || ms.y != my;
        let clicked = ms.left && !prev_left;
        prev_left = ms.left;
        if moved {
            mx = ms.x.clamp(0, canvas.w - 1);
            my = ms.y.clamp(0, canvas.h - 1);
            countdown_active = false;
            dirty = true;
        }

        if countdown_active {
            let elapsed_s = timer::ticks().saturating_sub(start_tick) / 100;
            let rem = 10u64.saturating_sub(elapsed_s);
            if rem != last_sec {
                last_sec = rem;
                dirty = true;
            }
            if rem == 0 {
                return;
            }
        }

        let mut trigger_rescan = false;

        if moved || clicked {
            for i in 0..visible_rows {
                let ry = list_y + 8 + (i as i32) * row_h;
                let r = (card_x + 10, ry, card_w - 20, row_h - 8);
                if rect_contains(r, mx, my) {
                    if selected != i {
                        selected = i;
                        dirty = true;
                    }
                    if clicked {
                        return;
                    }
                }
            }
            if clicked && rect_contains(rescan_rect, mx, my) {
                trigger_rescan = true;
            } else if clicked && rect_contains(lang_rect, mx, my) {
                let next_code = if crate::i18n::active_code().eq_ignore_ascii_case("tr-TR") {
                    "en-US"
                } else {
                    "tr-TR"
                };
                let _ = crate::i18n::set_locale(next_code);
                dirty = true;
            } else if clicked && rect_contains(close_rect, mx, my) {
                return;
            }
        }

        while let Some(ch) = keyboard::pop_char() {
            countdown_active = false;
            dirty = true;
            match ch {
                KEY_UP => {
                    selected = if selected == 0 {
                        visible_rows.saturating_sub(1)
                    } else {
                        selected - 1
                    };
                }
                KEY_DOWN => {
                    selected = (selected + 1) % visible_rows;
                }
                KEY_F5 | 'r' | 'R' => {
                    trigger_rescan = true;
                }
                '\x1B' | '\n' | '\r' | ' ' => return,
                'l' | 'L' => {
                    let next_code = if crate::i18n::active_code().eq_ignore_ascii_case("tr-TR") {
                        "en-US"
                    } else {
                        "tr-TR"
                    };
                    let _ = crate::i18n::set_locale(next_code);
                }
                _ => {}
            }
        }

        if trigger_rescan {
            report = crate::os_detector::scan_all();
            selected = selected.min(report.entries.len().saturating_sub(1));
            countdown_active = false;
            let cnt_str = format!("{}", report.entries.len());
            rescan_notice = Some(crate::i18n::tr_fmt(
                "bootmenu.rescan_done",
                "Rescan complete: {count} OS(es) listed",
                &[("count", &cnt_str)],
            ));
            dirty = true;
            continue;
        }

        if dirty {
            canvas.reset_to_bg();

            let text_hi = RgbColor::new(241, 245, 249);
            let text_muted = RgbColor::new(148, 163, 184);
            let sky = RgbColor::new(56, 189, 248);
            let card_bg = RgbColor::new(18, 27, 45);
            let row_sel = RgbColor::new(26, 46, 76);
            let row_idle = RgbColor::new(22, 33, 54);
            let border = RgbColor::new(48, 66, 98);

            canvas.blit_logo_centered(canvas.w / 2, 28);
            let title = crate::i18n::tr("bootmenu.title", "Artan OS — Operating System Selector");
            let sub = crate::i18n::tr(
                "bootmenu.subtitle",
                "Select an operating system to start (shown automatically after installation when another OS is present)",
            );
            canvas.draw_text_centered(canvas.w / 2, 92, &title, 24, text_hi, 255);
            canvas.draw_text_centered(canvas.w / 2, 128, &sub, 14, text_muted, 235);

            // Top-right [F5] Rescan pill + TR | EN button
            let rhov = rect_contains(rescan_rect, mx, my);
            let rescan_lbl = crate::i18n::tr("bootmenu.rescan", "[F5] Rescan");
            canvas.fill_rounded_rect_alpha(
                rescan_rect.0,
                rescan_rect.1,
                rescan_rect.2,
                rescan_rect.3,
                10,
                if rhov { row_sel } else { row_idle },
                235,
            );
            canvas.stroke_rounded_rect(
                rescan_rect.0,
                rescan_rect.1,
                rescan_rect.2,
                rescan_rect.3,
                10,
                if rhov { sky } else { border },
                245,
            );
            canvas.draw_text_centered(
                rescan_rect.0 + rescan_rect.2 / 2,
                rescan_rect.1 + 8,
                &rescan_lbl,
                13,
                if rhov { sky } else { text_hi },
                255,
            );

            let is_tr = crate::i18n::active_code().eq_ignore_ascii_case("tr-TR");
            let lhov = rect_contains(lang_rect, mx, my);
            canvas.fill_rounded_rect_alpha(
                lang_rect.0,
                lang_rect.1,
                lang_rect.2,
                lang_rect.3,
                10,
                if lhov { row_sel } else { row_idle },
                235,
            );
            canvas.stroke_rounded_rect(
                lang_rect.0,
                lang_rect.1,
                lang_rect.2,
                lang_rect.3,
                10,
                if lhov { sky } else { border },
                245,
            );
            canvas.draw_text_centered(
                lang_rect.0 + lang_rect.2 / 2,
                lang_rect.1 + 8,
                if is_tr { "TR | en" } else { "tr | EN" },
                14,
                sky,
                255,
            );

            // Real OS list container
            canvas.fill_rounded_rect_alpha(card_x, list_y, card_w, list_h, 16, card_bg, 235);
            canvas.stroke_rounded_rect(card_x, list_y, card_w, list_h, 16, border, 255);

            for (i, entry) in report.entries.iter().take(visible_rows).enumerate() {
                let ry = list_y + 8 + (i as i32) * row_h;
                let rx = card_x + 10;
                let rw = card_w - 20;
                let rh = row_h - 8;
                let sel = i == selected;

                canvas.fill_rounded_rect_alpha(
                    rx,
                    ry,
                    rw,
                    rh,
                    12,
                    if sel { row_sel } else { row_idle },
                    245,
                );
                canvas.stroke_rounded_rect(
                    rx,
                    ry,
                    rw,
                    rh,
                    12,
                    if sel { sky } else { border },
                    255,
                );
                if sel {
                    canvas.fill_rounded_rect_alpha(rx + 4, ry + 10, 4, rh - 20, 2, sky, 255);
                }

                let (badge_bg, badge_fg, badge_txt) = match entry.kind {
                    crate::os_detector::DetectedOsKind::Artan => {
                        (RgbColor::new(14, 44, 68), sky, "OS")
                    }
                    crate::os_detector::DetectedOsKind::Windows => {
                        (RgbColor::new(16, 40, 74), RgbColor::new(59, 130, 246), "WIN")
                    }
                    crate::os_detector::DetectedOsKind::Linux => {
                        (RgbColor::new(46, 36, 18), RgbColor::new(251, 191, 36), ">_")
                    }
                    crate::os_detector::DetectedOsKind::MacOs => {
                        (RgbColor::new(38, 42, 54), RgbColor::new(226, 232, 240), "MAC")
                    }
                    crate::os_detector::DetectedOsKind::Bsd => {
                        (RgbColor::new(56, 22, 26), RgbColor::new(248, 113, 113), "BSD")
                    }
                    crate::os_detector::DetectedOsKind::Other => {
                        (RgbColor::new(30, 41, 59), text_muted, "EFI")
                    }
                };
                canvas.fill_rounded_rect_alpha(rx + 16, ry + 10, 40, 40, 10, badge_bg, 250);
                canvas.stroke_rounded_rect(rx + 16, ry + 10, 40, 40, 10, badge_fg, 220);
                canvas.draw_text_centered(rx + 36, ry + 22, badge_txt, 14, badge_fg, 255);

                canvas.draw_text(rx + 70, ry + 12, &entry.name, 16, text_hi, 255);
                let detail = if entry.partition.is_empty() {
                    entry.boot_path.clone()
                } else {
                    format!("{}  ·  {}", entry.boot_path, entry.partition)
                };
                canvas.draw_text(rx + 70, ry + 34, &detail, 13, text_muted, 230);

                let tag = if i == 0 {
                    crate::i18n::tr("bootmenu.default_tag", "Default")
                } else {
                    match entry.source {
                        crate::os_detector::OsDiscoverySource::RootPartition => {
                            crate::i18n::tr("bootmenu.source_root", "OS Root")
                        }
                        crate::os_detector::OsDiscoverySource::Manual => {
                            crate::i18n::tr("bootmenu.source_manual", "Manual")
                        }
                        _ => String::from("UEFI"),
                    }
                };
                let tw = canvas.measure_text(&tag, 13);
                canvas.draw_text(
                    rx + rw - tw - 18,
                    ry + 22,
                    &tag,
                    13,
                    if sel { sky } else { text_muted },
                    245,
                );
            }

            // Status note below the OS list (real detection count or rescan confirmation)
            let status_txt = if let Some(ref note) = rescan_notice {
                note.clone()
            } else if report.external_count() == 0 {
                crate::i18n::tr(
                    "bootmenu.only_artan",
                    "Only Artan OS detected — press [F5] to rescan or run 'os-detector scan'",
                )
            } else {
                let cstr = format!("{}", report.external_count());
                crate::i18n::tr_fmt(
                    "bootmenu.found_count",
                    "{count} external OS(es) detected",
                    &[("count", &cstr)],
                )
            };
            canvas.draw_text_centered(
                canvas.w / 2,
                list_y + list_h + 18,
                &status_txt,
                14,
                if rescan_notice.is_some() { sky } else { text_muted },
                245,
            );

            let close_hov = rect_contains(close_rect, mx, my);
            let close_lbl = crate::i18n::tr("live.preview.close", "[Esc] Close Preview");
            canvas.fill_rounded_rect_alpha(
                close_rect.0,
                close_rect.1,
                close_rect.2,
                close_rect.3,
                10,
                if close_hov { row_sel } else { row_idle },
                240,
            );
            canvas.stroke_rounded_rect(
                close_rect.0,
                close_rect.1,
                close_rect.2,
                close_rect.3,
                10,
                if close_hov { sky } else { border },
                250,
            );
            canvas.draw_text_centered(
                close_rect.0 + close_rect.2 / 2,
                close_rect.1 + 10,
                &close_lbl,
                14,
                text_hi,
                255,
            );

            canvas.draw_cursor(mx, my);
            canvas.present();
            dirty = false;
        } else {
            arch::enable_interrupts_and_halt();
        }
    }
}
