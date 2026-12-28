//! # Artan UI Double-Buffered Compositor (`kernel/src/ui/compositor.rs`)
//!
//! Renders the entire graphical desktop into a fast RAM backbuffer (`Vec<u32>`)
//! before blitting scanlines to the hardware GOP linear framebuffer, eliminating
//! screen tearing and flicker during window dragging and live updates.
//!
//! Integrates with [`crate::ui::effects`] (Phase 7A) to provide:
//! - Luminous procedural Artan UI backdrop AND dynamic decoded image wallpapers.
//! - Zero-allocation-per-frame frosted-glass backdrop blur (`blur_scratch`).
//! - Rounded glass panels, soft multi-ring drop shadows, vertical gradients,
//!   and per-pixel RGBA8888 image blitting.

use alloc::vec;
use alloc::vec::Vec;
use core::ptr;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use artan_shared::{FramebufferInfo, PixelFormat};

use crate::drivers::timer;
use crate::font::{self, glyph_16_for, GLYPH_HEIGHT_16, GLYPH_WIDTH};
use crate::framebuffer::RgbColor;
use crate::ui::effects::{self, GlassStyle};
use crate::image::{ImageBuffer, ImageFormat};
use crate::ui::theme::{Rect, ThemeMode};

/// Maximum number of merged dirty rectangles tracked per frame before promoting to full-screen diff.
const MAX_DIRTY_RECTS: usize = 16;

/// Global toggle for Phase 16D dirty-rect partial blitting (`perf dirty on|off`).
static DIRTY_RECT_ENABLED: AtomicBool = AtomicBool::new(true);
static STAT_FPS: AtomicU32 = AtomicU32::new(0);
static STAT_TOTAL_FRAMES: AtomicU64 = AtomicU64::new(0);
static STAT_DIRTY_FRAMES: AtomicU64 = AtomicU64::new(0);
static STAT_CURSOR_FRAMES: AtomicU64 = AtomicU64::new(0);
static STAT_LAST_PIXELS: AtomicU32 = AtomicU32::new(0);
static STAT_LAST_RECTS: AtomicU32 = AtomicU32::new(0);

/// Live Phase 16D compositor telemetry snapshot (inspected via `perf`).
#[derive(Debug, Clone, Copy)]
pub struct CompositorStats {
    pub dirty_rect_enabled: bool,
    pub fps: u32,
    pub total_frames: u64,
    pub dirty_frames: u64,
    pub cursor_frames: u64,
    pub last_pixels_blitted: u32,
    pub last_dirty_rects: u32,
}

/// Returns the latest compositor performance telemetry snapshot.
pub fn stats() -> CompositorStats {
    CompositorStats {
        dirty_rect_enabled: DIRTY_RECT_ENABLED.load(Ordering::Relaxed),
        fps: STAT_FPS.load(Ordering::Relaxed),
        total_frames: STAT_TOTAL_FRAMES.load(Ordering::Relaxed),
        dirty_frames: STAT_DIRTY_FRAMES.load(Ordering::Relaxed),
        cursor_frames: STAT_CURSOR_FRAMES.load(Ordering::Relaxed),
        last_pixels_blitted: STAT_LAST_PIXELS.load(Ordering::Relaxed),
        last_dirty_rects: STAT_LAST_RECTS.load(Ordering::Relaxed),
    }
}

/// Enables or disables Phase 16D dirty-rectangle partial blitting at runtime.
pub fn set_dirty_rect_enabled(enabled: bool) {
    DIRTY_RECT_ENABLED.store(enabled, Ordering::Relaxed);
}

/// Zero-allocation dirty-rectangle accumulator with automatic overlap/proximity coalescing.
#[derive(Clone, Copy)]
pub struct DirtyRegion {
    rects: [Rect; MAX_DIRTY_RECTS],
    count: usize,
    full_screen: bool,
}

impl DirtyRegion {
    pub const fn new() -> Self {
        Self {
            rects: [Rect::new(0, 0, 0, 0); MAX_DIRTY_RECTS],
            count: 0,
            full_screen: false,
        }
    }

    #[inline]
    pub fn clear(&mut self) {
        self.count = 0;
        self.full_screen = false;
    }

    #[inline]
    pub const fn is_empty(&self) -> bool {
        !self.full_screen && self.count == 0
    }

    #[inline]
    pub const fn is_full(&self) -> bool {
        self.full_screen
    }

    #[inline]
    pub fn mark_full(&mut self) {
        self.full_screen = true;
        self.count = 0;
    }

    /// Adds `rect` clipped to `[0..screen_w, 0..screen_h]`, coalescing nearby/overlapping spans.
    pub fn add(&mut self, rect: Rect, screen_w: i32, screen_h: i32) {
        if self.full_screen || rect.w <= 0 || rect.h <= 0 {
            return;
        }
        let x0 = rect.x.clamp(0, screen_w);
        let y0 = rect.y.clamp(0, screen_h);
        let x1 = rect.right().clamp(0, screen_w);
        let y1 = rect.bottom().clamp(0, screen_h);
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let mut cur = Rect::new(x0, y0, x1 - x0, y1 - y0);

        // Coalesce with any existing rectangle that overlaps or sits within a 16 px margin.
        let mut i = 0;
        while i < self.count {
            let r = self.rects[i];
            let near = cur.x <= r.right() + 16
                && cur.right() + 16 >= r.x
                && cur.y <= r.bottom() + 16
                && cur.bottom() + 16 >= r.y;
            if near {
                let nx0 = cur.x.min(r.x);
                let ny0 = cur.y.min(r.y);
                let nx1 = cur.right().max(r.right());
                let ny1 = cur.bottom().max(r.bottom());
                cur = Rect::new(nx0, ny0, nx1 - nx0, ny1 - ny0);
                self.count -= 1;
                self.rects[i] = self.rects[self.count];
                // Re-scan from start because the merged box may now overlap earlier entries.
                i = 0;
            } else {
                i += 1;
            }
        }

        if self.count < MAX_DIRTY_RECTS {
            self.rects[self.count] = cur;
            self.count += 1;
        } else {
            self.mark_full();
        }
    }

    #[inline]
    pub fn slice(&self) -> &[Rect] {
        &self.rects[..self.count]
    }
}

/// Horizontal character cell advance in pixels for `8x16` UI/Terminal text.
pub const UI_CHAR_W: i32 = 9;

/// Vertical line advance in pixels for `8x16` UI/Terminal text.
#[allow(dead_code)]
pub const UI_LINE_H: i32 = 18;

/// Maximum cursor sprite bounding box (`16x18`) used by the fast `O(1)` cursor restorer.
const CURSOR_W: usize = 16;
const CURSOR_H: usize = 18;

/// Visual pointer shape rendered by the compositor (switches automatically on resize edges, text inputs, links, and background activity).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorShape {
    Arrow,
    IBeam,
    Hand,
    ResizeHorizontal,
    ResizeVertical,
    ResizeDiagNWSE,
    ResizeDiagNESW,
    /// Arrow pointer with a smooth anti-aliased spinning accent ring (app launching / background work).
    AppStarting,
    /// Standalone centered spinning accent ring (blocking wait).
    Wait,
}

impl CursorShape {
    /// `(hotspot_x, hotspot_y)` offset subtracted from `(mouse.x, mouse.y)` when drawing cursors.
    #[inline]
    pub const fn hotspot(&self) -> (i32, i32) {
        match self {
            Self::Arrow | Self::AppStarting => (0, 0),
            Self::IBeam => (4, 8),
            Self::Hand => (5, 1),
            Self::Wait => (11, 11),
            Self::ResizeHorizontal
            | Self::ResizeVertical
            | Self::ResizeDiagNWSE
            | Self::ResizeDiagNESW => (7, 7),
        }
    }

    /// Screen bounding box dimensions `(width, height)` covered by this cursor sprite.
    #[inline]
    pub const fn bounds_size(&self) -> (i32, i32) {
        match self {
            Self::AppStarting => (28, 28),
            Self::Wait => (24, 24),
            _ => (CURSOR_W as i32, CURSOR_H as i32),
        }
    }

    /// Returns `true` for animated spinner cursors that repaint periodically even while stationary.
    #[inline]
    pub const fn is_animated(&self) -> bool {
        matches!(self, Self::AppStarting | Self::Wait)
    }
}

/// Fast pure-integer octant `atan2` returning `0..=255` clockwise from 12 o'clock (zero floats).
#[inline]
fn atan2_256(dx: i32, dy: i32) -> i32 {
    if dx == 0 && dy == 0 {
        return 0;
    }
    let ax = dx.abs();
    let ay = dy.abs();
    let (min_v, max_v) = if ax < ay { (ax, ay) } else { (ay, ax) };
    let t = (min_v * 32) / max_v.max(1);
    let oct = (t + (t * (32 - t)) / 115).min(32);
    if dx >= 0 && dy < 0 {
        if ax <= ay { oct } else { 64 - oct }
    } else if dx >= 0 && dy >= 0 {
        if ax >= ay { 64 + oct } else { 128 - oct }
    } else if dx < 0 && dy >= 0 {
        if ax <= ay { 128 + oct } else { 192 - oct }
    } else if ax >= ay {
        192 + oct
    } else {
        (256 - oct) & 255
    }
}

/// Integer square root (`floor(sqrt(n))`) for Q4 sub-pixel SDF cursor rings.
#[inline]
fn isqrt_u64(n: u64) -> u64 {
    if n < 2 {
        return n;
    }
    let mut x = 1u64 << ((64 - n.leading_zeros() + 1) / 2);
    loop {
        let next = (x + n / x) >> 1;
        if next >= x {
            return x;
        }
        x = next;
    }
}

#[rustfmt::skip]
static ARROW_CURSOR: [[u8; CURSOR_W]; CURSOR_H] = [
    [1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [1, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [1, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [1, 2, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [1, 2, 2, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [1, 2, 2, 2, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [1, 2, 2, 2, 2, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0],
    [1, 2, 2, 2, 2, 2, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0],
    [1, 2, 2, 2, 2, 2, 2, 2, 2, 1, 0, 0, 0, 0, 0, 0],
    [1, 2, 2, 2, 2, 2, 2, 2, 2, 2, 1, 0, 0, 0, 0, 0],
    [1, 2, 2, 2, 2, 2, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0],
    [1, 2, 2, 2, 1, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0],
    [1, 2, 2, 1, 0, 1, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0],
    [1, 2, 1, 0, 0, 1, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0],
    [1, 1, 0, 0, 0, 0, 1, 2, 2, 1, 0, 0, 0, 0, 0, 0],
    [1, 0, 0, 0, 0, 0, 1, 2, 2, 1, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 1, 1, 0, 0, 0, 0, 0, 0, 0],
];

#[rustfmt::skip]
static RESIZE_H_CURSOR: [[u8; CURSOR_W]; CURSOR_H] = [
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0],
    [0, 0, 0, 1, 1, 0, 0, 0, 0, 0, 1, 1, 0, 0, 0, 0],
    [0, 0, 1, 2, 1, 0, 0, 0, 0, 0, 1, 2, 1, 0, 0, 0],
    [0, 1, 2, 2, 1, 1, 1, 1, 1, 1, 1, 2, 2, 1, 0, 0],
    [1, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 1, 0],
    [0, 1, 2, 2, 1, 1, 1, 1, 1, 1, 1, 2, 2, 1, 0, 0],
    [0, 0, 1, 2, 1, 0, 0, 0, 0, 0, 1, 2, 1, 0, 0, 0],
    [0, 0, 0, 1, 1, 0, 0, 0, 0, 0, 1, 1, 0, 0, 0, 0],
    [0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
];

#[rustfmt::skip]
static RESIZE_V_CURSOR: [[u8; CURSOR_W]; CURSOR_H] = [
    [0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 1, 2, 1, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 1, 2, 2, 2, 1, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 1, 2, 2, 2, 2, 2, 1, 0, 0, 0, 0, 0],
    [0, 0, 0, 1, 1, 1, 1, 2, 1, 1, 1, 1, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 1, 2, 1, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 1, 2, 1, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 1, 2, 1, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 1, 2, 1, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 1, 2, 1, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 1, 1, 1, 1, 2, 1, 1, 1, 1, 0, 0, 0, 0],
    [0, 0, 0, 0, 1, 2, 2, 2, 2, 2, 1, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 1, 2, 2, 2, 1, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 1, 2, 1, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
];

#[rustfmt::skip]
static RESIZE_NWSE_CURSOR: [[u8; CURSOR_W]; CURSOR_H] = [
    [0, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 1, 2, 2, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 1, 2, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 1, 2, 2, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 1, 2, 1, 1, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 1, 1, 0, 0, 1, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 1, 2, 2, 1, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 1, 2, 2, 1, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 1, 2, 2, 1, 0, 1, 1, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 2, 2, 1, 2, 1, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 2, 2, 2, 1, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 2, 2, 2, 1, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 2, 2, 2, 2, 1, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
];

#[rustfmt::skip]
static RESIZE_NESW_CURSOR: [[u8; CURSOR_W]; CURSOR_H] = [
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 2, 2, 2, 2, 1, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 2, 2, 2, 1, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 2, 2, 2, 2, 1, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 1, 2, 2, 1, 1, 2, 1, 0],
    [0, 0, 0, 0, 0, 0, 0, 1, 2, 2, 1, 0, 0, 1, 1, 0],
    [0, 0, 0, 0, 0, 0, 1, 2, 2, 1, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 1, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0],
    [0, 1, 1, 0, 1, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 1, 2, 1, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 1, 2, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 1, 2, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 1, 2, 2, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
];

#[rustfmt::skip]
static IBEAM_CURSOR: [[u8; CURSOR_W]; CURSOR_H] = [
    [0, 1, 1, 1, 0, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 1, 2, 2, 1, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 1, 1, 1, 2, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 1, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 1, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 1, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 1, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 1, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 1, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 1, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 1, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 1, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 1, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 1, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 1, 1, 1, 2, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 1, 2, 2, 1, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 1, 1, 1, 0, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
];

#[rustfmt::skip]
static HAND_CURSOR: [[u8; CURSOR_W]; CURSOR_H] = [
    [0, 0, 0, 0, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 1, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 1, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 1, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 1, 2, 2, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 1, 2, 2, 1, 2, 2, 1, 1, 0, 0, 0, 0, 0],
    [0, 1, 1, 1, 2, 2, 1, 2, 2, 1, 2, 1, 1, 0, 0, 0],
    [1, 2, 2, 1, 2, 2, 2, 2, 2, 1, 2, 1, 2, 1, 0, 0],
    [1, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 1, 0, 0],
    [0, 1, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 1, 0, 0],
    [0, 1, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 1, 0, 0],
    [0, 0, 1, 2, 2, 2, 2, 2, 2, 2, 2, 2, 1, 0, 0, 0],
    [0, 0, 1, 2, 2, 2, 2, 2, 2, 2, 2, 2, 1, 0, 0, 0],
    [0, 0, 0, 1, 2, 2, 2, 2, 2, 2, 2, 1, 0, 0, 0, 0],
    [0, 0, 0, 1, 2, 2, 2, 2, 2, 2, 2, 1, 0, 0, 0, 0],
    [0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
];

/// Double-buffered surface managing offscreen composition, glass effects, dirty-rect tracking, and GOP presentation.
pub struct Compositor {
    info: FramebufferInfo,
    width: i32,
    height: i32,
    wallpaper: Vec<u32>,
    custom_wallpaper_active: bool,
    scene_cache: Vec<u32>,
    backbuffer: Vec<u32>,
    vram_shadow: Vec<u32>,
    blur_scratch: Vec<u32>,
    scale_row_buf: Vec<u32>,
    clip: Option<Rect>,
    dirty: DirtyRegion,
    fps_window_start: u64,
    fps_window_frames: u32,
}

impl Compositor {
    /// Allocates the RAM backbuffer, scene/VRAM diff caches, and pre-renders the Artan UI wallpaper.
    pub fn new(info: FramebufferInfo, initial_theme: ThemeMode) -> Self {
        let (lw, lh) = crate::drivers::display::logical_dimensions(info.width, info.height);
        let width = lw as i32;
        let height = lh as i32;
        let total_pixels = (width as usize) * (height as usize);

        let mut comp = Self {
            info,
            width,
            height,
            wallpaper: vec![0u32; total_pixels],
            custom_wallpaper_active: false,
            scene_cache: vec![0u32; total_pixels],
            backbuffer: vec![0u32; total_pixels],
            vram_shadow: vec![u32::MAX; total_pixels],
            blur_scratch: Vec::with_capacity((width as usize) * 64),
            scale_row_buf: vec![0u32; info.width.max(1) as usize],
            clip: None,
            dirty: DirtyRegion::new(),
            fps_window_start: timer::ticks(),
            fps_window_frames: 0,
        };
        comp.reset_procedural_wallpaper(initial_theme);
        comp
    }

    /// Dynamically reallocates all offscreen surfaces for a live Phase 16D hardware resolution or DPI scale change.
    pub fn resize(&mut self, info: FramebufferInfo, theme: ThemeMode) {
        // Release previous buffers first so peak heap stays well within limits at 1920x1080.
        self.wallpaper = Vec::new();
        self.scene_cache = Vec::new();
        self.backbuffer = Vec::new();
        self.vram_shadow = Vec::new();
        self.blur_scratch = Vec::new();
        self.scale_row_buf = Vec::new();

        let (lw, lh) = crate::drivers::display::logical_dimensions(info.width, info.height);
        let width = lw as i32;
        let height = lh as i32;
        let total_pixels = (width as usize) * (height as usize);

        self.info = info;
        self.width = width;
        self.height = height;
        self.wallpaper = vec![0u32; total_pixels];
        self.custom_wallpaper_active = false;
        self.scene_cache = vec![0u32; total_pixels];
        self.backbuffer = vec![0u32; total_pixels];
        self.vram_shadow = vec![u32::MAX; total_pixels];
        self.blur_scratch = Vec::with_capacity((width as usize) * 64);
        self.scale_row_buf = vec![0u32; info.width.max(1) as usize];
        self.clip = None;
        self.dirty.mark_full();
        self.reset_procedural_wallpaper(theme);
    }

    /// Returns `true` if a decoded VFS image wallpaper is currently active instead of procedural Artan UI.
    #[inline]
    pub const fn has_custom_wallpaper(&self) -> bool {
        self.custom_wallpaper_active
    }

    /// Generates the procedural Artan UI backdrop (`Dark` = Slate-Aurora, `Light` = Daylight Sky-Crystal).
    pub fn reset_procedural_wallpaper(&mut self, mode: ThemeMode) {
        self.custom_wallpaper_active = false;
        let width = self.width;
        let height = self.height;
        let fmt = self.info.pixel_format;

        let c1x = width / 4;
        let c1y = height / 3;
        let c2x = (width * 3) / 4;
        let c2y = (height * 2) / 3;
        let rad_sq = ((height.max(360) as i64) * (height.max(360) as i64)) / 3;

        for y in 0..height {
            let t = (y * 255) / height.max(1);
            let (base_r, base_g, base_b) = match mode {
                ThemeMode::Dark => (9 + (t * 9) / 255, 15 + (t * 18) / 255, 28 + (t * 34) / 255),
                ThemeMode::Light => (
                    178 + (t * 42) / 255,
                    204 + (t * 34) / 255,
                    236 + (t * 16) / 255,
                ),
            };

            for x in 0..width {
                let d1 = ((x - c1x) as i64) * ((x - c1x) as i64)
                    + ((y - c1y) as i64) * ((y - c1y) as i64);
                let d2 = ((x - c2x) as i64) * ((x - c2x) as i64)
                    + ((y - c2y) as i64) * ((y - c2y) as i64);

                let g1 = if d1 < rad_sq {
                    (((rad_sq - d1) * 42) / rad_sq) as i32
                } else {
                    0
                };
                let g2 = if d2 < rad_sq {
                    (((rad_sq - d2) * 38) / rad_sq) as i32
                } else {
                    0
                };

                let (mut r, mut g, mut b) = match mode {
                    ThemeMode::Dark => (
                        (base_r + (g2 * 2) / 3).min(255) as u8,
                        (base_g + g1 + g2 / 4).min(255) as u8,
                        (base_b + (g1 * 3) / 2 + g2).min(255) as u8,
                    ),
                    ThemeMode::Light => (
                        (base_r + g1 / 2 + g2 / 3).min(255) as u8,
                        (base_g + g1 / 2 + g2 / 4).min(255) as u8,
                        (base_b + g1 / 3 + g2 / 2).min(255) as u8,
                    ),
                };

                if (x % 48 == 0) || (y % 48 == 0) {
                    match mode {
                        ThemeMode::Dark => {
                            r = r.saturating_add(7);
                            g = g.saturating_add(12);
                            b = b.saturating_add(20);
                        }
                        ThemeMode::Light => {
                            r = r.saturating_sub(8);
                            g = g.saturating_sub(6);
                            b = b.saturating_sub(3);
                        }
                    }
                }

                self.wallpaper[(y as usize) * (width as usize) + (x as usize)] =
                    RgbColor::new(r, g, b).encode(fmt);
            }
        }
    }

    /// Replaces the cached desktop wallpaper with a cover-scaled decoded `ImageBuffer`.
    pub fn set_wallpaper_image(&mut self, img: &ImageBuffer) {
        self.custom_wallpaper_active = true;
        let fmt = self.info.pixel_format;
        if img.width == self.width as u32 && img.height == self.height as u32 {
            for (dst, &argb) in self.wallpaper.iter_mut().zip(img.pixels.iter()) {
                let r = ((argb >> 16) & 0xFF) as u8;
                let g = ((argb >> 8) & 0xFF) as u8;
                let b = (argb & 0xFF) as u8;
                *dst = RgbColor::new(r, g, b).encode(fmt);
            }
        } else {
            let fitted = img.scale_cover(self.width as u32, self.height as u32);
            for (dst, &argb) in self.wallpaper.iter_mut().zip(fitted.pixels.iter()) {
                let r = ((argb >> 16) & 0xFF) as u8;
                let g = ((argb >> 8) & 0xFF) as u8;
                let b = (argb & 0xFF) as u8;
                *dst = RgbColor::new(r, g, b).encode(fmt);
            }
        }
    }

    #[inline]
    pub fn width(&self) -> i32 {
        self.width
    }

    #[inline]
    pub fn height(&self) -> i32 {
        self.height
    }

    /// Sets or clears an active scissor clip rectangle for scrollable UI viewports.
    #[inline]
    pub fn set_clip(&mut self, rect: Option<Rect>) {
        self.clip = rect;
    }

    #[inline]
    fn effective_clip(&self) -> (i32, i32, i32, i32) {
        match self.clip {
            Some(r) => (
                r.x.clamp(0, self.width),
                r.y.clamp(0, self.height),
                r.right().clamp(0, self.width),
                r.bottom().clamp(0, self.height),
            ),
            None => (0, 0, self.width, self.height),
        }
    }

    /// Resets the backbuffer to the cached desktop wallpaper in a single fast slice copy.
    pub fn restore_wallpaper(&mut self) {
        self.backbuffer.copy_from_slice(&self.wallpaper);
    }

    /// Restores only `rect` from the cached wallpaper into `backbuffer` (used for Phase 16D partial repaints).
    pub fn restore_wallpaper_rect(&mut self, rect: Rect) {
        let x0 = rect.x.clamp(0, self.width) as usize;
        let y0 = rect.y.clamp(0, self.height) as usize;
        let x1 = rect.right().clamp(0, self.width) as usize;
        let y1 = rect.bottom().clamp(0, self.height) as usize;
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let stride = self.width as usize;
        for py in y0..y1 {
            let off = py * stride;
            self.backbuffer[off + x0..off + x1].copy_from_slice(&self.wallpaper[off + x0..off + x1]);
        }
    }

    /// Returns the exact screen bounding rectangle of cursor sprite `shape` placed at `(cx, cy)`.
    #[inline]
    pub fn cursor_bounds(cx: i32, cy: i32, shape: CursorShape) -> Rect {
        let (hx, hy) = shape.hotspot();
        let (bw, bh) = shape.bounds_size();
        Rect::new(cx - hx, cy - hy, bw, bh)
    }

    /// Marks `rect` dirty for the next [`Self::present_dirty`] blit.
    #[inline]
    #[allow(dead_code)]
    pub fn mark_dirty(&mut self, rect: Rect) {
        self.dirty.add(rect, self.width, self.height);
    }

    /// Marks the entire screen dirty for the next [`Self::present_dirty`] blit.
    #[inline]
    #[allow(dead_code)]
    pub fn mark_full_dirty(&mut self) {
        self.dirty.mark_full();
    }

    /// Renders a complete frosted-glass panel `(x, y, w, h)` (backdrop blur + translucent tint + specular border).
    /// When system Power Saver mode is active, backdrop blur and translucency are bypassed cleanly for solid opaque rendering.
    pub fn draw_glass_surface(&mut self, x: i32, y: i32, w: i32, h: i32, style: GlassStyle) {
        let stride = self.width as usize;
        let fmt = self.info.pixel_format;
        let power_saver = effects::is_power_saver_active();
        let eff_alpha = if power_saver && style.tint_alpha > 0 {
            255
        } else {
            style.tint_alpha
        };
        let eff_blur = if power_saver { 0 } else { style.blur_radius };
        let eff_highlight = if power_saver { 0 } else { style.highlight_alpha };

        if eff_blur > 0 && eff_alpha < 255 && style.blur_passes > 0 {
            effects::blur_rounded_rect(
                &mut self.backbuffer,
                stride,
                self.width,
                self.height,
                fmt,
                &mut self.blur_scratch,
                x,
                y,
                w,
                h,
                style.corner_radius,
                eff_blur,
                style.blur_passes,
            );
        }

        effects::fill_rounded_rect_alpha(
            &mut self.backbuffer,
            stride,
            self.width,
            self.height,
            fmt,
            x,
            y,
            w,
            h,
            style.corner_radius,
            style.tint,
            eff_alpha,
        );

        effects::stroke_rounded_glass_border(
            &mut self.backbuffer,
            stride,
            self.width,
            self.height,
            fmt,
            x,
            y,
            w,
            h,
            style.corner_radius,
            style.border,
            style.border_alpha,
            eff_highlight,
        );
    }

    /// Draws a feathered multi-ring ambient drop shadow behind `(x, y, w, h)`.
    /// Automatically skipped when Power Saver mode is active.
    pub fn draw_soft_shadow(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        corner_radius: i32,
        spread: i32,
        max_alpha: u8,
    ) {
        if effects::is_power_saver_active() || spread <= 0 || max_alpha == 0 {
            return;
        }
        effects::draw_soft_shadow(
            &mut self.backbuffer,
            self.width as usize,
            self.width,
            self.height,
            self.info.pixel_format,
            x,
            y,
            w,
            h,
            corner_radius,
            spread,
            max_alpha,
        );
    }

    /// Fills a rounded rectangle `(x, y, w, h)` with alpha translucency.
    pub fn fill_rounded_rect_alpha(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        radius: i32,
        color: RgbColor,
        alpha: u8,
    ) {
        let clip = self.effective_clip();
        effects::fill_rounded_rect_alpha_clipped(
            &mut self.backbuffer,
            self.width as usize,
            clip,
            self.info.pixel_format,
            x,
            y,
            w,
            h,
            radius,
            color,
            alpha,
        );
    }

    /// Fills a top-rounded vertical gradient (used for Artan UI window title bars).
    #[allow(clippy::too_many_arguments)]
    pub fn fill_top_rounded_gradient(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        top_radius: i32,
        top_color: RgbColor,
        bottom_color: RgbColor,
        alpha: u8,
    ) {
        effects::fill_top_rounded_gradient(
            &mut self.backbuffer,
            self.width as usize,
            self.width,
            self.height,
            self.info.pixel_format,
            x,
            y,
            w,
            h,
            top_radius,
            top_color,
            bottom_color,
            alpha,
        );
    }

    /// Blits a decoded RGBA `ImageBuffer` onto the backbuffer with per-pixel alpha blending.
    pub fn blit_image(&mut self, img: &ImageBuffer, x: i32, y: i32, opacity: u8) {
        let clip = self.effective_clip();
        effects::blit_image_alpha_clipped(
            &mut self.backbuffer,
            self.width as usize,
            clip,
            self.info.pixel_format,
            img,
            x,
            y,
            opacity,
        );
    }

    /// Blits a decoded RGBA `ImageBuffer` multiplicatively tinted by `tint` (for theme-aware vector icons).
    pub fn blit_image_tinted(
        &mut self,
        img: &ImageBuffer,
        x: i32,
        y: i32,
        tint: RgbColor,
        opacity: u8,
    ) {
        let clip = self.effective_clip();
        effects::blit_image_tinted_clipped(
            &mut self.backbuffer,
            self.width as usize,
            clip,
            self.info.pixel_format,
            img,
            x,
            y,
            tint,
            opacity,
        );
    }

    /// Captures and aspect-preserving box-downsamples `region` from the current offscreen backbuffer
    /// into a crisp RGBA `ImageBuffer` thumbnail (used for live dockbar hover previews).
    pub fn capture_thumbnail(&self, region: Rect, max_w: u32, max_h: u32) -> Option<ImageBuffer> {
        let x0 = region.x.clamp(0, self.width);
        let y0 = region.y.clamp(0, self.height);
        let x1 = region.right().clamp(0, self.width);
        let y1 = region.bottom().clamp(0, self.height);
        let sw = (x1 - x0) as u32;
        let sh = (y1 - y0) as u32;
        if sw < 16 || sh < 16 || max_w == 0 || max_h == 0 {
            return None;
        }

        // Compute aspect-preserving target dimensions fitting inside `(max_w, max_h)`.
        let (dw, dh) = if sw <= max_w && sh <= max_h {
            (sw, sh)
        } else if (sw as u64) * (max_h as u64) >= (sh as u64) * (max_w as u64) {
            let h = (((sh as u64) * (max_w as u64)) / (sw as u64)).max(1) as u32;
            (max_w, h.min(max_h))
        } else {
            let w = (((sw as u64) * (max_h as u64)) / (sh as u64)).max(1) as u32;
            (w.min(max_w), max_h)
        };

        let mut pixels = vec![0u32; (dw as usize) * (dh as usize)];
        let stride = self.width as usize;
        let is_bgr = matches!(self.info.pixel_format, PixelFormat::Bgr);

        for dy in 0..dh {
            let sy_a = y0 as u32 + ((dy as u64 * sh as u64) / dh as u64) as u32;
            let sy_b = (y0 as u32 + (((dy + 1) as u64 * sh as u64) / dh as u64) as u32)
                .max(sy_a + 1)
                .min(y1 as u32);
            let sy_mid = (sy_a + sy_b - 1) >> 1;

            let row_a = (sy_a as usize) * stride;
            let row_m = (sy_mid as usize) * stride;
            let dst_row = (dy as usize) * (dw as usize);

            for dx in 0..dw {
                let sx_a = x0 as u32 + ((dx as u64 * sw as u64) / dw as u64) as u32;
                let sx_b = (x0 as u32 + (((dx + 1) as u64 * sw as u64) / dw as u64) as u32)
                    .max(sx_a + 1)
                    .min(x1 as u32);
                let sx_mid = (sx_a + sx_b - 1) >> 1;

                // Crisp 2x2 sub-box filter per destination pixel (preserves thin text & borders cleanly)
                let p0 = self.backbuffer[row_a + sx_a as usize];
                let p1 = self.backbuffer[row_a + sx_mid as usize];
                let p2 = self.backbuffer[row_m + sx_a as usize];
                let p3 = self.backbuffer[row_m + sx_mid as usize];

                let c0 = ((p0 >> 16) & 0xFF)
                    + ((p1 >> 16) & 0xFF)
                    + ((p2 >> 16) & 0xFF)
                    + ((p3 >> 16) & 0xFF);
                let c1 = ((p0 >> 8) & 0xFF)
                    + ((p1 >> 8) & 0xFF)
                    + ((p2 >> 8) & 0xFF)
                    + ((p3 >> 8) & 0xFF);
                let c2 = (p0 & 0xFF) + (p1 & 0xFF) + (p2 & 0xFF) + (p3 & 0xFF);

                let (r, g, b) = if is_bgr {
                    ((c0 + 2) >> 2, (c1 + 2) >> 2, (c2 + 2) >> 2)
                } else {
                    ((c2 + 2) >> 2, (c1 + 2) >> 2, (c0 + 2) >> 2)
                };
                pixels[dst_row + dx as usize] = 0xFF00_0000 | (r << 16) | (g << 8) | b;
            }
        }

        Some(ImageBuffer {
            width: dw,
            height: dh,
            orig_width: sw,
            orig_height: sh,
            format: ImageFormat::Png,
            has_alpha: false,
            pixels,
        })
    }

    /// Fills a clipped solid rectangle `(x, y, w, h)` in the backbuffer.
    pub fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, color: RgbColor) {
        if w <= 0 || h <= 0 {
            return;
        }
        let (cx0, cy0, cx1, cy1) = self.effective_clip();
        let x0 = x.max(cx0);
        let y0 = y.max(cy0);
        let x1 = (x + w).min(cx1);
        let y1 = (y + h).min(cy1);
        if x0 >= x1 || y0 >= y1 {
            return;
        }

        let encoded = color.encode(self.info.pixel_format);
        let stride = self.width as usize;
        let row_len = (x1 - x0) as usize;

        for py in y0..y1 {
            let start = (py as usize) * stride + (x0 as usize);
            self.backbuffer[start..start + row_len].fill(encoded);
        }
    }

    /// Blends a translucent axis-aligned rectangle `(x, y, w, h)` with `alpha` (`0..=255`).
    pub fn fill_rect_alpha(&mut self, x: i32, y: i32, w: i32, h: i32, color: RgbColor, alpha: u8) {
        self.fill_rounded_rect_alpha(x, y, w, h, 0, color, alpha);
    }

    /// Blends a smooth vertical alpha gradient of `color` from `alpha_top` down to `alpha_bottom`.
    #[allow(clippy::too_many_arguments)]
    pub fn fill_vertical_gradient_alpha(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        color: RgbColor,
        alpha_top: u8,
        alpha_bottom: u8,
    ) {
        if w <= 0 || h <= 0 {
            return;
        }
        let x0 = x.max(0);
        let x1 = (x + w).min(self.width);
        let y0 = y.max(0);
        let y1 = (y + h).min(self.height);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let sr = ((color.0 >> 16) & 0xFF) as u32;
        let sg = ((color.0 >> 8) & 0xFF) as u32;
        let sb = (color.0 & 0xFF) as u32;
        let is_bgr = matches!(self.info.pixel_format, PixelFormat::Bgr | PixelFormat::Unknown);
        let stride = self.width as usize;
        let span = (h - 1).max(1);
        let at = alpha_top as i32;
        let ab = alpha_bottom as i32;

        for py in y0..y1 {
            let a = (at + ((ab - at) * (py - y)) / span).clamp(0, 255) as u32;
            if a == 0 {
                continue;
            }
            let inv = 255 - a;
            let row = (py as usize) * stride;
            for px in x0..x1 {
                let idx = row + (px as usize);
                let bg = self.backbuffer[idx];
                let (br, bg_g, bb) = if is_bgr {
                    ((bg >> 16) & 0xFF, (bg >> 8) & 0xFF, bg & 0xFF)
                } else {
                    (bg & 0xFF, (bg >> 8) & 0xFF, (bg >> 16) & 0xFF)
                };
                let nr = (sr * a + br * inv + 127) / 255;
                let ng = (sg * a + bg_g * inv + 127) / 255;
                let nb = (sb * a + bb * inv + 127) / 255;
                self.backbuffer[idx] = if is_bgr {
                    (nr << 16) | (ng << 8) | nb
                } else {
                    (nb << 16) | (ng << 8) | nr
                };
            }
        }
    }

    /// Draws a 1-pixel outline rectangle around `(x, y, w, h)`.
    pub fn stroke_rect(&mut self, x: i32, y: i32, w: i32, h: i32, color: RgbColor) {
        if w <= 0 || h <= 0 {
            return;
        }
        self.fill_rect(x, y, w, 1, color);
        self.fill_rect(x, y + h - 1, w, 1, color);
        self.fill_rect(x, y, 1, h, color);
        self.fill_rect(x + w - 1, y, 1, h, color);
    }

    /// Draws a smooth 1-pixel translucent rounded outline matching `fill_rounded_rect_alpha`.
    #[allow(clippy::too_many_arguments)]
    pub fn stroke_rounded_rect_alpha(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        radius: i32,
        color: RgbColor,
        alpha: u8,
    ) {
        let clip = self.effective_clip();
        effects::stroke_rounded_glass_border_clipped(
            &mut self.backbuffer,
            self.width as usize,
            self.width,
            self.height,
            self.info.pixel_format,
            x,
            y,
            w,
            h,
            radius,
            color,
            alpha,
            0,
            clip,
        );
    }

    /// Draws a subtle Artan rounded focus ring (`1px` accent hairline + delicate outer whisper).
    #[allow(dead_code)]
    pub fn draw_focus_glow_border(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        radius: i32,
        color: RgbColor,
    ) {
        self.stroke_rounded_rect_alpha(x - 1, y - 1, w + 2, h + 2, radius + 1, color, 34);
        self.stroke_rounded_rect_alpha(x, y, w, h, radius, color, 155);
    }

    /// Draws a single native `8x16` UTF-8 glyph (including Turkish diacritics) with transparent background.
    pub fn draw_glyph_8x16(&mut self, x: i32, y: i32, ch: char, fg: RgbColor) {
        let (cx0, cy0, cx1, cy1) = self.effective_clip();
        if x + (GLYPH_WIDTH as i32) <= cx0
            || x >= cx1
            || y + (GLYPH_HEIGHT_16 as i32) <= cy0
            || y >= cy1
        {
            return;
        }

        let glyph = glyph_16_for(ch);
        let encoded = fg.encode(self.info.pixel_format);
        let stride = self.width as usize;

        for (row, &bits) in glyph.iter().enumerate() {
            if bits == 0 {
                continue;
            }
            let py = y + (row as i32);
            if py < cy0 || py >= cy1 {
                continue;
            }
            let row_base = (py as usize) * stride;
            for col in 0..GLYPH_WIDTH {
                if ((bits >> (7 - col)) & 1) != 0 {
                    let px = x + (col as i32);
                    if px >= cx0 && px < cx1 {
                        self.backbuffer[row_base + (px as usize)] = encoded;
                    }
                }
            }
        }
    }

    /// Draws an integer-scaled `8x16` glyph (`scale >= 1`, e.g. `2` = `16x32` display title text).
    pub fn draw_glyph_scaled(&mut self, x: i32, y: i32, ch: char, fg: RgbColor, scale: i32) {
        let s = scale.clamp(1, 4);
        if s == 1 {
            self.draw_glyph_8x16(x, y, ch, fg);
            return;
        }
        let (cx0, cy0, cx1, cy1) = self.effective_clip();
        let glyph = glyph_16_for(ch);
        let encoded = fg.encode(self.info.pixel_format);
        let stride = self.width as usize;

        for (row, &bits) in glyph.iter().enumerate() {
            if bits == 0 {
                continue;
            }
            for sy in 0..s {
                let py = y + (row as i32) * s + sy;
                if py < cy0 || py >= cy1 {
                    continue;
                }
                let row_base = (py as usize) * stride;
                for col in 0..GLYPH_WIDTH {
                    if ((bits >> (7 - col)) & 1) != 0 {
                        let px0 = x + (col as i32) * s;
                        for sx in 0..s {
                            let px = px0 + sx;
                            if px >= cx0 && px < cx1 {
                                self.backbuffer[row_base + (px as usize)] = encoded;
                            }
                        }
                    }
                }
            }
        }
    }

    /// Blends an anti-aliased `RasterGlyph` alpha bitmap onto `backbuffer` at `(x, y)` in `fg`.
    fn blit_ttf_glyph(
        &mut self,
        x: i32,
        y: i32,
        g: &crate::ttf::RasterGlyph,
        fg: RgbColor,
        clip_right: i32,
    ) {
        if g.width <= 0 || g.height <= 0 || g.alpha.is_empty() {
            return;
        }
        let (cx0, cy0, cx1, cy1) = self.effective_clip();
        let fg_r = ((fg.0 >> 16) & 0xFF) as u32;
        let fg_g = ((fg.0 >> 8) & 0xFF) as u32;
        let fg_b = (fg.0 & 0xFF) as u32;
        let is_bgr = matches!(self.info.pixel_format, PixelFormat::Bgr);
        let stride = self.width as usize;
        let gx0 = x + g.x_off;
        let gy0 = y + g.y_off;
        let max_x = cx1.min(clip_right);

        for ry in 0..g.height {
            let py = gy0 + ry;
            if py < cy0 || py >= cy1 {
                continue;
            }
            let row_base = (py as usize) * stride;
            let src_row = (ry as usize) * (g.width as usize);
            for rx in 0..g.width {
                let a = g.alpha[src_row + (rx as usize)] as u32;
                if a == 0 {
                    continue;
                }
                let px = gx0 + rx;
                if px < cx0 || px >= max_x {
                    continue;
                }
                let dst_idx = row_base + (px as usize);
                if a >= 252 {
                    self.backbuffer[dst_idx] = if is_bgr {
                        (fg_r << 16) | (fg_g << 8) | fg_b
                    } else {
                        (fg_b << 16) | (fg_g << 8) | fg_r
                    };
                } else {
                    let bg = self.backbuffer[dst_idx];
                    let (bg_r, bg_g, bg_b) = if is_bgr {
                        ((bg >> 16) & 0xFF, (bg >> 8) & 0xFF, bg & 0xFF)
                    } else {
                        (bg & 0xFF, (bg >> 8) & 0xFF, (bg >> 16) & 0xFF)
                    };
                    let inv = 255 - a;
                    let nr = (fg_r * a + bg_r * inv + 127) / 255;
                    let ng = (fg_g * a + bg_g * inv + 127) / 255;
                    let nb = (fg_b * a + bg_b * inv + 127) / 255;
                    self.backbuffer[dst_idx] = if is_bgr {
                        (nr << 16) | (ng << 8) | nb
                    } else {
                        (nb << 16) | (ng << 8) | nr
                    };
                }
            }
        }
    }

    /// Draws a single-line scaled UTF-8 string (native TrueType raster when `.ttf` active).
    pub fn draw_text_scaled(
        &mut self,
        mut x: i32,
        y: i32,
        text: &str,
        fg: RgbColor,
        scale: i32,
        max_width: i32,
    ) {
        let s = scale.clamp(1, 4);
        let limit_x = x + max_width;
        if font::is_ttf_active() {
            let px_h = (16 * s).clamp(16, 48);
            for ch in text.chars() {
                let adv = font::with_ttf_glyph(ch, px_h, |g| {
                    if x + g.advance <= limit_x || x < limit_x {
                        self.blit_ttf_glyph(x, y, g, fg, limit_x);
                    }
                    g.advance
                })
                .unwrap_or(UI_CHAR_W * s);
                x += adv;
                if x >= limit_x {
                    break;
                }
            }
            return;
        }
        let adv = UI_CHAR_W * s;
        for ch in text.chars() {
            if x + adv > limit_x {
                break;
            }
            if ch != ' ' {
                self.draw_glyph_scaled(x, y, ch, fg, s);
            }
            x += adv;
        }
    }

    /// Measures exact pixel width of a UTF-8 string using the active font (TrueType or built-in).
    #[inline]
    pub fn measure_text_px(text: &str) -> i32 {
        font::measure_text_px(text)
    }

    /// Measures exact pixel width of a scaled UTF-8 string using the active font.
    #[inline]
    #[allow(dead_code)]
    pub fn measure_text_scaled_px(text: &str, scale: i32) -> i32 {
        let s = scale.clamp(1, 4);
        font::measure_text_at_px(text, (16 * s).clamp(16, 48))
    }

    /// Measures exact pixel width of a UTF-8 string rendered at an explicit TrueType `px_height`.
    #[inline]
    pub fn measure_text_at_px(text: &str, px_height: i32) -> i32 {
        font::measure_text_at_px(text, px_height.clamp(12, 64))
    }

    /// Draws a single-line UTF-8 string at an explicit pixel height (`px_height`, anti-aliased TrueType when active).
    pub fn draw_text_at_px(
        &mut self,
        mut x: i32,
        y: i32,
        text: &str,
        fg: RgbColor,
        px_height: i32,
        max_width: i32,
    ) {
        if max_width <= 0 {
            return;
        }
        let ph = px_height.clamp(12, 64);
        let limit_x = x + max_width;
        if font::is_ttf_active() {
            for ch in text.chars() {
                let adv = font::with_ttf_glyph(ch, ph, |g| {
                    if x < limit_x {
                        self.blit_ttf_glyph(x, y, g, fg, limit_x);
                    }
                    g.advance
                })
                .unwrap_or(UI_CHAR_W * (ph / 16).max(1));
                x += adv;
                if x >= limit_x {
                    break;
                }
            }
            return;
        }
        let scale = (ph / 16).clamp(1, 4);
        self.draw_text_scaled(x, y, text, fg, scale, max_width);
    }

    /// Draws a single-line UI text string clipped horizontally to `max_width` pixels.
    pub fn draw_text_clipped(&mut self, mut x: i32, y: i32, text: &str, fg: RgbColor, max_width: i32) {
        if max_width <= 0 {
            return;
        }
        let limit_x = x + max_width;
        if font::is_ttf_active() {
            for ch in text.chars() {
                let adv = font::with_ttf_glyph(ch, 16, |g| {
                    self.blit_ttf_glyph(x, y, g, fg, limit_x);
                    g.advance
                })
                .unwrap_or(UI_CHAR_W);
                x += adv;
                if x >= limit_x {
                    break;
                }
            }
            return;
        }
        for ch in text.chars() {
            if x + UI_CHAR_W > limit_x {
                break;
            }
            if ch != ' ' {
                self.draw_glyph_8x16(x, y, ch, fg);
            }
            x += UI_CHAR_W;
        }
    }

    /// Blends a single ARGB pixel onto `self.backbuffer` at `(px, py)` with alpha `a` (`0..=255`).
    #[inline]
    fn blend_cursor_px(&mut self, px: i32, py: i32, r: u32, g: u32, b: u32, a: u32) {
        if a == 0 || px < 0 || py < 0 || px >= self.width || py >= self.height {
            return;
        }
        let idx = (py as usize) * (self.width as usize) + (px as usize);
        let is_bgr = matches!(self.info.pixel_format, PixelFormat::Bgr | PixelFormat::Unknown);
        if a >= 254 {
            self.backbuffer[idx] = if is_bgr {
                (r << 16) | (g << 8) | b
            } else {
                (b << 16) | (g << 8) | r
            };
            return;
        }
        let bg = self.backbuffer[idx];
        let (br, bgc, bb) = if is_bgr {
            ((bg >> 16) & 0xFF, (bg >> 8) & 0xFF, bg & 0xFF)
        } else {
            (bg & 0xFF, (bg >> 8) & 0xFF, (bg >> 16) & 0xFF)
        };
        let inv = 255 - a;
        let nr = (r * a + br * inv + 127) / 255;
        let ng = (g * a + bgc * inv + 127) / 255;
        let nb = (b * a + bb * inv + 127) / 255;
        self.backbuffer[idx] = if is_bgr {
            (nr << 16) | (ng << 8) | nb
        } else {
            (nb << 16) | (ng << 8) | nr
        };
    }

    /// Renders a crisp, Q4 sub-pixel anti-aliased spinning accent ring centered at `(cx, cy)`.
    fn draw_cursor_spinner(&mut self, cx: i32, cy: i32, outer_q4: i32, inner_q4: i32, head_phase: i32) {
        let pad = (outer_q4 >> 4) + 3;
        let halo_out = outer_q4 + 18;
        let halo_in = (inner_q4 - 16).max(0);

        for dy in -pad..=pad {
            let py = cy + dy;
            if py < 0 || py >= self.height {
                continue;
            }
            let dy_q4 = dy << 4;
            let dy2 = (dy_q4 as i64) * (dy_q4 as i64);
            for dx in -pad..=pad {
                let px = cx + dx;
                if px < 0 || px >= self.width {
                    continue;
                }
                let dx_q4 = dx << 4;
                let dist = isqrt_u64(((dx_q4 as i64) * (dx_q4 as i64) + dy2) as u64) as i32;
                if dist > halo_out + 16 {
                    continue;
                }

                // 1. Subtle dark contrast halo so the bright spinner stays readable on Light & Dark backgrounds.
                let halo_cov = if dist <= halo_out && dist >= halo_in {
                    let edge_out = ((halo_out + 12 - dist) * 255 / 16).clamp(0, 255);
                    let edge_in = ((dist - (halo_in - 12)) * 255 / 16).clamp(0, 255);
                    edge_out.min(edge_in)
                } else {
                    0
                };
                if halo_cov > 0 {
                    let ha = ((halo_cov as u32) * 145) / 255;
                    self.blend_cursor_px(px, py, 10, 14, 24, ha);
                }

                // 2. Anti-aliased ring body (`inner_q4..outer_q4`) with 1px smooth edges.
                let aa_out = ((outer_q4 + 8 - dist) * 255 / 16).clamp(0, 255);
                let aa_in = ((dist - (inner_q4 - 8)) * 255 / 16).clamp(0, 255);
                let ring_cov = aa_out.min(aa_in);
                if ring_cov <= 0 {
                    continue;
                }

                // Faint full track
                let track_a = ((ring_cov as u32) * 76) / 255;
                self.blend_cursor_px(px, py, 226, 236, 248, track_a);

                // 3. Sweeping luminous Artan Sky-Cyan comet arc (~265 deg)
                let ang = atan2_256(dx_q4, dy_q4);
                let rel = (ang - head_phase) & 255;
                if rel >= 68 {
                    // `rel` runs 68..255 (tail -> glowing leading tip)
                    let t = ((rel - 68) * 255) / 187;
                    let arc_a = ((ring_cov as u32) * (t as u32)) / 255;
                    // Smooth gradient from `#38BDF8` sky-cyan tail to bright `#E8F9FF` tip
                    let tip = if t > 180 { ((t - 180) * 255) / 75 } else { 0 } as u32;
                    let r = 56 + ((232 - 56) * tip) / 255;
                    let g = 189 + ((249 - 189) * tip) / 255;
                    let b = 248 + ((255 - 248) * tip) / 255;
                    self.blend_cursor_px(px, py, r, g, b, arc_a);
                }
            }
        }
    }

    /// Draws an outlined mouse cursor sprite (`shape`) centered around its hotspot at `(cx, cy)`.
    pub fn draw_cursor(&mut self, cx: i32, cy: i32, shape: CursorShape) {
        if crate::drivers::mouse::is_pointer_locked() {
            return;
        }
        let outline = RgbColor::new(10, 14, 20).encode(self.info.pixel_format);
        let fill = RgbColor::new(245, 248, 255).encode(self.info.pixel_format);
        let stride = self.width as usize;
        let (hx, hy) = shape.hotspot();
        let ox = cx - hx;
        let oy = cy - hy;

        let phase = ((timer::ticks().wrapping_mul(5)) & 255) as i32;
        if shape == CursorShape::Wait {
            self.draw_cursor_spinner(ox + 11, oy + 11, 132, 80, phase);
            return;
        }

        let sprite = match shape {
            CursorShape::Arrow | CursorShape::AppStarting => &ARROW_CURSOR,
            CursorShape::IBeam => &IBEAM_CURSOR,
            CursorShape::Hand => &HAND_CURSOR,
            CursorShape::ResizeHorizontal => &RESIZE_H_CURSOR,
            CursorShape::ResizeVertical => &RESIZE_V_CURSOR,
            CursorShape::ResizeDiagNWSE => &RESIZE_NWSE_CURSOR,
            CursorShape::ResizeDiagNESW => &RESIZE_NESW_CURSOR,
            CursorShape::Wait => &ARROW_CURSOR,
        };

        for (ry, row) in sprite.iter().enumerate() {
            let py = oy + (ry as i32);
            if py < 0 || py >= self.height {
                continue;
            }
            let row_base = (py as usize) * stride;
            for (rx, &px_kind) in row.iter().enumerate() {
                if px_kind == 0 {
                    continue;
                }
                let px = ox + (rx as i32);
                if px >= 0 && px < self.width {
                    self.backbuffer[row_base + (px as usize)] =
                        if px_kind == 1 { outline } else { fill };
                }
            }
        }

        if shape == CursorShape::AppStarting {
            // Tucked cleanly beside the lower-right flank of the arrow so the pointer tip stays 100% crisp.
            self.draw_cursor_spinner(ox + 18, oy + 18, 98, 56, phase);
        }
    }

    /// Blits a Ring 3 SHM `0xAARRGGBB` pixel buffer into `(dst_x, dst_y, clip_w, clip_h)` with optional
    /// rounded-corner clipping (`corner_radius > 0` for Client-Side Decorated windows).
    #[allow(clippy::too_many_arguments)]
    pub fn blit_argb_buffer_rounded(
        &mut self,
        dst_x: i32,
        dst_y: i32,
        clip_w: i32,
        clip_h: i32,
        src_w: i32,
        src_h: i32,
        pixels: &[u32],
        corner_radius: i32,
    ) {
        if clip_w <= 0 || clip_h <= 0 || src_w <= 0 || src_h <= 0 {
            return;
        }
        let draw_w = clip_w.min(src_w);
        let draw_h = clip_h.min(src_h);
        let is_bgr = matches!(self.info.pixel_format, PixelFormat::Bgr | PixelFormat::Unknown);
        let dst_stride = self.width as usize;
        let src_stride = src_w as usize;
        let rad = corner_radius.max(0).min(draw_w / 2).min(draw_h / 2);

        for ry in 0..draw_h {
            let py = dst_y + ry;
            if py < 0 || py >= self.height {
                continue;
            }
            let src_row = (ry as usize) * src_stride;
            if src_row + (draw_w as usize) > pixels.len() {
                break;
            }
            let dst_row = (py as usize) * dst_stride;
            let in_corner_band = rad > 0 && (ry < rad || ry >= draw_h - rad);

            for rx in 0..draw_w {
                let px = dst_x + rx;
                if px < 0 || px >= self.width {
                    continue;
                }
                let argb = pixels[src_row + (rx as usize)];
                let mut a = (argb >> 24) & 0xFF;
                if a == 0 {
                    continue;
                }
                if in_corner_band && (rx < rad || rx >= draw_w - rad) {
                    let cov = effects::rounded_fill_coverage(rx, ry, draw_w, draw_h, rad);
                    if cov == 0 {
                        continue;
                    }
                    if cov < 255 {
                        a = (a * cov + 127) / 255;
                        if a == 0 {
                            continue;
                        }
                    }
                }
                let sr = (argb >> 16) & 0xFF;
                let sg = (argb >> 8) & 0xFF;
                let sb = argb & 0xFF;
                let dst_idx = dst_row + (px as usize);

                if a == 255 {
                    self.backbuffer[dst_idx] = if is_bgr {
                        (sr << 16) | (sg << 8) | sb
                    } else {
                        (sb << 16) | (sg << 8) | sr
                    };
                } else {
                    let bg = self.backbuffer[dst_idx];
                    let (br, bg_g, bb) = if is_bgr {
                        ((bg >> 16) & 0xFF, (bg >> 8) & 0xFF, bg & 0xFF)
                    } else {
                        (bg & 0xFF, (bg >> 8) & 0xFF, (bg >> 16) & 0xFF)
                    };
                    let inv = 255 - a;
                    let nr = (sr * a + br * inv + 127) / 255;
                    let ng = (sg * a + bg_g * inv + 127) / 255;
                    let nb = (sb * a + bb * inv + 127) / 255;
                    self.backbuffer[dst_idx] = if is_bgr {
                        (nr << 16) | (ng << 8) | nb
                    } else {
                        (nb << 16) | (ng << 8) | nr
                    };
                }
            }
        }
    }

    /// Blits a Ring 3 SHM `0xAARRGGBB` pixel buffer into the clipped client area `(dst_x, dst_y, clip_w, clip_h)`.
    #[allow(dead_code, clippy::too_many_arguments)]
    pub fn blit_argb_buffer(
        &mut self,
        dst_x: i32,
        dst_y: i32,
        clip_w: i32,
        clip_h: i32,
        src_w: i32,
        src_h: i32,
        pixels: &[u32],
    ) {
        self.blit_argb_buffer_rounded(dst_x, dst_y, clip_w, clip_h, src_w, src_h, pixels, 0);
    }

    /// Blits ONLY sub-rectangle `sub` from a screen-aligned Ring 3 `0xAARRGGBB` SHM buffer (`src_w × src_h`).
    /// Used by Stage B Hybrid Layer-Shell (`artan.shell`) so empty center-of-screen pixels cost zero cycles!
    pub fn blit_argb_subrect(&mut self, src_w: i32, src_h: i32, pixels: &[u32], sub: Rect) {
        if src_w <= 0 || src_h <= 0 || sub.w <= 0 || sub.h <= 0 {
            return;
        }
        let x0 = sub.x.clamp(0, self.width.min(src_w));
        let y0 = sub.y.clamp(0, self.height.min(src_h));
        let x1 = sub.right().clamp(0, self.width.min(src_w));
        let y1 = sub.bottom().clamp(0, self.height.min(src_h));
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let is_bgr = matches!(self.info.pixel_format, PixelFormat::Bgr | PixelFormat::Unknown);
        let dst_stride = self.width as usize;
        let src_stride = src_w as usize;
        for py in y0..y1 {
            let src_row = (py as usize) * src_stride;
            let dst_row = (py as usize) * dst_stride;
            if src_row + (x1 as usize) > pixels.len() {
                break;
            }
            for px in x0..x1 {
                let p = pixels[src_row + (px as usize)];
                let a = (p >> 24) & 0xFF;
                if a == 0 {
                    continue;
                }
                let sr = (p >> 16) & 0xFF;
                let sg = (p >> 8) & 0xFF;
                let sb = p & 0xFF;
                let dst_idx = dst_row + (px as usize);
                if a >= 254 {
                    self.backbuffer[dst_idx] = if is_bgr {
                        (sr << 16) | (sg << 8) | sb
                    } else {
                        (sb << 16) | (sg << 8) | sr
                    };
                } else {
                    let bg = self.backbuffer[dst_idx];
                    let (br, bgc, bb) = if is_bgr {
                        ((bg >> 16) & 0xFF, (bg >> 8) & 0xFF, bg & 0xFF)
                    } else {
                        (bg & 0xFF, (bg >> 8) & 0xFF, (bg >> 16) & 0xFF)
                    };
                    let inv = 255 - a;
                    let nr = (sr * a + br * inv + 127) / 255;
                    let ng = (sg * a + bgc * inv + 127) / 255;
                    let nb = (sb * a + bb * inv + 127) / 255;
                    self.backbuffer[dst_idx] = if is_bgr {
                        (nr << 16) | (ng << 8) | nb
                    } else {
                        (nb << 16) | (ng << 8) | nr
                    };
                }
            }
        }
    }

    /// Snapshots the composed cursor-free desktop into `scene_cache`, draws `shape` at `(cx, cy)`,
    /// and marks the full viewport dirty for fast 64-bit diff presentation.
    pub fn commit_scene_and_draw_cursor(&mut self, cx: i32, cy: i32, shape: CursorShape) {
        self.scene_cache.copy_from_slice(&self.backbuffer);
        self.draw_cursor(cx, cy, shape);
        self.dirty.mark_full();
    }

    /// Phase 16D partial scene commit: copies ONLY `dirty_rect` from `backbuffer` into `scene_cache`,
    /// restores any old cursor pixels outside `dirty_rect`, draws the active cursor, and queues
    /// strictly localized dirty rectangles (avoiding full-screen `3.6 MiB` copies & scans).
    pub fn commit_rect_and_draw_cursor(
        &mut self,
        dirty_rect: Rect,
        prev_x: i32,
        prev_y: i32,
        prev_shape: CursorShape,
        cx: i32,
        cy: i32,
        shape: CursorShape,
    ) {
        let stride = self.width as usize;

        // 1. Copy only the freshly rendered region into `scene_cache`.
        let x0 = dirty_rect.x.clamp(0, self.width) as usize;
        let y0 = dirty_rect.y.clamp(0, self.height) as usize;
        let x1 = dirty_rect.right().clamp(0, self.width) as usize;
        let y1 = dirty_rect.bottom().clamp(0, self.height) as usize;
        if x1 > x0 && y1 > y0 {
            for py in y0..y1 {
                let off = py * stride;
                self.scene_cache[off + x0..off + x1]
                    .copy_from_slice(&self.backbuffer[off + x0..off + x1]);
            }
        }

        // 2. Restore previous cursor pixels from the updated `scene_cache` (in case cursor moved).
        let old_rect = Self::cursor_bounds(prev_x, prev_y, prev_shape);
        let ox0 = old_rect.x.clamp(0, self.width) as usize;
        let oy0 = old_rect.y.clamp(0, self.height) as usize;
        let ox1 = old_rect.right().clamp(0, self.width) as usize;
        let oy1 = old_rect.bottom().clamp(0, self.height) as usize;
        if ox1 > ox0 && oy1 > oy0 {
            for py in oy0..oy1 {
                let off = py * stride;
                self.backbuffer[off + ox0..off + ox1]
                    .copy_from_slice(&self.scene_cache[off + ox0..off + ox1]);
            }
        }

        // 3. Draw cursor on top and queue only the minimal dirty rectangles.
        self.draw_cursor(cx, cy, shape);
        self.dirty.add(dirty_rect, self.width, self.height);
        self.dirty.add(old_rect, self.width, self.height);
        self.dirty
            .add(Self::cursor_bounds(cx, cy, shape), self.width, self.height);
    }

    /// Fast O(1) cursor update: restores `(prev_x, prev_y, prev_shape)` from `scene_cache`, draws
    /// `(new_x, new_y, new_shape)`, and queues ONLY the two tiny `16×18` cursor rectangles for VRAM blit.
    pub fn move_cursor_fast(
        &mut self,
        prev_x: i32,
        prev_y: i32,
        prev_shape: CursorShape,
        new_x: i32,
        new_y: i32,
        new_shape: CursorShape,
    ) {
        let stride = self.width as usize;
        let old_rect = Self::cursor_bounds(prev_x, prev_y, prev_shape);
        let new_rect = Self::cursor_bounds(new_x, new_y, new_shape);

        let x0 = old_rect.x.clamp(0, self.width) as usize;
        let y0 = old_rect.y.clamp(0, self.height) as usize;
        let x1 = old_rect.right().clamp(0, self.width) as usize;
        let y1 = old_rect.bottom().clamp(0, self.height) as usize;
        if x1 > x0 && y1 > y0 {
            for py in y0..y1 {
                let row_off = py * stride;
                self.backbuffer[row_off + x0..row_off + x1]
                    .copy_from_slice(&self.scene_cache[row_off + x0..row_off + x1]);
            }
        }
        self.draw_cursor(new_x, new_y, new_shape);
        self.dirty.add(old_rect, self.width, self.height);
        self.dirty.add(new_rect, self.width, self.height);
        STAT_CURSOR_FRAMES.fetch_add(1, Ordering::Relaxed);
    }

    /// Invalidates the VRAM shadow cache so the next present repaints every scanline
    /// (used after returning from the Ring 0 Kernel Recovery Environment).
    pub fn invalidate_shadow(&mut self) {
        self.vram_shadow.fill(u32::MAX);
        self.dirty.mark_full();
    }

    /// Scans a clipped horizontal band `[x_start..x_end)` on row `py` using fast 64-bit (`u64`)
    /// two-pixel-at-a-time comparisons and blits only the tight modified span to hardware GOP VRAM.
    #[inline]
    fn present_row_band(&mut self, py: usize, x_start: usize, x_end: usize) -> u32 {
        if x_end <= x_start {
            return 0;
        }
        let w = self.width as usize;
        let dst_stride = self.info.pixels_per_scanline as usize;
        let vram_ptr = self.info.base_address as *mut u32;
        let src_base = py * w;
        let src_row = &self.backbuffer[src_base..src_base + w];
        let shd_row = &mut self.vram_shadow[src_base..src_base + w];

        // Find first differing pixel using 64-bit (2 pixels/iter) word scans.
        let mut x = x_start;
        let mut first_diff: Option<usize> = None;
        while x + 2 <= x_end {
            let a = unsafe { (src_row.as_ptr().add(x) as *const u64).read_unaligned() };
            let b = unsafe { (shd_row.as_ptr().add(x) as *const u64).read_unaligned() };
            if a != b {
                first_diff = Some(if src_row[x] != shd_row[x] { x } else { x + 1 });
                break;
            }
            x += 2;
        }
        if first_diff.is_none() && x < x_end && src_row[x] != shd_row[x] {
            first_diff = Some(x);
        }

        let Some(x0) = first_diff else {
            return 0;
        };

        // Find last differing pixel scanning backwards with 64-bit pairs.
        let mut x1 = x0;
        let mut rx = x_end;
        while rx >= x0 + 2 {
            let pair_start = rx - 2;
            let a = unsafe { (src_row.as_ptr().add(pair_start) as *const u64).read_unaligned() };
            let b = unsafe { (shd_row.as_ptr().add(pair_start) as *const u64).read_unaligned() };
            if a != b {
                x1 = if src_row[pair_start + 1] != shd_row[pair_start + 1] {
                    pair_start + 1
                } else {
                    pair_start
                };
                break;
            }
            rx = pair_start;
        }
        if x1 == x0 && rx > x0 + 1 && src_row[rx - 1] != shd_row[rx - 1] {
            x1 = rx - 1;
        }

        let span_len = x1 - x0 + 1;
        shd_row[x0..=x1].copy_from_slice(&src_row[x0..=x1]);

        let dst_off = py * dst_stride + x0;
        if (dst_off + span_len) * 4 <= self.info.size_bytes {
            unsafe {
                ptr::copy_nonoverlapping(
                    src_row.as_ptr().add(x0),
                    vram_ptr.add(dst_off),
                    span_len,
                );
            }
        }
        span_len as u32
    }

    #[inline]
    fn is_scaled(&self) -> bool {
        self.width != self.info.width as i32 || self.height != self.info.height as i32
    }

    /// Scales dirty logical rectangle `lr` from `backbuffer` (`logical_w x logical_h`) into physical
    /// GOP VRAM (`phys_w x phys_h`) using crisp 2x integer replication (at 200%) or pure-integer
    /// fixed-point `Q8` bilinear interpolation (at 125%/150%/175%) with fast burst row copies.
    fn present_scaled_rect(&mut self, lr: Rect) -> u32 {
        let lw = self.width.max(1) as usize;
        let lh = self.height.max(1) as usize;
        let phys_w = self.info.width.max(1) as usize;
        let phys_h = self.info.height.max(1) as usize;
        let dst_stride = self.info.pixels_per_scanline as usize;
        let vram_ptr = self.info.base_address as *mut u32;

        // Expand by 1 logical pixel on each edge to keep bilinear taps seamless across dirty rects.
        let lx0 = (lr.x - 1).clamp(0, self.width) as usize;
        let ly0 = (lr.y - 1).clamp(0, self.height) as usize;
        let lx1 = (lr.right() + 1).clamp(0, self.width) as usize;
        let ly1 = (lr.bottom() + 1).clamp(0, self.height) as usize;
        if lx1 <= lx0 || ly1 <= ly0 {
            return 0;
        }

        let px0 = ((lx0 * phys_w) / lw).min(phys_w);
        let py0 = ((ly0 * phys_h) / lh).min(phys_h);
        let px1 = ((lx1 * phys_w + lw - 1) / lw).min(phys_w);
        let py1 = ((ly1 * phys_h + lh - 1) / lh).min(phys_h);
        if px1 <= px0 || py1 <= py0 {
            return 0;
        }

        let span = px1 - px0;
        if self.scale_row_buf.len() < span {
            self.scale_row_buf.resize(span, 0);
        }

        let exact_2x = phys_w == lw * 2 && phys_h == lh * 2;
        let sm1_x = lw.saturating_sub(1);
        let sm1_y = lh.saturating_sub(1);
        let dm1_x = phys_w.saturating_sub(1).max(1);
        let dm1_y = phys_h.saturating_sub(1).max(1);
        let mut written = 0u32;

        for py in py0..py1 {
            if exact_2x {
                let sy = (py >> 1).min(sm1_y);
                let row_off = sy * lw;
                for px in px0..px1 {
                    self.scale_row_buf[px - px0] = self.backbuffer[row_off + (px >> 1).min(sm1_x)];
                }
            } else {
                let fy = (py * sm1_y * 256) / dm1_y;
                let iy0 = (fy >> 8).min(sm1_y);
                let iy1 = (iy0 + 1).min(sm1_y);
                let wy = (fy & 0xFF) as u32;
                let iwy = 256 - wy;
                let row0 = iy0 * lw;
                let row1 = iy1 * lw;
                for px in px0..px1 {
                    let fx = (px * sm1_x * 256) / dm1_x;
                    let ix0 = (fx >> 8).min(sm1_x);
                    let ix1 = (ix0 + 1).min(sm1_x);
                    let wx = (fx & 0xFF) as u32;
                    let iwx = 256 - wx;

                    let w00 = iwx * iwy;
                    let w10 = wx * iwy;
                    let w01 = iwx * wy;
                    let w11 = wx * wy;

                    let p00 = self.backbuffer[row0 + ix0];
                    let p10 = self.backbuffer[row0 + ix1];
                    let p01 = self.backbuffer[row1 + ix0];
                    let p11 = self.backbuffer[row1 + ix1];

                    let c2 = (((p00 >> 16) & 0xFF) * w00
                        + ((p10 >> 16) & 0xFF) * w10
                        + ((p01 >> 16) & 0xFF) * w01
                        + ((p11 >> 16) & 0xFF) * w11
                        + 32768)
                        >> 16;
                    let c1 = (((p00 >> 8) & 0xFF) * w00
                        + ((p10 >> 8) & 0xFF) * w10
                        + ((p01 >> 8) & 0xFF) * w01
                        + ((p11 >> 8) & 0xFF) * w11
                        + 32768)
                        >> 16;
                    let c0 = ((p00 & 0xFF) * w00
                        + (p10 & 0xFF) * w10
                        + (p01 & 0xFF) * w01
                        + (p11 & 0xFF) * w11
                        + 32768)
                        >> 16;
                    self.scale_row_buf[px - px0] = (c2 << 16) | (c1 << 8) | c0;
                }
            }

            let dst_off = py * dst_stride + px0;
            if (dst_off + span) * 4 <= self.info.size_bytes {
                unsafe {
                    ptr::copy_nonoverlapping(
                        self.scale_row_buf.as_ptr(),
                        vram_ptr.add(dst_off),
                        span,
                    );
                }
                written = written.saturating_add(span as u32);
            }
        }
        written
    }

    /// Phase 16D Dirty-Rect partial blitter: inspects and blits ONLY queued dirty rectangles
    /// (falling back to full-screen 64-bit diff scan when `dirty.is_full()` or when disabled).
    pub fn present_dirty(&mut self) {
        if !self.info.is_available() {
            self.dirty.clear();
            return;
        }
        if self.dirty.is_empty() {
            return;
        }

        let dirty_mode = DIRTY_RECT_ENABLED.load(Ordering::Relaxed);
        let scaled = self.is_scaled();
        let mut pixels_written = 0u32;
        let rect_count: u32;

        if dirty_mode && !self.dirty.is_full() {
            // Copy active dirty rect slice onto stack so we can borrow `self` mutably per row.
            let mut local_rects = [Rect::new(0, 0, 0, 0); MAX_DIRTY_RECTS];
            let n = self.dirty.slice().len();
            local_rects[..n].copy_from_slice(self.dirty.slice());
            rect_count = n as u32;

            for r in &local_rects[..n] {
                if scaled {
                    pixels_written = pixels_written.saturating_add(self.present_scaled_rect(*r));
                } else {
                    let x0 = r.x.clamp(0, self.width) as usize;
                    let y0 = r.y.clamp(0, self.height) as usize;
                    let x1 = r.right().clamp(0, self.width) as usize;
                    let y1 = r.bottom().clamp(0, self.height) as usize;
                    for py in y0..y1 {
                        pixels_written =
                            pixels_written.saturating_add(self.present_row_band(py, x0, x1));
                    }
                }
            }
            STAT_DIRTY_FRAMES.fetch_add(1, Ordering::Relaxed);
        } else if scaled {
            rect_count = 1;
            let full = Rect::new(0, 0, self.width, self.height);
            pixels_written = self.present_scaled_rect(full);
        } else {
            let w = self.width as usize;
            let h = self.height as usize;
            rect_count = 1;
            for py in 0..h {
                pixels_written = pixels_written.saturating_add(self.present_row_band(py, 0, w));
            }
        }

        self.dirty.clear();

        // Update FPS and performance counters.
        STAT_TOTAL_FRAMES.fetch_add(1, Ordering::Relaxed);
        STAT_LAST_PIXELS.store(pixels_written, Ordering::Relaxed);
        STAT_LAST_RECTS.store(rect_count, Ordering::Relaxed);

        self.fps_window_frames = self.fps_window_frames.saturating_add(1);
        let now = timer::ticks();
        let elapsed = now.saturating_sub(self.fps_window_start);
        if elapsed >= 100 {
            let fps = ((self.fps_window_frames as u64) * 100 / elapsed) as u32;
            STAT_FPS.store(fps, Ordering::Relaxed);
            self.fps_window_frames = 0;
            self.fps_window_start = now;
        }
    }

    /// Backwards-compatible alias delegating to [`Self::present_dirty`] (full-screen if dirty queue empty).
    pub fn present_diff(&mut self) {
        if self.dirty.is_empty() {
            self.dirty.mark_full();
        }
        self.present_dirty();
    }

    /// Phase 17D: Fast non-blocking raw pixel snapshot of `scene_cache` (`full` or `region`)
    /// so PNG compression + VFS disk write can run off `PID 0` on a background kernel thread!
    pub fn snapshot_region_pixels(
        &self,
        region: Option<Rect>,
    ) -> Option<(Vec<u32>, usize, usize, PixelFormat)> {
        let r = match region {
            Some(req) => {
                let x0 = req.x.clamp(0, self.width);
                let y0 = req.y.clamp(0, self.height);
                let x1 = req.right().clamp(0, self.width);
                let y1 = req.bottom().clamp(0, self.height);
                if x1 <= x0 || y1 <= y0 {
                    return None;
                }
                Rect::new(x0, y0, x1 - x0, y1 - y0)
            }
            None => Rect::new(0, 0, self.width, self.height),
        };
        let rw = r.w as usize;
        let rh = r.h as usize;
        let stride = self.width as usize;
        let mut copy = Vec::with_capacity(rw * rh);
        for y in 0..rh {
            let off = (r.y as usize + y) * stride + (r.x as usize);
            copy.extend_from_slice(&self.scene_cache[off..off + rw]);
        }
        Some((copy, rw, rh, self.info.pixel_format))
    }

    /// Phase 17D: Encodes the clean cursor-free `scene_cache` (full screen or `region`) into a valid RGB24 PNG.
    #[allow(dead_code)]
    pub fn capture_png(&self, region: Option<Rect>) -> Option<Vec<u8>> {
        let r = match region {
            Some(req) => {
                let x0 = req.x.clamp(0, self.width);
                let y0 = req.y.clamp(0, self.height);
                let x1 = req.right().clamp(0, self.width);
                let y1 = req.bottom().clamp(0, self.height);
                if x1 <= x0 || y1 <= y0 {
                    return None;
                }
                Rect::new(x0, y0, x1 - x0, y1 - y0)
            }
            None => Rect::new(0, 0, self.width, self.height),
        };
        crate::image::png_encode::encode_framebuffer_png(
            &self.scene_cache,
            self.width as usize,
            self.info.pixel_format,
            r.x as usize,
            r.y as usize,
            r.w as usize,
            r.h as usize,
        )
    }

    /// Encodes the clean cursor-free `scene_cache` (full screen or `region`) into a compressed Baseline JPEG frame
    /// for the RIFF AVI MJPEG Screen Recorder. Returns `(jpeg_bytes, encoded_width, encoded_height)`.
    pub fn capture_jpeg(
        &self,
        region: Option<Rect>,
        max_w: usize,
        quality: u8,
    ) -> Option<(Vec<u8>, usize, usize)> {
        let r = match region {
            Some(req) => {
                let x0 = req.x.clamp(0, self.width);
                let y0 = req.y.clamp(0, self.height);
                let x1 = req.right().clamp(0, self.width);
                let y1 = req.bottom().clamp(0, self.height);
                if x1 - x0 < 8 || y1 - y0 < 8 {
                    return None;
                }
                Rect::new(x0, y0, x1 - x0, y1 - y0)
            }
            None => Rect::new(0, 0, self.width, self.height),
        };
        crate::image::jpeg_encode::encode_framebuffer_jpeg(
            &self.scene_cache,
            self.width as usize,
            self.info.pixel_format,
            r.x as usize,
            r.y as usize,
            r.w as usize,
            r.h as usize,
            max_w,
            quality,
        )
    }
}
