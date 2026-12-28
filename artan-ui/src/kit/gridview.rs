//! # Artan UI Unified GridView Component (`artan-ui/src/kit/gridview.rs`)
//!
//! Responsive multi-column scrollable grid widget supporting:
//! - Semantic vector icons (`IconId`) with accent badges,
//! - Solid color swatches (`Color`) or decoded ARGB32 image thumbnails,
//! - Smooth hover lift, active selection ring, single-click select,
//!   double-click activate, and right-click context menu targeting.

use alloc::string::String;
use alloc::vec::Vec;

use crate::color::{Color, Rect, Theme};
use crate::icons::{draw_icon, IconId};
use crate::kit::scrollview::ScrollState;
use crate::painter::UiPainter;
use crate::runtime::uptime_ms;
use crate::state::PointerEvent;

const DOUBLE_CLICK_MS: u64 = 420;

/// Single cell displayed inside a [`GridView`].
#[derive(Debug, Clone)]
pub struct GridItem {
    pub id: u32,
    pub title: String,
    pub subtitle: String,
    pub icon: Option<IconId>,
    pub accent: Option<Color>,
    pub swatch: Option<Color>,
    pub thumb: Option<(u32, u32, Vec<u32>)>,
}

impl GridItem {
    pub fn icon(id: u32, title: impl Into<String>, subtitle: impl Into<String>, icon: IconId) -> Self {
        Self {
            id,
            title: title.into(),
            subtitle: subtitle.into(),
            icon: Some(icon),
            accent: None,
            swatch: None,
            thumb: None,
        }
    }

    pub fn thumb(
        id: u32,
        title: impl Into<String>,
        w: u32,
        h: u32,
        pixels: Vec<u32>,
    ) -> Self {
        Self {
            id,
            title: title.into(),
            subtitle: String::new(),
            icon: None,
            accent: None,
            swatch: None,
            thumb: Some((w, h, pixels)),
        }
    }

    pub fn swatch(id: u32, title: impl Into<String>, color: Color) -> Self {
        Self {
            id,
            title: title.into(),
            subtitle: String::new(),
            icon: None,
            accent: Some(color),
            swatch: Some(color),
            thumb: None,
        }
    }

    pub fn with_accent(mut self, accent: Color) -> Self {
        self.accent = Some(accent);
        self
    }

    pub fn with_subtitle(mut self, subtitle: impl Into<String>) -> Self {
        self.subtitle = subtitle.into();
        self
    }
}

/// Interaction result emitted by [`GridView::interact`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GridAction {
    None,
    Selected(usize),
    Activated(usize),
    ContextMenu(usize, i32, i32),
}

/// Reusable responsive multi-column Artan UI GridView with built-in scrolling.
#[derive(Debug, Clone)]
pub struct GridView {
    pub items: Vec<GridItem>,
    pub scroll: ScrollState,
    pub selected: Option<usize>,
    pub multi_selected: Vec<usize>,
    pub hovered: Option<usize>,
    pub drop_target: Option<usize>,
    pub min_cell_w: i32,
    pub cell_h: i32,
    pub gap: i32,
    pub pad: i32,
    pub radius: i32,
    pub horizontal_card: bool,
    pub empty_text: String,
    last_click: Option<(usize, u64)>,
}

impl Default for GridView {
    fn default() -> Self {
        Self::new()
    }
}

impl GridView {
    pub const fn new() -> Self {
        Self {
            items: Vec::new(),
            scroll: ScrollState::new(),
            selected: None,
            multi_selected: Vec::new(),
            hovered: None,
            drop_target: None,
            min_cell_w: 156,
            cell_h: 112,
            gap: 10,
            pad: 2,
            radius: 12,
            horizontal_card: false,
            empty_text: String::new(),
            last_click: None,
        }
    }

    pub fn with_cell_size(mut self, min_cell_w: i32, cell_h: i32, gap: i32) -> Self {
        self.min_cell_w = min_cell_w.max(64);
        self.cell_h = cell_h.max(48);
        self.gap = gap.max(4);
        self
    }

    pub fn with_horizontal_cards(mut self, horizontal: bool) -> Self {
        self.horizontal_card = horizontal;
        self
    }

    pub fn with_empty_text(mut self, text: impl Into<String>) -> Self {
        self.empty_text = text.into();
        self
    }

    pub fn set_items(&mut self, items: Vec<GridItem>) {
        self.items = items;
        if let Some(sel) = self.selected {
            if sel >= self.items.len() {
                self.selected = None;
            }
        }
        if let Some(hov) = self.hovered {
            if hov >= self.items.len() {
                self.hovered = None;
            }
        }
        self.multi_selected.retain(|&i| i < self.items.len());
        if let Some(d) = self.drop_target {
            if d >= self.items.len() {
                self.drop_target = None;
            }
        }
    }

    pub fn item_at(&self, viewport: Rect, x: i32, y: i32) -> Option<usize> {
        if !viewport.contains(x, y) || x >= viewport.right() - 10 {
            return None;
        }
        (0..self.items.len()).find(|&i| self.cell_rect(viewport, i).contains(x, y))
    }

    fn grid_metrics(&self, viewport: Rect) -> (usize, i32, i32) {
        let usable_w = (viewport.w - self.pad * 2 - 10).max(self.min_cell_w);
        let cols = (((usable_w + self.gap) / (self.min_cell_w + self.gap)).max(1)) as usize;
        let cell_w = ((usable_w - (cols as i32 - 1) * self.gap) / (cols as i32)).max(64);
        let rows = if self.items.is_empty() {
            0
        } else {
            (self.items.len() + cols - 1) / cols
        };
        let total_h = (rows as i32) * (self.cell_h + self.gap) + self.pad * 2;
        (cols, cell_w, total_h)
    }

    pub fn cell_rect(&self, viewport: Rect, idx: usize) -> Rect {
        let (cols, cell_w, _) = self.grid_metrics(viewport);
        let c = (idx % cols) as i32;
        let r = (idx / cols) as i32;
        Rect::new(
            viewport.x + self.pad + c * (cell_w + self.gap),
            viewport.y + self.pad + r * (self.cell_h + self.gap) - self.scroll.offset,
            cell_w,
            self.cell_h,
        )
    }

    pub fn scroll_wheel(&mut self, viewport: Rect, delta_y: i32) -> bool {
        let (_, _, total_h) = self.grid_metrics(viewport);
        self.scroll.set_bounds(total_h, viewport.h);
        self.scroll.scroll_wheel(delta_y, (self.cell_h / 2).max(32))
    }

    pub fn interact(&mut self, viewport: Rect, ev: PointerEvent) -> (bool, GridAction) {
        let (_, _, total_h) = self.grid_metrics(viewport);
        self.scroll.set_bounds(total_h, viewport.h);

        let track = Rect::new(viewport.right() - 7, viewport.y + 4, 6, (viewport.h - 8).max(16));
        if self.scroll.interact_scrollbar(track, ev) {
            return (true, GridAction::None);
        }

        let (mx, my) = ev.coords();
        let hit = if viewport.contains(mx, my) {
            (0..self.items.len()).find(|&i| self.cell_rect(viewport, i).contains(mx, my))
        } else {
            None
        };

        let mut dirty = false;
        if hit != self.hovered {
            self.hovered = hit;
            dirty = true;
        }

        match ev {
            PointerEvent::Down { button: 2, x, y } => {
                if let Some(i) = hit {
                    self.selected = Some(i);
                    return (true, GridAction::ContextMenu(i, x, y));
                }
                (dirty, GridAction::None)
            }
            PointerEvent::Down { button: 1, .. } => {
                if let Some(i) = hit {
                    let now = uptime_ms();
                    let mod_held =
                        crate::runtime::ctrl_held() || crate::runtime::shift_held();
                    self.selected = Some(i);
                    if !mod_held {
                        if let Some((prev_i, prev_ms)) = self.last_click {
                            if prev_i == i && now.saturating_sub(prev_ms) <= DOUBLE_CLICK_MS {
                                self.last_click = None;
                                return (true, GridAction::Activated(i));
                            }
                        }
                        self.last_click = Some((i, now));
                    } else {
                        self.last_click = None;
                    }
                    return (true, GridAction::Selected(i));
                }
                (dirty, GridAction::None)
            }
            _ => (dirty, GridAction::None),
        }
    }

    pub fn draw<P: UiPainter>(&mut self, painter: &mut P, theme: &Theme, viewport: Rect) {
        self.draw_clipped(painter, theme, viewport, viewport);
    }

    pub fn draw_clipped<P: UiPainter>(
        &mut self,
        painter: &mut P,
        theme: &Theme,
        viewport: Rect,
        clip: Rect,
    ) {
        let (_, _, total_h) = self.grid_metrics(viewport);
        self.scroll.set_bounds(total_h, viewport.h);

        if self.items.is_empty() {
            if !self.empty_text.is_empty() {
                painter.draw_text_centered(viewport, &self.empty_text, theme.text_muted, 1);
            }
            return;
        }

        let eff_clip = viewport.intersect(clip);
        if eff_clip.w <= 0 || eff_clip.h <= 0 {
            return;
        }
        painter.set_clip(Some(eff_clip));
        for (i, item) in self.items.iter().enumerate() {
            let r = self.cell_rect(viewport, i);
            if r.bottom() < eff_clip.y || r.y > eff_clip.bottom() {
                continue;
            }
            let is_hov = self.hovered == Some(i);
            let is_drop = self.drop_target == Some(i);
            let is_sel = self.selected == Some(i) || self.multi_selected.contains(&i);
            let acc = item.accent.unwrap_or(theme.accent);

            let bg = if is_drop {
                theme.accent.with_alpha(86)
            } else if is_sel {
                acc.with_alpha(if theme.is_light { 44 } else { 58 })
            } else if is_hov {
                if theme.is_light {
                    Color::rgba(255, 255, 255, 192)
                } else {
                    theme.surface_alt.with_alpha(122)
                }
            } else if theme.is_light {
                Color::rgba(255, 255, 255, 128)
            } else {
                theme.surface_alt.mix(theme.surface, 100).with_alpha(72)
            };
            let rim = if is_drop {
                theme.accent.with_alpha(240)
            } else if is_sel {
                acc.with_alpha(228)
            } else if is_hov {
                acc.with_alpha(132)
            } else if theme.is_light {
                theme.border.with_alpha(52)
            } else {
                Color::rgba(255, 255, 255, 20)
            };

            painter.fill_rounded_rect(r, self.radius, bg);
            painter.stroke_rounded_rect(r, self.radius, rim);

            if let Some((tw, th, ref px)) = item.thumb {
                let pic = Rect::new(r.x + 6, r.y + 6, (r.w - 12).max(20), (r.h - 32).max(20));
                painter.blit_argb32_scaled_clipped(
                    pic,
                    pic.intersect(eff_clip),
                    tw as i32,
                    th as i32,
                    px,
                    false,
                );
                let cap = Rect::new(r.x + 6, pic.bottom() + 4, (r.w - 12).max(20), 20);
                painter.draw_text_px(
                    cap.x + ((cap.w - (item.title.chars().count() as i32) * 7) / 2).max(2),
                    cap.y + 2,
                    &item.title,
                    if is_sel { acc } else { theme.text_primary },
                    13,
                    cap.w,
                );
            } else if self.horizontal_card {
                let tile_sz = 44;
                let badge = Rect::new(r.x + 14, r.y + (r.h - tile_sz) / 2, tile_sz, tile_sz);
                painter.fill_rounded_rect(
                    badge,
                    12,
                    acc.with_alpha(if is_hov || is_sel { 52 } else { 34 }),
                );
                if let Some(sw) = item.swatch {
                    painter.fill_rounded_rect(badge.inset(8, 8), 8, sw);
                } else if let Some(ic) = item.icon {
                    let mut it = *theme;
                    it.accent = acc;
                    draw_icon(
                        painter,
                        &it,
                        ic,
                        badge.x + (tile_sz - 24) / 2,
                        badge.y + (tile_sz - 24) / 2,
                        24,
                        255,
                    );
                }
                let tx = badge.right() + 14;
                let tw = (r.right() - 12 - tx).max(24);
                let ty = r.y + ((r.h - if item.subtitle.is_empty() { 16 } else { 38 }) / 2).max(8);
                painter.draw_text(tx, ty, &item.title, theme.text_primary, tw);
                if !item.subtitle.is_empty() {
                    painter.draw_text_px(tx, ty + 21, &item.subtitle, theme.text_muted, 13, tw);
                }
            } else {
                let media_h = (r.h - 32).max(36);
                let lift = if is_hov { 2 } else { 0 };
                if let Some(sw) = item.swatch {
                    let sw_r = Rect::new(r.x + (r.w - 42) / 2, r.y + (media_h - 34) / 2 - lift, 42, 34);
                    painter.fill_rounded_rect(sw_r, 10, sw);
                } else if let Some(ic) = item.icon {
                    let mut it = *theme;
                    it.accent = acc;
                    draw_icon(
                        painter,
                        &it,
                        ic,
                        r.x + (r.w - 32) / 2,
                        r.y + (media_h - 32) / 2 - lift,
                        32,
                        255,
                    );
                }
                let cap = Rect::new(r.x + 6, r.bottom() - 26, (r.w - 12).max(20), 20);
                painter.draw_text_centered(
                    cap,
                    &item.title,
                    if is_sel { acc } else { theme.text_primary },
                    1,
                );
            }
        }
        painter.set_clip(None);

        let track = Rect::new(viewport.right() - 7, viewport.y + 4, 6, (viewport.h - 8).max(16));
        self.scroll.draw_scrollbar(painter, theme, track);
    }
}
