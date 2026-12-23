//! # Artan UI Kernel Bridge (`kernel/src/ui/bridge.rs`)
//!
//! Sole Ring 0 integration layer connecting the kernel `Compositor`, hardware timer,
//! keyboard, and system clipboard directly into the unified cross-ring [`artan_ui`]
//! framework. Replaces the former duplicated `kernel/src/ui/kit/` directory completely.

use alloc::string::String;
use artan_ui::animation::modulate_alpha;
use artan_ui::{Color, MouseInput, UiPainter, UiRuntime};

use crate::drivers::{keyboard, timer};
use crate::framebuffer::RgbColor;
use crate::ui::compositor::Compositor;
use crate::ui::effects::{self, GlassStyle};
use crate::ui::lifecycle::AppMouseEvent;
use crate::ui::theme::{ArtanTheme, Rect};

/// Copies a UTF-8 text slice into the unified Artan OS system clipboard (`Ring 0 + Ring 3`).
pub fn clipboard_copy(text: &str) {
    crate::ui::ipc::clipboard_set(text, artan_shared::clipboard_mime::TEXT_UTF8);
}

/// Returns a copy of the current Artan OS system clipboard text.
pub fn clipboard_paste() -> String {
    crate::ui::ipc::clipboard_get().0
}

fn kernel_measure_text(text: &str, scale: i32) -> i32 {
    Compositor::measure_text_px(text) * scale.max(1)
}

fn kernel_uptime_ms() -> u64 {
    timer::ticks().saturating_mul(10)
}

static KERNEL_UI_RUNTIME: UiRuntime = UiRuntime {
    measure_text: kernel_measure_text,
    clipboard_get: clipboard_paste,
    clipboard_set: clipboard_copy,
    uptime_ms: kernel_uptime_ms,
    shift_held: keyboard::is_shift_held,
};

/// Registers the Ring 0 kernel host runtime with the unified [`artan_ui`] crate.
pub fn init_runtime() {
    artan_ui::register_runtime(&KERNEL_UI_RUNTIME);
}

/// Converts a kernel [`Rect`] into an [`artan_ui::Rect`].
#[inline]
pub const fn to_ui_rect(r: Rect) -> artan_ui::Rect {
    artan_ui::Rect::new(r.x, r.y, r.w, r.h)
}

/// Converts an [`artan_ui::Rect`] back into a kernel [`Rect`].
#[inline]
pub const fn from_ui_rect(r: artan_ui::Rect) -> Rect {
    Rect::new(r.x, r.y, r.w, r.h)
}

/// Converts a kernel [`AppMouseEvent`] into a unified [`artan_ui::MouseInput`].
#[inline]
pub const fn to_mouse_input(ev: AppMouseEvent) -> MouseInput {
    MouseInput {
        x: ev.x,
        y: ev.y,
        left_held: ev.left_held,
        left_pressed: ev.left_pressed,
        left_released: ev.left_released,
        scroll_y: ev.scroll_y as i32,
    }
}

/// Converts an [`artan_ui::Color`] into a kernel [`RgbColor`] (dropping alpha).
#[inline]
pub const fn color_to_rgb(c: Color) -> RgbColor {
    RgbColor::new(c.r(), c.g(), c.b())
}

/// Integer RGB linear interpolation (`t = 0..=255`).
#[inline]
pub fn blend_rgb(a: RgbColor, b: RgbColor, t: u8) -> RgbColor {
    color_to_rgb(Color::from_rgb24(a.0).mix(Color::from_rgb24(b.0), t))
}

/// Converts the active kernel [`ArtanTheme`] into the unified [`artan_ui::Theme`].
#[inline]
pub const fn to_ui_theme(theme: &ArtanTheme) -> artan_ui::Theme {
    artan_ui::Theme {
        is_light: theme.is_light(),
        bg: Color::from_rgb24(theme.canvas.0),
        surface: Color::from_rgb24(theme.surface.0),
        surface_alt: Color::from_rgb24(theme.surface_alt.0),
        border: Color::from_rgb24(theme.border_inactive.0),
        border_focus: Color::from_rgb24(theme.border_active.0),
        accent: Color::from_rgb24(theme.accent.0),
        accent_hover: Color::from_rgb24(theme.accent.0).lighten(32),
        text_primary: Color::from_rgb24(theme.text_primary.0),
        text_muted: Color::from_rgb24(theme.text_muted.0),
        ok_green: Color::from_rgb24(theme.ok_green.0),
        warn_amber: Color::from_rgb24(theme.warn_amber.0),
        danger_red: Color::from_rgb24(theme.danger_red.0),
        shadow_focused: theme.shadow_focused,
        shadow_unfocused: theme.shadow_unfocused,
    }
}

/// Ring 0 [`UiPainter`] adapter rendering unified [`artan_ui`] widgets directly
/// onto [`Compositor`] with live frosted backdrop blur and soft ambient shadows.
pub struct KernelPainter<'a>(pub &'a mut Compositor);

impl<'a> UiPainter for KernelPainter<'a> {
    #[inline]
    fn width(&self) -> i32 {
        self.0.width()
    }

    #[inline]
    fn height(&self) -> i32 {
        self.0.height()
    }

    #[inline]
    fn fill_rect(&mut self, rect: artan_ui::Rect, color: Color) {
        if color.a() == 0 || rect.w <= 0 || rect.h <= 0 {
            return;
        }
        self.0
            .fill_rect_alpha(rect.x, rect.y, rect.w, rect.h, color_to_rgb(color), color.a());
    }

    #[inline]
    fn fill_rounded_rect(&mut self, rect: artan_ui::Rect, radius: i32, color: Color) {
        if color.a() == 0 || rect.w <= 0 || rect.h <= 0 {
            return;
        }
        self.0.fill_rounded_rect_alpha(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            radius,
            color_to_rgb(color),
            color.a(),
        );
    }

    #[inline]
    fn stroke_rounded_rect(&mut self, rect: artan_ui::Rect, radius: i32, color: Color) {
        if color.a() == 0 || rect.w <= 0 || rect.h <= 0 {
            return;
        }
        self.0.stroke_rounded_rect_alpha(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            radius,
            color_to_rgb(color),
            color.a(),
        );
    }

    #[inline]
    fn fill_circle(&mut self, cx: i32, cy: i32, radius: i32, color: Color) {
        if color.a() == 0 || radius <= 0 {
            return;
        }
        self.0.fill_rounded_rect_alpha(
            cx - radius,
            cy - radius,
            radius * 2,
            radius * 2,
            radius,
            color_to_rgb(color),
            color.a(),
        );
    }

    #[inline]
    fn stroke_circle(&mut self, cx: i32, cy: i32, radius: i32, color: Color) {
        if color.a() == 0 || radius <= 1 {
            return;
        }
        self.0.stroke_rounded_rect_alpha(
            cx - radius,
            cy - radius,
            radius * 2,
            radius * 2,
            radius,
            color_to_rgb(color),
            color.a(),
        );
    }

    #[inline]
    fn draw_text(&mut self, x: i32, y: i32, text: &str, color: Color, max_w: i32) {
        if color.a() == 0 || max_w <= 0 {
            return;
        }
        self.0
            .draw_text_clipped(x, y, text, color_to_rgb(color), max_w);
    }

    #[inline]
    fn draw_text_px(
        &mut self,
        x: i32,
        y: i32,
        text: &str,
        color: Color,
        px_height: i32,
        max_w: i32,
    ) {
        if color.a() == 0 || max_w <= 0 {
            return;
        }
        self.0
            .draw_text_at_px(x, y, text, color_to_rgb(color), px_height, max_w);
    }

    fn draw_text_centered(&mut self, rect: artan_ui::Rect, text: &str, color: Color, _scale: i32) {
        if color.a() == 0 || rect.w <= 0 || rect.h <= 0 {
            return;
        }
        let tw = Compositor::measure_text_px(text);
        let tx = rect.x + ((rect.w - tw) / 2).max(4);
        let ty = rect.y + ((rect.h - 16) / 2).max(1);
        self.0
            .draw_text_clipped(tx, ty, text, color_to_rgb(color), (rect.w - 8).max(0));
    }

    fn draw_text_right(
        &mut self,
        rect: artan_ui::Rect,
        text: &str,
        color: Color,
        _scale: i32,
        pad_right: i32,
    ) {
        if color.a() == 0 || rect.w <= 0 || rect.h <= 0 {
            return;
        }
        let tw = Compositor::measure_text_px(text);
        let tx = (rect.right() - pad_right - tw).max(rect.x + 2);
        let ty = rect.y + ((rect.h - 16) / 2).max(1);
        self.0.draw_text_clipped(
            tx,
            ty,
            text,
            color_to_rgb(color),
            (rect.right() - pad_right - tx).max(0),
        );
    }

    fn blit_argb32_scaled_clipped(
        &mut self,
        dst: artan_ui::Rect,
        clip: artan_ui::Rect,
        src_w: i32,
        src_h: i32,
        pixels: &[u32],
        _has_alpha: bool,
    ) {
        if dst.w <= 0 || dst.h <= 0 || src_w <= 0 || src_h <= 0 || pixels.is_empty() {
            return;
        }
        let x0 = dst.x.max(clip.x);
        let y0 = dst.y.max(clip.y);
        let x1 = dst.right().min(clip.right());
        let y1 = dst.bottom().min(clip.bottom());
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let sw = src_w as usize;
        for py in y0..y1 {
            let sy = (((py - dst.y) as i64 * src_h as i64) / dst.h as i64)
                .clamp(0, src_h as i64 - 1) as usize;
            let row = sy * sw;
            for px in x0..x1 {
                let sx = (((px - dst.x) as i64 * src_w as i64) / dst.w as i64)
                    .clamp(0, src_w as i64 - 1) as usize;
                let idx = row + sx;
                if idx < pixels.len() {
                    let argb = pixels[idx];
                    let a = ((argb >> 24) & 0xFF) as u8;
                    if a > 0 {
                        let col = RgbColor::new(
                            ((argb >> 16) & 0xFF) as u8,
                            ((argb >> 8) & 0xFF) as u8,
                            (argb & 0xFF) as u8,
                        );
                        self.0.fill_rect_alpha(px, py, 1, 1, col, a);
                    }
                }
            }
        }
    }

    fn draw_glass_rect(
        &mut self,
        rect: artan_ui::Rect,
        radius: i32,
        tint: Color,
        border: Color,
        opacity: u8,
        is_light: bool,
    ) {
        if opacity <= 4 || rect.w <= 0 || rect.h <= 0 {
            return;
        }
        let mut glass =
            GlassStyle::popup_menu(color_to_rgb(tint), color_to_rgb(border), is_light);
        glass.corner_radius = radius;
        glass.tint_alpha = modulate_alpha(tint.a(), opacity);
        glass.border_alpha = modulate_alpha(border.a(), opacity);
        glass.highlight_alpha = modulate_alpha(glass.highlight_alpha, opacity);
        self.0
            .draw_glass_surface(rect.x, rect.y, rect.w, rect.h, glass);
    }

    fn draw_soft_shadow(&mut self, rect: artan_ui::Rect, radius: i32, spread: i32, alpha: u8) {
        if alpha <= 4 || spread <= 0 {
            return;
        }
        let fx = effects::config();
        let eff_spread = (fx.shadow_spread as i32).max(spread);
        self.0
            .draw_soft_shadow(rect.x, rect.y, rect.w, rect.h, radius, eff_spread, alpha);
    }

    #[inline]
    fn set_clip(&mut self, clip: Option<artan_ui::Rect>) {
        self.0.set_clip(clip.map(from_ui_rect));
    }

    #[inline]
    fn draw_named_icon(
        &mut self,
        name: &str,
        x: i32,
        y: i32,
        size: i32,
        tint: Option<Color>,
        alpha: u8,
    ) -> bool {
        crate::ui::icons::draw_named_icon(
            self.0,
            name,
            x,
            y,
            size,
            tint.map(color_to_rgb),
            alpha,
        )
    }
}
