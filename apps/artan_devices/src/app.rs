use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan::locale::LocaleCatalog;
use libartan::settings::AppSettings;
use libartan_ui::{
    ctrl_held, keys, AppHandler, AppRouter, ArtanApp, ArtanWindow, Canvas, ContextMenuState,
    CsdState, DragRegionState, ListView, NumberInput, PointerEvent, ScrollState, SelectBox,
    TextInput, Theme, UiState, ViewTree, WidgetEvent, WindowConfig,
};

use crate::id;
use crate::layouts::device_layout::DeviceLayout;
use crate::models::device_model::*;
use crate::views::detail_view::{self, DetailAction};
use crate::views::settings_view;

pub(crate) struct DevicesWindow {
    pub(crate) ui: UiState,
    pub(crate) csd: CsdState,
    pub(crate) drag: DragRegionState,
    pub(crate) ctx_menu: ContextMenuState,
    pub(crate) filter: TextInput,
    pub(crate) list: ListView,
    pub(crate) loc: LocaleCatalog,
    pub(crate) settings_store: AppSettings,
    pub(crate) prefs: DevicePrefs,
    pub(crate) settings_open: bool,
    pub(crate) settings_cat: DeviceSettingsCat,
    pub(crate) settings_scroll: ScrollState,
    pub(crate) sidebar_scroll: ScrollState,
    pub(crate) overview_scroll: ScrollState,
    pub(crate) inspector_scroll: ScrollState,
    pub(crate) sel_startup: SelectBox,
    pub(crate) num_refresh_secs: NumberInput,
    pub(crate) detail_open: bool,
    pub(crate) detail_entry_idx: Option<usize>,
    pub(crate) detail_state: DetailLiveState,
    pub(crate) detail_scroll: ScrollState,
    pub(crate) detail_feedback: String,
    pub(crate) num_audio_vol: NumberInput,
    pub(crate) num_mic_vol: NumberInput,
    pub(crate) num_brightness: NumberInput,
    pub(crate) sel_disp_res: SelectBox,
    pub(crate) sel_kbd: SelectBox,
    pub(crate) section: DeviceSection,
    pub(crate) overview: HardwareOverview,
    pub(crate) raw_lines: Vec<String>,
    pub(crate) entries: Vec<DeviceEntry>,
    pub(crate) visible_indices: Vec<usize>,
    pub(crate) selected: Option<usize>,
    pub(crate) status: String,
    pub(crate) last_auto_refresh_ms: u64,
    pub(crate) width: i32,
    pub(crate) height: i32,
    pub(crate) router: AppRouter<DeviceSection>,
    pub(crate) tree: ViewTree,
}

impl DevicesWindow {
    fn new() -> Self {
        let loc = LocaleCatalog::for_current_app("artan.devices");
        let settings_store = AppSettings::load("artan.devices");
        let prefs = DevicePrefs::load(&settings_store);
        let init_sec = prefs.startup_section();

        let mut filter = TextInput::new(
            &loc.tr("devices.filter", "Filter devices, PCI IDs, drivers..."),
        )
        .with_max_len(48);
        filter.leading_icon = Some("search");
        filter.show_clear_btn = true;

        let empty_txt = loc.tr("devices.empty", "No matching hardware entries");
        let sync_txt = loc.tr("devices.synced", "Hardware inventory synchronized");
        let row_h = if prefs.compact_rows { 36 } else { 46 };
        let list = ListView::new()
            .with_empty_text(&empty_txt)
            .with_row_height(row_h);
        let sel_startup = SelectBox::new(prefs.startup_section_idx);
        let num_refresh_secs = NumberInput::new(prefs.refresh_secs, 1, 30)
            .with_step(1)
            .with_suffix("s");
        let num_audio_vol = NumberInput::new(75, 0, 100).with_step(5).with_suffix("%");
        let num_mic_vol = NumberInput::new(80, 0, 100).with_step(5).with_suffix("%");
        let num_brightness = NumberInput::new(100, 40, 100).with_step(5).with_suffix("%");

        let mut s = Self {
            ui: UiState::new(),
            csd: CsdState::new(),
            drag: DragRegionState::new(),
            ctx_menu: ContextMenuState::new(),
            filter,
            list,
            loc,
            settings_store,
            prefs,
            settings_open: false,
            settings_cat: DeviceSettingsCat::General,
            settings_scroll: ScrollState::new(),
            sidebar_scroll: ScrollState::new(),
            overview_scroll: ScrollState::new(),
            inspector_scroll: ScrollState::new(),
            sel_startup,
            num_refresh_secs,
            detail_open: false,
            detail_entry_idx: None,
            detail_state: DetailLiveState::default(),
            detail_scroll: ScrollState::new(),
            detail_feedback: String::new(),
            num_audio_vol,
            num_mic_vol,
            num_brightness,
            sel_disp_res: SelectBox::new(5),
            sel_kbd: SelectBox::new(0),
            section: init_sec,
            overview: HardwareOverview::default(),
            raw_lines: Vec::new(),
            entries: Vec::new(),
            visible_indices: Vec::new(),
            selected: None,
            status: sync_txt,
            last_auto_refresh_ms: 0,
            width: 900,
            height: 580,
            router: AppRouter::new(init_sec),
            tree: ViewTree::new(),
        };
        s.reload_all();
        s
    }

    pub(crate) fn rebuild_layout(&mut self) {
        DeviceLayout::build(&mut self.tree, self.width, self.height);
    }
}

impl AppHandler for DevicesWindow {
    fn onCreate(&mut self, win: &mut ArtanWindow) {
        self.width = win.width();
        self.height = win.height();
        self.rebuild_layout();
        win.setTitle(&self.loc.tr("devices.title", "Hardware Manager"));
    }

    fn onLanguageChanged(&mut self, win: &mut ArtanWindow) {
        self.loc.reload();
        self.filter.placeholder = self
            .loc
            .tr("devices.filter", "Filter devices, PCI IDs, drivers...");
        win.setTitle(&self.loc.tr("devices.title", "Hardware Manager"));
    }

    fn onResize(&mut self, _win: &mut ArtanWindow, width: i32, height: i32) {
        self.width = width.max(720);
        self.height = height.max(460);
        self.rebuild_layout();
    }

    fn onTick(&mut self, _win: &mut ArtanWindow, now_ms: u64) -> bool {
        if self.prefs.auto_refresh && !self.settings_open && !self.detail_open {
            let interval = (self.prefs.refresh_secs.clamp(1, 30) as u64) * 1000;
            if self.last_auto_refresh_ms == 0 {
                self.last_auto_refresh_ms = now_ms;
                return false;
            }
            if now_ms.saturating_sub(self.last_auto_refresh_ms) >= interval {
                self.last_auto_refresh_ms = now_ms;
                self.reload_all();
                return true;
            }
        }
        false
    }

    fn onMouseMove(&mut self, win: &mut ArtanWindow, x: i32, y: i32, _left_held: bool) -> bool {
        self.dispatch_pointer(win, PointerEvent::Move { x, y })
    }

    fn onMouseDown(&mut self, win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {
        self.dispatch_pointer(win, PointerEvent::Down { x, y, button })
    }

    fn onMouseUp(&mut self, win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {
        self.dispatch_pointer(win, PointerEvent::Up { x, y, button })
    }

    fn onMouseScroll(&mut self, _win: &mut ArtanWindow, x: i32, y: i32, delta_y: i32) -> bool {
        if self.settings_open {
            let area = self.settings_area();
            let (dirty, changed) = settings_view::scroll_settings_wheel(
                area,
                self.settings_cat,
                &mut self.prefs,
                &mut self.sel_startup,
                &mut self.num_refresh_secs,
                &mut self.settings_scroll,
                x,
                y,
                delta_y,
            );
            if changed {
                self.save_prefs();
            }
            return dirty;
        }
        if self.detail_open {
            if let Some(idx) = self.detail_entry_idx {
                if idx < self.entries.len() {
                    let area = self.detail_area();
                    let (dirty, action) = detail_view::scroll_detail_wheel(
                        area,
                        &self.entries[idx],
                        &mut self.detail_state,
                        &self.prefs,
                        &self.detail_feedback,
                        &mut self.detail_scroll,
                        &mut self.num_audio_vol,
                        &mut self.num_mic_vol,
                        &mut self.num_brightness,
                        &mut self.sel_disp_res,
                        &mut self.sel_kbd,
                        x,
                        y,
                        delta_y,
                    );
                    if !matches!(action, DetailAction::None) {
                        self.apply_detail_action(action);
                        return true;
                    }
                    return dirty;
                }
            }
            return false;
        }

        // Left Sidebar wheel scroll
        let side = self.tree.rectOf(id::SIDEBAR);
        if side.contains(x, y) {
            let vp = self.sidebar_viewport();
            self.sidebar_scroll
                .set_bounds(Self::sidebar_content_h(), vp.h);
            return self.sidebar_scroll.scroll_wheel(delta_y, 38);
        }

        if self.section == DeviceSection::Overview {
            let (_, _, _, ov_vp, _, _, content_h) = self.overview_layout();
            if ov_vp.contains(x, y) {
                self.overview_scroll.set_bounds(content_h, ov_vp.h);
                return self.overview_scroll.scroll_wheel(delta_y, 42);
            }
            return false;
        }
        let insp = self.tree.rectOf(id::INSPECTOR);
        if insp.contains(x, y) {
            return self.inspector_scroll.scroll_wheel(delta_y, 32);
        }
        let lr = self.tree.rectOf(id::DEVICE_LIST);
        self.list.on_scroll(lr, delta_y)
    }

    fn onKey(&mut self, _win: &mut ArtanWindow, ch: char) -> bool {
        if ctrl_held() && ch == ',' {
            self.toggle_settings();
            return true;
        }
        if self.settings_open {
            if self.sel_startup.open {
                let (consumed, changed) = settings_view::handle_settings_key(
                    &mut self.prefs,
                    self.settings_cat,
                    &mut self.sel_startup,
                    &mut self.num_refresh_secs,
                    ch,
                );
                if changed {
                    self.save_prefs();
                }
                if consumed {
                    return true;
                }
            }
            if ch == keys::ESC {
                self.toggle_settings();
                return true;
            }
            let (consumed, changed) = settings_view::handle_settings_key(
                &mut self.prefs,
                self.settings_cat,
                &mut self.sel_startup,
                &mut self.num_refresh_secs,
                ch,
            );
            if changed {
                self.save_prefs();
            }
            return consumed;
        }

        if self.detail_open {
            if let Some(kind) = self
                .detail_entry_idx
                .and_then(|i| self.entries.get(i))
                .map(|e| e.kind)
            {
                if detail_view::has_open_popup(kind, &self.sel_disp_res, &self.sel_kbd) {
                    let (consumed, action) = detail_view::handle_detail_key(
                        kind,
                        &mut self.detail_state,
                        &mut self.num_audio_vol,
                        &mut self.num_mic_vol,
                        &mut self.num_brightness,
                        &mut self.sel_disp_res,
                        &mut self.sel_kbd,
                        ch,
                    );
                    if !matches!(action, DetailAction::None) {
                        self.apply_detail_action(action);
                    }
                    if consumed {
                        return true;
                    }
                }
                let (consumed, action) = detail_view::handle_detail_key(
                    kind,
                    &mut self.detail_state,
                    &mut self.num_audio_vol,
                    &mut self.num_mic_vol,
                    &mut self.num_brightness,
                    &mut self.sel_disp_res,
                    &mut self.sel_kbd,
                    ch,
                );
                if !matches!(action, DetailAction::None) {
                    self.apply_detail_action(action);
                    return true;
                }
                if consumed {
                    return true;
                }
            }
            if ch == keys::ESC {
                self.close_detail();
                return true;
            }
            if ch == keys::F5 {
                self.apply_detail_action(DetailAction::Refresh);
                return true;
            }
            if ch == keys::CTRL_C {
                self.apply_detail_action(DetailAction::CopyEntry);
                return true;
            }
            return false;
        }

        if ch == keys::F5 {
            self.reload_all();
            let n = format!("{}", self.overview.total_entries);
            self.status = self.loc.tr_fmt(
                "devices.enumerated",
                "Enumerated {n} hardware item(s)",
                &[("n", &n)],
            );
            return true;
        }

        if ch == keys::CTRL_F && self.section != DeviceSection::Overview {
            self.filter.focused = true;
            return true;
        }

        if self.filter.focused {
            if ch == keys::ESC {
                if !self.filter.text.is_empty() {
                    self.filter.clear();
                    self.sync_list();
                } else {
                    self.filter.focused = false;
                }
                return true;
            }
            let (_, r_filter, _) = self.toolbar_rects();
            match self.filter.handle_key_ex(Some(r_filter), ch) {
                WidgetEvent::TextChanged => {
                    self.sync_list();
                    return true;
                }
                ev => return ev.is_dirty(),
            }
        }

        if ch == keys::CTRL_C && self.section != DeviceSection::Overview {
            self.copy_report(true);
            return true;
        }

        if ch == keys::ENTER && self.section != DeviceSection::Overview {
            if let Some(sel) = self.selected {
                self.open_detail(sel);
                return true;
            }
        }

        if let '1'..='9' = ch {
            let idx = (ch as usize) - ('1' as usize);
            self.set_section(DeviceSection::from_index(idx));
            return true;
        }

        if self.section != DeviceSection::Overview {
            let lr = self.tree.rectOf(id::DEVICE_LIST);
            if let WidgetEvent::Selected(vis_idx) = self.list.handle_key(lr, ch) {
                if let Some(&orig) = self.visible_indices.get(vis_idx) {
                    self.selected = Some(orig);
                    self.inspector_scroll.offset = 0;
                }
                return true;
            }
        }
        false
    }

    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        self.rebuild_layout();
        self.render_main(canvas, theme);
    }
}

pub fn run(_args: &str) -> i32 {
    let loc = LocaleCatalog::for_current_app("artan.devices");
    let title = loc.tr("devices.title", "Hardware Manager");
    ArtanApp::run_csd(
        WindowConfig {
            app_id: "artan.devices",
            title: &title,
            width: 900,
            height: 580,
            min_width: 720,
            min_height: 460,
        },
        DevicesWindow::new(),
    )
}
