use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan_ui::{
    draw_button, draw_card, draw_checkbox, draw_divider, draw_label, draw_progress_bar, draw_radio,
    draw_segmented_control, draw_slider, draw_toggle, ButtonVariant, Canvas, Color, CsdState, Rect,
    TextAlign, TextTone, Theme, CSD_HEADER_H,
};

use crate::app::UiKitWindow;
use crate::data::showcase_data::SELECT_OPTS;
use crate::id;

impl UiKitWindow {
    pub(crate) fn render_main(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        canvas.clear(Color::TRANSPARENT);
        let w = canvas.width();
        let h = canvas.height();
        self.width = w;
        self.height = h;

        let tab_lbls = self.tab_labels();
        CsdState::draw_tabs(
            canvas,
            theme,
            &self.ui,
            &[
                tab_lbls[0].as_str(),
                tab_lbls[1].as_str(),
                tab_lbls[2].as_str(),
                tab_lbls[3].as_str(),
            ],
            self.tab,
            false,
            false,
        );

        let b = self.body_rect();
        draw_card(canvas, theme, b, 12);

        if self.tab == 0 {
            let clicks_s = format!("{}", self.clicks);
            let hdr = self.loc.tr_fmt(
                "uikit.controls_hdr",
                "Artan UI Interactive Controls  (Clicks: {n})",
                &[("n", &clicks_s)],
            );
            draw_label(
                canvas,
                theme,
                Rect::new(b.x + 12, b.y + 10, b.w - 24, 20),
                &hdr,
                TextTone::Accent,
                TextAlign::Left,
            );
            let (bc_r, btns, seg_r, sl_r, tog_r, chk_r, radios, sel_r, inp_r) = self.controls_rects();
            self.demo_breadcrumb
                .draw(canvas, theme, bc_r, self.ui.mouse_x, self.ui.mouse_y);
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
            for (i, (id, lbl, var)) in specs.iter().enumerate() {
                draw_button(canvas, theme, &self.ui, *id, btns[i], lbl, *var, 1);
            }
            let l_c0 = self.loc.tr("uikit.seg.compact", "Compact");
            let l_c1 = self.loc.tr("uikit.seg.balanced", "Balanced");
            let l_c2 = self.loc.tr("uikit.seg.comfortable", "Comfortable");
            draw_segmented_control(
                canvas,
                theme,
                &self.ui,
                id::SEG_DEMO,
                seg_r,
                &[l_c0.as_str(), l_c1.as_str(), l_c2.as_str()],
                Some(self.seg_idx),
            );
            draw_slider(
                canvas,
                theme,
                &self.ui,
                id::SLIDER_DEMO,
                sl_r,
                self.slider_val,
                0,
                100,
                "%",
            );
            let l_glass = self.loc.tr("uikit.glass_toggle", "Frosted Glass Surface");
            let l_chk = self.loc.tr("uikit.checkbox_demo", "Enable Live Effects");
            draw_toggle(canvas, theme, &self.ui, id::TOG_GLASS, tog_r, &l_glass, self.glass_preview);
            draw_checkbox(canvas, theme, &self.ui, id::CHK_BLUR, chk_r, &l_chk, self.chk_demo, false);

            let l_r0 = self.loc.tr("uikit.radio.a", "Option A");
            let l_r1 = self.loc.tr("uikit.radio.b", "Option B");
            let l_r2 = self.loc.tr("uikit.radio.c", "Option C");
            let r_labels = [l_r0.as_str(), l_r1.as_str(), l_r2.as_str()];
            for (i, id) in [id::RADIO_0, id::RADIO_1, id::RADIO_2].iter().enumerate() {
                draw_radio(canvas, theme, &self.ui, *id, radios[i], r_labels[i], self.radio_idx == i, false);
            }

            let cur_opt = SELECT_OPTS.get(self.select_box.selected).copied().unwrap_or(SELECT_OPTS[0]);
            let sel_hov = sel_r.contains(self.ui.mouse_x, self.ui.mouse_y);
            self.select_box.draw_header(canvas, theme, sel_r, cur_opt, sel_hov);

            let inp_hov = inp_r.contains(self.ui.mouse_x, self.ui.mouse_y);
            self.text_input
                .draw_styled(canvas, theme, inp_r, self.text_input.focused, inp_hov, true);

            let bar_y = sel_r.bottom() + 14;
            draw_divider(canvas, theme, b.x + 12, bar_y - 6, b.w - 24);
            let pct_s = format!("{}", self.slider_val);
            let plbl = self.loc.tr_fmt("uikit.progress_lbl", "Linked Progress Bar: {pct}%", &[("pct", &pct_s)]);
            draw_label(canvas, theme, Rect::new(b.x + 12, bar_y, b.w - 24, 18), &plbl, TextTone::Muted, TextAlign::Left);
            draw_progress_bar(
                canvas,
                theme,
                Rect::new(b.x + 12, bar_y + 20, b.w - 24, 10),
                self.slider_val.clamp(0, 100) as u8,
                theme.accent,
            );

            if self.select_box.open {
                let opts: Vec<String> = SELECT_OPTS.iter().map(|s| String::from(*s)).collect();
                let bounds = Rect::new(0, CSD_HEADER_H, self.width, self.height - CSD_HEADER_H);
                self.select_box.draw_popup(canvas, theme, sel_r, &opts, bounds);
            } else {
                self.tooltip
                    .draw(canvas, theme, Rect::new(0, 0, self.width, self.height));
            }
        } else if self.tab == 1 {
            let v_hdr = self.loc.tr(
                "uikit.views_hdr",
                "SplitPane: 44px ListView | GridView & Scrollable TextView",
            );
            draw_label(
                canvas,
                theme,
                Rect::new(b.x + 12, b.y + 10, b.w - 24, 20),
                &v_hdr,
                TextTone::Accent,
                TextAlign::Left,
            );
            let sb = self.views_split_bounds();
            let (list_r, grid_r, tv_r) = self.views_rects();
            self.demo_list.draw(canvas, theme, list_r, true);
            self.split_pane.draw(canvas, theme, sb);
            self.demo_grid.draw(canvas, theme, grid_r);
            self.demo_text.draw(canvas, theme, tv_r);
        } else if self.tab == 2 {
            let (cp_r, btns) = self.dialog_rects();
            self.picker.draw(canvas, theme, cp_r);
            let l_df = self.loc.tr("uikit.dlg.file", "Open File...");
            let l_dc = self.loc.tr("uikit.dlg.confirm", "Confirm Dialog");
            let l_dm = self.loc.tr("uikit.dlg.info", "Info Dialog");
            draw_button(canvas, theme, &self.ui, id::DLG_FILE, btns[0], &l_df, ButtonVariant::Primary, 1);
            draw_button(canvas, theme, &self.ui, id::DLG_CONFIRM, btns[1], &l_dc, ButtonVariant::Operator, 1);
            draw_button(canvas, theme, &self.ui, id::DLG_MSG, btns[2], &l_dm, ButtonVariant::Standard, 1);
            let st_r = Rect::new(b.x + 14, btns[0].bottom() + 16, b.w - 28, 36);
            let hex = format!("#{:06X}   |   {}", self.picker.rgb24(), self.dialog_status);
            draw_label(canvas, theme, st_r, &hex, TextTone::Muted, TextAlign::Left);
        } else {
            let pid = libartan::getpid();
            let mode = if theme.is_light { "Artan Light" } else { "Artan Dark" };
            draw_label(
                canvas,
                theme,
                Rect::new(b.x + 16, b.y + 14, b.w - 32, 22),
                "Isolated Ring 3 Application Telemetry",
                TextTone::Accent,
                TextAlign::Left,
            );
            let lines = [
                format!("Process PID    : {} (CPL = 3, Private CR3)", pid),
                format!("Active Theme   : {}", mode),
                format!("Client Surface : {} x {} px (SHM ARGB32)", w, h),
                String::from("Package Format : /System/Apps/uikit.artapp"),
                format!("OS Version     : Artan OS {}", libartan::ARTAN_OS_VERSION),
            ];
            for (idx, line) in lines.iter().enumerate() {
                draw_label(
                    canvas,
                    theme,
                    Rect::new(b.x + 16, b.y + 46 + (idx as i32) * 22, b.w - 32, 20),
                    line,
                    if idx < 3 { TextTone::Primary } else { TextTone::Muted },
                    TextAlign::Left,
                );
            }

            let swatches = [
                ("Accent", theme.accent),
                ("Success", theme.ok_green),
                ("Warning", theme.warn_amber),
                ("Danger", theme.danger_red),
            ];
            let sw = ((b.w - 50) / 4).max(60);
            for (i, (name, col)) in swatches.iter().enumerate() {
                let r = Rect::new(b.x + 16 + (i as i32) * (sw + 6), b.y + 172, sw, 52);
                canvas.fill_rounded_rect(r, 10, *col);
                canvas.draw_text_centered(r, name, Color::rgb(255, 255, 255), 1);
            }
        }
    }
}
