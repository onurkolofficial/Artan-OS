//! # Artan UI 1.0 Start Menu / Application Launcher (`kernel/src/ui/start_menu.rs`)
//!
//! Modern frosted-glass application launcher inspired by Artan 1.0 (`05-desktop-starter-1.png`):
//! - Top live search box with glowing cyan focus outline (`Uygulama, ayar veya komut ara...`),
//! - Filtered app list with icon, primary title, muted subtitle, and rounded category badge pill,
//! - Sleek bottom User Profile card (initial avatar circle, username & Admin/Standard role),
//!   quick Lock / Reboot controls, and circular crimson Power button.

use alloc::string::String;
use alloc::vec::Vec;

use crate::framebuffer::RgbColor;
use crate::security;
use crate::serial_println;
use crate::ui::animation::{modulate_alpha, Easing, ScalarTween};
use crate::ui::compositor::Compositor;
use crate::ui::effects::{self, GlassStyle};
use crate::ui::icons::{self, AppIcon, IconId};
use crate::ui::kit::{TextBox, UiContext, WidgetEvent, WidgetId};
use crate::ui::lifecycle::{AppMouseEvent, DesktopAction};
use crate::ui::panel::{
    PanelMode, BOTTOM_BAR_H, DUAL_TOP_BAR_H, PANEL_FLOAT_MARGIN_X, PANEL_FLOAT_MARGIN_Y,
    TOP_ONLY_BAR_H,
};
use crate::ui::theme::{ArtanTheme, Rect};

const ID_START_SEARCH: WidgetId = 901;

pub const START_MENU_W: i32 = 432;
pub const START_MENU_H: i32 = 528;

const MAX_VISIBLE_ITEMS: usize = 8;

struct StartEntry {
    icon: AppIcon,
    title: String,
    subtitle: String,
    category: String,
    action: DesktopAction,
}

pub enum StartMenuClick {
    ClickedOutside,
    ConsumedInside,
    Action {
        action: DesktopAction,
        close_menu: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StartHover {
    None,
    Search,
    Item(usize),
    Lock,
    Reboot,
    Power,
}

pub struct StartMenu {
    open: bool,
    reveal: ScalarTween,
    search: TextBox,
    search_ui: UiContext,
    hovered: StartHover,
}

impl StartMenu {
    pub fn new() -> Self {
        let mut search_ui = UiContext::new();
        search_ui.set_focus(Some(ID_START_SEARCH));
        Self {
            open: false,
            reveal: ScalarTween::settled(0),
            search: TextBox::new(ID_START_SEARCH, "Search apps, settings, or commands...", 48),
            search_ui,
            hovered: StartHover::None,
        }
    }

    #[inline]
    pub fn is_search_dragging(&self) -> bool {
        self.open && self.search_ui.is_pressed(ID_START_SEARCH)
    }

    pub fn clear_hover(&mut self) -> bool {
        let mut dirty = false;
        if self.hovered != StartHover::None {
            self.hovered = StartHover::None;
            dirty = true;
        }
        if self.search_ui.hovered.take().is_some() {
            dirty = true;
        }
        dirty
    }

    #[inline]
    pub const fn is_open(&self) -> bool {
        self.open
    }

    #[inline]
    pub fn is_animating(&self, now_tick: u64) -> bool {
        self.reveal.is_active(now_tick)
    }

    pub fn toggle(&mut self, now_tick: u64) {
        if self.open {
            self.close(now_tick);
        } else {
            self.open = true;
            self.search.clear();
            self.search_ui.clear_transient();
            self.search_ui.set_focus(Some(ID_START_SEARCH));
            self.hovered = StartHover::None;
            self.reveal.retarget(255, now_tick, 14, Easing::CubicOut);
            serial_println!("[START] Menu open=true");
        }
    }

    pub fn close(&mut self, now_tick: u64) {
        if self.open {
            self.open = false;
            self.search.clear();
            self.search_ui.clear_transient();
            self.hovered = StartHover::None;
            self.reveal.retarget(0, now_tick, 10, Easing::CubicIn);
            serial_println!("[START] Menu closed.");
        }
    }

    fn all_entries() -> Vec<StartEntry> {
        let mut list = Vec::new();
        let installed = crate::task::artapp::installed_apps();

        // Dynamically discovered native Ring 3 `.artapp` applications (with embedded 48x48 PNG icons).
        for pkg in &installed {
            if pkg.manifest.category.eq_ignore_ascii_case("Diagnostic")
                || pkg.manifest.category.eq_ignore_ascii_case("CLI")
                || pkg.manifest.id == "artan.installer"
            {
                continue;
            }
            list.push(StartEntry {
                icon: pkg.app_icon(),
                title: pkg.manifest.name.clone(),
                subtitle: pkg.manifest.description.clone(),
                category: pkg.manifest.category.clone(),
                action: DesktopAction::LaunchArtApp {
                    path: pkg.path.clone(),
                    args: String::new(),
                },
            });
        }

        list
    }

    fn filtered_entries(&self) -> Vec<StartEntry> {
        let all = Self::all_entries();
        let q = self.search.value.trim().to_ascii_lowercase();
        if q.is_empty() {
            return all;
        }
        all.into_iter()
            .filter(|e| {
                e.title.to_ascii_lowercase().contains(&q)
                    || e.subtitle.to_ascii_lowercase().contains(&q)
                    || e.category.to_ascii_lowercase().contains(&q)
            })
            .collect()
    }

    /// Handles typing, selection, and clipboard shortcuts inside the Start Menu search box.
    pub fn handle_key(&mut self, ch: char, now_tick: u64) -> Option<DesktopAction> {
        if !self.open {
            return None;
        }
        self.search_ui.set_focus(Some(ID_START_SEARCH));
        let sr_local = Self::search_local_rect();
        if self.search.handle_key(&mut self.search_ui, sr_local, ch) == WidgetEvent::Submitted {
            let first = self.filtered_entries().into_iter().next().map(|e| e.action);
            if let Some(act) = first {
                self.close(now_tick);
                return Some(act);
            }
        }
        None
    }

    pub fn bounds(&self, panel_mode: PanelMode, floating: bool, _screen_w: i32, screen_h: i32) -> Rect {
        let x = if floating { PANEL_FLOAT_MARGIN_X } else { 8 };
        let fy = if floating { PANEL_FLOAT_MARGIN_Y } else { 0 };
        let y = match panel_mode {
            PanelMode::TopOnly => TOP_ONLY_BAR_H + fy + 8,
            PanelMode::TopAndBottom => DUAL_TOP_BAR_H + fy + 8,
            PanelMode::BottomOnly => (screen_h - BOTTOM_BAR_H - fy - START_MENU_H - 8).max(8),
        };
        Rect::new(x, y, START_MENU_W, START_MENU_H)
    }

    fn search_local_rect() -> Rect {
        Rect::new(14, 14, START_MENU_W - 28, 34)
    }

    fn search_rect(menu: Rect) -> Rect {
        Rect::new(menu.x + 14, menu.y + 14, menu.w - 28, 34)
    }

    fn item_rect(menu: Rect, idx: usize) -> Rect {
        Rect::new(menu.x + 14, menu.y + 58 + (idx as i32) * 48, menu.w - 28, 43)
    }

    fn footer_rect(menu: Rect) -> Rect {
        Rect::new(menu.x + 14, menu.bottom() - 62, menu.w - 28, 48)
    }

    fn power_btn_rect(menu: Rect) -> Rect {
        let f = Self::footer_rect(menu);
        Rect::new(f.right() - 40, f.y + 8, 32, 32)
    }

    fn reboot_btn_rect(menu: Rect) -> Rect {
        let f = Self::footer_rect(menu);
        Rect::new(f.right() - 78, f.y + 8, 32, 32)
    }

    fn lock_btn_rect(menu: Rect) -> Rect {
        let f = Self::footer_rect(menu);
        Rect::new(f.right() - 116, f.y + 8, 32, 32)
    }

    /// Tracks live pointer hover across search bar, filtered app rows, and footer buttons.
    pub fn on_mouse_move(
        &mut self,
        mx: i32,
        my: i32,
        panel_mode: PanelMode,
        floating: bool,
        screen_w: i32,
        screen_h: i32,
    ) -> bool {
        if !self.open {
            return self.clear_hover();
        }
        let menu = self.bounds(panel_mode, floating, screen_w, screen_h);
        let mut next = StartHover::None;
        if menu.contains(mx, my) {
            if Self::search_rect(menu).contains(mx, my) {
                next = StartHover::Search;
            } else if Self::power_btn_rect(menu).contains(mx, my) {
                next = StartHover::Power;
            } else if Self::reboot_btn_rect(menu).contains(mx, my) {
                next = StartHover::Reboot;
            } else if Self::lock_btn_rect(menu).contains(mx, my) {
                next = StartHover::Lock;
            } else {
                let count = self.filtered_entries().len().min(MAX_VISIBLE_ITEMS);
                for vis_idx in 0..count {
                    if Self::item_rect(menu, vis_idx).contains(mx, my) {
                        next = StartHover::Item(vis_idx);
                        break;
                    }
                }
            }
        }
        let mut dirty = false;
        if next != self.hovered {
            self.hovered = next;
            dirty = true;
        }
        self.search_ui.begin_mouse();
        let ev = AppMouseEvent {
            x: mx - menu.x,
            y: my - menu.y,
            client_w: menu.w,
            client_h: menu.h,
            left_pressed: false,
            left_held: false,
            left_released: false,
            right_pressed: false,
            scroll_y: 0,
        };
        let _ = self.search.handle_mouse(&mut self.search_ui, Self::search_local_rect(), ev);
        if self.search_ui.end_mouse(false) {
            dirty = true;
        }
        dirty
    }

    /// Continues or finishes a mouse drag text-selection inside the Start Menu search box.
    #[allow(clippy::too_many_arguments)]
    pub fn handle_search_drag(
        &mut self,
        mx: i32,
        my: i32,
        left_held: bool,
        left_released: bool,
        panel_mode: PanelMode,
        floating: bool,
        screen_w: i32,
        screen_h: i32,
    ) -> bool {
        if !self.open {
            return false;
        }
        let menu = self.bounds(panel_mode, floating, screen_w, screen_h);
        self.search_ui.begin_mouse();
        let ev = AppMouseEvent {
            x: mx - menu.x,
            y: my - menu.y,
            client_w: menu.w,
            client_h: menu.h,
            left_pressed: false,
            left_held,
            left_released,
            right_pressed: false,
            scroll_y: 0,
        };
        let _ = self.search.handle_mouse(&mut self.search_ui, Self::search_local_rect(), ev);
        self.search_ui.end_mouse(left_released)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn handle_click(
        &mut self,
        mx: i32,
        my: i32,
        panel_mode: PanelMode,
        floating: bool,
        screen_w: i32,
        screen_h: i32,
        _current_theme: &ArtanTheme,
    ) -> StartMenuClick {
        let menu = self.bounds(panel_mode, floating, screen_w, screen_h);
        if !menu.contains(mx, my) {
            return StartMenuClick::ClickedOutside;
        }

        if Self::search_rect(menu).contains(mx, my) {
            self.search_ui.begin_mouse();
            let ev = AppMouseEvent {
                x: mx - menu.x,
                y: my - menu.y,
                client_w: menu.w,
                client_h: menu.h,
                left_pressed: true,
                left_held: true,
                left_released: false,
                right_pressed: false,
                scroll_y: 0,
            };
            let _ = self.search.handle_mouse(&mut self.search_ui, Self::search_local_rect(), ev);
            let _ = self.search_ui.end_mouse(false);
            return StartMenuClick::ConsumedInside;
        }

        let entries = self.filtered_entries();
        for (vis_idx, entry) in entries.into_iter().take(MAX_VISIBLE_ITEMS).enumerate() {
            if Self::item_rect(menu, vis_idx).contains(mx, my) {
                return StartMenuClick::Action {
                    action: entry.action,
                    close_menu: true,
                };
            }
        }

        if Self::lock_btn_rect(menu).contains(mx, my) {
            return StartMenuClick::Action {
                action: DesktopAction::LockSession,
                close_menu: true,
            };
        }
        if Self::reboot_btn_rect(menu).contains(mx, my) {
            return StartMenuClick::Action {
                action: DesktopAction::PowerReboot,
                close_menu: true,
            };
        }
        if Self::power_btn_rect(menu).contains(mx, my) {
            return StartMenuClick::Action {
                action: DesktopAction::PowerShutdown,
                close_menu: true,
            };
        }

        StartMenuClick::ConsumedInside
    }

    pub fn render(
        &self,
        comp: &mut Compositor,
        theme: &ArtanTheme,
        panel_mode: PanelMode,
        floating: bool,
        now_tick: u64,
    ) {
        let op_i32 = self.reveal.value(now_tick).clamp(0, 255);
        if op_i32 <= 4 {
            return;
        }
        let op = op_i32 as u8;

        let base = self.bounds(panel_mode, floating, comp.width(), comp.height());
        let slide_px = ((255 - op_i32) * 14) / 255;
        let anim_y = match panel_mode {
            PanelMode::BottomOnly => base.y + slide_px,
            PanelMode::TopOnly | PanelMode::TopAndBottom => base.y - slide_px,
        };
        let menu = Rect::new(base.x, anim_y, base.w, base.h);

        let fx = effects::config();
        let mut glass = GlassStyle::popup_menu(theme.surface, theme.border_inactive, theme.is_light());
        glass.corner_radius = 14;
        glass.tint_alpha = modulate_alpha(glass.tint_alpha, op);
        glass.border_alpha = modulate_alpha(glass.border_alpha, op);
        glass.highlight_alpha = modulate_alpha(glass.highlight_alpha, op);

        comp.draw_soft_shadow(
            menu.x,
            menu.y,
            menu.w,
            menu.h,
            14,
            (fx.shadow_spread as i32).max(12),
            modulate_alpha(theme.shadow_focused, op),
        );
        comp.draw_glass_surface(menu.x, menu.y, menu.w, menu.h, glass);

        // 1. Sleek Top Search Bar (`TextBox` with full click/double-click/triple-click/drag selection!)
        let sr = Self::search_rect(menu);
        if op >= 96 {
            self.search.render(
                comp,
                theme,
                &self.search_ui,
                Self::search_local_rect(),
                menu.x,
                menu.y,
                true,
                now_tick,
            );
        } else {
            comp.fill_rounded_rect_alpha(sr.x, sr.y, sr.w, sr.h, 8, theme.canvas, modulate_alpha(215, op));
        }

        // 2. Filtered Application List with Category Pills & crisp hover glow
        let entries = self.filtered_entries();
        for (vis_idx, entry) in entries.iter().take(MAX_VISIBLE_ITEMS).enumerate() {
            let r = Self::item_rect(menu, vis_idx);
            let is_hovered = self.hovered == StartHover::Item(vis_idx);
            let is_top_match = vis_idx == 0 && !self.search.value.is_empty();
            if is_hovered {
                comp.fill_rounded_rect_alpha(
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    9,
                    theme.accent,
                    modulate_alpha(58, op),
                );
                comp.stroke_rounded_rect_alpha(
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    9,
                    theme.border_active,
                    modulate_alpha(235, op),
                );
            } else {
                comp.fill_rounded_rect_alpha(
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    9,
                    theme.surface_alt,
                    modulate_alpha(if is_top_match { 195 } else { 118 }, op),
                );
                if is_top_match && op >= 100 {
                    comp.stroke_rounded_rect_alpha(r.x, r.y, r.w, r.h, 9, theme.accent, modulate_alpha(210, op));
                }
            }
            icons::draw_app_icon(comp, theme, entry.icon, r.x + 10, r.y + 8, 26, op);
            if op >= 96 {
                let cat_w = Compositor::measure_text_px(&entry.category) + 18;
                let cat_x = r.right() - cat_w - 8;
                comp.fill_rounded_rect_alpha(
                    cat_x,
                    r.y + 10,
                    cat_w,
                    22,
                    10,
                    theme.surface_recessed,
                    modulate_alpha(210, op),
                );
                comp.draw_text_clipped(
                    cat_x + 9,
                    r.y + 13,
                    &entry.category,
                    theme.text_muted,
                    cat_w - 12,
                );
                let text_lim = (cat_x - (r.x + 48) - 8).max(40);
                comp.draw_text_clipped(r.x + 48, r.y + 5, &entry.title, theme.text_primary, text_lim);
                comp.draw_text_clipped(r.x + 48, r.y + 22, &entry.subtitle, theme.text_muted, text_lim);
            }
        }

        // 3. Sleek Bottom User Profile Card + Circular Crimson Power Button (`05-desktop-starter-1.png`)
        let fr = Self::footer_rect(menu);
        comp.fill_rounded_rect_alpha(
            fr.x,
            fr.y,
            fr.w,
            fr.h,
            12,
            theme.surface_recessed,
            modulate_alpha(220, op),
        );
        comp.stroke_rounded_rect_alpha(
            fr.x,
            fr.y,
            fr.w,
            fr.h,
            12,
            theme.border_inactive,
            modulate_alpha(135, op),
        );

        let user = security::active_user();
        // User initial avatar badge
        comp.fill_rounded_rect_alpha(fr.x + 10, fr.y + 8, 32, 32, 16, theme.surface_alt, modulate_alpha(235, op));
        if op >= 96 {
            let init = user.username.chars().next().unwrap_or('A').to_ascii_uppercase();
            let mut ibuf = [0u8; 4];
            let istr = init.encode_utf8(&mut ibuf);
            let iw = Compositor::measure_text_px(istr);
            comp.draw_text_clipped(fr.x + 10 + (32 - iw) / 2, fr.y + 16, istr, theme.accent, 24);
            comp.draw_text_clipped(fr.x + 52, fr.y + 7, &user.username, theme.text_primary, 180);
            comp.draw_text_clipped(fr.x + 52, fr.y + 25, user.role.label(), theme.text_muted, 180);
        }

        let lck = Self::lock_btn_rect(menu);
        let lck_hov = self.hovered == StartHover::Lock;
        comp.fill_rounded_rect_alpha(
            lck.x,
            lck.y,
            lck.w,
            lck.h,
            16,
            if lck_hov { theme.accent } else { theme.surface_alt },
            modulate_alpha(if lck_hov { 84 } else { 220 }, op),
        );
        if lck_hov {
            comp.stroke_rounded_rect_alpha(lck.x, lck.y, lck.w, lck.h, 16, theme.border_active, modulate_alpha(240, op));
        }
        icons::draw_icon(comp, theme, IconId::Lock, lck.x + 8, lck.y + 8, 16, op);

        let reb = Self::reboot_btn_rect(menu);
        let reb_hov = self.hovered == StartHover::Reboot;
        comp.fill_rounded_rect_alpha(
            reb.x,
            reb.y,
            reb.w,
            reb.h,
            16,
            if reb_hov { theme.accent } else { theme.surface_alt },
            modulate_alpha(if reb_hov { 84 } else { 220 }, op),
        );
        if reb_hov {
            comp.stroke_rounded_rect_alpha(reb.x, reb.y, reb.w, reb.h, 16, theme.border_active, modulate_alpha(240, op));
        }
        icons::draw_icon(comp, theme, IconId::Reboot, reb.x + 8, reb.y + 8, 16, op);

        let pwr = Self::power_btn_rect(menu);
        let pwr_hov = self.hovered == StartHover::Power;
        if pwr_hov {
            comp.stroke_rounded_rect_alpha(
                pwr.x - 1,
                pwr.y - 1,
                pwr.w + 2,
                pwr.h + 2,
                17,
                RgbColor::new(255, 165, 165),
                modulate_alpha(150, op),
            );
        }
        comp.fill_rounded_rect_alpha(
            pwr.x,
            pwr.y,
            pwr.w,
            pwr.h,
            16,
            if pwr_hov { RgbColor::new(248, 113, 113) } else { theme.danger_red },
            modulate_alpha(250, op),
        );
        if pwr_hov {
            comp.stroke_rounded_rect_alpha(
                pwr.x,
                pwr.y,
                pwr.w,
                pwr.h,
                16,
                RgbColor::new(255, 200, 200),
                modulate_alpha(240, op),
            );
        }
        icons::draw_icon(comp, theme, IconId::PowerOff, pwr.x + 8, pwr.y + 8, 16, op);
    }
}
