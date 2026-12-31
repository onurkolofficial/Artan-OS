use libartan_ui::{Canvas, Rect, ViewTree, CSD_HEADER_H};

use crate::app::CameraApp;
use crate::id;
use crate::models::camera_model::ScaleMode;

pub struct CameraLayout;

impl CameraLayout {
    pub fn build(tree: &mut ViewTree, win_w: i32, win_h: i32) {
        tree.beginLayout();
        let vf = Rect::new(
            14,
            CSD_HEADER_H + 10,
            (win_w - 28).max(240),
            (win_h - CSD_HEADER_H - 106).max(200),
        );
        let dock = Rect::new(14, win_h - 86, (win_w - 28).max(240), 74);
        tree.register(id::VIEWFINDER, vf);
        tree.register(id::BOTTOM_BAR, dock);
    }
}

impl CameraApp {
    pub(crate) fn header_settings_btn(&self) -> Rect {
        Rect::new(self.width - 146, 8, 30, 28)
    }

    pub(crate) fn settings_area(&self) -> Rect {
        Rect::new(
            14,
            CSD_HEADER_H + 10,
            (self.width - 28).max(400),
            (self.height - CSD_HEADER_H - 22).max(260),
        )
    }

    pub(crate) fn viewfinder_rect(&self) -> Rect {
        Rect::new(
            14,
            CSD_HEADER_H + 10,
            (self.width - 28).max(240),
            (self.height - CSD_HEADER_H - 106).max(200),
        )
    }

    /// Computes `(inner_clip, dst_rect, vis_frame_rect)` for the live camera feed inside `vf`.
    /// Scales up or down cleanly preserving aspect ratio (`Fit`) or filling the frame (`Fill`).
    pub(crate) fn compute_frame_rects(&self, vf: Rect) -> (Rect, Rect, Rect) {
        let inner = vf.inset(2, 2);
        if self.frame_w == 0 || self.frame_h == 0 || inner.w < 16 || inner.h < 16 {
            return (inner, inner, inner);
        }

        let sw = self.frame_w as i64;
        let sh = self.frame_h as i64;
        let iw = inner.w as i64;
        let ih = inner.h as i64;

        let (dw, dh) = match self.prefs.scale_mode {
            ScaleMode::Fit => {
                if sw * ih >= sh * iw {
                    let w = iw.max(1);
                    let h = ((sh * w) / sw).max(1);
                    (w as i32, h as i32)
                } else {
                    let h = ih.max(1);
                    let w = ((sw * h) / sh).max(1);
                    (w as i32, h as i32)
                }
            }
            ScaleMode::Fill => {
                if sw * ih >= sh * iw {
                    let h = ih.max(1);
                    let w = ((sw * h) / sh).max(1);
                    (w as i32, h as i32)
                } else {
                    let w = iw.max(1);
                    let h = ((sh * w) / sw).max(1);
                    (w as i32, h as i32)
                }
            }
        };

        let dx = inner.x + (inner.w - dw) / 2;
        let dy = inner.y + (inner.h - dh) / 2;
        let dst = Rect::new(dx, dy, dw, dh);

        let vx0 = dst.x.max(inner.x);
        let vy0 = dst.y.max(inner.y);
        let vx1 = dst.right().min(inner.right());
        let vy1 = dst.bottom().min(inner.bottom());
        let vis = Rect::new(vx0, vy0, (vx1 - vx0).max(1), (vy1 - vy0).max(1));

        (inner, dst, vis)
    }

    /// Top-right floating HUD quick pills inside viewfinder:
    /// `[0]=Timer, [1]=Grid, [2]=Mirror, [3]=Scale(Fit/Fill), [4]=Filter`.
    pub(crate) fn hud_chip_rects(&self) -> [Rect; 5] {
        let vf = self.viewfinder_rect();
        let y = vf.y + 12;
        let h = 30;
        let gap = 6;

        let t_lbl = self.timer_short_label();
        let g_lbl = self.grid_short_label();
        let m_lbl = self.loc.tr("camera.mirror", "Mirror");
        let s_lbl = self.scale_short_label();
        let f_lbl = self.filter_name(self.prefs.filter_id);

        let w0 = (Canvas::measure_text_px(&t_lbl, 12) + 32).clamp(58, 92);
        let w1 = (Canvas::measure_text_px(&g_lbl, 12) + 32).clamp(62, 100);
        let w2 = (Canvas::measure_text_px(&m_lbl, 12) + 22).clamp(54, 84);
        let w3 = (Canvas::measure_text_px(&s_lbl, 12) + 22).clamp(52, 82);
        let w4 = (Canvas::measure_text_px(&f_lbl, 12) + 34).clamp(76, 120);

        let ws = [w0, w1, w2, w3, w4];
        let mut out = [Rect::default(); 5];
        let mut right = vf.right() - 12;
        for i in (0..5).rev() {
            let x = right - ws[i];
            out[i] = Rect::new(x, y, ws[i], h);
            right = x - gap;
        }
        out
    }

    /// Bottom-center floating filter selector bar inside viewfinder when `filter_strip_open`.
    pub(crate) fn filter_strip_rects(&self) -> (Rect, [Rect; 5]) {
        let vf = self.viewfinder_rect();
        let bar_w = (vf.w - 36).clamp(360, 510);
        let bar_h = 38;
        let bar = Rect::new(
            vf.x + (vf.w - bar_w) / 2,
            vf.bottom() - bar_h - 12,
            bar_w,
            bar_h,
        );
        let inner = bar.inset(6, 5);
        let gap = 5;
        let chip_w = (inner.w - gap * 4) / 5;
        let mut chips = [Rect::default(); 5];
        for i in 0..5 {
            chips[i] = Rect::new(inner.x + (i as i32) * (chip_w + gap), inner.y, chip_w, inner.h);
        }
        (bar, chips)
    }

    pub(crate) fn bottom_bar_rect(&self) -> Rect {
        Rect::new(14, self.height - 86, (self.width - 28).max(240), 74)
    }

    pub(crate) fn shutter_rect(&self) -> Rect {
        let b = self.bottom_bar_rect();
        Rect::new(b.x + b.w / 2 - 29, b.y + (b.h - 58) / 2, 58, 58)
    }

    pub(crate) fn mode_seg_rect(&self) -> Rect {
        let sh = self.shutter_rect();
        let seg_w = 136;
        Rect::new(sh.x - seg_w - 16, sh.y + (sh.h - 34) / 2, seg_w, 34)
    }

    pub(crate) fn gallery_rect(&self) -> Rect {
        let b = self.bottom_bar_rect();
        let seg = self.mode_seg_rect();
        let avail = (seg.x - b.x - 22).clamp(112, 212);
        Rect::new(b.x + 10, b.y + (b.h - 56) / 2, avail, 56)
    }

    pub(crate) fn res_seg_rect(&self) -> Rect {
        let sh = self.shutter_rect();
        let seg_w = 150;
        Rect::new(sh.right() + 16, sh.y + (sh.h - 34) / 2, seg_w, 34)
    }

    pub(crate) fn folder_btn_rect(&self) -> Rect {
        let b = self.bottom_bar_rect();
        let res = self.res_seg_rect();
        let avail = (b.right() - res.right() - 24).clamp(38, 126);
        Rect::new(b.right() - avail - 12, b.y + (b.h - 34) / 2, avail, 34)
    }
}
