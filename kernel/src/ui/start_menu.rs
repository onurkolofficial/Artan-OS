//! # Artan UI Start Menu Overlay (`kernel/src/ui/start_menu.rs`)
//!
//! Renders and hit-tests the frosted-glass **Artan Start Menu** (`Layer 4` overlay),
//! anchored dynamically to the `ARTAN OS` brand button across all three panel
//! modes (`TopOnly`, `BottomOnly`, `TopAndBottom`).
//!
//! ## Phase 7D Animations
//! Uses [`ScalarTween`] (`CubicOut` on open, `CubicIn` on close) to slide the menu
//! smoothly out from the panel bar while modulating frosted-glass translucency and shadow!

use alloc::string::String;

use crate::framebuffer::RgbColor;
use crate::serial_println;
use crate::ui::animation::{modulate_alpha, Easing, ScalarTween};
use crate::ui::compositor::{Compositor, UI_CHAR_W};
use crate::ui::effects::{self, GlassStyle};
use crate::ui::image::ImageBuffer;
use crate::ui::lifecycle::{BuiltinAppKind, DesktopAction};
use crate::ui::panel::{
    PanelMode, BOTTOM_BAR_H, DUAL_TOP_BAR_H, PANEL_FLOAT_MARGIN_X, PANEL_FLOAT_MARGIN_Y,
    TOP_ONLY_BAR_H,
};
use crate::ui::theme::{ArtanTheme, Rect};

/// Width of the frosted-glass Start Menu popup in pixels.
pub const START_MENU_W: i32 = 344;

/// Height of the frosted-glass Start Menu popup in pixels.
pub const START_MENU_H: i32 = 434;

struct MenuEntrySpec {
    badge: &'static str,
    title: &'static str,
    subtitle: &'static str,
}

const MENU_ENTRIES: [MenuEntrySpec; 6] = [
    MenuEntrySpec {
        badge: ">_",
        title: "Artan Terminal",
        subtitle: "Komut kabugu ve Ring 3 calistirici",
    },
    MenuEntrySpec {
        badge: "DY",
        title: "Dosya Yoneticisi",
        subtitle: "Disk dizinleri ve gorsel onizleme",
    },
    MenuEntrySpec {
        badge: "SI",
        title: "Sistem Izleyici",
        subtitle: "RAM, cekirdek heap ve gorevler",
    },
    MenuEntrySpec {
        badge: "GD",
        title: "Gorunum ve Duvar Kagidi",
        subtitle: "Tema, panel, efektler ve arka plan",
    },
    MenuEntrySpec {
        badge: "UI",
        title: "Artan UI Bilesenleri",
        subtitle: "Buton, metin, kaydirici ve liste vitrini",
    },
    MenuEntrySpec {
        badge: "NT",
        title: "Artan Notlar (note.elf)",
        subtitle: "Kalici kullanici not defteri araci",
    },
];

/// Interactive result of a mouse click while the Start Menu is open.
pub enum StartMenuClick {
    /// Click landed outside the Start Menu -> close menu and let caller process click if needed.
    ClickedOutside,
    /// Click landed on non-interactive menu glass -> keep menu open, consume click.
    ConsumedInside,
    /// User selected a launcher, theme toggle, or power button -> execute action!
    Action {
        action: DesktopAction,
        close_menu: bool,
    },
}

/// Manages open/closed state, slide/fade tweening, `logo.png` asset, hit-testing, and rendering.
pub struct StartMenu {
    open: bool,
    reveal: ScalarTween,
    logo: Option<ImageBuffer>,
}

impl StartMenu {
    /// Loads `/System/ui/Images/logo.png` (`214x64` -> anti-aliased `107x32` RGBA) and starts closed.
    pub fn new() -> Self {
        let logo = match ImageBuffer::load_from_vfs("/System/ui/Images/logo.png") {
            Ok(raw) => {
                serial_println!(
                    "[UI] Decoded '/System/ui/Images/logo.png' ({}x{} PNG, alpha={}).",
                    raw.orig_width,
                    raw.orig_height,
                    raw.has_alpha
                );
                Some(raw.scale_smooth(107, 32))
            }
            Err(err) => {
                serial_println!("[UI] Warning: could not load logo.png ({})", err);
                None
            }
        };
        Self {
            open: false,
            reveal: ScalarTween::settled(0),
            logo,
        }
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
            self.reveal.retarget(255, now_tick, 16, Easing::CubicOut);
            serial_println!("[START] Menu open=true");
        }
    }

    pub fn close(&mut self, now_tick: u64) {
        if self.open {
            self.open = false;
            self.reveal.retarget(0, now_tick, 12, Easing::CubicIn);
            serial_println!("[START] Menu closed.");
        }
    }

    /// Computes the resting outer bounds of the Start Menu anchored to the active panel bar.
    pub fn bounds(&self, panel_mode: PanelMode, floating: bool, _screen_w: i32, screen_h: i32) -> Rect {
        let x = if floating { PANEL_FLOAT_MARGIN_X } else { 8 };
        let fy = if floating { PANEL_FLOAT_MARGIN_Y } else { 0 };
        let y = match panel_mode {
            PanelMode::TopOnly => TOP_ONLY_BAR_H + fy + 6,
            PanelMode::TopAndBottom => DUAL_TOP_BAR_H + fy + 6,
            PanelMode::BottomOnly => (screen_h - BOTTOM_BAR_H - fy - START_MENU_H - 6).max(6),
        };
        Rect::new(x, y, START_MENU_W, START_MENU_H)
    }

    fn theme_toggle_rect(menu: Rect) -> Rect {
        Rect::new(menu.right() - 122, menu.y + 18, 110, 28)
    }

    fn item_rect(menu: Rect, idx: usize) -> Rect {
        Rect::new(menu.x + 12, menu.y + 68 + (idx as i32) * 50, menu.w - 24, 44)
    }

    fn reboot_btn_rect(menu: Rect) -> Rect {
        let bw = (menu.w - 32) / 2;
        Rect::new(menu.x + 12, menu.bottom() - 46, bw, 34)
    }

    fn shutdown_btn_rect(menu: Rect) -> Rect {
        let bw = (menu.w - 32) / 2;
        Rect::new(menu.x + 20 + bw, menu.bottom() - 46, bw, 34)
    }

    /// Hit-tests a left mouse click at `(mx, my)` when `self.is_open()` is `true`.
    #[allow(clippy::too_many_arguments)]
    pub fn handle_click(
        &self,
        mx: i32,
        my: i32,
        panel_mode: PanelMode,
        floating: bool,
        screen_w: i32,
        screen_h: i32,
        current_theme: &ArtanTheme,
    ) -> StartMenuClick {
        let menu = self.bounds(panel_mode, floating, screen_w, screen_h);
        if !menu.contains(mx, my) {
            return StartMenuClick::ClickedOutside;
        }

        if Self::theme_toggle_rect(menu).contains(mx, my) {
            return StartMenuClick::Action {
                action: DesktopAction::SetThemeMode(current_theme.mode.toggle()),
                close_menu: false,
            };
        }

        for idx in 0..MENU_ENTRIES.len() {
            if Self::item_rect(menu, idx).contains(mx, my) {
                let action = match idx {
                    0 => DesktopAction::SpawnApp(BuiltinAppKind::Terminal),
                    1 => DesktopAction::SpawnApp(BuiltinAppKind::FileManager),
                    2 => DesktopAction::SpawnApp(BuiltinAppKind::SystemMonitor),
                    3 => DesktopAction::SpawnApp(BuiltinAppKind::Appearance),
                    4 => DesktopAction::SpawnApp(BuiltinAppKind::UiKitDemo),
                    _ => DesktopAction::RunElfInTerminal {
                        path: String::from("/Artan/Apps/note.elf"),
                        args: String::new(),
                    },
                };
                return StartMenuClick::Action {
                    action,
                    close_menu: true,
                };
            }
        }

        if Self::reboot_btn_rect(menu).contains(mx, my) {
            return StartMenuClick::Action {
                action: DesktopAction::PowerReboot,
                close_menu: true,
            };
        }
        if Self::shutdown_btn_rect(menu).contains(mx, my) {
            return StartMenuClick::Action {
                action: DesktopAction::PowerShutdown,
                close_menu: true,
            };
        }

        StartMenuClick::ConsumedInside
    }

    /// Renders the animated frosted-glass Start Menu overlay (`open` or fading out).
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
        let slide_px = ((255 - op_i32) * 18) / 255;
        let anim_y = match panel_mode {
            PanelMode::BottomOnly => base.y + slide_px,
            PanelMode::TopOnly | PanelMode::TopAndBottom => base.y - slide_px,
        };
        let menu = Rect::new(base.x, anim_y, base.w, base.h);

        let fx = effects::config();
        let mut glass = GlassStyle::popup_menu(theme.surface, theme.border_active, theme.is_light());
        glass.tint_alpha = modulate_alpha(glass.tint_alpha, op);
        glass.border_alpha = modulate_alpha(glass.border_alpha, op);
        glass.highlight_alpha = modulate_alpha(glass.highlight_alpha, op);

        comp.draw_soft_shadow(
            menu.x,
            menu.y,
            menu.w,
            menu.h,
            glass.corner_radius,
            (fx.shadow_spread as i32).max(8),
            modulate_alpha(theme.shadow_focused, op),
        );
        comp.draw_glass_surface(menu.x, menu.y, menu.w, menu.h, glass);

        // Deep royal-navy brand header banner
        comp.fill_rounded_rect_alpha(
            menu.x + 12,
            menu.y + 12,
            menu.w - 24,
            44,
            7,
            RgbColor::new(16, 26, 44),
            modulate_alpha(232, op),
        );
        if let Some(logo) = &self.logo {
            comp.blit_image(logo, menu.x + 20, menu.y + 18, op);
        } else if op >= 96 {
            comp.draw_text_clipped(
                menu.x + 22,
                menu.y + 26,
                "ARTAN OS",
                RgbColor::new(255, 255, 255),
                120,
            );
        }

        let tbtn = Self::theme_toggle_rect(menu);
        comp.fill_rounded_rect_alpha(
            tbtn.x,
            tbtn.y,
            tbtn.w,
            tbtn.h,
            5,
            theme.accent,
            modulate_alpha(232, op),
        );
        if op >= 96 {
            let toggle_label = if theme.is_light() {
                "Koyu Tema"
            } else {
                "Aydinlik"
            };
            let tlw = (toggle_label.len() as i32) * UI_CHAR_W;
            comp.draw_text_clipped(
                tbtn.x + ((tbtn.w - tlw) / 2).max(6),
                tbtn.y + 6,
                toggle_label,
                RgbColor::new(255, 255, 255),
                tbtn.w - 8,
            );
        }

        for (idx, spec) in MENU_ENTRIES.iter().enumerate() {
            let r = Self::item_rect(menu, idx);
            comp.fill_rounded_rect_alpha(
                r.x,
                r.y,
                r.w,
                r.h,
                6,
                theme.surface_alt,
                modulate_alpha(205, op),
            );
            if op >= 120 {
                comp.stroke_rect(r.x, r.y, r.w, r.h, theme.border_inactive);
            }

            let badge_bg = match idx {
                0 => theme.accent,
                1 => RgbColor::new(24, 132, 198),
                2 => RgbColor::new(28, 150, 82),
                3 => RgbColor::new(146, 84, 222),
                4 => RgbColor::new(22, 156, 168),
                _ => RgbColor::new(204, 126, 28),
            };
            comp.fill_rounded_rect_alpha(
                r.x + 8,
                r.y + 7,
                32,
                30,
                5,
                badge_bg,
                modulate_alpha(235, op),
            );
            if op >= 96 {
                comp.draw_text_clipped(
                    r.x + 15,
                    r.y + 14,
                    spec.badge,
                    RgbColor::new(255, 255, 255),
                    22,
                );
                comp.draw_text_clipped(r.x + 48, r.y + 5, spec.title, theme.text_primary, r.w - 56);
                comp.draw_text_clipped(
                    r.x + 48,
                    r.y + 23,
                    spec.subtitle,
                    theme.text_muted,
                    r.w - 56,
                );
            }
        }

        comp.fill_rect_alpha(
            menu.x + 14,
            menu.bottom() - 56,
            menu.w - 28,
            1,
            theme.border_inactive,
            modulate_alpha(200, op),
        );

        let reb = Self::reboot_btn_rect(menu);
        comp.fill_rounded_rect_alpha(
            reb.x,
            reb.y,
            reb.w,
            reb.h,
            6,
            RgbColor::new(42, 92, 156),
            modulate_alpha(228, op),
        );
        let sht = Self::shutdown_btn_rect(menu);
        comp.fill_rounded_rect_alpha(
            sht.x,
            sht.y,
            sht.w,
            sht.h,
            6,
            theme.danger_red,
            modulate_alpha(236, op),
        );

        if op >= 96 {
            let reb_lbl = "Yeniden Baslat";
            let rlw = (reb_lbl.len() as i32) * UI_CHAR_W;
            comp.draw_text_clipped(
                reb.x + ((reb.w - rlw) / 2).max(6),
                reb.y + 9,
                reb_lbl,
                RgbColor::new(255, 255, 255),
                reb.w - 8,
            );

            let sht_lbl = "Sistemi Kapat";
            let slw = (sht_lbl.len() as i32) * UI_CHAR_W;
            comp.draw_text_clipped(
                sht.x + ((sht.w - slw) / 2).max(6),
                sht.y + 9,
                sht_lbl,
                RgbColor::new(255, 255, 255),
                sht.w - 8,
            );
        }
    }
}
