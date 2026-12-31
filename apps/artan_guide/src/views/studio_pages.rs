//! # Interactive Artan UI Studio Pages (`src/views/studio_pages.rs`)
//!
//! Live playground pages inside the right content card:
//! - `PAGE_UI_CONTROLS`: Breadcrumb, Buttons, SegmentedControl, NumberInput, Slider, Toggle, Checkbox, Radio, SelectBox, TextInput, ProgressBar, Tooltip
//! - `PAGE_UI_VIEWS`: SplitPane + ListView + GridView + scrollable TextView
//! - `PAGE_UI_DIALOGS`: ColorPicker + Layer 5 Native Dialog tests (File, Confirm, Info, Masked Password) + SDK Extension notes

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan_ui::{
    draw_button, draw_card, draw_checkbox, draw_divider, draw_label, draw_progress_bar, draw_radio,
    draw_section_header, draw_segmented_control, draw_slider, draw_toggle, ButtonVariant, Canvas,
    Color, Rect, TextAlign, TextTone, Theme, BUTTON_HEIGHT, CSD_HEADER_H, NUMBER_INPUT_HEIGHT,
    SEGMENTED_HEIGHT, SELECT_BOX_HEIGHT,
};

use crate::app::UiKitWindow;
use crate::data::showcase_data::SELECT_OPTS;
use crate::id::{self, ID_NUM_DEMO_BASE, ID_SEG_DEMO_BASE};
use crate::models::uikit_model::*;

const HDR_H: i32 = 58;

pub(crate) struct ControlsRects {
    pub bc_r: Rect,
    pub btns: [Rect; 4],
    pub seg_r: Rect,
    pub num_r: Rect,
    pub sl_r: Rect,
    pub tog_r: Rect,
    pub chk_r: Rect,
    pub radios: [Rect; 3],
    pub sel_r: Rect,
    pub inp_r: Rect,
    pub prog_y: i32,
}

impl UiKitWindow {
    pub(crate) fn studio_controls_rects(&self) -> ControlsRects {
        let (_, _, view, _, inner_w) = self.content_card_layout();
        let x0 = view.x + 14;
        let y0 = view.y + 12 - self.page_scroll.offset;

        let bc_r = Rect::new(x0, y0, inner_w, 30);

        let bw = ((inner_w - 24) / 4).max(76);
        let by = bc_r.bottom() + 12;
        let btns = [
            Rect::new(x0, by, bw, BUTTON_HEIGHT),
            Rect::new(x0 + (bw + 8), by, bw, BUTTON_HEIGHT),
            Rect::new(x0 + (bw + 8) * 2, by, bw, BUTTON_HEIGHT),
            Rect::new(x0 + (bw + 8) * 3, by, (inner_w - (bw + 8) * 3).max(68), BUTTON_HEIGHT),
        ];

        let row2_y = by + BUTTON_HEIGHT + 12;
        let num_w = 148.min((inner_w / 3).max(116));
        let seg_r = Rect::new(x0, row2_y, (inner_w - num_w - 12).max(160), SEGMENTED_HEIGHT);
        let num_r = Rect::new(seg_r.right() + 12, row2_y, num_w, NUMBER_INPUT_HEIGHT);

        let sl_r = Rect::new(x0, row2_y + SEGMENTED_HEIGHT + 14, inner_w, 30);

        let half = ((inner_w - 12) / 2).max(110);
        let tog_y = sl_r.bottom() + 12;
        let tog_r = Rect::new(x0, tog_y, half, 38);
        let chk_r = Rect::new(x0 + half + 12, tog_y, (inner_w - half - 12).max(110), 38);

        let ry = tog_r.bottom() + 10;
        let rw = ((inner_w - 16) / 3).max(72);
        let radios = [
            Rect::new(x0, ry, rw, 30),
            Rect::new(x0 + rw + 8, ry, rw, 30),
            Rect::new(x0 + (rw + 8) * 2, ry, (inner_w - (rw + 8) * 2).max(72), 30),
        ];

        let sy = ry + 38;
        let sel_r = Rect::new(x0, sy, half, SELECT_BOX_HEIGHT);
        let inp_r = Rect::new(x0 + half + 12, sy, (inner_w - half - 12).max(110), SELECT_BOX_HEIGHT);
        let prog_y = sel_r.bottom() + 18;

        ControlsRects {
            bc_r,
            btns,
            seg_r,
            num_r,
            sl_r,
            tog_r,
            chk_r,
            radios,
            sel_r,
            inp_r,
            prog_y,
        }
    }

    pub(crate) fn studio_views_split_bounds(&self) -> Rect {
        let (_, _, view, _, _) = self.content_card_layout();
        Rect::new(view.x + 12, view.y + 12, (view.w - 24).max(200), (view.h - 24).max(160))
    }

    pub(crate) fn studio_views_rects(&self) -> (Rect, Rect, Rect) {
        let sb = self.studio_views_split_bounds();
        let (list_r, _, right_r) = self.split_pane.panes(sb);
        let grid_h = ((right_r.h - 10) * 52 / 100).max(96);
        let grid_r = Rect::new(right_r.x, right_r.y, right_r.w, grid_h);
        let tv_r = Rect::new(
            right_r.x,
            grid_r.bottom() + 10,
            right_r.w,
            (right_r.bottom() - grid_r.bottom() - 10).max(72),
        );
        (list_r, grid_r, tv_r)
    }

    pub(crate) fn studio_dialogs_rects(&self) -> (Rect, [Rect; 4], Rect, Rect) {
        let (_, _, view, _, inner_w) = self.content_card_layout();
        let x0 = view.x + 14;
        let y0 = view.y + 12 - self.page_scroll.offset;
        let cp_r = Rect::new(x0, y0, inner_w, 196);
        let by = cp_r.bottom() + 14;
        let bw = ((inner_w - 24) / 4).max(76);
        let btns = [
            Rect::new(x0, by, bw, BUTTON_HEIGHT),
            Rect::new(x0 + (bw + 8), by, bw, BUTTON_HEIGHT),
            Rect::new(x0 + (bw + 8) * 2, by, bw, BUTTON_HEIGHT),
            Rect::new(x0 + (bw + 8) * 3, by, (inner_w - (bw + 8) * 3).max(72), BUTTON_HEIGHT),
        ];
        let st_r = Rect::new(x0, by + BUTTON_HEIGHT + 12, inner_w, 34);
        let sdk_r = Rect::new(x0, st_r.bottom() + 12, inner_w, 134);
        (cp_r, btns, st_r, sdk_r)
    }

    pub(crate) fn draw_studio_page(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let (card, hdr, view, track, inner_w) = self.content_card_layout();
        draw_card(canvas, theme, card, 14);

        let title = topic_title(&self.loc, self.page);
        let sub = if self.page == PAGE_UI_CONTROLS {
            let cs = format!("{}", self.clicks);
            self.loc.tr_fmt(
                "uikit.controls_hdr",
                "Artan UI Interactive Controls  (Clicks: {n})",
                &[("n", &cs)],
            )
        } else {
            topic_desc(&self.loc, self.page)
        };
        draw_section_header(canvas, theme, hdr, &title, Some(&sub));
        draw_divider(canvas, theme, card.x + 14, card.y + HDR_H, (card.w - 28).max(16));

        match self.page {
            PAGE_UI_CONTROLS => {
                self.page_scroll.set_bounds(390, view.h);
                let cr = self.studio_controls_rects();
                canvas.set_clip(Some(view));

                self.demo_breadcrumb
                    .draw(canvas, theme, cr.bc_r, self.ui.mouse_x, self.ui.mouse_y);

                let l_pri = self.loc.tr("uikit.btn.primary", "Primary");
                let l_op = self.loc.tr("uikit.btn.operator", "Operator");
                let l_std = self.loc.tr("uikit.btn.standard", "Standard");
                let l_rst = self.loc.tr("common.reset", "Reset");
                let specs = [
                    (id::BTN_PRIMARY, l_pri.as_str(), ButtonVariant::Primary),
                    (id::BTN_OPER, l_op.as_str(), ButtonVariant::Operator),
                    (id::BTN_STD, l_std.as_str(), ButtonVariant::Standard),
                    (id::BTN_DANGER, l_rst.as_str(), ButtonVariant::Danger),
                ];
                for (i, (wid, lbl, var)) in specs.iter().enumerate() {
                    draw_button(canvas, theme, &self.ui, *wid, cr.btns[i], lbl, *var, 1);
                }

                let l_c0 = self.loc.tr("uikit.seg.compact", "Compact");
                let l_c1 = self.loc.tr("uikit.seg.balanced", "Balanced");
                let l_c2 = self.loc.tr("uikit.seg.comfortable", "Comfortable");
                draw_segmented_control(
                    canvas,
                    theme,
                    &self.ui,
                    ID_SEG_DEMO_BASE,
                    cr.seg_r,
                    &[l_c0.as_str(), l_c1.as_str(), l_c2.as_str()],
                    Some(self.seg_idx),
                );
                self.num_demo
                    .draw(canvas, theme, &self.ui, ID_NUM_DEMO_BASE, cr.num_r);

                draw_slider(
                    canvas,
                    theme,
                    &self.ui,
                    id::SLIDER_DEMO,
                    cr.sl_r,
                    self.slider_val,
                    0,
                    100,
                    "%",
                );

                let l_glass = self.loc.tr("uikit.glass_toggle", "Frosted Glass Surface");
                let l_chk = self.loc.tr("uikit.checkbox_demo", "Enable Live Effects");
                draw_toggle(
                    canvas,
                    theme,
                    &self.ui,
                    id::TOG_GLASS,
                    cr.tog_r,
                    &l_glass,
                    self.glass_preview,
                );
                draw_checkbox(
                    canvas,
                    theme,
                    &self.ui,
                    id::CHK_BLUR,
                    cr.chk_r,
                    &l_chk,
                    self.chk_demo,
                    false,
                );

                let l_r0 = self.loc.tr("uikit.radio.a", "Option A");
                let l_r1 = self.loc.tr("uikit.radio.b", "Option B");
                let l_r2 = self.loc.tr("uikit.radio.c", "Option C");
                let r_labels = [l_r0.as_str(), l_r1.as_str(), l_r2.as_str()];
                for (i, wid) in [id::RADIO_0, id::RADIO_1, id::RADIO_2].iter().enumerate() {
                    draw_radio(
                        canvas,
                        theme,
                        &self.ui,
                        *wid,
                        cr.radios[i],
                        r_labels[i],
                        self.radio_idx == i,
                        false,
                    );
                }

                let cur_opt = SELECT_OPTS
                    .get(self.select_box.selected)
                    .copied()
                    .unwrap_or(SELECT_OPTS[0]);
                let sel_hov = cr.sel_r.contains(self.ui.mouse_x, self.ui.mouse_y);
                self.select_box
                    .draw_header(canvas, theme, cr.sel_r, cur_opt, sel_hov);

                let inp_hov = cr.inp_r.contains(self.ui.mouse_x, self.ui.mouse_y);
                self.text_input.draw_styled(
                    canvas,
                    theme,
                    cr.inp_r,
                    self.text_input.focused,
                    inp_hov,
                    true,
                );

                draw_divider(canvas, theme, view.x + 14, cr.prog_y - 6, inner_w);
                let pct_s = format!("{}", self.slider_val);
                let plbl = self.loc.tr_fmt(
                    "uikit.progress_lbl",
                    "Linked Progress Bar: {pct}%",
                    &[("pct", &pct_s)],
                );
                draw_label(
                    canvas,
                    theme,
                    Rect::new(view.x + 14, cr.prog_y, inner_w, 18),
                    &plbl,
                    TextTone::Muted,
                    TextAlign::Left,
                );
                draw_progress_bar(
                    canvas,
                    theme,
                    Rect::new(view.x + 14, cr.prog_y + 22, inner_w, 10),
                    self.slider_val.clamp(0, 100) as u8,
                    theme.accent,
                );

                canvas.set_clip(None);
                self.page_scroll.draw_scrollbar(canvas, theme, track);

                if self.select_box.open {
                    let opts: Vec<String> = SELECT_OPTS.iter().map(|s| String::from(*s)).collect();
                    let bounds = Rect::new(0, CSD_HEADER_H, self.width, self.height - CSD_HEADER_H);
                    self.select_box
                        .draw_popup(canvas, theme, cr.sel_r, &opts, bounds);
                } else {
                    self.tooltip
                        .draw(canvas, theme, Rect::new(0, 0, self.width, self.height));
                }
            }
            PAGE_UI_VIEWS => {
                let sb = self.studio_views_split_bounds();
                let (list_r, grid_r, tv_r) = self.studio_views_rects();
                self.demo_list.draw(canvas, theme, list_r, true);
                self.split_pane.draw(canvas, theme, sb);
                self.demo_grid.draw(canvas, theme, grid_r);
                self.demo_text.draw(canvas, theme, tv_r);
            }
            PAGE_UI_DIALOGS => {
                self.page_scroll.set_bounds(446, view.h);
                let (cp_r, btns, st_r, sdk_r) = self.studio_dialogs_rects();
                canvas.set_clip(Some(view));

                self.picker.draw(canvas, theme, cp_r);

                let l_df = self.loc.tr("uikit.dlg.file", "Open File...");
                let l_dc = self.loc.tr("uikit.dlg.confirm", "Confirm");
                let l_dm = self.loc.tr("uikit.dlg.info", "Info Dialog");
                let l_dp = self.loc.tr("uikit.dlg.pw", "Password...");
                draw_button(canvas, theme, &self.ui, id::DLG_FILE, btns[0], &l_df, ButtonVariant::Primary, 1);
                draw_button(canvas, theme, &self.ui, id::DLG_CONFIRM, btns[1], &l_dc, ButtonVariant::Operator, 1);
                draw_button(canvas, theme, &self.ui, id::DLG_MSG, btns[2], &l_dm, ButtonVariant::Standard, 1);
                draw_button(canvas, theme, &self.ui, id::DLG_PW, btns[3], &l_dp, ButtonVariant::Standard, 1);

                let st_bg = if theme.is_light {
                    Color::rgba(0, 0, 0, 10)
                } else {
                    Color::rgba(255, 255, 255, 14)
                };
                canvas.fill_rounded_rect(st_r, 9, st_bg);
                let hex = format!("#{:06X}   |   {}", self.picker.rgb24(), self.dialog_status);
                canvas.draw_text_px(
                    st_r.x + 12,
                    st_r.y + 9,
                    &hex,
                    theme.text_primary,
                    12,
                    (st_r.w - 24).max(80),
                );

                // SDK Developer Integration Reference Card
                let cbg = if theme.is_light {
                    Color::rgb(255, 255, 255).with_alpha(152)
                } else {
                    theme.surface_alt.with_alpha(76)
                };
                let cbd = if theme.is_light {
                    theme.border.with_alpha(74)
                } else {
                    Color::rgba(255, 255, 255, 22)
                };
                canvas.fill_rounded_rect(sdk_r, 12, cbg);
                canvas.stroke_rounded_rect(sdk_r, 12, cbd);
                let sdk_t = self.loc.tr("uikit.sdk.title", "Artan OS SDK Extension APIs");
                let sdk_1 = self.loc.tr("uikit.sdk.l1", "• Context Menus: Declare ctx_menu_group + ctx_menu= in app.manifest or call libartan::ctx_menu::register_context_menu().");
                let sdk_2 = self.loc.tr("uikit.sdk.l2", "• Background Progress: Use libartan::FileOpProgress::start(...) to publish live cards to the bottom-right overlay.");
                let sdk_3 = self.loc.tr("uikit.sdk.l3", "• App Settings: Persist preferences via AppSettings::load(\"app.id\") with unified 2-column sidebar Settings.");
                canvas.draw_text_px(sdk_r.x + 14, sdk_r.y + 12, &sdk_t, theme.accent, 13, sdk_r.w - 28);
                canvas.draw_text_px(sdk_r.x + 14, sdk_r.y + 38, &sdk_1, theme.text_muted, 12, sdk_r.w - 28);
                canvas.draw_text_px(sdk_r.x + 14, sdk_r.y + 62, &sdk_2, theme.text_muted, 12, sdk_r.w - 28);
                canvas.draw_text_px(sdk_r.x + 14, sdk_r.y + 86, &sdk_3, theme.text_muted, 12, sdk_r.w - 28);

                canvas.set_clip(None);
                self.page_scroll.draw_scrollbar(canvas, theme, track);
            }
            _ => {}
        }
    }
}
