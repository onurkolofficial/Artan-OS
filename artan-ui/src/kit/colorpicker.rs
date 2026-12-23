//! # Artan UI Pure-Integer Color Picker Component (`artan-ui/src/kit/colorpicker.rs`)
//!
//! Zero-float interactive HSV color picker with:
//! - 2D Saturation/Value color field,
//! - Horizontal Hue spectrum bar,
//! - 10 curated Artan OS accent swatches,
//! - Live `#RRGGBB` hex preview & RGB readout.

use alloc::format;

use crate::color::{Color, Rect, Theme};
use crate::painter::UiPainter;
use crate::state::{PointerEvent, WidgetId};

/// Curated Artan OS accent palette swatches (`0x00RRGGBB`).
pub const ARTAN_ACCENT_SWATCHES: [u32; 10] = [
    0x38BDF8, // Artan Sky Cyan (default)
    0x3B82F6, // Ocean Blue
    0x6366F1, // Indigo
    0x8B5CF6, // Violet
    0xEC4899, // Rose
    0xEF4444, // Crimson
    0xF97316, // Tangerine
    0xF59E0B, // Amber
    0x22C55E, // Emerald
    0x14B8A6, // Teal
];

/// Converts pure-integer HSV (`h: 0..360`, `s: 0..=255`, `v: 0..=255`) to `0x00RRGGBB`.
pub fn hsv_to_rgb24(h: u16, s: u8, v: u8) -> u32 {
    let h = h % 360;
    let s = s as u32;
    let v = v as u32;
    let region = h / 60;
    let rem = ((h % 60) as u32 * 255) / 60;
    let p = (v * (255 - s)) / 255;
    let q = (v * (255 - (s * rem) / 255)) / 255;
    let t = (v * (255 - (s * (255 - rem)) / 255)) / 255;
    let (r, g, b) = match region {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    ((r & 0xFF) << 16) | ((g & 0xFF) << 8) | (b & 0xFF)
}

/// Converts `0x00RRGGBB` to pure-integer HSV (`h: 0..360`, `s: 0..=255`, `v: 0..=255`).
pub fn rgb24_to_hsv(rgb: u32) -> (u16, u8, u8) {
    let r = ((rgb >> 16) & 0xFF) as i32;
    let g = ((rgb >> 8) & 0xFF) as i32;
    let b = (rgb & 0xFF) as i32;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let v = max as u8;
    let s = if max == 0 { 0 } else { ((d * 255) / max) as u8 };
    let h = if d == 0 {
        0
    } else if max == r {
        ((60 * (g - b)) / d).rem_euclid(360)
    } else if max == g {
        (60 * (b - r)) / d + 120
    } else {
        (60 * (r - g)) / d + 240
    };
    (h as u16, s, v)
}

/// Interactive Artan UI Color Picker state.
#[derive(Debug, Clone, Copy)]
pub struct ColorPicker {
    pub hue: u16,
    pub sat: u8,
    pub val: u8,
    drag_mode: u8, // 0=none, 1=sv field, 2=hue bar
}

impl ColorPicker {
    pub fn from_rgb24(rgb: u32) -> Self {
        let (h, s, v) = rgb24_to_hsv(rgb);
        Self {
            hue: h,
            sat: s,
            val: v,
            drag_mode: 0,
        }
    }

    pub fn set_rgb24(&mut self, rgb: u32) {
        let (h, s, v) = rgb24_to_hsv(rgb);
        self.hue = h;
        self.sat = s;
        self.val = v;
    }

    #[inline]
    pub fn rgb24(&self) -> u32 {
        hsv_to_rgb24(self.hue, self.sat, self.val)
    }

    #[inline]
    pub fn color(&self) -> Color {
        Color::from_rgb24(self.rgb24())
    }

    fn layout(bounds: Rect) -> (Rect, Rect, Rect, [Rect; 10]) {
        let pad = 10;
        let inner_w = (bounds.w - pad * 2).max(160);
        let preview_r = Rect::new(bounds.x + pad, bounds.y + pad, 64, 34);
        let sv_h = (bounds.h - 134).clamp(72, 180);
        let sv_r = Rect::new(bounds.x + pad, preview_r.bottom() + 10, inner_w, sv_h);
        let hue_r = Rect::new(bounds.x + pad, sv_r.bottom() + 10, inner_w, 20);

        let sw_y = hue_r.bottom() + 12;
        let gap = 6;
        let sw_w = ((inner_w - gap * 9) / 10).max(16);
        let mut swatches = [Rect::default(); 10];
        for i in 0..10 {
            swatches[i] = Rect::new(bounds.x + pad + (i as i32) * (sw_w + gap), sw_y, sw_w, 28);
        }
        (preview_r, sv_r, hue_r, swatches)
    }

    fn update_sv(&mut self, sv_r: Rect, mx: i32, my: i32) {
        let sx = (mx - sv_r.x).clamp(0, sv_r.w.max(1));
        let sy = (my - sv_r.y).clamp(0, sv_r.h.max(1));
        self.sat = ((sx * 255) / sv_r.w.max(1)) as u8;
        self.val = (255 - (sy * 255) / sv_r.h.max(1)) as u8;
    }

    fn update_hue(&mut self, hue_r: Rect, mx: i32) {
        let hx = (mx - hue_r.x).clamp(0, hue_r.w.max(1));
        self.hue = (((hx * 359) / hue_r.w.max(1)) % 360) as u16;
    }

    /// Processes pointer input; returns `Some(new_rgb24)` when the selected color changes.
    pub fn interact(&mut self, bounds: Rect, _id: WidgetId, ev: PointerEvent) -> Option<u32> {
        let (_, sv_r, hue_r, swatches) = Self::layout(bounds);
        let (mx, my) = ev.coords();
        let before = self.rgb24();

        match ev {
            PointerEvent::Down { button: 1, .. } => {
                if sv_r.contains(mx, my) {
                    self.drag_mode = 1;
                    self.update_sv(sv_r, mx, my);
                } else if hue_r.contains(mx, my) {
                    self.drag_mode = 2;
                    self.update_hue(hue_r, mx);
                } else {
                    for (i, sr) in swatches.iter().enumerate() {
                        if sr.contains(mx, my) {
                            self.set_rgb24(ARTAN_ACCENT_SWATCHES[i]);
                            return Some(self.rgb24());
                        }
                    }
                }
            }
            PointerEvent::Move { .. } => {
                if self.drag_mode == 1 {
                    self.update_sv(sv_r, mx, my);
                } else if self.drag_mode == 2 {
                    self.update_hue(hue_r, mx);
                }
            }
            PointerEvent::Up { .. } => {
                self.drag_mode = 0;
            }
            _ => {}
        }

        let after = self.rgb24();
        if after != before {
            Some(after)
        } else {
            None
        }
    }

    pub fn draw<P: UiPainter>(&self, painter: &mut P, theme: &Theme, bounds: Rect) {
        let (preview_r, sv_r, hue_r, swatches) = Self::layout(bounds);
        let rgb = self.rgb24();
        let col = Color::from_rgb24(rgb);

        // Live swatch preview + #RRGGBB hex + RGB integers
        painter.fill_rounded_rect(preview_r, 10, col);
        painter.stroke_rounded_rect(preview_r, 10, Color::rgba(255, 255, 255, 96));
        let hex = format!("#{:06X}", rgb);
        let rgb_txt = format!("R {}  G {}  B {}", col.r(), col.g(), col.b());
        painter.draw_text(preview_r.right() + 12, preview_r.y + 1, &hex, theme.text_primary, 160);
        painter.draw_text_px(preview_r.right() + 12, preview_r.y + 19, &rgb_txt, theme.text_muted, 13, 180);

        // 2D Saturation / Value plane rendered in crisp 4px tiles (fast across Ring 0 & Ring 3 SHM)
        let step = 4;
        let mut y = 0;
        while y < sv_r.h {
            let bh = step.min(sv_r.h - y);
            let v = (255 - (y * 255) / sv_r.h.max(1)).clamp(0, 255) as u8;
            let mut x = 0;
            while x < sv_r.w {
                let bw = step.min(sv_r.w - x);
                let s = ((x * 255) / sv_r.w.max(1)).clamp(0, 255) as u8;
                painter.fill_rect(
                    Rect::new(sv_r.x + x, sv_r.y + y, bw, bh),
                    Color::from_rgb24(hsv_to_rgb24(self.hue, s, v)),
                );
                x += step;
            }
            y += step;
        }
        painter.stroke_rounded_rect(sv_r, 4, Color::rgba(255, 255, 255, 68));
        let kx = sv_r.x + ((self.sat as i32 * sv_r.w) / 255).clamp(0, sv_r.w);
        let ky = sv_r.y + (((255 - self.val as i32) * sv_r.h) / 255).clamp(0, sv_r.h);
        painter.stroke_circle(kx, ky, 7, Color::rgb(0, 0, 0));
        painter.stroke_circle(kx, ky, 6, Color::rgb(255, 255, 255));

        // Hue spectrum bar
        let mut hx = 0;
        while hx < hue_r.w {
            let bw = 3.min(hue_r.w - hx);
            let h = (((hx * 359) / hue_r.w.max(1)) % 360) as u16;
            painter.fill_rect(
                Rect::new(hue_r.x + hx, hue_r.y, bw, hue_r.h),
                Color::from_rgb24(hsv_to_rgb24(h, 255, 255)),
            );
            hx += 3;
        }
        painter.stroke_rounded_rect(hue_r, 4, Color::rgba(255, 255, 255, 68));
        let hkx = hue_r.x + ((self.hue as i32 * hue_r.w) / 359).clamp(2, hue_r.w - 2);
        painter.fill_rounded_rect(Rect::new(hkx - 3, hue_r.y - 2, 6, hue_r.h + 4), 3, Color::rgb(255, 255, 255));
        painter.stroke_rounded_rect(Rect::new(hkx - 3, hue_r.y - 2, 6, hue_r.h + 4), 3, Color::rgba(0, 0, 0, 180));

        // Curated swatches
        for (i, sr) in swatches.iter().enumerate() {
            let sw = ARTAN_ACCENT_SWATCHES[i];
            painter.fill_rounded_rect(*sr, 8, Color::from_rgb24(sw));
            if sw == rgb {
                painter.stroke_rounded_rect(sr.inset(-2, -2), 9, Color::rgb(255, 255, 255));
            }
        }
    }
}
