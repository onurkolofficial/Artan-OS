//! Appearance, Desktop & Quick Settings page builders.

use super::*;

impl SettingsWindow {
    pub(super) fn build_personalize_page(&self, page: usize, blocks_out: &mut Vec<Block>, x: i32, w: i32, y_out: &mut i32) {
        let mut blocks = core::mem::take(blocks_out);
        let mut y = *y_out;
        match page {
            PAGE_APPEARANCE => {
                push_section(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc.tr("settings.theme.section", "System Color Theme:"),
                    Some(self.loc.tr(
                        "settings.appearance.theme_desc",
                        "Switch the complete Artan UI theme live across all surfaces",
                    )),
                );
                let is_light = self.get("theme") == "light";
                let labels = vec![
                    self.loc.tr("settings.theme.dark", "Artan Dark"),
                    self.loc.tr("settings.theme.light", "Artan Light"),
                ];
                let actions = vec![
                    PageAction::Command(String::from("theme dark")),
                    PageAction::Command(String::from("theme light")),
                ];
                push_segmented(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_SEG_THEME,
                    self.loc.tr("settings.appearance.theme_choice", "Color Theme"),
                    self.loc.tr(
                        "settings.appearance.theme_choice_desc",
                        "Artan Dark and Artan Light palettes",
                    ),
                    IconId::Palette,
                    labels,
                    Some(if is_light { 1 } else { 0 }),
                    actions,
                );

                push_section(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc.tr("settings.appearance.wallpapers", "Wallpapers"),
                    Some(self.loc.tr(
                        "settings.appearance.wallpapers_desc",
                        "Select a desktop background from Artan OS wallpaper gallery",
                    )),
                );
                let inner_wp = (w - 30).max(132);
                let wp_cols = ((inner_wp + 10) / 142).max(1) as usize;
                let wp_rows = ((self.wallpaper_grid.items.len() + wp_cols - 1) / wp_cols).clamp(1, 3) as i32;
                let wp_h = (wp_rows * 102 + 16).max(118);
                blocks.push(Block::WallpaperGrid {
                    rect: Rect::new(x, y, w, wp_h),
                });
                y += wp_h + BLOCK_GAP;

                push_button(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_WP_BROWSE,
                    self.loc.tr("settings.appearance.wp_custom", "Custom Wallpaper Image"),
                    self.loc.tr(
                        "settings.appearance.wp_custom_desc",
                        "Choose any PNG, JPEG, WebP, GIF, or BMP image from your files",
                    ),
                    IconId::FileImage,
                    self.loc.tr("settings.appearance.wp_browse", "Browse..."),
                    ButtonVariant::Primary,
                    PageAction::BrowseWallpaper,
                );

                push_section(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc.tr("settings.appearance.accent", "Accent Color"),
                    Some(self.loc.tr(
                        "settings.appearance.accent_desc",
                        "Pick a custom highlight color or click any Artan swatch",
                    )),
                );
                let cp_h = 266;
                let reset_rect = Rect::new(x + w - 124, y + 12, 110, 32);
                blocks.push(Block::ColorPickerBox {
                    rect: Rect::new(x, y, w, cp_h),
                    reset_rect,
                });
                y += cp_h + BLOCK_GAP;

                push_section(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc.tr("settings.fx.section", "Artan UI Frosted Glass Engine:"),
                    Some(self.loc.tr(
                        "settings.fx.section_desc",
                        "Tune glass blur radius, opacity and power-saving overrides",
                    )),
                );
                let saver = self.get("power_saver") == "true";
                let save_cmd = if saver {
                    String::from("power balanced")
                } else {
                    String::from("power powersaver")
                };
                push_toggle(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_POWER_SAVER_TOG,
                    self.loc.tr(
                        "settings.fx.power_saver",
                        "Power Saver (Disable Blur, Transparency & Shadows)",
                    ),
                    self.loc.tr(
                        "settings.fx.power_saver_desc",
                        "Pause backdrop blur, glass transparency and shadows",
                    ),
                    IconId::Battery,
                    saver,
                    PageAction::Command(save_cmd),
                );
                if saver {
                    blocks.push(Block::Note {
                        rect: Rect::new(x, y, w, 24),
                        text: self.loc.tr(
                            "settings.fx.power_saver_active",
                            "Power Saver active - blur, transparency & shadows paused",
                        ),
                    });
                    y += 24 + BLOCK_GAP;
                }

                let surf_groups: [(
                    &str,
                    &str,
                    &str,
                    &str,
                    &str,
                    i32,
                    i32,
                    WidgetId,
                    WidgetId,
                    WidgetId,
                    WidgetId,
                ); 3] = [
                    (
                        "panel",
                        "settings.fx.panels",
                        "Panels",
                        "panel_blur",
                        "panel_alpha",
                        8,
                        198,
                        ID_PANEL_BLUR_DEC,
                        ID_PANEL_BLUR_INC,
                        ID_PANEL_ALPHA_DEC,
                        ID_PANEL_ALPHA_INC,
                    ),
                    (
                        "window",
                        "settings.fx.windows",
                        "Application Windows",
                        "window_blur",
                        "window_alpha",
                        10,
                        196,
                        ID_WIN_BLUR_DEC,
                        ID_WIN_BLUR_INC,
                        ID_WIN_ALPHA_DEC,
                        ID_WIN_ALPHA_INC,
                    ),
                    (
                        "launcher",
                        "settings.fx.launcher",
                        "Launcher & Start Menu",
                        "launcher_blur",
                        "launcher_alpha",
                        8,
                        214,
                        ID_LNCH_BLUR_DEC,
                        ID_LNCH_BLUR_INC,
                        ID_LNCH_ALPHA_DEC,
                        ID_LNCH_ALPHA_INC,
                    ),
                ];
                for (surf, title_key, title_def, bkey, akey, bdef, adef, b_id, _, a_id, _) in
                    surf_groups
                {
                    let group_title = self.loc.tr(title_key, title_def);
                    push_section(&mut blocks, x, w, &mut y, group_title, None);
                    let bv = self.get_i32(bkey, bdef).clamp(0, 16);
                    let av = self.get_i32(akey, adef).clamp(96, 255);
                    let cmd_b = format!("fx {} blur", surf);
                    let cmd_a = format!("fx {} alpha", surf);
                    push_slider(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        b_id,
                        self.loc.tr("settings.fx.blur_label", "Blur Radius"),
                        self.loc.tr("settings.fx.blur_desc", "Gaussian frosted glass radius (0 - 16 px)"),
                        IconId::Sliders,
                        bv,
                        0,
                        16,
                        "px",
                        &cmd_b,
                    );
                    push_slider(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        a_id,
                        self.loc.tr("settings.fx.alpha_label", "Surface Opacity"),
                        self.loc.tr("settings.fx.alpha_desc", "Glass translucency alpha (96 - 255)"),
                        IconId::Sliders,
                        av,
                        96,
                        255,
                        "",
                        &cmd_a,
                    );
                }
                let anim_on = self.get("anim") != "false";
                push_toggle(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_ANIM_TOG,
                    self.loc.tr("settings.fx.animations", "Smooth UI Animations"),
                    self.loc.tr(
                        "settings.fx.animations_desc",
                        "Enable spring and cubic easing for menus, windows, and popups",
                    ),
                    IconId::Sliders,
                    anim_on,
                    PageAction::Command(String::from(if anim_on { "anim off" } else { "anim on" })),
                );

                let rad_v = self.get_i32("radius", 14).clamp(0, 20);
                push_slider(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_SLIDER_RADIUS,
                    self.loc.tr("settings.fx.radius", "Window Corner Radius"),
                    self.loc.tr("settings.fx.radius_desc", "Rounded corner softness for Artan windows (0 - 20 px)"),
                    IconId::Sliders,
                    rad_v,
                    0,
                    20,
                    "px",
                    "fx radius",
                );

                let sh_v = self.get_i32("shadow", 14).clamp(0, 24);
                push_slider(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_SLIDER_SHADOW,
                    self.loc.tr("settings.fx.shadow", "Window Drop Shadow"),
                    self.loc.tr("settings.fx.shadow_desc", "Elevation shadow softness around windows (0 - 24 px)"),
                    IconId::Sliders,
                    sh_v,
                    0,
                    24,
                    "px",
                    "fx shadow",
                );

                push_button(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_FX_RESET,
                    self.loc.tr("settings.fx.reset", "Reset Defaults"),
                    self.loc.tr(
                        "settings.fx.reset_desc",
                        "Restore default blur and opacity values for every surface",
                    ),
                    IconId::Sliders,
                    self.loc.tr("settings.fx.reset", "Reset Defaults"),
                    ButtonVariant::Standard,
                    PageAction::Command(String::from("fx reset")),
                );
            }
            PAGE_DESKTOP => {
                push_section(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc.tr("settings.panel.section", "Panel Layout:"),
                    Some(self.loc.tr(
                        "settings.desktop.panel_desc",
                        "Choose where the Artan panels appear on screen",
                    )),
                );
                let pmode = self.get("panel");
                let labels = vec![
                    self.loc.tr("settings.panel.top", "Top Only"),
                    self.loc.tr("settings.panel.bottom", "Bottom Only"),
                    self.loc.tr("settings.panel.both", "Top + Bottom"),
                ];
                let sel = if pmode == "top" {
                    0
                } else if pmode == "bottom" {
                    1
                } else {
                    2
                };
                let actions = vec![
                    PageAction::Command(String::from("panel top")),
                    PageAction::Command(String::from("panel bottom")),
                    PageAction::Command(String::from("panel both")),
                ];
                push_segmented(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_SEG_PANEL,
                    self.loc.tr("settings.desktop.layout", "Panel Placement"),
                    self.loc.tr(
                        "settings.desktop.layout_desc",
                        "Place panels on the top edge, bottom edge or both",
                    ),
                    IconId::Sliders,
                    labels,
                    Some(sel),
                    actions,
                );

                let floating = self.get("floating") == "true";
                push_toggle(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_FLOAT_TOG,
                    self.loc.tr("settings.panel.floating", "Floating Inset Panels"),
                    self.loc.tr(
                        "settings.panel.floating_desc",
                        "Inset panels from the screen edges for a floating look",
                    ),
                    IconId::Sliders,
                    floating,
                    PageAction::Command(String::from(if floating {
                        "panel float off"
                    } else {
                        "panel float on"
                    })),
                );

                let icon_dock = self.get("dock") == "icon_only";
                push_toggle(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_DOCK_TOG,
                    self.loc.tr("settings.panel.compact_dock", "Compact Icon-Only Dockbar"),
                    self.loc.tr(
                        "settings.panel.compact_dock_desc",
                        "Show only application icons in the dockbar without text labels",
                    ),
                    IconId::Sliders,
                    icon_dock,
                    PageAction::Command(String::from(if icon_dock {
                        "panel dock title"
                    } else {
                        "panel dock icon"
                    })),
                );

                push_section(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc.tr("settings.dock.section", "Dockbar Geometry"),
                    Some(self.loc.tr(
                        "settings.dock.section_desc",
                        "Control dockbar width and icon alignment",
                    )),
                );
                let is_content = self.get("dock_width") == "content";
                let labels = vec![
                    self.loc.tr("settings.dock.full", "Full Width"),
                    self.loc.tr("settings.dock.content", "Fit Content"),
                ];
                let actions = vec![
                    PageAction::Command(String::from("panel dockwidth full")),
                    PageAction::Command(String::from("panel dockwidth content")),
                ];
                push_segmented(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_SEG_DOCK_W,
                    self.loc.tr("settings.dock.width", "Dockbar Width:"),
                    self.loc.tr(
                        "settings.dock.width_desc",
                        "Stretch across the whole edge or fit dock icon content",
                    ),
                    IconId::Sliders,
                    labels,
                    Some(if is_content { 1 } else { 0 }),
                    actions,
                );

                let align_title = if is_content {
                    self.loc
                        .tr("settings.dock.position", "Dockbar Position:")
                } else {
                    self.loc
                        .tr("settings.dock.alignment", "Dockbar Icon Alignment:")
                };
                let dalign = self.get("dock_align");
                let labels = vec![
                    self.loc.tr("settings.align.left", "Left"),
                    self.loc.tr("settings.align.center", "Center"),
                    self.loc.tr("settings.align.right", "Right"),
                ];
                let sel = if dalign == "left" {
                    0
                } else if dalign == "right" {
                    2
                } else {
                    1
                };
                let actions = vec![
                    PageAction::Command(String::from("panel dockalign left")),
                    PageAction::Command(String::from("panel dockalign center")),
                    PageAction::Command(String::from("panel dockalign right")),
                ];
                push_segmented(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_SEG_DOCK_A,
                    align_title,
                    self.loc.tr(
                        "settings.dock.align_desc",
                        "Position the dockbar along its edge",
                    ),
                    IconId::Sliders,
                    labels,
                    Some(sel),
                    actions,
                );

                push_section(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc.tr("settings.desktop.icons_section", "Desktop Icons & Launcher"),
                    Some(self.loc.tr(
                        "settings.desktop.icons_section_desc",
                        "Adjust desktop icon scale and default Start Launcher presentation",
                    )),
                );

                let dsz = self.get("desktop_icon_size");
                let dsz_sel = if dsz == "small" {
                    0
                } else if dsz == "large" {
                    2
                } else {
                    1
                };
                push_segmented(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_SEG_DESK_ICON,
                    self.loc.tr("desktop.ctx.icon_size", "Desktop Icon Size"),
                    self.loc.tr(
                        "settings.desktop.icon_size_desc",
                        "Choose Small, Medium, or Large shortcut icons on the Desktop",
                    ),
                    IconId::UiKit,
                    vec![
                        self.loc.tr("desktop.ctx.size_small", "Small"),
                        self.loc.tr("desktop.ctx.size_medium", "Medium"),
                        self.loc.tr("desktop.ctx.size_large", "Large"),
                    ],
                    Some(dsz_sel),
                    vec![
                        PageAction::Command(String::from("desktop iconsize small")),
                        PageAction::Command(String::from("desktop iconsize medium")),
                        PageAction::Command(String::from("desktop iconsize large")),
                    ],
                );

                let lmode_sel = if self.get("launcher_mode") == "fullscreen" {
                    1
                } else {
                    0
                };
                push_segmented(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_SEG_LNCH_MODE,
                    self.loc.tr("settings.desktop.launcher_mode", "Launcher Mode"),
                    self.loc.tr(
                        "settings.desktop.launcher_mode_desc",
                        "Open Start Launcher as a floating panel or full-screen overlay",
                    ),
                    IconId::ArtanLogo,
                    vec![
                        self.loc.tr("startmenu.mode.panel", "Panel Mode"),
                        self.loc.tr("startmenu.mode.fullscreen", "Full Screen"),
                    ],
                    Some(lmode_sel),
                    vec![
                        PageAction::Command(String::from("start panel")),
                        PageAction::Command(String::from("start fullscreen")),
                    ],
                );

                let lview_sel = if self.get("launcher_view") == "grid" {
                    1
                } else {
                    0
                };
                push_segmented(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_SEG_LNCH_VIEW,
                    self.loc.tr("settings.desktop.launcher_view", "Launcher Layout"),
                    self.loc.tr(
                        "settings.desktop.launcher_view_desc",
                        "Switch default Start Launcher catalog between List and Grid",
                    ),
                    IconId::ArtanLogo,
                    vec![
                        self.loc.tr("startmenu.view.list", "List"),
                        self.loc.tr("startmenu.view.grid", "Grid"),
                    ],
                    Some(lview_sel),
                    vec![
                        PageAction::Command(String::from("start list")),
                        PageAction::Command(String::from("start grid")),
                    ],
                );
            }
            PAGE_QUICK => {
                push_section(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc.tr("settings.quick.panel_section", "Quick Settings Panel"),
                    None,
                );
                let qs_fs = self.get("qs_fullscreen") == "true";
                let qs_cols = (self.get_i32("qs_columns", 2).clamp(1, 3)) as u8;
                let cfg_h = 138;
                let cfg_rect = Rect::new(x, y, w, cfg_h);
                let row1_rect = Rect::new(x, y, w, 68);
                let tog_rect = Rect::new(cfg_rect.right() - 16 - 48, y + (68 - 26) / 2, 48, 26);
                let seg_w = 136;
                let seg_rect = Rect::new(cfg_rect.right() - 16 - seg_w, y + 69 + (68 - 34) / 2, seg_w, 34);
                blocks.push(Block::QuickSettingsConfig {
                    rect: cfg_rect,
                    row1_rect,
                    tog_rect,
                    seg_rect,
                    fullscreen: qs_fs,
                    cols: qs_cols,
                });
                y += cfg_h + BLOCK_GAP + 4;

                push_section(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc.tr("settings.quick.capsule_section", "Status Capsule Indicators"),
                    Some(self.loc.tr(
                        "settings.quick.capsule_desc",
                        "Choose which indicators are visible inside the panel quick settings capsule",
                    )),
                );
                let show_bat_pct = self.get("panel_show_battery_pct") != "false";
                push_toggle(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_PANEL_BAT_PCT_TOG,
                    self.loc.tr("settings.panel.show_bat_pct", "Show Battery Percentage"),
                    self.loc.tr(
                        "settings.panel.show_bat_pct_desc",
                        "Display the battery charge percentage in the panel status capsule",
                    ),
                    IconId::Battery,
                    show_bat_pct,
                    PageAction::Command(String::from(if show_bat_pct {
                        "panel battery off"
                    } else {
                        "panel battery on"
                    })),
                );
                let show_kbd = self.get("panel_show_kbd") == "true";
                push_toggle(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_PANEL_KBD_TOG,
                    self.loc.tr("settings.panel.show_kbd", "Show Keyboard Layout Indicator"),
                    self.loc.tr(
                        "settings.panel.show_kbd_desc",
                        "Display the active keyboard layout badge in the panel status capsule",
                    ),
                    IconId::Keyboard,
                    show_kbd,
                    PageAction::Command(String::from(if show_kbd {
                        "panel kbd off"
                    } else {
                        "panel kbd on"
                    })),
                );

                push_section(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc.tr("settings.quick.section", "Shell Overlays"),
                    Some(self.loc.tr(
                        "settings.quick.subtitle",
                        "Control the Artan Shell Quick Settings and Notification Center",
                    )),
                );
                blocks.push(Block::Note {
                    rect: Rect::new(x, y, w, 24),
                    text: self.loc.tr(
                        "settings.quick.hint",
                        "Quick Settings and notifications are managed by the Artan Shell overlay.",
                    ),
                });
                y += 24 + BLOCK_GAP;
                push_button(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_QUICK_TOGGLE,
                    self.loc.tr("settings.quick.open_quick", "Quick Settings Panel"),
                    self.loc.tr(
                        "settings.quick.quick_desc",
                        "Open or close the Quick Settings overlay",
                    ),
                    IconId::Sliders,
                    self.loc.tr("settings.action.toggle", "Toggle"),
                    ButtonVariant::Primary,
                    PageAction::OpenQuick,
                );
            }
            _ => {}
        }
        *blocks_out = blocks;
        *y_out = y;
    }
}
