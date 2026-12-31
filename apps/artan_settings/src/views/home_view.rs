//! Home Page view: hero banner, centered settings search results, and grouped two-column category cards.

use alloc::string::String;
use alloc::vec::Vec;

use libartan_ui::{
    draw_outline_icon, Color, IconId, PointerEvent, Rect, Theme, Tile, WidgetId, TILE_HEIGHT,
};

use crate::app::SettingsWindow;
use crate::id;
use crate::models::settings_model::*;

enum HomeEntryKind {
    Hero,
    SettingsTitle,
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
const HOME_GROUP_GAP: i32 = 6;
const HOME_SCROLLBAR_W: i32 = 10;

impl SettingsWindow {
    pub(crate) fn home_hero_rect(&self) -> Rect {
        self.tree.rawRectOf(id::HOME_HERO)
    }

    pub(crate) fn home_viewport_rect(&self) -> Rect {
        self.tree.rawRectOf(id::HOME_VIEWPORT)
    }

    fn layout_home_entries(&self, viewport: Rect, offset: i32) -> (Vec<HomeEntry>, i32) {
        let matching = self.matching_categories();
        let cards_w = (viewport.w - HOME_SCROLLBAR_W).max(120);
        let col_w = ((cards_w - HOME_CELL_GAP) / 2).max(80);
        let hero_h = self.home_hero_rect().h.max(96);
        let mut entries = Vec::new();
        let start_y = viewport.y - offset;
        let mut y = start_y;

        entries.push(HomeEntry {
            kind: HomeEntryKind::Hero,
            rect: Rect::new(viewport.x, y, cards_w, hero_h),
        });
        y += hero_h + 18;

        entries.push(HomeEntry {
            kind: HomeEntryKind::SettingsTitle,
            rect: Rect::new(viewport.x + 2, y, cards_w, 24),
        });
        y += 30;

        for group in 0..GROUPS.len() {
            let in_group: Vec<usize> = matching
                .iter()
                .copied()
                .filter(|&page| CATEGORIES[page % PAGE_COUNT].group == group)
                .collect();
            if in_group.is_empty() {
                continue;
            }
            entries.push(HomeEntry {
                kind: HomeEntryKind::Header(group),
                rect: Rect::new(viewport.x, y, cards_w, HOME_GROUP_HEADER_H),
            });
            y += HOME_GROUP_HEADER_H + 4;
            for chunk in in_group.chunks(2) {
                for (col, &page) in chunk.iter().enumerate() {
                    let x = viewport.x + col as i32 * (col_w + HOME_CELL_GAP);
                    entries.push(HomeEntry {
                        kind: HomeEntryKind::Card(page),
                        rect: Rect::new(x, y, col_w, TILE_HEIGHT),
                    });
                }
                y += TILE_HEIGHT + HOME_ROW_GAP;
            }
            y += HOME_GROUP_GAP;
        }
        let total_h = (y - start_y).max(0) + 10;
        (entries, total_h)
    }

    pub(crate) fn interact_home(&mut self, ev: PointerEvent) -> bool {
        let viewport = self.home_viewport_rect();
        let (_, total_h) = self.layout_home_entries(viewport, 0);
        self.home_scroll.set_bounds(total_h, viewport.h);
        let (entries, _) = self.layout_home_entries(viewport, self.home_scroll.offset);

        let mut acted = false;
        for entry in entries {
            if let HomeEntryKind::Card(page) = entry.kind {
                let visible = intersect_rect(entry.rect, viewport);
                if visible.w > 0 && visible.h > 32 {
                    let id = ID_HOME_CARD_BASE + page as WidgetId;
                    if self.ui.interact(id, visible, ev) {
                        self.navigate(page);
                        acted = true;
                        break;
                    }
                }
            }
        }
        if !acted {
            let track = Rect::new(
                viewport.right() - 7,
                viewport.y,
                6,
                viewport.h,
            );
            if self.home_scroll.interact_scrollbar(track, ev) {
                acted = true;
            }
        }
        acted
    }

    fn draw_hero(&self, canvas: &mut libartan_ui::Canvas<'_>, theme: &Theme, hero: Rect) {
        let bg = if theme.is_light {
            Color::rgb(255, 255, 255)
                .mix(theme.surface, 26)
                .with_alpha(128)
        } else {
            theme
                .surface_alt
                .mix(theme.surface, 86)
                .with_alpha(78)
        };
        canvas.fill_rounded_rect(hero, 18, bg);
        canvas.stroke_rounded_rect(
            hero,
            18,
            if theme.is_light {
                theme.border.with_alpha(78)
            } else {
                Color::rgba(255, 255, 255, 30)
            },
        );

        let badge_sz = 64;
        let badge = Rect::new(
            hero.x + 24,
            hero.y + (hero.h - badge_sz) / 2,
            badge_sz,
            badge_sz,
        );
        canvas.fill_rounded_rect(badge, 18, theme.accent.with_alpha(236));
        canvas.stroke_rounded_rect(badge, 18, Color::rgb(255, 255, 255).with_alpha(48));
        draw_outline_icon(
            canvas,
            IconId::Settings,
            badge.x + (badge_sz - 32) / 2,
            badge.y + (badge_sz - 32) / 2,
            32,
            Color::rgb(255, 255, 255),
            255,
        );

        let text_x = badge.right() + 20;
        let max_w = (hero.right() - 22 - text_x).max(100);
        let title = self
            .loc
            .tr("settings.home.hero_title", "ArtanOS Control Center");
        let subtitle = self.loc.tr(
            "settings.home.hero_subtitle",
            "System settings, customization and device management center",
        );
        let title_y = hero.y + if hero.h < 104 { 18 } else { 24 };
        canvas.draw_text_scaled(text_x, title_y, &title, theme.text_primary, 2, max_w);
        canvas.draw_text(
            text_x,
            title_y + 40,
            &subtitle,
            theme.text_muted,
            max_w,
        );
    }

    pub(crate) fn draw_home(&mut self, canvas: &mut libartan_ui::Canvas<'_>, theme: &Theme) {
        let viewport = self.home_viewport_rect();
        let hero_h = self.home_hero_rect().h.max(96);
        let heading = self.loc.tr("settings.home.settings", "Settings");

        let matching = self.matching_categories();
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
                HomeEntryKind::Hero => {
                    self.draw_hero(canvas, theme, entry.rect);
                }
                HomeEntryKind::SettingsTitle => {
                    canvas.draw_text(
                        entry.rect.x,
                        entry.rect.y,
                        &heading,
                        theme.text_primary,
                        entry.rect.w.min(300),
                    );
                }
                HomeEntryKind::Header(group) => {
                    let label = group_title(&self.loc, group);
                    canvas.fill_circle(
                        entry.rect.x + 4,
                        entry.rect.y + 11,
                        2,
                        theme.accent,
                    );
                    canvas.draw_text(
                        entry.rect.x + 14,
                        entry.rect.y + 3,
                        &label,
                        theme.text_muted,
                        (entry.rect.w - 16).max(20),
                    );
                }
                HomeEntryKind::Card(page) => {
                    let title = category_title(&self.loc, page);
                    let desc = category_desc(&self.loc, page);
                    let accent = category_accent(theme, page);
                    let id = ID_HOME_CARD_BASE + page as WidgetId;
                    let card = Tile::new(
                        id,
                        entry.rect,
                        &title,
                        &desc,
                        CATEGORIES[page % PAGE_COUNT].icon,
                    )
                    .accent(accent);
                    card.draw(canvas, theme, &self.ui);
                }
            }
        }

        if matching.is_empty() {
            let msg = self.loc.tr(
                "settings.home.no_results",
                "No settings match your search",
            );
            let cards_w = (viewport.w - HOME_SCROLLBAR_W).max(120);
            let box_r = Rect::new(
                viewport.x,
                viewport.y + hero_h + 56 - self.home_scroll.offset,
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
            canvas.stroke_rounded_rect(
                box_r,
                14,
                theme.border.with_alpha(70),
            );
            canvas.draw_text_centered(box_r, &msg, theme.text_muted, 1);
            let _ = String::new();
        }
        canvas.set_clip(None);

        let track = Rect::new(viewport.right() - 7, viewport.y, 6, viewport.h);
        self.home_scroll.draw_scrollbar(canvas, theme, track);
    }
}
