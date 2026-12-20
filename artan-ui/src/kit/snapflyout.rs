//! # Artan UI Unified Snap Layouts Flyout Component (`artan-ui/src/kit/snapflyout.rs`)
//!
//! Reusable Windows 11–style 2×2 Snap Layouts picker (`11` interactive tiles across
//! `4` layout cards) shared between Ring 0 WindowManager and Ring 3 CSD windows.

use crate::animation::{lerp_u8, modulate_alpha, HoverTransition};
use crate::color::{Color, Rect, Theme};
use crate::painter::UiPainter;

/// Logical desktop snap target selected from the 2×2 Snap Layouts flyout or screen edges.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapZone {
    LeftHalf,
    RightHalf,
    LeftWide,
    RightNarrow,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    Maximized,
}

const SNAP_EDGE_PX: i32 = 16;
const SNAP_TOP_EDGE_PX: i32 = 10;
const SNAP_CORNER_PX: i32 = 88;

impl SnapZone {
    /// Computes the exact pixel rectangle inside `wa` for this snap zone with subtle `4px` inner gaps.
    pub fn rect_for(self, wa: Rect) -> Rect {
        let gap = 4;
        let half_w = ((wa.w - gap * 3) / 2).max(160);
        let half_h = ((wa.h - gap * 3) / 2).max(120);
        let full_h = (wa.h - gap * 2).max(120);
        let left_x = wa.x + gap;
        let right_x = left_x + half_w + gap;
        let right_w = (wa.right() - gap - right_x).max(160);

        let wide_w = (((wa.w - gap * 3) * 2) / 3).max(200);
        let narrow_x = left_x + wide_w + gap;
        let narrow_w = (wa.right() - gap - narrow_x).max(160);

        let top_y = wa.y + gap;
        let bot_y = top_y + half_h + gap;
        let bot_h = (wa.bottom() - gap - bot_y).max(120);

        match self {
            Self::LeftHalf => Rect::new(left_x, top_y, half_w, full_h),
            Self::RightHalf => Rect::new(right_x, top_y, right_w, full_h),
            Self::LeftWide => Rect::new(left_x, top_y, wide_w, full_h),
            Self::RightNarrow => Rect::new(narrow_x, top_y, narrow_w, full_h),
            Self::TopLeft => Rect::new(left_x, top_y, half_w, half_h),
            Self::TopRight => Rect::new(right_x, top_y, right_w, half_h),
            Self::BottomLeft => Rect::new(left_x, bot_y, half_w, bot_h),
            Self::BottomRight => Rect::new(right_x, bot_y, right_w, bot_h),
            Self::Maximized => wa,
        }
    }

    /// Detects whether cursor `(mx, my)` is inside an edge or corner snap zone of `wa`.
    pub fn detect_at(mx: i32, my: i32, wa: Rect) -> Option<Self> {
        let near_left = mx <= wa.x + SNAP_EDGE_PX;
        let near_right = mx >= wa.right() - SNAP_EDGE_PX;
        let near_top = my <= wa.y + SNAP_TOP_EDGE_PX;
        let near_top_corner = my <= wa.y + SNAP_CORNER_PX;
        let near_bot_corner = my >= wa.bottom() - SNAP_CORNER_PX;

        if near_left {
            if near_top_corner {
                Some(Self::TopLeft)
            } else if near_bot_corner {
                Some(Self::BottomLeft)
            } else {
                Some(Self::LeftHalf)
            }
        } else if near_right {
            if near_top_corner {
                Some(Self::TopRight)
            } else if near_bot_corner {
                Some(Self::BottomRight)
            } else {
                Some(Self::RightHalf)
            }
        } else if near_top {
            Some(Self::Maximized)
        } else {
            None
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::LeftHalf => "Left",
            Self::RightHalf => "Right",
            Self::LeftWide => "Left 2/3",
            Self::RightNarrow => "Right 1/3",
            Self::TopLeft => "Top-Left",
            Self::TopRight => "Top-Right",
            Self::BottomLeft => "Bottom-Left",
            Self::BottomRight => "Bottom-Right",
            Self::Maximized => "Max",
        }
    }
}

pub const SNAP_FLYOUT_PAD: i32 = 14;
pub const SNAP_CARD_W: i32 = 106;
pub const SNAP_CARD_H: i32 = 66;
pub const SNAP_CARD_GAP_X: i32 = 14;
pub const SNAP_CARD_GAP_Y: i32 = 14;
pub const SNAP_TILE_GAP: i32 = 4;
pub const SNAP_FLYOUT_W: i32 = SNAP_FLYOUT_PAD * 2 + SNAP_CARD_W * 2 + SNAP_CARD_GAP_X;
pub const SNAP_FLYOUT_H: i32 = SNAP_FLYOUT_PAD * 2 + SNAP_CARD_H * 2 + SNAP_CARD_GAP_Y;
pub const SNAP_TILE_COUNT: usize = 11;

/// Single clickable layout tile inside a Snap Flyout card.
#[derive(Debug, Clone, Copy)]
pub struct SnapTile {
    pub rect: Rect,
    pub zone: SnapZone,
}

/// Computes `(flyout_rect, opened_upward)` anchored cleanly beneath (or above) `btn_rect`.
pub fn compute_snap_flyout_bounds(btn_rect: Rect, screen_w: i32, screen_h: i32) -> (Rect, bool) {
    let fx = (btn_rect.x + btn_rect.w / 2 - SNAP_FLYOUT_W / 2)
        .clamp(8, (screen_w - SNAP_FLYOUT_W - 8).max(8));
    let below_y = btn_rect.bottom() + 8;
    if below_y + SNAP_FLYOUT_H <= screen_h - 8 {
        (Rect::new(fx, below_y, SNAP_FLYOUT_W, SNAP_FLYOUT_H), false)
    } else {
        let above_y = (btn_rect.y - SNAP_FLYOUT_H - 8).max(8);
        (Rect::new(fx, above_y, SNAP_FLYOUT_W, SNAP_FLYOUT_H), true)
    }
}

/// Generates the `11` interactive snap layout tiles across the `4` cards inside `flyout`.
pub fn snap_flyout_tiles(flyout: Rect) -> [SnapTile; SNAP_TILE_COUNT] {
    let c0x = flyout.x + SNAP_FLYOUT_PAD;
    let c1x = c0x + SNAP_CARD_W + SNAP_CARD_GAP_X;
    let c0y = flyout.y + SNAP_FLYOUT_PAD;
    let c1y = c0y + SNAP_CARD_H + SNAP_CARD_GAP_Y;
    let g = SNAP_TILE_GAP;
    let half_w = (SNAP_CARD_W - g) / 2;
    let right_w = SNAP_CARD_W - g - half_w;
    let half_h = (SNAP_CARD_H - g) / 2;
    let bot_h = SNAP_CARD_H - g - half_h;
    let wide_w = ((SNAP_CARD_W - g) * 62) / 100;
    let narrow_w = SNAP_CARD_W - g - wide_w;

    [
        SnapTile { rect: Rect::new(c0x, c0y, half_w, SNAP_CARD_H), zone: SnapZone::LeftHalf },
        SnapTile { rect: Rect::new(c0x + half_w + g, c0y, right_w, SNAP_CARD_H), zone: SnapZone::RightHalf },
        SnapTile { rect: Rect::new(c1x, c0y, wide_w, SNAP_CARD_H), zone: SnapZone::LeftWide },
        SnapTile { rect: Rect::new(c1x + wide_w + g, c0y, narrow_w, SNAP_CARD_H), zone: SnapZone::RightNarrow },
        SnapTile { rect: Rect::new(c0x, c1y, half_w, SNAP_CARD_H), zone: SnapZone::LeftHalf },
        SnapTile { rect: Rect::new(c0x + half_w + g, c1y, right_w, half_h), zone: SnapZone::TopRight },
        SnapTile { rect: Rect::new(c0x + half_w + g, c1y + half_h + g, right_w, bot_h), zone: SnapZone::BottomRight },
        SnapTile { rect: Rect::new(c1x, c1y, half_w, half_h), zone: SnapZone::TopLeft },
        SnapTile { rect: Rect::new(c1x + half_w + g, c1y, right_w, half_h), zone: SnapZone::TopRight },
        SnapTile { rect: Rect::new(c1x, c1y + half_h + g, half_w, bot_h), zone: SnapZone::BottomLeft },
        SnapTile { rect: Rect::new(c1x + half_w + g, c1y + half_h + g, right_w, bot_h), zone: SnapZone::BottomRight },
    ]
}

/// Renders the live translucent Snap Zone preview rectangle on the desktop workspace.
pub fn draw_snap_preview<P: UiPainter>(painter: &mut P, theme: &Theme, rect: Rect, alpha: u8) {
    if alpha <= 6 || rect.w < 32 || rect.h < 32 {
        return;
    }
    let fill_a = modulate_alpha(if theme.is_light { 52 } else { 40 }, alpha);
    let rim_a = modulate_alpha(210, alpha);
    painter.fill_rounded_rect(rect, 12, theme.accent.with_alpha(fill_a));
    painter.stroke_rounded_rect(rect, 12, theme.accent.with_alpha(rim_a));
}

/// Renders the frosted-glass 2×2 Snap Layouts Flyout popup using any [`UiPainter`].
pub fn draw_snap_flyout<P: UiPainter>(
    painter: &mut P,
    theme: &Theme,
    base_rect: Rect,
    upward: bool,
    reveal_opacity: u8,
    tile_hover: &HoverTransition<usize>,
    now_tick: u64,
) {
    if reveal_opacity <= 6 {
        return;
    }
    let slide = ((255 - reveal_opacity as i32) * 8) / 255;
    let dy = if upward { slide } else { -slide };
    let r = Rect::new(base_rect.x, base_rect.y + dy, base_rect.w, base_rect.h);

    painter.draw_soft_shadow(r, 12, 12, modulate_alpha(theme.shadow_focused, reveal_opacity));
    painter.draw_glass_rect(
        r,
        12,
        theme.surface.with_alpha(if theme.is_light { 236 } else { 228 }),
        theme.border.with_alpha(135),
        reveal_opacity,
        theme.is_light,
    );

    let tiles = snap_flyout_tiles(r);
    let idle_fill = if theme.is_light {
        theme.surface_alt
    } else {
        Color::rgb(56, 62, 76)
    };
    let idle_border = if theme.is_light {
        theme.border
    } else {
        Color::rgb(148, 156, 172)
    };

    for (i, t) in tiles.iter().enumerate() {
        let hov_t = tile_hover.strength(i, now_tick);
        let fill_col = idle_fill.mix(theme.accent, hov_t);
        let fill_a = modulate_alpha(
            lerp_u8(if theme.is_light { 180 } else { 155 }, 225, hov_t),
            reveal_opacity,
        );
        let border_col = idle_border.mix(theme.accent, hov_t);
        let border_a = modulate_alpha(lerp_u8(165, 255, hov_t), reveal_opacity);

        painter.fill_rounded_rect(t.rect, 6, fill_col.with_alpha(fill_a));
        painter.stroke_rounded_rect(t.rect, 6, border_col.with_alpha(border_a));
    }
}
