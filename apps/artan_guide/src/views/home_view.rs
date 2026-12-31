//! # Artan Guide & UI Studio Home Welcome Screen (`src/views/home_view.rs`)
//!
//! Control-Center-style scrollable Home landing screen:
//! - Rounded frosted Welcome Hero Banner (`ArtanLogo` squircle badge + scaled title + subtitle + version pill)
//! - Grouped two-column `Tile` grid dynamically filtered by topbar search.

use alloc::format;
use alloc::vec::Vec;

use libartan_ui::{
    draw_outline_icon, Canvas, Color, IconId, PointerEvent, Rect, Theme, Tile, WidgetId,
    TILE_HEIGHT,
};

use crate::app::UiKitWindow;
use crate::id::{self, ID_HOME_CARD_BASE};
use crate::models::uikit_model::*;

enum HomeEntryKind {
    Hero,
    Header(usize),
    Card(usize),
}

struct HomeEntry {
    kind: HomeEntryKind,
    rect: Rect,
}

const HOME_CELL_GAP: i32 = 14;
const HOME_GROUP_HEADER_H: i32 = 26;
const HOME_ROW_GAP: i32 = 10;
const HOME_GROUP_GAP: i32 = 10;
const HOME_SCROLLBAR_W: i32 = 10;

impl UiKitWindow {
    pub(crate) fn matching_topics(&self) -> Vec<usize> {
        let q = self.search.text.trim().to_ascii_lowercase();
        if q.is_empty() {
            return TOPICS.iter().map(|t| t.page).collect();
        }
        let mut out = Vec::new();
        for t in &TOPICS {
            let title = self.loc.tr(t.title_key, t.title_def).to_ascii_lowercase();
            let desc = self.loc.tr(t.desc_key, t.desc_def).to_ascii_lowercase();
            if title.contains(&q) || desc.contains(&q) || t.keywords.contains(&q) {
                out.push(t.page);
            }
        }
        out
    }

    fn layout_home_entries(&self, viewport: Rect, offset: i32) -> (Vec<HomeEntry>, i32) {
        let matching = self.matching_topics();
        let cards_w = (viewport.w - HOME_SCROLLBAR_W).max(160);
        let col_w = ((cards_w - HOME_CELL_GAP) / 2).max(120);
        let hero_h = self.tree.rawRectOf(id::HOME_HERO).h.max(96);
        let mut entries = Vec::new();
        let start_y = viewport.y - offset;
        let mut y = start_y;

        entries.push(HomeEntry {
            kind: HomeEntryKind::Hero,
            rect: Rect::new(viewport.x, y, cards_w, hero_h),
        });
        y += hero_h + 18;

        for group in 0..GROUPS.len() {
            let in_group: Vec<usize> = matching
                .iter()
                .copied()
                .filter(|&p| topic_for_page(p).map(|t| t.group == group).unwrap_or(false))
                .collect();
            if in_group.is_empty() {
                continue;
            }
            entries.push(HomeEntry {
                kind: HomeEntryKind::Header(group),
                rect: Rect::new(viewport.x, y, cards_w, HOME_GROUP_HEADER_H),
            });
            y += HOME_GROUP_HEADER_H + 6;
            for chunk in in_group.chunks(2) {
                for (col, &page) in chunk.iter().enumerate() {
                    let x = viewport.x + (col as i32) * (col_w + HOME_CELL_GAP);
                    entries.push(HomeEntry {
                        kind: HomeEntryKind::Card(page),
                        rect: Rect::new(x, y, col_w, TILE_HEIGHT),
                    });
                }
                y += TILE_HEIGHT + HOME_ROW_GAP;
            }
            y += HOME_GROUP_GAP;
        }
        let total_h = (y - start_y).max(0) + 12;
        (entries, total_h)
    }

    pub(crate) fn interact_home(&mut self, ev: PointerEvent) -> bool {
        let viewport = self.tree.rawRectOf(id::HOME_VIEWPORT);
        let (_, total_h) = self.layout_home_entries(viewport, 0);
        self.home_scroll.set_bounds(total_h, viewport.h);
        let (entries, _) = self.layout_home_entries(viewport, self.home_scroll.offset);

        let mut acted = false;
        for entry in entries {
            if let HomeEntryKind::Card(page) = entry.kind {
                let visible = intersect_rect(entry.rect, viewport);
                if visible.w > 0 && visible.h > 28 {
                    let wid = ID_HOME_CARD_BASE + page as WidgetId;
                    if self.ui.interact(wid, visible, ev) {
                        self.navigate(page);
                        acted = true;
                        break;
                    }
                }
            }
        }
        if !acted {
            let track = Rect::new(viewport.right() - 7, viewport.y, 6, viewport.h);
            if self.home_scroll.interact_scrollbar(track, ev) {
                acted = true;
            }
        }
        acted
    }

    fn draw_hero(&self, canvas: &mut Canvas<'_>, theme: &Theme, hero: Rect) {
        let bg = if theme.is_light {
            Color::rgb(255, 255, 255)
                .mix(theme.surface, 26)
                .with_alpha(132)
        } else {
            theme
                .surface_alt
                .mix(theme.surface, 86)
                .with_alpha(84)
        };
        canvas.fill_rounded_rect(hero, 18, bg);
        canvas.stroke_rounded_rect(
            hero,
            18,
            if theme.is_light {
                theme.border.with_alpha(82)
            } else {
                Color::rgba(255, 255, 255, 30)
            },
        );

        let badge_sz = 64;
        let badge = Rect::new(
            hero.x + 22,
            hero.y + (hero.h - badge_sz) / 2,
            badge_sz,
            badge_sz,
        );
        canvas.fill_rounded_rect(badge, 18, theme.accent.with_alpha(238));
        canvas.stroke_rounded_rect(badge, 18, Color::rgb(255, 255, 255).with_alpha(52));
        draw_outline_icon(
            canvas,
            IconId::ArtanLogo,
            badge.x + (badge_sz - 34) / 2,
            badge.y + (badge_sz - 34) / 2,
            34,
            Color::rgb(255, 255, 255),
            255,
        );

        // Version pill on top-right of hero banner
        let ver_txt = format!("Artan OS {}", libartan::ARTAN_OS_VERSION);
        let vw = (Canvas::measure_text(&ver_txt, 1) + 18).min(164);
        let ver_r = Rect::new(hero.right() - vw - 18, hero.y + 18, vw, 24);
        if ver_r.x > badge.right() + 240 {
            canvas.fill_rounded_rect(
                ver_r,
                8,
                theme.accent.with_alpha(if theme.is_light { 28 } else { 36 }),
            );
            canvas.stroke_rounded_rect(ver_r, 8, theme.accent.with_alpha(115));
            canvas.draw_text_centered(ver_r, &ver_txt, theme.accent, 1);
        }

        let text_x = badge.right() + 20;
        let max_w = (hero.right() - 22 - text_x).max(120);
        let title = self
            .loc
            .tr("uikit.hero.title", "Welcome to Artan OS");
        let subtitle = self.loc.tr(
            "uikit.hero.subtitle",
            "Quick start guide, system tips, and interactive Artan UI design studio",
        );
        let title_y = hero.y + if hero.h < 102 { 18 } else { 22 };
        canvas.draw_text_scaled(text_x, title_y, &title, theme.text_primary, 2, max_w);
        canvas.draw_text_px(
            text_x,
            title_y + 42,
            &subtitle,
            theme.text_muted,
            13,
            max_w,
        );
    }

    pub(crate) fn draw_home(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let viewport = self.tree.rawRectOf(id::HOME_VIEWPORT);
        let hero_h = self.tree.rawRectOf(id::HOME_HERO).h.max(96);
        let matching = self.matching_topics();
        let (_, total_h) = self.layout_home_entries(viewport, 0);
        self.home_scroll.set_bounds(total_h, viewport.h);
        let (entries, _) = self.layout_home_entries(viewport, self.home_scroll.offset);

        canvas.set_clip(Some(viewport));
        for entry in entries {
            let visible = intersect_rect(entry.rect, viewport);
            if visible.w <= 0 || visible.h <= 0 {
                continue;
            }
            match entry.kind {
                HomeEntryKind::Hero => self.draw_hero(canvas, theme, entry.rect),
                HomeEntryKind::Header(group) => {
                    let (gkey, gdef) = GROUPS[group];
                    let label = self.loc.tr(gkey, gdef);
                    canvas.fill_circle(entry.rect.x + 4, entry.rect.y + 11, 2, theme.accent);
                    canvas.draw_text_px(
                        entry.rect.x + 14,
                        entry.rect.y + 4,
                        &label,
                        theme.text_muted,
                        12,
                        (entry.rect.w - 16).max(40),
                    );
                }
                HomeEntryKind::Card(page) => {
                    let Some(meta) = topic_for_page(page) else {
                        continue;
                    };
                    let title = self.loc.tr(meta.title_key, meta.title_def);
                    let desc = self.loc.tr(meta.desc_key, meta.desc_def);
                    let accent = topic_accent(theme, page);
                    let wid = ID_HOME_CARD_BASE + page as WidgetId;
                    let card = Tile::new(wid, entry.rect, &title, &desc, meta.icon).accent(accent);
                    card.draw(canvas, theme, &self.ui);
                }
            }
        }

        if matching.is_empty() {
            let msg = self
                .loc
                .tr("uikit.home.no_results", "No guide topics match your search");
            let cards_w = (viewport.w - HOME_SCROLLBAR_W).max(160);
            let box_r = Rect::new(
                viewport.x,
                viewport.y + hero_h + 44 - self.home_scroll.offset,
                cards_w,
                64,
            );
            canvas.fill_rounded_rect(
                box_r,
                14,
                if theme.is_light {
                    Color::rgb(255, 255, 255).with_alpha(150)
                } else {
                    theme.surface_alt.with_alpha(88)
                },
            );
            canvas.stroke_rounded_rect(box_r, 14, theme.border.with_alpha(70));
            canvas.draw_text_centered(box_r, &msg, theme.text_muted, 1);
        }
        canvas.set_clip(None);

        let track = Rect::new(viewport.right() - 7, viewport.y, 6, viewport.h);
        self.home_scroll.draw_scrollbar(canvas, theme, track);
    }
}
