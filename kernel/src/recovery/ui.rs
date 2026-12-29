//! # Ring 0 Categorized Grid-Card Kernel Recovery UI & CLI Shell (`kernel/src/recovery/ui.rs`)
//!
//! Pure-integer, double-buffered GOP framebuffer Recovery Environment completely independent
//! of Ring 3 apps and the Window Manager:
//! - **Home Hub:** 3×2 Grid Cards (`Terminal`, `Backup & Reset`, `Filesystem`, `System Tools`,
//!   `Diagnostics & Debug`, `Boot & Power`), live health telemetry pill, and 4 quick-boot buttons.
//! - **Category Subpages:** Left action list + right live monospace diagnostic console + clickable
//!   `[Esc] Back to Menu` header button.
//! - **Confirmation Modal:** Two-step mouse+keyboard confirmation overlay for destructive operations.
//! - **Ring 0 Recovery Shell (`recovery>`):** Full interactive CLI with history & `backup` commands.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::Ordering;

use artan_shared::{FramebufferInfo, PixelFormat};

use crate::arch::{self, power};
use crate::backup::{self, BackupScope, SnapshotInfo};
use crate::crash::CRASH_LOG_DIR;
use crate::drivers::keyboard::{self, KEY_DOWN, KEY_F8, KEY_F9, KEY_LEFT, KEY_RIGHT, KEY_UP};
use crate::drivers::{mouse, rtc, timer};
use crate::font::{self, glyph_16_for, GLYPH_HEIGHT_16, GLYPH_WIDTH};
use crate::framebuffer::RgbColor;
use crate::fs;
use crate::image::ImageBuffer;
use crate::memory;
use crate::serial_println;

use super::{
    backup_overview_lines, boot_and_ops_log_lines, clear_crash_logs, count_crash_logs,
    disable_all_autostart, health_summary_lines, latest_crash_dump_lines, list_crash_logs,
    read_boot_mode_cfg, reset_ui_and_autostart, restore_default_admin, run_fsck,
    run_os_detect_and_sync_lines, run_package_verification, run_selftest_lines, set_boot_mode_cfg,
    set_safe_mode, storage_overview_lines, BootMode, RecoveryOutcome, ACTIVE_BOOT_MODE,
    TONE_ACCENT, TONE_ERR, TONE_OK, TONE_TEXT, TONE_WARN,
};

static EMBEDDED_ARTAN_ICON_PNG: &[u8] = include_bytes!("../../../assets/Images/artan-icon.png");

#[derive(Clone, Copy, PartialEq, Eq)]
struct Rect {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

impl Rect {
    const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    #[inline]
    fn contains(self, px: i32, py: i32) -> bool {
        px >= self.x && py >= self.y && px < self.x + self.w && py < self.y + self.h
    }
}

// ============================================================================
// Double-Buffered Pure-Integer Canvas (Artan Sans TTF + Bitmap Fallback)
// ============================================================================

struct RecoveryFb {
    info: FramebufferInfo,
    w: i32,
    h: i32,
    bg_cache: Vec<u32>,
    buf: Vec<u32>,
    logo: Option<ImageBuffer>,
}

impl RecoveryFb {
    fn new(info: FramebufferInfo) -> Self {
        let w = info.width.max(640) as i32;
        let h = info.height.max(480) as i32;
        let len = (w as usize).saturating_mul(h as usize);
        let logo = ImageBuffer::decode_bounded(EMBEDDED_ARTAN_ICON_PNG, 36, 36).ok();
        let mut s = Self {
            info,
            w,
            h,
            bg_cache: vec![0u32; len],
            buf: vec![0u32; len],
            logo,
        };
        s.build_bg_cache();
        s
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

    fn build_bg_cache(&mut self) {
        let w = self.w;
        let h = self.h.max(1);
        let cx1 = w / 4;
        let cy1 = h / 3;
        let cx2 = (w * 3) / 4;
        let cy2 = (h * 2) / 3;
        let r_max2 = ((w / 2) as i64).saturating_mul((w / 2) as i64).max(1);
        for y in 0..h {
            let base_r = 9 + (y * 5) / h;
            let base_g = 14 + (y * 8) / h;
            let base_b = 25 + (y * 13) / h;
            let dy1 = (y - cy1) as i64;
            let dy2 = (y - cy2) as i64;
            let row_off = (y as usize) * (w as usize);
            for x in 0..w {
                let dx1 = (x - cx1) as i64;
                let dx2 = (x - cx2) as i64;
                let d1 = dx1 * dx1 + dy1 * dy1;
                let d2 = dx2 * dx2 + dy2 * dy2;
                let g1 = if d1 < r_max2 {
                    (((r_max2 - d1) * 16) / r_max2) as i32
                } else {
                    0
                };
                let g2 = if d2 < r_max2 {
                    (((r_max2 - d2) * 12) / r_max2) as i32
                } else {
                    0
                };
                let r = (base_r + g2 / 2).min(255) as u8;
                let g = (base_g + g1 / 2 + g2 / 3).min(255) as u8;
                let b = (base_b + g1 + g2).min(255) as u8;
                self.bg_cache[row_off + x as usize] = self.encode(RgbColor::new(r, g, b));
            }
        }
    }

    fn reset_bg(&mut self) {
        self.buf.copy_from_slice(&self.bg_cache);
    }

    #[inline]
    fn blend_pixel(&mut self, idx: usize, c: RgbColor, alpha: u8) {
        if alpha == 0 {
            return;
        }
        if alpha == 255 {
            self.buf[idx] = self.encode(c);
            return;
        }
        let a = alpha as u32;
        let inv = 255 - a;
        let (dr, dg, db) = self.decode_rgb(self.buf[idx]);
        let sr = (c.0 >> 16) & 0xFF;
        let sg = (c.0 >> 8) & 0xFF;
        let sb = c.0 & 0xFF;
        let nr = (sr * a + dr * inv) / 255;
        let ng = (sg * a + dg * inv) / 255;
        let nb = (sb * a + db * inv) / 255;
        self.buf[idx] = self.encode(RgbColor::new(nr as u8, ng as u8, nb as u8));
    }

    #[inline]
    fn put_px(&mut self, x: i32, y: i32, c: RgbColor, alpha: u8) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return;
        }
        let idx = (y as usize) * (self.w as usize) + (x as usize);
        self.blend_pixel(idx, c, alpha);
    }

    fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: RgbColor) {
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x + w).min(self.w);
        let y1 = (y + h).min(self.h);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let px = self.encode(c);
        let stride = self.w as usize;
        for row in y0..y1 {
            let start = (row as usize) * stride + (x0 as usize);
            let end = (row as usize) * stride + (x1 as usize);
            self.buf[start..end].fill(px);
        }
    }

    fn fill_rect_alpha(&mut self, x: i32, y: i32, w: i32, h: i32, c: RgbColor, alpha: u8) {
        if alpha == 255 {
            self.fill_rect(x, y, w, h, c);
            return;
        }
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x + w).min(self.w);
        let y1 = (y + h).min(self.h);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let stride = self.w as usize;
        for row in y0..y1 {
            let off = (row as usize) * stride;
            for col in x0..x1 {
                self.blend_pixel(off + col as usize, c, alpha);
            }
        }
    }

    fn fill_rounded_rect(&mut self, r: Rect, rad: i32, c: RgbColor, alpha: u8) {
        crate::ui::effects::fill_rounded_rect_alpha(
            &mut self.buf,
            self.w as usize,
            self.w,
            self.h,
            self.info.pixel_format,
            r.x,
            r.y,
            r.w,
            r.h,
            rad,
            c,
            alpha,
        );
    }

    fn stroke_rounded_rect(&mut self, r: Rect, rad: i32, c: RgbColor, alpha: u8) {
        if r.w < 2 || r.h < 2 {
            return;
        }
        let cr = rad.min(r.w / 2).min(r.h / 2).max(0);
        self.fill_rect_alpha(r.x + cr, r.y, r.w - cr * 2, 1, c, alpha);
        self.fill_rect_alpha(r.x + cr, r.y + r.h - 1, r.w - cr * 2, 1, c, alpha);
        self.fill_rect_alpha(r.x, r.y + cr, 1, r.h - cr * 2, c, alpha);
        self.fill_rect_alpha(r.x + r.w - 1, r.y + cr, 1, r.h - cr * 2, c, alpha);
        let r2 = cr * cr;
        for dy in 0..cr {
            let cy = cr - 1 - dy;
            let mut inset = 0i32;
            while inset < cr && (cr - 1 - inset) * (cr - 1 - inset) + cy * cy > r2 {
                inset += 1;
            }
            self.put_px(r.x + inset, r.y + dy, c, alpha);
            self.put_px(r.x + r.w - 1 - inset, r.y + dy, c, alpha);
            self.put_px(r.x + inset, r.y + r.h - 1 - dy, c, alpha);
            self.put_px(r.x + r.w - 1 - inset, r.y + r.h - 1 - dy, c, alpha);
        }
    }

    fn blit_logo(&mut self, dst_x: i32, dst_y: i32) {
        let Some(img) = self.logo.clone() else {
            return;
        };
        let iw = img.width as i32;
        let ih = img.height as i32;
        let stride = self.w as usize;
        for sy in 0..ih {
            let py = dst_y + sy;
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

    fn measure_ttf(&self, text: &str, px_h: i32) -> i32 {
        let fallback_adv = ((GLYPH_WIDTH as i32 + 1) * (px_h / 16).max(1)).max(9);
        let mut total = 0i32;
        for ch in text.chars() {
            total += font::with_ttf_glyph(ch, px_h, |g| g.advance).unwrap_or(fallback_adv);
        }
        total
    }

    fn draw_ttf_clipped(&mut self, x: i32, y: i32, text: &str, px_h: i32, col: RgbColor, max_w: i32) {
        if max_w < 12 {
            return;
        }
        let fallback_adv = ((GLYPH_WIDTH as i32 + 1) * (px_h / 16).max(1)).max(9);
        let ell_w = self.measure_ttf("...", px_h);
        let full_w = self.measure_ttf(text, px_h);
        let needs_ell = full_w > max_w && max_w > ell_w + 8;
        let limit_x = x + if needs_ell { max_w - ell_w } else { max_w };

        let mut cx = x;
        let stride = self.w as usize;
        for ch in text.chars() {
            let adv = font::with_ttf_glyph(ch, px_h, |g| g.advance).unwrap_or(fallback_adv);
            if cx + adv > limit_x {
                if needs_ell {
                    self.draw_ttf_raw(cx, y, "...", px_h, col);
                }
                return;
            }
            let drawn = font::with_ttf_glyph(ch, px_h, |g| {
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
                            self.blend_pixel(dst_row + px as usize, col, ga);
                        }
                    }
                }
                g.advance
            });
            if let Some(a) = drawn {
                cx += a;
            } else {
                self.draw_mono_char(cx, y, ch, col);
                cx += fallback_adv;
            }
        }
    }

    fn draw_ttf_raw(&mut self, mut cx: i32, y: i32, text: &str, px_h: i32, col: RgbColor) {
        let fallback_adv = ((GLYPH_WIDTH as i32 + 1) * (px_h / 16).max(1)).max(9);
        let stride = self.w as usize;
        for ch in text.chars() {
            let drawn = font::with_ttf_glyph(ch, px_h, |g| {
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
                            self.blend_pixel(dst_row + px as usize, col, ga);
                        }
                    }
                }
                g.advance
            });
            if let Some(a) = drawn {
                cx += a;
            } else {
                self.draw_mono_char(cx, y, ch, col);
                cx += fallback_adv;
            }
        }
    }

    fn draw_ttf_wrapped(
        &mut self,
        x: i32,
        y: i32,
        text: &str,
        px_h: i32,
        col: RgbColor,
        max_w: i32,
        max_lines: usize,
    ) {
        if max_w < 24 || max_lines == 0 {
            return;
        }
        let line_h = px_h + 4;
        let mut lines: Vec<String> = Vec::new();
        let mut cur = String::new();
        for word in text.split_whitespace() {
            let cand = if cur.is_empty() {
                String::from(word)
            } else {
                format!("{} {}", cur, word)
            };
            if self.measure_ttf(&cand, px_h) <= max_w || cur.is_empty() {
                cur = cand;
            } else {
                lines.push(cur);
                cur = String::from(word);
                if lines.len() >= max_lines {
                    break;
                }
            }
        }
        if !cur.is_empty() && lines.len() < max_lines {
            lines.push(cur);
        }
        for (i, line) in lines.iter().enumerate() {
            self.draw_ttf_clipped(x, y + (i as i32) * line_h, line, px_h, col, max_w);
        }
    }

    fn draw_mono_char(&mut self, cx: i32, y: i32, ch: char, c: RgbColor) {
        let px = self.encode(c);
        let stride = self.w as usize;
        let glyph = glyph_16_for(ch);
        for (row, &bits) in glyph.iter().enumerate() {
            let py = y + row as i32;
            if py < 0 || py >= self.h {
                continue;
            }
            let row_off = (py as usize) * stride;
            for col in 0..8i32 {
                if ((bits >> (7 - col)) & 1) != 0 {
                    let px_x = cx + col;
                    if px_x >= 0 && px_x < self.w {
                        self.buf[row_off + px_x as usize] = px;
                    }
                }
            }
        }
    }

    fn draw_mono(&mut self, x: i32, y: i32, text: &str, c: RgbColor, max_w: i32) {
        let gw = GLYPH_WIDTH as i32;
        if max_w < gw {
            return;
        }
        let mut cx = x;
        let limit_x = (x + max_w).min(self.w);
        for ch in text.chars() {
            if cx + gw > limit_x {
                break;
            }
            self.draw_mono_char(cx, y, ch, c);
            cx += gw + 1;
        }
    }

    /// Draws a crisp pure-integer vector icon inside a 36×36 tinted badge (`idx: 0..6`).
    fn draw_cat_icon(&mut self, bx: i32, by: i32, idx: usize, col: RgbColor) {
        let badge = Rect::new(bx, by, 38, 38);
        self.fill_rounded_rect(badge, 10, col, 36);
        self.stroke_rounded_rect(badge, 10, col, 125);
        let cx = bx + 19;
        let cy = by + 19;
        match idx {
            0 => {
                // Terminal: frame + `>_`
                self.stroke_rounded_rect(Rect::new(bx + 9, by + 10, 20, 18), 3, col, 240);
                for i in 0..4 {
                    self.put_px(bx + 13 + i, by + 15 + i, col, 255);
                    self.put_px(bx + 14 + i, by + 15 + i, col, 255);
                    self.put_px(bx + 13 + i, by + 22 - i, col, 255);
                    self.put_px(bx + 14 + i, by + 22 - i, col, 255);
                }
                self.fill_rect(bx + 20, by + 22, 6, 2, col);
            }
            1 => {
                // Backup & Reset: circular restore ring + arrow tip
                for dy in -8..=8i32 {
                    for dx in -8..=8i32 {
                        let d2 = dx * dx + dy * dy;
                        if (42..=72).contains(&d2) && !(dx < -2 && dy < -2) {
                            self.put_px(cx + dx, cy + dy, col, 245);
                        }
                    }
                }
                // Arrowhead at top-left
                self.fill_rect(cx - 8, cy - 8, 6, 2, col);
                self.fill_rect(cx - 8, cy - 8, 2, 6, col);
                // Center dot
                self.fill_rect(cx - 2, cy - 2, 4, 4, col);
            }
            2 => {
                // Filesystem & Storage: stacked disk platter enclosure
                self.stroke_rounded_rect(Rect::new(bx + 9, by + 10, 20, 8), 3, col, 245);
                self.stroke_rounded_rect(Rect::new(bx + 9, by + 20, 20, 8), 3, col, 245);
                self.fill_rect(bx + 23, by + 13, 3, 2, col);
                self.fill_rect(bx + 23, by + 23, 3, 2, col);
                self.fill_rect(bx + 12, by + 13, 7, 2, col);
                self.fill_rect(bx + 12, by + 23, 7, 2, col);
            }
            3 => {
                // System Tools: shield + check mark
                self.fill_rect(cx - 8, cy - 9, 17, 2, col);
                self.fill_rect(cx - 8, cy - 9, 2, 10, col);
                self.fill_rect(cx + 7, cy - 9, 2, 10, col);
                for i in 0..8 {
                    self.put_px(cx - 8 + i, cy + 1 + i, col, 255);
                    self.put_px(cx - 7 + i, cy + 1 + i, col, 255);
                    self.put_px(cx + 8 - i, cy + 1 + i, col, 255);
                    self.put_px(cx + 7 - i, cy + 1 + i, col, 255);
                }
                // Check mark inside shield
                for i in 0..4 {
                    self.put_px(cx - 4 + i, cy - 1 + i, col, 255);
                    self.put_px(cx - 4 + i, cy + i, col, 255);
                }
                for i in 0..6 {
                    self.put_px(cx - 1 + i, cy + 2 - i, col, 255);
                    self.put_px(cx - 1 + i, cy + 3 - i, col, 255);
                }
            }
            4 => {
                // Diagnostics & Debug: waveform pulse inside monitor frame
                self.stroke_rounded_rect(Rect::new(bx + 9, by + 10, 20, 18), 3, col, 240);
                self.fill_rect(bx + 11, cy, 4, 2, col);
                for i in 0..4 {
                    self.put_px(bx + 15 + i, cy - i * 2, col, 255);
                    self.put_px(bx + 15 + i, cy - i * 2 + 1, col, 255);
                }
                for i in 0..5 {
                    self.put_px(bx + 18 + i, cy - 6 + i * 3, col, 255);
                    self.put_px(bx + 19 + i, cy - 6 + i * 3, col, 255);
                }
                self.fill_rect(bx + 23, cy, 4, 2, col);
            }
            _ => {
                // Boot & Power: classic power ring + top stem
                for dy in -8..=8i32 {
                    for dx in -8..=8i32 {
                        let d2 = dx * dx + dy * dy;
                        if (42..=72).contains(&d2) && !(dy < -3 && dx.abs() <= 3) {
                            self.put_px(cx + dx, cy + dy, col, 245);
                        }
                    }
                }
                self.fill_rect(cx - 1, cy - 10, 2, 10, col);
            }
        }
    }

    fn draw_cursor(&mut self, mx: i32, my: i32) {
        const CURSOR: [&[u8; 12]; 18] = [
            b"100000000000",
            b"110000000000",
            b"121000000000",
            b"122100000000",
            b"122210000000",
            b"122221000000",
            b"122222100000",
            b"122222210000",
            b"122222221000",
            b"122222222100",
            b"122222222210",
            b"122222111111",
            b"122122100000",
            b"121012210000",
            b"110012210000",
            b"100001221000",
            b"000001221000",
            b"000000110000",
        ];
        let dark = self.encode(RgbColor::new(10, 14, 24));
        let white = self.encode(RgbColor::new(248, 250, 252));
        let stride = self.w as usize;
        for (ry, row) in CURSOR.iter().enumerate() {
            let py = my + ry as i32;
            if py < 0 || py >= self.h {
                continue;
            }
            let row_off = (py as usize) * stride;
            for (rx, &cell) in row.iter().enumerate() {
                if cell == b'0' {
                    continue;
                }
                let px = mx + rx as i32;
                if px < 0 || px >= self.w {
                    continue;
                }
                self.buf[row_off + px as usize] = if cell == b'1' { dark } else { white };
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
                    self.buf.as_ptr().add(y * w),
                    fb_ptr.add(y * pps),
                    w,
                );
            }
        }
    }
}

#[inline]
fn tone_color(tone: u8) -> RgbColor {
    match tone {
        TONE_ACCENT => RgbColor::new(56, 189, 248),
        TONE_OK => RgbColor::new(52, 211, 153),
        TONE_WARN => RgbColor::new(251, 191, 36),
        TONE_ERR => RgbColor::new(248, 113, 113),
        _ => RgbColor::new(226, 232, 240),
    }
}

// ============================================================================
// Navigation, Categories, Actions & Confirm Modal State
// ============================================================================

#[derive(Clone, Copy, PartialEq, Eq)]
enum CategoryId {
    BackupReset,
    Filesystem,
    Tools,
    Diagnostics,
    BootPower,
}

impl CategoryId {
    fn title(self) -> String {
        match self {
            Self::BackupReset => crate::i18n::tr("recovery.cat.backup.title", "Backup & Reset"),
            Self::Filesystem => crate::i18n::tr("recovery.cat.fs.title", "Filesystem & Storage"),
            Self::Tools => crate::i18n::tr("recovery.cat.tools.title", "System Tools"),
            Self::Diagnostics => crate::i18n::tr("recovery.cat.debug.title", "Diagnostics & Debug"),
            Self::BootPower => crate::i18n::tr("recovery.cat.boot.title", "Boot & Power"),
        }
    }

    const fn icon_idx(self) -> usize {
        match self {
            Self::BackupReset => 1,
            Self::Filesystem => 2,
            Self::Tools => 3,
            Self::Diagnostics => 4,
            Self::BootPower => 5,
        }
    }

    const fn accent(self) -> RgbColor {
        match self {
            Self::BackupReset => RgbColor::new(167, 139, 250),
            Self::Filesystem => RgbColor::new(52, 211, 153),
            Self::Tools => RgbColor::new(59, 130, 246),
            Self::Diagnostics => RgbColor::new(251, 191, 36),
            Self::BootPower => RgbColor::new(248, 113, 113),
        }
    }

    const fn action_count(self) -> usize {
        match self {
            Self::BackupReset => 8,
            Self::Filesystem => 4,
            Self::Tools => 5,
            Self::Diagnostics => 6,
            Self::BootPower => 7,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RecoveryView {
    Home,
    Category(CategoryId),
    Shell,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ConfirmKind {
    RestoreSnapshot,
    DeleteSnapshot,
    FactorySoft,
    FactoryFull,
    ResetUsers,
    ClearCrashes,
}

struct ConfirmModal {
    kind: ConfirmKind,
    target_label: String,
    focus_confirm: bool,
    danger: bool,
}

struct ActionMeta {
    title: String,
    desc: String,
    danger: bool,
}

fn home_card_meta(idx: usize) -> (String, String, RgbColor) {
    match idx {
        0 => (
            crate::i18n::tr("recovery.cat.terminal.title", "Recovery Terminal"),
            crate::i18n::tr(
                "recovery.cat.terminal.desc",
                "Full Ring 0 command line for fsck, backup, disk and system inspection.",
            ),
            RgbColor::new(56, 189, 248),
        ),
        1 => (
            crate::i18n::tr("recovery.cat.backup.title", "Backup & Reset"),
            crate::i18n::tr(
                "recovery.cat.backup.desc",
                "Manage hidden recovery restore points, UI reset and factory reset.",
            ),
            RgbColor::new(167, 139, 250),
        ),
        2 => (
            crate::i18n::tr("recovery.cat.fs.title", "Filesystem & Storage"),
            crate::i18n::tr(
                "recovery.cat.fs.desc",
                "Check and repair AFS/FAT volumes, inspect partitions and sync caches.",
            ),
            RgbColor::new(52, 211, 153),
        ),
        3 => (
            crate::i18n::tr("recovery.cat.tools.title", "System Tools"),
            crate::i18n::tr(
                "recovery.cat.tools.desc",
                "Verify packages, repair system files, reset admin and detect OSes.",
            ),
            RgbColor::new(59, 130, 246),
        ),
        4 => (
            crate::i18n::tr("recovery.cat.debug.title", "Diagnostics & Debug"),
            crate::i18n::tr(
                "recovery.cat.debug.desc",
                "Inspect crash dumps, kernel boot logs, memory telemetry and tests.",
            ),
            RgbColor::new(251, 191, 36),
        ),
        _ => (
            crate::i18n::tr("recovery.cat.boot.title", "Boot & Power"),
            crate::i18n::tr(
                "recovery.cat.boot.desc",
                "Boot normal or safe mode, schedule next boot, reboot or power off.",
            ),
            RgbColor::new(248, 113, 113),
        ),
    }
}

fn category_action_meta(
    cat: CategoryId,
    idx: usize,
    snaps: &[SnapshotInfo],
    sel_snap: usize,
) -> ActionMeta {
    let selected_snap_str = snaps
        .get(sel_snap)
        .map(|s| format!("{} ({})", s.id, s.name))
        .unwrap_or_else(|| String::from("None"));

    match (cat, idx) {
        (CategoryId::BackupReset, 0) => ActionMeta {
            title: crate::i18n::tr(
                "recovery.act.backup_snap_sys.title",
                "[1] Create System Restore Point",
            ),
            desc: crate::i18n::tr(
                "recovery.act.backup_snap_sys.desc",
                "Save /Data/System, app settings, themes and boot.cfg to Recovery.",
            ),
            danger: false,
        },
        (CategoryId::BackupReset, 1) => ActionMeta {
            title: crate::i18n::tr(
                "recovery.act.backup_snap_full.title",
                "[2] Create Full Backup (+ Users)",
            ),
            desc: crate::i18n::tr(
                "recovery.act.backup_snap_full.desc",
                "Save system settings plus /Artan/Users personal files (no Trash).",
            ),
            danger: false,
        },
        (CategoryId::BackupReset, 2) => ActionMeta {
            title: crate::i18n::tr(
                "recovery.act.backup_cycle.title",
                "[3] Select Target Restore Point",
            ),
            desc: format!("Target ({}/{}): {}", if snaps.is_empty() { 0 } else { sel_snap + 1 }, snaps.len(), selected_snap_str),
            danger: false,
        },
        (CategoryId::BackupReset, 3) => ActionMeta {
            title: crate::i18n::tr(
                "recovery.act.backup_restore.title",
                "[4] Restore Selected Snapshot",
            ),
            desc: if snaps.is_empty() {
                crate::i18n::tr(
                    "recovery.act.backup_restore.desc",
                    "Roll back Artan OS to the currently selected restore point.",
                )
            } else {
                format!("-> {}", selected_snap_str)
            },
            danger: false,
        },
        (CategoryId::BackupReset, 4) => ActionMeta {
            title: crate::i18n::tr(
                "recovery.act.backup_delete.title",
                "[5] Delete Selected Snapshot",
            ),
            desc: if snaps.is_empty() {
                crate::i18n::tr(
                    "recovery.act.backup_delete.desc",
                    "Permanently remove the selected restore point to free space.",
                )
            } else {
                format!("-> {}", selected_snap_str)
            },
            danger: true,
        },
        (CategoryId::BackupReset, 5) => ActionMeta {
            title: crate::i18n::tr(
                "recovery.act.backup_reset_ui.title",
                "[6] Reset UI Configs & Autostart",
            ),
            desc: crate::i18n::tr(
                "recovery.act.backup_reset_ui.desc",
                "Restore default desktop/theme/font settings; keeps user files.",
            ),
            danger: false,
        },
        (CategoryId::BackupReset, 6) => ActionMeta {
            title: crate::i18n::tr(
                "recovery.act.backup_factory_soft.title",
                "[7] Factory Reset (Keep Files)",
            ),
            desc: crate::i18n::tr(
                "recovery.act.backup_factory_soft.desc",
                "Reset system settings & repair OS files while keeping /Artan/Users.",
            ),
            danger: true,
        },
        (CategoryId::BackupReset, _) => ActionMeta {
            title: crate::i18n::tr(
                "recovery.act.backup_factory_full.title",
                "[8] Full Factory Reset (Erase All)",
            ),
            desc: crate::i18n::tr(
                "recovery.act.backup_factory_full.desc",
                "Wipe all user data, apps and settings back to factory state.",
            ),
            danger: true,
        },
        (CategoryId::Filesystem, 0) => ActionMeta {
            title: crate::i18n::tr("recovery.act.fs_check.title", "[1] Check Filesystem (Read-Only)"),
            desc: crate::i18n::tr(
                "recovery.act.fs_check.desc",
                "Audit AFS/FAT root, hidden ARTAN_RECOVERY and core directories.",
            ),
            danger: false,
        },
        (CategoryId::Filesystem, 1) => ActionMeta {
            title: crate::i18n::tr("recovery.act.fs_repair.title", "[2] Check & Repair Filesystem"),
            desc: crate::i18n::tr(
                "recovery.act.fs_repair.desc",
                "Run full integrity audit and recreate missing VFS directories.",
            ),
            danger: false,
        },
        (CategoryId::Filesystem, 2) => ActionMeta {
            title: crate::i18n::tr("recovery.act.fs_mounts.title", "[3] Inspect Disks & Partitions"),
            desc: crate::i18n::tr(
                "recovery.act.fs_mounts.desc",
                "Show root AFS, /Volumes mounts and hidden ARTAN_RECOVERY stats.",
            ),
            danger: false,
        },
        (CategoryId::Filesystem, _) => ActionMeta {
            title: crate::i18n::tr("recovery.act.fs_sync.title", "[4] Flush & Sync Storage Caches"),
            desc: crate::i18n::tr(
                "recovery.act.fs_sync.desc",
                "Commit WAL journals and flush all active block devices to disk.",
            ),
            danger: false,
        },
        (CategoryId::Tools, 0) => ActionMeta {
            title: crate::i18n::tr("recovery.act.tools_verify.title", "[1] Verify .artapp & .artloc"),
            desc: crate::i18n::tr(
                "recovery.act.tools_verify.desc",
                "CRC32-validate every installed app package and language catalog.",
            ),
            danger: false,
        },
        (CategoryId::Tools, 1) => ActionMeta {
            title: crate::i18n::tr(
                "recovery.act.tools_repair.title",
                "[2] Repair System Files (Factory)",
            ),
            desc: crate::i18n::tr(
                "recovery.act.tools_repair.desc",
                "Restore missing or corrupt /System files from ARTAN_RECOVERY.",
            ),
            danger: false,
        },
        (CategoryId::Tools, 2) => ActionMeta {
            title: crate::i18n::tr(
                "recovery.act.tools_autostart.title",
                "[3] Disable All Autostart Apps",
            ),
            desc: crate::i18n::tr(
                "recovery.act.tools_autostart.desc",
                "Turn off every startup entry in /Data/System/autostart.cfg.",
            ),
            danger: false,
        },
        (CategoryId::Tools, 3) => ActionMeta {
            title: crate::i18n::tr(
                "recovery.act.tools_admin.title",
                "[4] Restore Default Admin Account",
            ),
            desc: crate::i18n::tr(
                "recovery.act.tools_admin.desc",
                "Reset 'artan' (Administrator / artan) and 'guest' user accounts.",
            ),
            danger: true,
        },
        (CategoryId::Tools, _) => ActionMeta {
            title: crate::i18n::tr(
                "recovery.act.tools_osdetect.title",
                "[5] Scan Installed OSes (os-detector)",
            ),
            desc: crate::i18n::tr(
                "recovery.act.tools_osdetect.desc",
                "Probe disks & ESPs for operating systems and sync UEFI boot menu.",
            ),
            danger: false,
        },
        (CategoryId::Diagnostics, 0) => ActionMeta {
            title: crate::i18n::tr(
                "recovery.act.debug_health.title",
                "[1] Live System Health Telemetry",
            ),
            desc: crate::i18n::tr(
                "recovery.act.debug_health.desc",
                "Show RAM, kernel heap, AFS storage, Recovery and stability stats.",
            ),
            danger: false,
        },
        (CategoryId::Diagnostics, 1) => ActionMeta {
            title: crate::i18n::tr("recovery.act.debug_crashes.title", "[2] List Saved Crash Logs"),
            desc: crate::i18n::tr(
                "recovery.act.debug_crashes.desc",
                "List crash* dump files recorded under /Data/Logs/System.",
            ),
            danger: false,
        },
        (CategoryId::Diagnostics, 2) => ActionMeta {
            title: crate::i18n::tr(
                "recovery.act.debug_crash_last.title",
                "[3] Inspect Latest Crash Dump",
            ),
            desc: crate::i18n::tr(
                "recovery.act.debug_crash_last.desc",
                "Print the header and stack details of the newest crash dump.",
            ),
            danger: false,
        },
        (CategoryId::Diagnostics, 3) => ActionMeta {
            title: crate::i18n::tr("recovery.act.debug_crash_clear.title", "[4] Clear All Crash Logs"),
            desc: crate::i18n::tr(
                "recovery.act.debug_crash_clear.desc",
                "Delete all saved crash* dump files from /Data/Logs/System.",
            ),
            danger: true,
        },
        (CategoryId::Diagnostics, 4) => ActionMeta {
            title: crate::i18n::tr(
                "recovery.act.debug_bootlog.title",
                "[5] View Boot & Recovery Logs",
            ),
            desc: crate::i18n::tr(
                "recovery.act.debug_bootlog.desc",
                "Display /System/Logs/boot.log and recent recovery operations.",
            ),
            danger: false,
        },
        (CategoryId::Diagnostics, _) => ActionMeta {
            title: crate::i18n::tr(
                "recovery.act.debug_selftest.title",
                "[6] Run AFS & Vault Self-Tests",
            ),
            desc: crate::i18n::tr(
                "recovery.act.debug_selftest.desc",
                "Verify AFS WAL replay and ChaCha20-Poly1305 Home Vault crypto.",
            ),
            danger: false,
        },
        (CategoryId::BootPower, 0) => ActionMeta {
            title: crate::i18n::tr("recovery.act.boot_normal.title", "[1] Continue Normal Boot"),
            desc: crate::i18n::tr(
                "recovery.act.boot_normal.desc",
                "Exit Recovery and launch Artan UI Desktop normally.",
            ),
            danger: false,
        },
        (CategoryId::BootPower, 1) => ActionMeta {
            title: crate::i18n::tr("recovery.act.boot_safe.title", "[2] Boot into Safe Mode"),
            desc: crate::i18n::tr(
                "recovery.act.boot_safe.desc",
                "Start desktop in minimal Safe Mode with autostart disabled.",
            ),
            danger: false,
        },
        (CategoryId::BootPower, 2) => ActionMeta {
            title: crate::i18n::tr(
                "recovery.act.boot_sched_safe.title",
                "[3] Schedule Next Boot: Safe Mode",
            ),
            desc: crate::i18n::tr(
                "recovery.act.boot_sched_safe.desc",
                "Configure one-shot Safe Mode in /Data/System/boot_mode.cfg.",
            ),
            danger: false,
        },
        (CategoryId::BootPower, 3) => ActionMeta {
            title: crate::i18n::tr(
                "recovery.act.boot_sched_rec.title",
                "[4] Schedule Next Boot: Recovery",
            ),
            desc: crate::i18n::tr(
                "recovery.act.boot_sched_rec.desc",
                "Configure one-shot Recovery Environment for the next boot.",
            ),
            danger: false,
        },
        (CategoryId::BootPower, 4) => ActionMeta {
            title: crate::i18n::tr(
                "recovery.act.boot_cancel_op.title",
                "[5] Cancel Pending Offline Op",
            ),
            desc: crate::i18n::tr(
                "recovery.act.boot_cancel_op.desc",
                "Clear any queued boot-time restore, reset or update job.",
            ),
            danger: false,
        },
        (CategoryId::BootPower, 5) => ActionMeta {
            title: crate::i18n::tr("recovery.act.boot_reboot.title", "[6] Reboot System"),
            desc: crate::i18n::tr(
                "recovery.act.boot_reboot.desc",
                "Flush storage caches and restart the computer.",
            ),
            danger: false,
        },
        (CategoryId::BootPower, _) => ActionMeta {
            title: crate::i18n::tr("recovery.act.boot_poweroff.title", "[7] Power Off System"),
            desc: crate::i18n::tr(
                "recovery.act.boot_poweroff.desc",
                "Flush storage caches and shut down hardware cleanly.",
            ),
            danger: true,
        },
    }
}

fn confirm_texts(kind: ConfirmKind) -> (String, String) {
    match kind {
        ConfirmKind::RestoreSnapshot => (
            crate::i18n::tr("recovery.confirm.restore.title", "Confirm System Restore"),
            crate::i18n::tr(
                "recovery.confirm.restore.body",
                "Restore Artan OS from the selected snapshot? Current system configuration will be replaced.",
            ),
        ),
        ConfirmKind::DeleteSnapshot => (
            crate::i18n::tr("recovery.confirm.delete_snap.title", "Delete Restore Point"),
            crate::i18n::tr(
                "recovery.confirm.delete_snap.body",
                "Permanently delete the selected snapshot from ARTAN_RECOVERY? This cannot be undone.",
            ),
        ),
        ConfirmKind::FactorySoft => (
            crate::i18n::tr(
                "recovery.confirm.factory_soft.title",
                "Confirm Soft Factory Reset",
            ),
            crate::i18n::tr(
                "recovery.confirm.factory_soft.body",
                "Reset system configs, app data and themes to factory defaults? Personal files in /Artan/Users are kept.",
            ),
        ),
        ConfirmKind::FactoryFull => (
            crate::i18n::tr(
                "recovery.confirm.factory_full.title",
                "Confirm Full Factory Reset",
            ),
            crate::i18n::tr(
                "recovery.confirm.factory_full.body",
                "WARNING: Erase ALL personal files, user accounts and app data and restore factory defaults?",
            ),
        ),
        ConfirmKind::ResetUsers => (
            crate::i18n::tr(
                "recovery.confirm.reset_users.title",
                "Restore Default User Accounts",
            ),
            crate::i18n::tr(
                "recovery.confirm.reset_users.body",
                "Reset local accounts back to default 'artan' (Admin / password: artan) and 'guest'?",
            ),
        ),
        ConfirmKind::ClearCrashes => (
            crate::i18n::tr("recovery.confirm.clear_crashes.title", "Clear All Crash Logs"),
            crate::i18n::tr(
                "recovery.confirm.clear_crashes.body",
                "Delete all saved crash* dump files from /Data/Logs/System?",
            ),
        ),
    }
}

// ============================================================================
// Responsive Layout Metrics (Clean across 800x600 .. 1920x1080)
// ============================================================================

const FOOTER_H: i32 = 34;
const BANNER_H: i32 = 68;

fn home_grid_card_rect(w: i32, h: i32, idx: usize) -> Rect {
    let pad_x = 28;
    let top_y = 128;
    let bottom_limit = h - FOOTER_H - 60;
    let gap = 16;
    let avail_w = (w - pad_x * 2).max(560);
    let avail_h = (bottom_limit - top_y).max(240);
    let card_w = (avail_w - gap * 2) / 3;
    let card_h = ((avail_h - gap) / 2).clamp(112, 220);
    let grid_h = card_h * 2 + gap;
    let start_y = top_y + ((avail_h - grid_h) / 2).max(0);
    let col = (idx % 3) as i32;
    let row = (idx / 3) as i32;
    Rect::new(
        pad_x + col * (card_w + gap),
        start_y + row * (card_h + gap),
        card_w,
        card_h,
    )
}

fn home_quick_btn_rect(w: i32, h: i32, idx: usize) -> Rect {
    let pad_x = 28;
    let gap = 12;
    let bar_y = h - FOOTER_H - 48;
    let avail_w = (w - pad_x * 2).max(560);
    let btn_w = (avail_w - gap * 3) / 4;
    Rect::new(pad_x + (idx as i32) * (btn_w + gap), bar_y, btn_w, 36)
}

fn subpage_back_btn_rect() -> Rect {
    Rect::new(24, BANNER_H + 12, 168, 32)
}

fn subpage_body_metrics(w: i32, h: i32, count: usize) -> (i32, i32, i32, i32) {
    let body_y = BANNER_H + 54;
    let body_h = (h - body_y - FOOTER_H - 12).max(200);
    let left_w = ((w - 64) * 46) / 100;
    let item_h = ((body_h - 24) / (count.max(1) as i32)).clamp(44, 62);
    (body_y, body_h, left_w, item_h)
}

fn subpage_action_rect(w: i32, h: i32, count: usize, idx: usize) -> Rect {
    let (body_y, _, left_w, item_h) = subpage_body_metrics(w, h, count);
    let iy = body_y + 12 + (idx as i32) * item_h;
    Rect::new(34, iy, left_w - 20, item_h - 6)
}

fn shell_menu_btn_rect(w: i32) -> Rect {
    let btn_w = 138;
    Rect::new(w - 25 - btn_w - 8, BANNER_H + 17, btn_w, 24)
}

fn confirm_modal_rects(w: i32, h: i32) -> (Rect, Rect, Rect) {
    let mw = 540.min(w - 48).max(360);
    let mh = 210;
    let mx = (w - mw) / 2;
    let my = (h - mh) / 2;
    let card = Rect::new(mx, my, mw, mh);
    let btn_w = 148;
    let btn_h = 36;
    let by = my + mh - btn_h - 20;
    let cancel_r = Rect::new(mx + mw - btn_w * 2 - 34, by, btn_w, btn_h);
    let confirm_r = Rect::new(mx + mw - btn_w - 20, by, btn_w, btn_h);
    (card, cancel_r, confirm_r)
}

// ============================================================================
// Log & Recovery CLI Shell Execution
// ============================================================================

fn push_log(log: &mut Vec<(u8, String)>, lines: Vec<(u8, String)>) {
    for item in lines {
        log.push(item);
        if log.len() > 260 {
            log.remove(0);
        }
    }
}

fn execute_recovery_shell_cmd(
    cmd_raw: &str,
    shell_log: &mut Vec<(u8, String)>,
    view: &mut RecoveryView,
) -> Option<RecoveryOutcome> {
    let cmd = cmd_raw.trim();
    if cmd.is_empty() {
        return None;
    }
    shell_log.push((TONE_ACCENT, format!("recovery> {}", cmd)));

    let (verb, rest) = match cmd.split_once(' ') {
        Some((v, r)) => (v.trim(), r.trim()),
        None => (cmd, ""),
    };

    match verb {
        "help" | "?" => {
            push_log(
                shell_log,
                vec![
                    (
                        TONE_ACCENT,
                        String::from("Artan OS Kernel Recovery Shell (Ring 0) Commands:"),
                    ),
                    (
                        TONE_TEXT,
                        String::from("  status | health            - Show RAM, heap, storage, Recovery & crashes"),
                    ),
                    (
                        TONE_TEXT,
                        String::from("  fsck [repair]              - AFS/FAT & VFS integrity audit (or repair)"),
                    ),
                    (
                        TONE_TEXT,
                        String::from("  backup <status|list|create|restore|delete|factory-reset|repair|cancel>"),
                    ),
                    (
                        TONE_TEXT,
                        String::from("  verify                     - CRC32 verify all .artapp & .artloc files"),
                    ),
                    (
                        TONE_TEXT,
                        String::from("  os-detector                - Scan disks/ESPs for OSes & sync boot menu"),
                    ),
                    (
                        TONE_TEXT,
                        String::from("  crashes | crash-cat <f> | crash-clear"),
                    ),
                    (
                        TONE_TEXT,
                        String::from("  reset-ui | disable-autostart | reset-users | bootmode [...]"),
                    ),
                    (
                        TONE_TEXT,
                        String::from("  ls | cat | rm | mkdir | disk | mem | sync | lang | kbd"),
                    ),
                    (
                        TONE_TEXT,
                        String::from("  continue | boot | safemode | menu | clear | reboot | shutdown"),
                    ),
                ],
            );
        }
        "clear" => shell_log.clear(),
        "menu" => *view = RecoveryView::Home,
        "status" | "health" => push_log(shell_log, health_summary_lines()),
        "fsck" => {
            let repair = rest.eq_ignore_ascii_case("repair")
                || rest.eq_ignore_ascii_case("--repair")
                || rest.eq_ignore_ascii_case("-y");
            push_log(shell_log, run_fsck(repair));
        }
        "verify" => push_log(shell_log, run_package_verification()),
        "crashes" => push_log(shell_log, list_crash_logs()),
        "crash-cat" => {
            if rest.is_empty() {
                shell_log.push((TONE_WARN, String::from("Usage: crash-cat <filename>")));
            } else {
                let path = if rest.starts_with('/') {
                    String::from(rest)
                } else {
                    format!("{}/{}", CRASH_LOG_DIR, rest)
                };
                match fs::read_file(&path) {
                    Ok(bytes) => {
                        let txt = core::str::from_utf8(&bytes).unwrap_or("<binary>");
                        for l in txt.lines().take(32) {
                            shell_log.push((TONE_TEXT, String::from(l)));
                        }
                    }
                    Err(e) => shell_log.push((TONE_ERR, format!("Cannot read '{}': {}", path, e))),
                }
            }
        }
        "crash-clear" => {
            let n = clear_crash_logs();
            shell_log.push((TONE_OK, format!("Cleared {} crash dump file(s).", n)));
        }
        "reset-ui" => push_log(shell_log, reset_ui_and_autostart()),
        "disable-autostart" => {
            let n = disable_all_autostart();
            shell_log.push((TONE_OK, format!("Disabled {} autostart entry(ies).", n)));
        }
        "reset-users" => push_log(shell_log, restore_default_admin()),
        "bootmode" => {
            if rest.is_empty() {
                let (m, once) = read_boot_mode_cfg();
                shell_log.push((
                    TONE_OK,
                    format!("Configured next boot mode: {} (once={})", m.as_str(), once),
                ));
            } else {
                let (target, once) = match rest.to_ascii_lowercase().as_str() {
                    "normal" => (BootMode::Normal, false),
                    "safe" | "safe-once" => (BootMode::Safe, true),
                    "recovery" | "recovery-once" => (BootMode::Recovery, true),
                    _ => {
                        shell_log.push((
                            TONE_WARN,
                            String::from(
                                "Usage: bootmode <normal|safe|safe-once|recovery|recovery-once>",
                            ),
                        ));
                        return None;
                    }
                };
                match set_boot_mode_cfg(target, once) {
                    Ok(()) => shell_log.push((
                        TONE_OK,
                        format!(
                            "Saved boot_mode.cfg -> mode={} once={}",
                            target.as_str(),
                            once
                        ),
                    )),
                    Err(e) => {
                        shell_log.push((TONE_ERR, format!("Failed to write boot_mode.cfg: {}", e)))
                    }
                }
            }
        }
        "continue" | "boot" => {
            let _ = set_boot_mode_cfg(BootMode::Normal, false);
            set_safe_mode(false);
            return Some(RecoveryOutcome::NormalDesktop);
        }
        "safemode" | "safe" => {
            let _ = set_boot_mode_cfg(BootMode::Normal, false);
            set_safe_mode(true);
            return Some(RecoveryOutcome::SafeDesktop);
        }
        "reboot" => {
            let _ = fs::sync();
            power::reboot_immediate();
        }
        "shutdown" | "poweroff" => {
            let _ = fs::sync();
            power::shutdown_immediate();
        }
        _ => {
            struct RecSink<'a> {
                log: &'a mut Vec<(u8, String)>,
                tone: u8,
                line_buf: String,
            }
            impl<'a> crate::shell::ShellSink for RecSink<'a> {
                fn set_color(&mut self, fg: RgbColor) {
                    let r = ((fg.0 >> 16) & 0xFF) as u8;
                    let g = ((fg.0 >> 8) & 0xFF) as u8;
                    let b = (fg.0 & 0xFF) as u8;
                    self.tone = if r > 200 && g < 120 {
                        TONE_ERR
                    } else if r > 200 && g > 150 && b < 100 {
                        TONE_WARN
                    } else if g > 180 && r < 120 && b < 170 {
                        TONE_OK
                    } else if b > 200 && r < 120 {
                        TONE_ACCENT
                    } else {
                        TONE_TEXT
                    };
                }
                fn write_text(&mut self, s: &str) {
                    for ch in s.chars() {
                        if ch == '\n' {
                            let line = core::mem::take(&mut self.line_buf);
                            self.log.push((self.tone, line));
                            if self.log.len() > 260 {
                                self.log.remove(0);
                            }
                        } else if ch != '\r' {
                            self.line_buf.push(ch);
                        }
                    }
                }
                fn clear(&mut self) {
                    self.log.clear();
                    self.line_buf.clear();
                }
            }
            let mut sink = RecSink {
                log: shell_log,
                tone: TONE_TEXT,
                line_buf: String::new(),
            };
            let _ = crate::shell::execute_command_gui(cmd, &mut sink);
            if !sink.line_buf.is_empty() {
                let rem = core::mem::take(&mut sink.line_buf);
                sink.log.push((sink.tone, rem));
            }
        }
    }
    None
}

// ============================================================================
// Rendering Engine (Home 3x2 Grid, Category Subpages, Confirm Modal, Shell)
// ============================================================================

struct UiRenderState<'a> {
    view: RecoveryView,
    home_selected: usize,
    home_quick_hover: Option<usize>,
    sub_selected: usize,
    back_hover: bool,
    mouse_pos: (i32, i32),
    snaps: &'a [SnapshotInfo],
    sel_snap: usize,
    diag_log: &'a [(u8, String)],
    shell_log: &'a [(u8, String)],
    shell_input: &'a str,
    blink_on: bool,
    confirm: Option<&'a ConfirmModal>,
}

fn render_recovery_ui(fb: &mut RecoveryFb, st: &UiRenderState<'_>) {
    let w = fb.w;
    let h = fb.h;

    let header_bg = RgbColor::new(13, 20, 36);
    let card_bg = RgbColor::new(20, 30, 50);
    let card_alt = RgbColor::new(26, 39, 64);
    let border = RgbColor::new(50, 68, 102);
    let accent = RgbColor::new(56, 189, 248);
    let amber = RgbColor::new(245, 158, 11);
    let danger = RgbColor::new(239, 68, 68);
    let ok_col = RgbColor::new(52, 211, 153);
    let text_hi = RgbColor::new(241, 245, 249);
    let text_muted = RgbColor::new(148, 163, 184);

    fb.reset_bg();

    // ── 1. Top Header Banner ────────────────────────────────────────────────
    fb.fill_rect_alpha(0, 0, w, BANNER_H, header_bg, 238);
    fb.fill_rect(0, BANNER_H, w, 2, amber);
    fb.blit_logo(24, 16);

    let title_x = if fb.logo.is_some() { 70 } else { 24 };
    let hdr_title = crate::i18n::tr("recovery.banner.title", "ARTAN OS - KERNEL RECOVERY");
    let hdr_sub = crate::i18n::tr(
        "recovery.banner.subtitle",
        "Ring 0 Pre-Desktop Recovery, Filesystem Repair & Safe Boot Environment",
    );
    fb.draw_ttf_clipped(title_x, 12, &hdr_title, 22, accent, w - title_x - 270);
    fb.draw_ttf_clipped(title_x, 40, &hdr_sub, 13, text_muted, w - title_x - 270);

    let dt = rtc::now_local();
    let clock = format!(
        "{:02}:{:02}:{:02}   {:02}.{:02}.{:04}",
        dt.hour, dt.minute, dt.second, dt.day, dt.month, dt.year
    );
    let badge_w = 224;
    let badge_r = Rect::new(w - badge_w - 24, 12, badge_w, 24);
    fb.fill_rounded_rect(badge_r, 8, amber, 36);
    fb.stroke_rounded_rect(badge_r, 8, amber, 180);
    let badge_lbl = crate::i18n::tr("recovery.badge.ring0", "RING 0 RECOVERY TOOLKIT");
    fb.draw_ttf_clipped(
        badge_r.x + 12,
        badge_r.y + 5,
        &badge_lbl,
        13,
        amber,
        badge_r.w - 20,
    );
    fb.draw_ttf_clipped(badge_r.x + 12, 42, &clock, 13, text_muted, badge_w - 16);

    // ── 2. Active View Body ─────────────────────────────────────────────────
    match st.view {
        RecoveryView::Home => {
            // Compact live health summary bar
            let strip = Rect::new(28, BANNER_H + 12, (w - 56).max(320), 36);
            fb.fill_rounded_rect(strip, 10, card_bg, 210);
            fb.stroke_rounded_rect(strip, 10, border, 150);

            let pmm = memory::pmm::stats();
            let used_ram = (pmm.used_frames * 4) / 1024;
            let tot_ram = (pmm.usable_frames * 4) / 1024;
            let rec_st = backup::recovery_status();
            let crashes = count_crash_logs();
            let root_txt = if fs::is_root_afs() {
                if let Some(rm) = fs::list_mounts().into_iter().find(|m| m.mount_point == "/") {
                    format!(
                        "Root: AFS {} ({}/{} MiB free)",
                        rm.label,
                        rm.free_bytes / (1024 * 1024),
                        rm.total_bytes / (1024 * 1024)
                    )
                } else {
                    String::from("Root: AFS OK")
                }
            } else {
                String::from("Root: FAT/Live")
            };
            let rec_txt = if rec_st.mounted {
                format!(
                    "Recovery: {} ({} MiB free, {} snap)",
                    rec_st.label,
                    rec_st.free_bytes / (1024 * 1024),
                    rec_st.snapshot_count
                )
            } else {
                String::from("Recovery: Offline")
            };
            let summary_line = format!(
                "{}   |   {}   |   RAM: {}/{} MiB   |   Crash: {}",
                root_txt, rec_txt, used_ram, tot_ram, crashes
            );
            fb.draw_ttf_clipped(
                strip.x + 14,
                strip.y + 10,
                &summary_line,
                14,
                if crashes == 0 && rec_st.mounted {
                    text_hi
                } else {
                    amber
                },
                strip.w - 28,
            );

            // 3x2 Category Grid Cards
            let badges: [String; 6] = [
                String::from("CLI"),
                format!("{} snap", rec_st.snapshot_count),
                String::from(if fs::is_root_afs() { "AFS" } else { "FAT" }),
                format!("{} apps", crate::task::artapp::installed_apps().len()),
                format!("{} crash", crashes),
                String::from(super::active_boot_mode().label()),
            ];

            for idx in 0..6 {
                let r = home_grid_card_rect(w, h, idx);
                let (title, desc, cat_accent) = home_card_meta(idx);
                let is_sel = st.home_quick_hover.is_none() && idx == st.home_selected;
                if is_sel {
                    fb.fill_rounded_rect(r, 14, RgbColor::new(22, 46, 76), 232);
                    fb.stroke_rounded_rect(r, 14, cat_accent, 235);
                    fb.fill_rounded_rect(
                        Rect::new(r.x + 12, r.y + 1, r.w - 24, 3),
                        2,
                        cat_accent,
                        255,
                    );
                } else {
                    fb.fill_rounded_rect(r, 14, card_bg, 210);
                    fb.stroke_rounded_rect(r, 14, border, 140);
                }

                // Icon badge top-left
                fb.draw_cat_icon(r.x + 16, r.y + 16, idx, cat_accent);

                // Shortcut + micro-badge top-right
                let key_tag = format!("[{}]", idx + 1);
                let tag_w = (fb.measure_ttf(&key_tag, 13) + 14).max(32);
                let tag_r = Rect::new(r.x + r.w - tag_w - 14, r.y + 16, tag_w, 22);
                fb.fill_rounded_rect(
                    tag_r,
                    6,
                    if is_sel { cat_accent } else { card_alt },
                    if is_sel { 64 } else { 220 },
                );
                fb.stroke_rounded_rect(
                    tag_r,
                    6,
                    if is_sel { cat_accent } else { border },
                    180,
                );
                fb.draw_ttf_clipped(
                    tag_r.x + 7,
                    tag_r.y + 4,
                    &key_tag,
                    13,
                    if is_sel { cat_accent } else { text_muted },
                    tag_r.w - 10,
                );

                let mb_w = (fb.measure_ttf(&badges[idx], 12) + 14).clamp(44, 96);
                let mb_r = Rect::new(tag_r.x - mb_w - 6, r.y + 16, mb_w, 22);
                if mb_r.x > r.x + 64 {
                    fb.fill_rounded_rect(mb_r, 6, cat_accent, 28);
                    fb.draw_ttf_clipped(
                        mb_r.x + 7,
                        mb_r.y + 5,
                        &badges[idx],
                        12,
                        cat_accent,
                        mb_r.w - 10,
                    );
                }

                // Title & wrapped 2-line description
                let text_y = r.y + 66;
                fb.draw_ttf_clipped(
                    r.x + 16,
                    text_y,
                    &title,
                    18,
                    if is_sel { text_hi } else { RgbColor::new(226, 232, 240) },
                    r.w - 32,
                );
                if r.h >= 120 {
                    fb.draw_ttf_wrapped(
                        r.x + 16,
                        text_y + 26,
                        &desc,
                        13,
                        text_muted,
                        r.w - 32,
                        if r.h >= 152 { 3 } else { 2 },
                    );
                }
            }

            // Bottom 4 Quick-Boot / Power Pills
            let quick_defs: [(String, RgbColor, bool); 4] = [
                (
                    crate::i18n::tr("recovery.btn.normal_boot", "Normal Boot"),
                    RgbColor::new(37, 99, 235),
                    true,
                ),
                (
                    crate::i18n::tr("recovery.btn.safe_boot", "[F8] Safe Mode"),
                    amber,
                    false,
                ),
                (
                    crate::i18n::tr("recovery.btn.reboot", "[9] Reboot"),
                    accent,
                    false,
                ),
                (
                    crate::i18n::tr("recovery.btn.poweroff", "[0] Power Off"),
                    danger,
                    false,
                ),
            ];
            for (i, (lbl, col, filled)) in quick_defs.iter().enumerate() {
                let br = home_quick_btn_rect(w, h, i);
                let hov = st.home_quick_hover == Some(i);
                if *filled {
                    fb.fill_rounded_rect(br, 10, *col, if hov { 235 } else { 185 });
                    fb.stroke_rounded_rect(br, 10, accent, if hov { 240 } else { 120 });
                } else {
                    fb.fill_rounded_rect(
                        br,
                        10,
                        if hov { *col } else { card_bg },
                        if hov { 52 } else { 215 },
                    );
                    fb.stroke_rounded_rect(
                        br,
                        10,
                        if hov { *col } else { border },
                        if hov { 230 } else { 150 },
                    );
                }
                let tw = fb.measure_ttf(lbl, 14);
                let tx = br.x + ((br.w - tw) / 2).max(10);
                fb.draw_ttf_clipped(
                    tx,
                    br.y + 10,
                    lbl,
                    14,
                    if *filled || hov { text_hi } else { *col },
                    br.w - 16,
                );
            }
        }
        RecoveryView::Category(cat) => {
            let cat_accent = cat.accent();

            // Subpage Header Bar with clickable Back button
            let back_r = subpage_back_btn_rect();
            fb.fill_rounded_rect(
                back_r,
                9,
                if st.back_hover { cat_accent } else { card_bg },
                if st.back_hover { 56 } else { 220 },
            );
            fb.stroke_rounded_rect(
                back_r,
                9,
                if st.back_hover { cat_accent } else { border },
                200,
            );
            let back_lbl = crate::i18n::tr("recovery.btn.back", "[Esc] Back to Menu");
            fb.draw_ttf_clipped(
                back_r.x + 12,
                back_r.y + 8,
                &back_lbl,
                14,
                if st.back_hover { text_hi } else { accent },
                back_r.w - 20,
            );

            let cat_title = cat.title();
            fb.draw_cat_icon(back_r.x + back_r.w + 14, back_r.y - 3, cat.icon_idx(), cat_accent);
            fb.draw_ttf_clipped(
                back_r.x + back_r.w + 62,
                back_r.y + 5,
                &cat_title,
                20,
                cat_accent,
                w - back_r.w - 116,
            );

            let count = cat.action_count();
            let (body_y, body_h, left_w, item_h) = subpage_body_metrics(w, h, count);
            let right_x = 24 + left_w + 16;
            let right_w = (w - right_x - 24).max(200);

            // Left Panel: Category Actions
            let left_panel = Rect::new(24, body_y, left_w, body_h);
            fb.fill_rounded_rect(left_panel, 12, card_bg, 215);
            fb.stroke_rounded_rect(left_panel, 12, border, 150);

            for i in 0..count {
                let ar = subpage_action_rect(w, h, count, i);
                let meta = category_action_meta(cat, i, st.snaps, st.sel_snap);
                let is_sel = i == st.sub_selected;
                let row_accent = if meta.danger { danger } else { cat_accent };
                if is_sel {
                    fb.fill_rounded_rect(
                        ar,
                        9,
                        if meta.danger {
                            RgbColor::new(72, 22, 32)
                        } else {
                            RgbColor::new(22, 52, 82)
                        },
                        235,
                    );
                    fb.stroke_rounded_rect(ar, 9, row_accent, 230);
                    fb.fill_rounded_rect(Rect::new(ar.x + 2, ar.y + 6, 4, ar.h - 12), 2, row_accent, 255);
                } else {
                    fb.fill_rounded_rect(ar, 9, card_alt, 185);
                    fb.stroke_rounded_rect(ar, 9, border, 90);
                }

                fb.draw_ttf_clipped(
                    ar.x + 14,
                    ar.y + if item_h >= 48 { 6 } else { 10 },
                    &meta.title,
                    15,
                    if is_sel {
                        if meta.danger { danger } else { text_hi }
                    } else if meta.danger {
                        RgbColor::new(252, 165, 165)
                    } else {
                        text_hi
                    },
                    ar.w - 24,
                );
                if item_h >= 48 {
                    fb.draw_ttf_clipped(
                        ar.x + 14,
                        ar.y + 25,
                        &meta.desc,
                        12,
                        text_muted,
                        ar.w - 24,
                    );
                }
            }

            // Right Panel: Live Diagnostic & Operation Output Console
            let right_panel = Rect::new(right_x, body_y, right_w, body_h);
            fb.fill_rounded_rect(right_panel, 12, RgbColor::new(10, 15, 26), 236);
            fb.stroke_rounded_rect(right_panel, 12, border, 165);
            let log_hdr = crate::i18n::tr("recovery.log.header", "Diagnostic & Repair Output");
            fb.draw_ttf_clipped(right_x + 14, body_y + 10, &log_hdr, 14, amber, right_w - 28);
            fb.fill_rect_alpha(right_x + 12, body_y + 32, right_w - 24, 1, border, 160);

            let max_rows = ((body_h - 46) / 18).max(1) as usize;
            let start = st.diag_log.len().saturating_sub(max_rows);
            for (row, (tone, line)) in st.diag_log[start..].iter().enumerate() {
                fb.draw_mono(
                    right_x + 14,
                    body_y + 40 + (row as i32) * 18,
                    line,
                    tone_color(*tone),
                    right_w - 28,
                );
            }
        }
        RecoveryView::Shell => {
            let body_y = BANNER_H + 14;
            let body_h = (h - body_y - FOOTER_H - 12).max(200);
            let sh_box = Rect::new(24, body_y, w - 48, body_h);
            fb.fill_rounded_rect(sh_box, 12, RgbColor::new(9, 13, 22), 244);
            fb.stroke_rounded_rect(sh_box, 12, accent, 210);

            let mbtn = shell_menu_btn_rect(w);
            let sh_hdr = crate::i18n::tr(
                "recovery.shell.header",
                "Artan OS Kernel Recovery Shell (Ring 0) - Type 'help', 'fsck repair', 'verify', 'continue', or [Esc]",
            );
            fb.fill_rect_alpha(25, body_y + 1, w - 50, 32, card_bg, 220);
            fb.draw_ttf_clipped(36, body_y + 9, &sh_hdr, 14, amber, (mbtn.x - 48).max(120));

            fb.fill_rounded_rect(
                mbtn,
                7,
                if st.back_hover { accent } else { card_alt },
                if st.back_hover { 60 } else { 220 },
            );
            fb.stroke_rounded_rect(mbtn, 7, if st.back_hover { accent } else { border }, 200);
            let back_lbl = crate::i18n::tr("recovery.btn.back", "[Esc] Back to Menu");
            fb.draw_ttf_clipped(
                mbtn.x + 10,
                mbtn.y + 5,
                &back_lbl,
                13,
                if st.back_hover { text_hi } else { accent },
                mbtn.w - 16,
            );
            fb.fill_rect_alpha(25, body_y + 33, w - 50, 1, border, 160);

            let content_top = body_y + 42;
            let prompt_y = body_y + body_h - 28;
            let max_rows = ((prompt_y - content_top - 8) / 18).max(1) as usize;
            let start = st.shell_log.len().saturating_sub(max_rows);
            for (row, (tone, line)) in st.shell_log[start..].iter().enumerate() {
                fb.draw_mono(
                    36,
                    content_top + (row as i32) * 18,
                    line,
                    tone_color(*tone),
                    w - 72,
                );
            }

            fb.fill_rect_alpha(25, prompt_y - 6, w - 50, 1, border, 160);
            let prompt = if st.blink_on {
                format!("recovery> {}_", st.shell_input)
            } else {
                format!("recovery> {}", st.shell_input)
            };
            fb.draw_mono(36, prompt_y, &prompt, accent, w - 72);
        }
    }

    // ── 3. Footer Bar ───────────────────────────────────────────────────────
    fb.fill_rect_alpha(0, h - FOOTER_H, w, FOOTER_H, header_bg, 240);
    fb.fill_rect_alpha(0, h - FOOTER_H, w, 1, border, 180);
    let foot = if st.confirm.is_some() {
        crate::i18n::tr(
            "recovery.footer.confirm",
            "Mouse: Click Button  |  Keys: [Left/Right] Choose  |  [Enter] Confirm  |  [Esc] Cancel",
        )
    } else {
        match st.view {
            RecoveryView::Home => crate::i18n::tr(
                "recovery.footer.home",
                "Mouse: Click Card  |  Keys: [Arrows] Navigate  |  [Enter / 1-6] Open  |  [F8] Safe  |  [9] Reboot  |  [0] Off",
            ),
            RecoveryView::Category(_) => crate::i18n::tr(
                "recovery.footer.sub",
                "Mouse: Click Action  |  Keys: [Up/Down] Select  |  [Enter / 1-8] Run  |  [Esc] Back to Menu",
            ),
            RecoveryView::Shell => crate::i18n::tr(
                "recovery.footer.shell",
                "Mouse: Click Menu  |  Keys: [Enter] Run  |  [Up/Down] History  |  [Esc] Recovery Menu",
            ),
        }
    };
    fb.draw_ttf_clipped(
        24,
        h - FOOTER_H + (FOOTER_H - GLYPH_HEIGHT_16 as i32) / 2,
        &foot,
        13,
        text_muted,
        w - 48,
    );

    // ── 4. Optional Two-Step Confirmation Modal Overlay ─────────────────────
    if let Some(cm) = st.confirm {
        fb.fill_rect_alpha(0, 0, w, h, RgbColor::new(4, 7, 14), 178);
        let (card, cancel_r, confirm_r) = confirm_modal_rects(w, h);
        let m_accent = if cm.danger { danger } else { amber };
        fb.fill_rounded_rect(card, 14, RgbColor::new(18, 26, 44), 250);
        fb.stroke_rounded_rect(card, 14, m_accent, 235);
        fb.fill_rounded_rect(
            Rect::new(card.x + 14, card.y + 1, card.w - 28, 3),
            2,
            m_accent,
            255,
        );

        let (ctitle, cbody) = confirm_texts(cm.kind);
        fb.draw_ttf_clipped(card.x + 22, card.y + 20, &ctitle, 19, m_accent, card.w - 44);
        fb.draw_ttf_wrapped(card.x + 22, card.y + 54, &cbody, 14, text_hi, card.w - 44, 3);
        if !cm.target_label.is_empty() {
            let pill = Rect::new(card.x + 22, card.y + 112, card.w - 44, 28);
            fb.fill_rounded_rect(pill, 8, card_alt, 220);
            fb.stroke_rounded_rect(pill, 8, border, 150);
            fb.draw_ttf_clipped(
                pill.x + 12,
                pill.y + 7,
                &cm.target_label,
                13,
                ok_col,
                pill.w - 24,
            );
        }

        // Cancel button
        let cancel_lbl = crate::i18n::tr("recovery.btn.cancel", "[Esc] Cancel");
        fb.fill_rounded_rect(
            cancel_r,
            9,
            if !cm.focus_confirm {
                RgbColor::new(40, 56, 86)
            } else {
                card_alt
            },
            235,
        );
        fb.stroke_rounded_rect(
            cancel_r,
            9,
            if !cm.focus_confirm { accent } else { border },
            220,
        );
        let cw = fb.measure_ttf(&cancel_lbl, 14);
        fb.draw_ttf_clipped(
            cancel_r.x + ((cancel_r.w - cw) / 2).max(8),
            cancel_r.y + 10,
            &cancel_lbl,
            14,
            text_hi,
            cancel_r.w - 14,
        );

        // Confirm button
        let ok_lbl = crate::i18n::tr("recovery.btn.confirm", "[Enter] Confirm");
        let ok_bg = if cm.danger {
            danger
        } else {
            RgbColor::new(37, 99, 235)
        };
        fb.fill_rounded_rect(
            confirm_r,
            9,
            ok_bg,
            if cm.focus_confirm { 245 } else { 155 },
        );
        fb.stroke_rounded_rect(
            confirm_r,
            9,
            if cm.focus_confirm { text_hi } else { m_accent },
            if cm.focus_confirm { 235 } else { 150 },
        );
        let ow = fb.measure_ttf(&ok_lbl, 14);
        fb.draw_ttf_clipped(
            confirm_r.x + ((confirm_r.w - ow) / 2).max(8),
            confirm_r.y + 10,
            &ok_lbl,
            14,
            text_hi,
            confirm_r.w - 14,
        );
    }

    fb.draw_cursor(st.mouse_pos.0, st.mouse_pos.1);
    fb.present();
}

// ============================================================================
// Category Action & Confirm Dispatch
// ============================================================================

fn enter_category(
    cat: CategoryId,
    snaps: &mut Vec<SnapshotInfo>,
    sel_snap: &mut usize,
    diag_log: &mut Vec<(u8, String)>,
) {
    diag_log.clear();
    match cat {
        CategoryId::BackupReset => {
            *snaps = backup::list_snapshots();
            if *sel_snap >= snaps.len() {
                *sel_snap = 0;
            }
            push_log(diag_log, backup_overview_lines(snaps, *sel_snap));
        }
        CategoryId::Filesystem => {
            push_log(diag_log, storage_overview_lines());
        }
        CategoryId::Tools => {
            push_log(
                diag_log,
                vec![
                    (
                        TONE_ACCENT,
                        String::from("=== Artan OS System Repair & Verification Tools ==="),
                    ),
                    (
                        TONE_TEXT,
                        String::from("Select any tool on the left to verify packages, repair /System from ARTAN_RECOVERY, or scan OSes."),
                    ),
                ],
            );
            push_log(diag_log, health_summary_lines());
        }
        CategoryId::Diagnostics => {
            push_log(diag_log, health_summary_lines());
        }
        CategoryId::BootPower => {
            let (cfg_m, once) = read_boot_mode_cfg();
            let pend = backup::read_pending_op();
            let mut lines = vec![
                (TONE_ACCENT, String::from("=== Boot & Power Options ===")),
                (
                    TONE_TEXT,
                    format!(
                        "Active Boot Mode : {} | Next Cfg: {} (once={})",
                        super::active_boot_mode().label(),
                        cfg_m.as_str(),
                        once
                    ),
                ),
            ];
            if let Some(op) = pend {
                lines.push((
                    TONE_WARN,
                    format!(
                        "Pending Offline Op: {} (target='{}', requested {})",
                        op.kind.as_str(),
                        op.target,
                        op.requested_at
                    ),
                ));
            } else {
                lines.push((
                    TONE_OK,
                    String::from("Pending Offline Op: None scheduled."),
                ));
            }
            push_log(diag_log, lines);
        }
    }
}

fn execute_category_action(
    cat: CategoryId,
    idx: usize,
    snaps: &mut Vec<SnapshotInfo>,
    sel_snap: &mut usize,
    diag_log: &mut Vec<(u8, String)>,
    confirm: &mut Option<ConfirmModal>,
) -> Option<RecoveryOutcome> {
    match (cat, idx) {
        (CategoryId::BackupReset, 0) => {
            match backup::create_snapshot("Recovery Backup", BackupScope::SystemConfig) {
                Ok(info) => {
                    *snaps = backup::list_snapshots();
                    *sel_snap = 0;
                    push_log(
                        diag_log,
                        vec![(
                            TONE_OK,
                            format!(
                                "[OK] Created restore point '{}' ({} files, {} KiB).",
                                info.id,
                                info.file_count,
                                info.total_bytes / 1024
                            ),
                        )],
                    );
                    push_log(diag_log, backup_overview_lines(snaps, *sel_snap));
                }
                Err(e) => push_log(diag_log, vec![(TONE_ERR, format!("[ERROR] {}", e))]),
            }
        }
        (CategoryId::BackupReset, 1) => {
            match backup::create_snapshot("Full Recovery Backup", BackupScope::Full) {
                Ok(info) => {
                    *snaps = backup::list_snapshots();
                    *sel_snap = 0;
                    push_log(
                        diag_log,
                        vec![(
                            TONE_OK,
                            format!(
                                "[OK] Created full backup '{}' ({} files, {} KiB).",
                                info.id,
                                info.file_count,
                                info.total_bytes / 1024
                            ),
                        )],
                    );
                    push_log(diag_log, backup_overview_lines(snaps, *sel_snap));
                }
                Err(e) => push_log(diag_log, vec![(TONE_ERR, format!("[ERROR] {}", e))]),
            }
        }
        (CategoryId::BackupReset, 2) => {
            *snaps = backup::list_snapshots();
            if snaps.is_empty() {
                *sel_snap = 0;
                push_log(
                    diag_log,
                    vec![(TONE_WARN, String::from("No saved restore points to select."))],
                );
            } else {
                *sel_snap = (*sel_snap + 1) % snaps.len();
                push_log(diag_log, backup_overview_lines(snaps, *sel_snap));
            }
        }
        (CategoryId::BackupReset, 3) => {
            if let Some(s) = snaps.get(*sel_snap) {
                *confirm = Some(ConfirmModal {
                    kind: ConfirmKind::RestoreSnapshot,
                    target_label: format!("{} ({}, {})", s.id, s.scope.as_str(), s.name),
                    focus_confirm: false,
                    danger: false,
                });
            } else {
                push_log(
                    diag_log,
                    vec![(TONE_WARN, String::from("No restore point available to restore."))],
                );
            }
        }
        (CategoryId::BackupReset, 4) => {
            if let Some(s) = snaps.get(*sel_snap) {
                *confirm = Some(ConfirmModal {
                    kind: ConfirmKind::DeleteSnapshot,
                    target_label: format!("{} ({})", s.id, s.name),
                    focus_confirm: false,
                    danger: true,
                });
            } else {
                push_log(
                    diag_log,
                    vec![(TONE_WARN, String::from("No restore point available to delete."))],
                );
            }
        }
        (CategoryId::BackupReset, 5) => push_log(diag_log, reset_ui_and_autostart()),
        (CategoryId::BackupReset, 6) => {
            *confirm = Some(ConfirmModal {
                kind: ConfirmKind::FactorySoft,
                target_label: String::from("ARTAN_RECOVERY:/factory -> /Data & /System (/Artan/Users kept)"),
                focus_confirm: false,
                danger: true,
            });
        }
        (CategoryId::BackupReset, 7) => {
            *confirm = Some(ConfirmModal {
                kind: ConfirmKind::FactoryFull,
                target_label: String::from("ARTAN_RECOVERY:/factory -> Full Erase & Clean Install State"),
                focus_confirm: false,
                danger: true,
            });
        }
        (CategoryId::Filesystem, 0) => push_log(diag_log, run_fsck(false)),
        (CategoryId::Filesystem, 1) => push_log(diag_log, run_fsck(true)),
        (CategoryId::Filesystem, 2) => push_log(diag_log, storage_overview_lines()),
        (CategoryId::Filesystem, 3) => {
            let r1 = fs::sync();
            let r2 = if fs::recovery_available() {
                fs::recovery_sync()
            } else {
                Ok(())
            };
            push_log(
                diag_log,
                vec![(
                    if r1.is_ok() && r2.is_ok() {
                        TONE_OK
                    } else {
                        TONE_WARN
                    },
                    format!(
                        "[SYNC] Root AFS: {} | Hidden Recovery: {}",
                        if r1.is_ok() { "OK" } else { "ERR" },
                        if r2.is_ok() { "OK" } else { "ERR" }
                    ),
                )],
            );
        }
        (CategoryId::Tools, 0) => push_log(diag_log, run_package_verification()),
        (CategoryId::Tools, 1) => match backup::repair_system_from_factory() {
            Ok(lines) => push_log(diag_log, lines),
            Err(e) => push_log(diag_log, vec![(TONE_ERR, format!("[ERROR] {}", e))]),
        },
        (CategoryId::Tools, 2) => {
            let n = disable_all_autostart();
            push_log(
                diag_log,
                vec![(
                    TONE_OK,
                    format!("[OK] Disabled {} autostart entry(ies).", n),
                )],
            );
        }
        (CategoryId::Tools, 3) => {
            *confirm = Some(ConfirmModal {
                kind: ConfirmKind::ResetUsers,
                target_label: String::from("artan (Admin / password: artan) & guest"),
                focus_confirm: false,
                danger: true,
            });
        }
        (CategoryId::Tools, 4) => push_log(diag_log, run_os_detect_and_sync_lines()),
        (CategoryId::Diagnostics, 0) => push_log(diag_log, health_summary_lines()),
        (CategoryId::Diagnostics, 1) => push_log(diag_log, list_crash_logs()),
        (CategoryId::Diagnostics, 2) => push_log(diag_log, latest_crash_dump_lines()),
        (CategoryId::Diagnostics, 3) => {
            *confirm = Some(ConfirmModal {
                kind: ConfirmKind::ClearCrashes,
                target_label: format!("{}/crash*", CRASH_LOG_DIR),
                focus_confirm: false,
                danger: true,
            });
        }
        (CategoryId::Diagnostics, 4) => push_log(diag_log, boot_and_ops_log_lines()),
        (CategoryId::Diagnostics, 5) => push_log(diag_log, run_selftest_lines()),
        (CategoryId::BootPower, 0) => {
            let _ = set_boot_mode_cfg(BootMode::Normal, false);
            set_safe_mode(false);
            serial_println!("[RECOVERY] Leaving Recovery -> Normal Boot.");
            return Some(RecoveryOutcome::NormalDesktop);
        }
        (CategoryId::BootPower, 1) => {
            let _ = set_boot_mode_cfg(BootMode::Normal, false);
            set_safe_mode(true);
            serial_println!("[RECOVERY] Leaving Recovery -> Safe Mode Boot.");
            return Some(RecoveryOutcome::SafeDesktop);
        }
        (CategoryId::BootPower, 2) => match set_boot_mode_cfg(BootMode::Safe, true) {
            Ok(()) => push_log(
                diag_log,
                vec![(
                    TONE_OK,
                    String::from("[OK] Next boot scheduled for Safe Mode (one-shot)."),
                )],
            ),
            Err(e) => push_log(diag_log, vec![(TONE_ERR, format!("[ERROR] {}", e))]),
        },
        (CategoryId::BootPower, 3) => match set_boot_mode_cfg(BootMode::Recovery, true) {
            Ok(()) => push_log(
                diag_log,
                vec![(
                    TONE_OK,
                    String::from("[OK] Next boot scheduled for Kernel Recovery (one-shot)."),
                )],
            ),
            Err(e) => push_log(diag_log, vec![(TONE_ERR, format!("[ERROR] {}", e))]),
        },
        (CategoryId::BootPower, 4) => match backup::clear_pending_op() {
            Ok(()) => push_log(
                diag_log,
                vec![(
                    TONE_OK,
                    String::from("[OK] Cleared any scheduled pending offline boot operation."),
                )],
            ),
            Err(e) => push_log(diag_log, vec![(TONE_ERR, format!("[ERROR] {}", e))]),
        },
        (CategoryId::BootPower, 5) => {
            let _ = fs::sync();
            power::reboot_immediate();
        }
        (CategoryId::BootPower, 6) => {
            let _ = fs::sync();
            power::shutdown_immediate();
        }
        _ => {}
    }
    None
}

fn execute_confirmed_modal(
    kind: ConfirmKind,
    snaps: &mut Vec<SnapshotInfo>,
    sel_snap: &mut usize,
    diag_log: &mut Vec<(u8, String)>,
) {
    match kind {
        ConfirmKind::RestoreSnapshot => {
            if let Some(s) = snaps.get(*sel_snap).cloned() {
                match backup::restore_snapshot_now(&s.id) {
                    Ok(lines) => push_log(diag_log, lines),
                    Err(e) => push_log(diag_log, vec![(TONE_ERR, format!("[ERROR] {}", e))]),
                }
            }
        }
        ConfirmKind::DeleteSnapshot => {
            if let Some(s) = snaps.get(*sel_snap).cloned() {
                match backup::delete_snapshot(&s.id) {
                    Ok(()) => {
                        *snaps = backup::list_snapshots();
                        if *sel_snap >= snaps.len() {
                            *sel_snap = 0;
                        }
                        push_log(
                            diag_log,
                            vec![(TONE_OK, format!("[OK] Deleted snapshot '{}'.", s.id))],
                        );
                        push_log(diag_log, backup_overview_lines(snaps, *sel_snap));
                    }
                    Err(e) => push_log(diag_log, vec![(TONE_ERR, format!("[ERROR] {}", e))]),
                }
            }
        }
        ConfirmKind::FactorySoft => match backup::factory_reset_now(true) {
            Ok(lines) => push_log(diag_log, lines),
            Err(e) => push_log(diag_log, vec![(TONE_ERR, format!("[ERROR] {}", e))]),
        },
        ConfirmKind::FactoryFull => match backup::factory_reset_now(false) {
            Ok(lines) => push_log(diag_log, lines),
            Err(e) => push_log(diag_log, vec![(TONE_ERR, format!("[ERROR] {}", e))]),
        },
        ConfirmKind::ResetUsers => push_log(diag_log, restore_default_admin()),
        ConfirmKind::ClearCrashes => {
            let n = clear_crash_logs();
            push_log(
                diag_log,
                vec![(TONE_OK, format!("[OK] Cleared {} crash dump file(s).", n))],
            );
        }
    }
}

fn open_home_card(
    idx: usize,
    view: &mut RecoveryView,
    sub_selected: &mut usize,
    snaps: &mut Vec<SnapshotInfo>,
    sel_snap: &mut usize,
    diag_log: &mut Vec<(u8, String)>,
) {
    match idx {
        0 => *view = RecoveryView::Shell,
        1 => {
            *view = RecoveryView::Category(CategoryId::BackupReset);
            *sub_selected = 0;
            enter_category(CategoryId::BackupReset, snaps, sel_snap, diag_log);
        }
        2 => {
            *view = RecoveryView::Category(CategoryId::Filesystem);
            *sub_selected = 0;
            enter_category(CategoryId::Filesystem, snaps, sel_snap, diag_log);
        }
        3 => {
            *view = RecoveryView::Category(CategoryId::Tools);
            *sub_selected = 0;
            enter_category(CategoryId::Tools, snaps, sel_snap, diag_log);
        }
        4 => {
            *view = RecoveryView::Category(CategoryId::Diagnostics);
            *sub_selected = 0;
            enter_category(CategoryId::Diagnostics, snaps, sel_snap, diag_log);
        }
        _ => {
            *view = RecoveryView::Category(CategoryId::BootPower);
            *sub_selected = 0;
            enter_category(CategoryId::BootPower, snaps, sel_snap, diag_log);
        }
    }
}

fn execute_home_quick_btn(idx: usize) -> Option<RecoveryOutcome> {
    match idx {
        0 => {
            let _ = set_boot_mode_cfg(BootMode::Normal, false);
            set_safe_mode(false);
            serial_println!("[RECOVERY] Leaving Recovery -> Normal Boot.");
            Some(RecoveryOutcome::NormalDesktop)
        }
        1 => {
            let _ = set_boot_mode_cfg(BootMode::Normal, false);
            set_safe_mode(true);
            serial_println!("[RECOVERY] Leaving Recovery -> Safe Mode Boot.");
            Some(RecoveryOutcome::SafeDesktop)
        }
        2 => {
            let _ = fs::sync();
            power::reboot_immediate();
        }
        _ => {
            let _ = fs::sync();
            power::shutdown_immediate();
        }
    }
}

// ============================================================================
// Main Interactive Ring 0 Recovery Environment Event Loop
// ============================================================================

/// Launches the standalone Ring 0 **Artan OS Kernel Recovery Environment** directly on the GOP framebuffer.
///
/// Can be invoked either pre-desktop at boot (`mode=recovery` / `F9`) OR live from the desktop (`recovery`).
/// Supports both keyboard navigation and PS/2 + USB HID mouse hover/clicking.
pub fn run_environment(fb_info: FramebufferInfo) -> RecoveryOutcome {
    serial_println!(
        "[RECOVERY] Entering Ring 0 Categorized Kernel Recovery Environment ({}x{}).",
        fb_info.width,
        fb_info.height
    );
    ACTIVE_BOOT_MODE.store(BootMode::Recovery as u8, Ordering::Relaxed);
    arch::enable_interrupts();

    mouse::set_bounds(fb_info.width, fb_info.height);
    while keyboard::pop_char().is_some() {}
    while mouse::pop_event().is_some() {}

    let mut fb = RecoveryFb::new(fb_info);
    let mut view = RecoveryView::Home;
    let mut home_selected: usize = 0;
    let mut home_quick_hover: Option<usize> = None;
    let mut sub_selected: usize = 0;
    let mut back_hover = false;
    let mut confirm: Option<ConfirmModal> = None;
    let mut mx: i32 = fb.w / 2;
    let mut my: i32 = fb.h / 2;
    let mut prev_left = false;

    let mut snaps = backup::list_snapshots();
    let mut sel_snap: usize = 0;
    let mut diag_log: Vec<(u8, String)> = Vec::new();

    let mut shell_log: Vec<(u8, String)> = vec![(
        TONE_ACCENT,
        String::from(
            "Artan OS Kernel Recovery Shell (Ring 0) — Type 'help' or 'backup status' for commands.",
        ),
    )];
    let mut shell_input = String::new();
    let mut shell_history: Vec<String> = Vec::new();
    let mut hist_idx: Option<usize> = None;

    let mut last_blink = timer::ticks();
    let mut blink_on = true;
    let mut dirty = true;

    loop {
        let now = timer::ticks();
        if now.saturating_sub(last_blink) >= 50 {
            last_blink = now;
            blink_on = !blink_on;
            dirty = true;
        }

        crate::drivers::usb_xhci::poll();

        // ── Pointer (PS/2 + USB HID Mouse) ──────────────────────────────────
        while let Some(m) = mouse::pop_event() {
            let moved = m.x != mx || m.y != my;
            mx = m.x.clamp(0, (fb.w - 1).max(0));
            my = m.y.clamp(0, (fb.h - 1).max(0));
            let clicked = m.left && !prev_left;
            prev_left = m.left;
            if moved || clicked {
                dirty = true;
            }

            if let Some(ref mut cm) = confirm {
                let (_, cancel_r, confirm_r) = confirm_modal_rects(fb.w, fb.h);
                if cancel_r.contains(mx, my) {
                    cm.focus_confirm = false;
                    if clicked {
                        confirm = None;
                    }
                } else if confirm_r.contains(mx, my) {
                    cm.focus_confirm = true;
                    if clicked {
                        let kind = cm.kind;
                        confirm = None;
                        execute_confirmed_modal(kind, &mut snaps, &mut sel_snap, &mut diag_log);
                    }
                }
                continue;
            }

            match view {
                RecoveryView::Home => {
                    home_quick_hover = None;
                    let mut hit_card: Option<usize> = None;
                    for i in 0..6 {
                        if home_grid_card_rect(fb.w, fb.h, i).contains(mx, my) {
                            home_selected = i;
                            hit_card = Some(i);
                            break;
                        }
                    }
                    if hit_card.is_none() {
                        for qi in 0..4 {
                            if home_quick_btn_rect(fb.w, fb.h, qi).contains(mx, my) {
                                home_quick_hover = Some(qi);
                                break;
                            }
                        }
                    }
                    if clicked {
                        if let Some(ci) = hit_card {
                            open_home_card(
                                ci,
                                &mut view,
                                &mut sub_selected,
                                &mut snaps,
                                &mut sel_snap,
                                &mut diag_log,
                            );
                        } else if let Some(qi) = home_quick_hover {
                            if let Some(outcome) = execute_home_quick_btn(qi) {
                                return outcome;
                            }
                        }
                    }
                }
                RecoveryView::Category(cat) => {
                    back_hover = subpage_back_btn_rect().contains(mx, my);
                    if clicked && back_hover {
                        view = RecoveryView::Home;
                        back_hover = false;
                        continue;
                    }
                    let count = cat.action_count();
                    let mut hit_act: Option<usize> = None;
                    for i in 0..count {
                        if subpage_action_rect(fb.w, fb.h, count, i).contains(mx, my) {
                            sub_selected = i;
                            hit_act = Some(i);
                            break;
                        }
                    }
                    if clicked {
                        if let Some(ai) = hit_act {
                            if let Some(outcome) = execute_category_action(
                                cat,
                                ai,
                                &mut snaps,
                                &mut sel_snap,
                                &mut diag_log,
                                &mut confirm,
                            ) {
                                return outcome;
                            }
                        }
                    }
                }
                RecoveryView::Shell => {
                    back_hover = shell_menu_btn_rect(fb.w).contains(mx, my);
                    if clicked && back_hover {
                        view = RecoveryView::Home;
                        back_hover = false;
                    }
                }
            }
        }

        // ── Keyboard ────────────────────────────────────────────────────────
        while let Some(ch) = keyboard::pop_char() {
            dirty = true;

            if let Some(ref mut cm) = confirm {
                match ch {
                    '\x1B' => confirm = None,
                    KEY_LEFT => cm.focus_confirm = false,
                    KEY_RIGHT => cm.focus_confirm = true,
                    '\n' | '\r' => {
                        let do_it = cm.focus_confirm;
                        let kind = cm.kind;
                        confirm = None;
                        if do_it {
                            execute_confirmed_modal(kind, &mut snaps, &mut sel_snap, &mut diag_log);
                        }
                    }
                    _ => {}
                }
                continue;
            }

            match view {
                RecoveryView::Home => {
                    home_quick_hover = None;
                    match ch {
                        KEY_LEFT => {
                            home_selected = if home_selected % 3 == 0 {
                                home_selected + 2
                            } else {
                                home_selected - 1
                            };
                        }
                        KEY_RIGHT => {
                            home_selected = if home_selected % 3 == 2 {
                                home_selected - 2
                            } else {
                                home_selected + 1
                            };
                        }
                        KEY_UP | KEY_DOWN => {
                            home_selected = (home_selected + 3) % 6;
                        }
                        '\n' | '\r' => {
                            open_home_card(
                                home_selected,
                                &mut view,
                                &mut sub_selected,
                                &mut snaps,
                                &mut sel_snap,
                                &mut diag_log,
                            );
                        }
                        '1'..='6' => {
                            let idx = (ch as u8 - b'1') as usize;
                            home_selected = idx;
                            open_home_card(
                                idx,
                                &mut view,
                                &mut sub_selected,
                                &mut snaps,
                                &mut sel_snap,
                                &mut diag_log,
                            );
                        }
                        '8' => {
                            home_selected = 0;
                            view = RecoveryView::Shell;
                        }
                        '9' => {
                            let _ = execute_home_quick_btn(2);
                        }
                        '0' => {
                            let _ = execute_home_quick_btn(3);
                        }
                        KEY_F8 => {
                            if let Some(outcome) = execute_home_quick_btn(1) {
                                return outcome;
                            }
                        }
                        KEY_F9 => {}
                        _ => {}
                    }
                }
                RecoveryView::Category(cat) => {
                    let count = cat.action_count();
                    match ch {
                        '\x1B' | '\x08' => {
                            view = RecoveryView::Home;
                            back_hover = false;
                        }
                        KEY_UP => {
                            sub_selected = if sub_selected == 0 {
                                count - 1
                            } else {
                                sub_selected - 1
                            };
                        }
                        KEY_DOWN => {
                            sub_selected = (sub_selected + 1) % count;
                        }
                        '\n' | '\r' => {
                            if let Some(outcome) = execute_category_action(
                                cat,
                                sub_selected,
                                &mut snaps,
                                &mut sel_snap,
                                &mut diag_log,
                                &mut confirm,
                            ) {
                                return outcome;
                            }
                        }
                        '1'..='8' => {
                            let idx = (ch as u8 - b'1') as usize;
                            if idx < count {
                                sub_selected = idx;
                                if let Some(outcome) = execute_category_action(
                                    cat,
                                    idx,
                                    &mut snaps,
                                    &mut sel_snap,
                                    &mut diag_log,
                                    &mut confirm,
                                ) {
                                    return outcome;
                                }
                            }
                        }
                        _ => {}
                    }
                }
                RecoveryView::Shell => match ch {
                    '\x1B' => {
                        view = RecoveryView::Home;
                        back_hover = false;
                    }
                    '\n' | '\r' => {
                        let cmd = core::mem::take(&mut shell_input);
                        hist_idx = None;
                        if !cmd.trim().is_empty() {
                            shell_history.push(cmd.clone());
                            if shell_history.len() > 32 {
                                shell_history.remove(0);
                            }
                        }
                        if let Some(outcome) =
                            execute_recovery_shell_cmd(&cmd, &mut shell_log, &mut view)
                        {
                            return outcome;
                        }
                    }
                    '\x08' => {
                        shell_input.pop();
                    }
                    KEY_UP => {
                        if !shell_history.is_empty() {
                            let next = match hist_idx {
                                None => shell_history.len() - 1,
                                Some(0) => 0,
                                Some(i) => i - 1,
                            };
                            hist_idx = Some(next);
                            shell_input = shell_history[next].clone();
                        }
                    }
                    KEY_DOWN => {
                        if let Some(i) = hist_idx {
                            if i + 1 < shell_history.len() {
                                hist_idx = Some(i + 1);
                                shell_input = shell_history[i + 1].clone();
                            } else {
                                hist_idx = None;
                                shell_input.clear();
                            }
                        }
                    }
                    c if !c.is_control() && shell_input.chars().count() < 110 => {
                        shell_input.push(c);
                    }
                    _ => {}
                },
            }
        }

        if dirty {
            let st = UiRenderState {
                view,
                home_selected,
                home_quick_hover,
                sub_selected,
                back_hover,
                mouse_pos: (mx, my),
                snaps: &snaps,
                sel_snap,
                diag_log: &diag_log,
                shell_log: &shell_log,
                shell_input: &shell_input,
                blink_on,
                confirm: confirm.as_ref(),
            };
            render_recovery_ui(&mut fb, &st);
            dirty = false;
        } else {
            arch::enable_interrupts_and_halt();
        }
    }
}
