//! # Artan UI Drawing & Host Traits (`artan-ui/src/painter.rs`)
//!
//! Backend-agnostic 2D rendering surface implemented by:
//! - **Ring 0:** `kernel/src/ui/bridge.rs` (`KernelPainter` over `Compositor` with live backdrop blur)
//! - **Ring 3:** `sdk/libartan-ui/src/canvas.rs` (`Canvas` over SHM) & `ArtanWindow`

use crate::color::{Color, Rect};

/// Backend-agnostic 2D drawing surface consumed by every Artan UI component.
pub trait UiPainter {
    fn width(&self) -> i32;
    fn height(&self) -> i32;

    fn fill_rect(&mut self, rect: Rect, color: Color);
    fn fill_rounded_rect(&mut self, rect: Rect, radius: i32, color: Color);
    fn stroke_rounded_rect(&mut self, rect: Rect, radius: i32, color: Color);
    fn fill_circle(&mut self, cx: i32, cy: i32, radius: i32, color: Color);
    fn stroke_circle(&mut self, cx: i32, cy: i32, radius: i32, color: Color);

    fn draw_text(&mut self, x: i32, y: i32, text: &str, color: Color, max_w: i32);
    fn draw_text_px(
        &mut self,
        x: i32,
        y: i32,
        text: &str,
        color: Color,
        _px_height: i32,
        max_w: i32,
    ) {
        self.draw_text(x, y, text, color, max_w);
    }
    fn draw_text_scaled(
        &mut self,
        x: i32,
        y: i32,
        text: &str,
        color: Color,
        _scale: i32,
        max_w: i32,
    ) {
        self.draw_text(x, y, text, color, max_w);
    }
    fn draw_text_centered(&mut self, rect: Rect, text: &str, color: Color, scale: i32);
    fn draw_text_right(&mut self, rect: Rect, text: &str, color: Color, scale: i32, pad_right: i32);

    fn blit_argb32_scaled_clipped(
        &mut self,
        dst: Rect,
        clip: Rect,
        src_w: i32,
        src_h: i32,
        pixels: &[u32],
        has_alpha: bool,
    );

    /// Draws a frosted-glass popup/card surface.
    /// Ring 0 `KernelPainter` applies real backdrop blur (`Compositor::draw_glass_surface`);
    /// Ring 3 `Canvas` renders matching translucent tinted glass with a subtle border.
    fn draw_glass_rect(
        &mut self,
        rect: Rect,
        radius: i32,
        tint: Color,
        border: Color,
        opacity: u8,
        is_light: bool,
    ) {
        let _ = is_light;
        let fill = tint.scale_alpha(opacity);
        if fill.a() > 0 {
            self.fill_rounded_rect(rect, radius, fill);
        }
        let rim = border.scale_alpha(opacity);
        if rim.a() > 0 {
            self.stroke_rounded_rect(rect, radius, rim);
        }
    }

    /// Draws a soft ambient drop shadow behind floating popups, dialogs, toasts, and flyouts.
    fn draw_soft_shadow(&mut self, rect: Rect, radius: i32, spread: i32, alpha: u8) {
        if alpha == 0 || spread <= 0 {
            return;
        }
        let sh_a = (alpha / 3).min(95);
        self.fill_rounded_rect(
            Rect::new(rect.x + 2, rect.y + 4, rect.w, rect.h),
            radius + 1,
            Color::rgba(0, 0, 0, sh_a),
        );
    }

    /// Optional clip rectangle (supported by Ring 0 `Compositor` for smooth slide/unfold menus).
    fn set_clip(&mut self, _clip: Option<Rect>) {}

    /// Optional named Artan vector pack icon draw hook (`/System/ui/Icons/<name>.png`).
    /// Returns `true` if the external icon asset was found and rendered.
    fn draw_named_icon(
        &mut self,
        _name: &str,
        _x: i32,
        _y: i32,
        _size: i32,
        _tint: Option<Color>,
        _alpha: u8,
    ) -> bool {
        false
    }
}

/// Optional per-window cursor hint hook passed to widgets requesting dynamic cursors (`IBEAM`, `HAND`).
pub trait UiCursorHost {
    fn set_cursor(&mut self, cursor_kind: u32);
}

/// Zero-sized no-op [`UiCursorHost`] for contexts managing cursors externally.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoopCursorHost;

impl UiCursorHost for NoopCursorHost {
    #[inline]
    fn set_cursor(&mut self, _cursor_kind: u32) {}
}
