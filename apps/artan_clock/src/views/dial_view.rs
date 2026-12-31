use libartan_ui::{Canvas, Color, Theme};

use crate::app::ClockApp;
use crate::data::alarm_store::DIAL_LUT;

impl ClockApp {
    pub(crate) fn draw_analog_dial(
        &self,
        canvas: &mut Canvas<'_>,
        theme: &Theme,
        cx: i32,
        cy: i32,
        rad: i32,
    ) {
        canvas.fill_circle(
            cx,
            cy,
            rad,
            if theme.is_light {
                Color::rgb(255, 255, 255).with_alpha(152)
            } else {
                theme.bg.with_alpha(120)
            },
        );
        canvas.stroke_circle(
            cx,
            cy,
            rad,
            if theme.is_light {
                theme.border.with_alpha(135)
            } else {
                Color::rgba(255, 255, 255, 44)
            },
        );
        // 12 hour markers
        for h in 0..12 {
            let (sx, sy) = DIAL_LUT[h * 5];
            let x0 = cx + (sx * (rad - 10)) / 1000;
            let y0 = cy + (sy * (rad - 10)) / 1000;
            let x1 = cx + (sx * (rad - 3)) / 1000;
            let y1 = cy + (sy * (rad - 3)) / 1000;
            canvas.draw_line(
                x0,
                y0,
                x1,
                y1,
                if h % 3 == 0 { 2 } else { 1 },
                if h % 3 == 0 {
                    theme.accent
                } else {
                    theme.text_muted
                },
            );
        }

        // Hour hand
        let h_idx =
            (((self.now_dt.hour as usize % 12) * 5) + (self.now_dt.minute as usize / 12)) % 60;
        let (hx, hy) = DIAL_LUT[h_idx];
        canvas.draw_line(
            cx,
            cy,
            cx + (hx * (rad * 52 / 100)) / 1000,
            cy + (hy * (rad * 52 / 100)) / 1000,
            3,
            theme.text_primary,
        );

        // Minute hand
        let (mx, my) = DIAL_LUT[(self.now_dt.minute as usize) % 60];
        canvas.draw_line(
            cx,
            cy,
            cx + (mx * (rad * 74 / 100)) / 1000,
            cy + (my * (rad * 74 / 100)) / 1000,
            2,
            theme.text_primary,
        );

        // Optional second hand
        if self.prefs.show_seconds {
            let (sx, sy) = DIAL_LUT[(self.now_dt.second as usize) % 60];
            canvas.draw_line(
                cx,
                cy,
                cx + (sx * (rad * 84 / 100)) / 1000,
                cy + (sy * (rad * 84 / 100)) / 1000,
                1,
                theme.accent,
            );
        }
        canvas.fill_circle(cx, cy, 4, theme.accent);
    }
}
