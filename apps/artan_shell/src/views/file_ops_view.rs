//! # Ring 3 Asynchronous File Operations Frosted-Glass Cards (`apps/artan_shell/src/file_ops.rs`)
//!
//! Renders non-modal, collapsible frosted-glass progress cards for concurrent
//! Copy, Move, Trash, and Delete jobs with pure-integer progress bars, byte
//! transfer counters, Pause/Resume, Cancel/Dismiss, and Hide-to-Panel controls.
//!
//! Placement is coordinated with `NotificationsOverlay` so job cards never
//! overlap live Toast banners, Top Panel, or Bottom Dockbar in any panel mode.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan::{
    fop_kind, fop_state, shell_mutate, shell_region_flags, shell_region_style, ShellRegion,
};
use libartan_ui::{
    draw_icon, draw_progress_bar, Canvas, Color, IconId, Rect, Theme,
};

use crate::layouts::panel_layout::{BOTTOM_BAR_H, FLOAT_MX, FLOAT_MY};
use crate::models::shell_state::{tr, FileOpCard, PanelMode, ShellState};

const CARD_W: i32 = 368;
const CARD_H: i32 = 104;
const CARD_GAP: i32 = 8;
const MAX_VISIBLE_CARDS: usize = 3;
const MORE_PILL_H: i32 = 28;
const TOAST_SLOT_H: i32 = 80; // 72px toast + 8px gap

pub struct FileOpsOverlay {
    pub collapsed: bool,
    max_seen_id: u64,
    /// `(job_id, btn_code)` where `1 = hide`, `2 = pause/resume`, `3 = cancel/dismiss`
    hover_btn: Option<(u64, u8)>,
    hover_any: bool,
}

impl FileOpsOverlay {
    pub const fn new() -> Self {
        Self {
            collapsed: false,
            max_seen_id: 0,
            hover_btn: None,
            hover_any: false,
        }
    }

    /// Auto-expands whenever a newly submitted job appears; resets collapse when queue empties.
    pub fn sync_jobs(&mut self, st: &ShellState) {
        if st.file_ops.is_empty() {
            self.collapsed = false;
            self.hover_btn = None;
            self.hover_any = false;
            return;
        }
        let mut newest = self.max_seen_id;
        for j in &st.file_ops {
            if j.id > newest {
                newest = j.id;
            }
        }
        if newest > self.max_seen_id {
            self.max_seen_id = newest;
            self.collapsed = false;
        }
    }

    /// Toggles card visibility when the user clicks the panel progress ring capsule.
    pub fn toggle_collapsed(&mut self, st: &ShellState) {
        if st.file_ops.is_empty() {
            self.collapsed = false;
            return;
        }
        let any_active = st
            .file_ops
            .iter()
            .any(|j| j.state == fop_state::RUNNING || j.state == fop_state::PAUSED);
        if !any_active && !self.collapsed {
            for j in &st.file_ops {
                let _ = shell_mutate(&format!("fop dismiss {}", j.id));
            }
            return;
        }
        self.collapsed = !self.collapsed;
        if self.collapsed {
            self.hover_btn = None;
            self.hover_any = false;
        }
    }

    pub fn is_hovering(&self) -> bool {
        self.hover_any
    }

    fn base_bottom_y(sh: i32, st: &ShellState) -> i32 {
        let fy = if st.floating { FLOAT_MY } else { 0 };
        match st.panel_mode {
            PanelMode::TopAndBottom => sh - BOTTOM_BAR_H - fy - 12,
            PanelMode::TopOnly => sh - 14,
            PanelMode::BottomOnly => {
                let toast_cnt = st.toasts.len().min(3) as i32;
                sh - BOTTOM_BAR_H - fy - 12 - toast_cnt * TOAST_SLOT_H
            }
        }
    }

    fn card_rect(idx: usize, sw: i32, sh: i32, st: &ShellState) -> Rect {
        let fx = if st.floating { FLOAT_MX } else { 0 };
        let x = (sw - CARD_W - fx - 4).max(12);
        let bottom = Self::base_bottom_y(sh, st);
        let y = (bottom - CARD_H - (idx as i32) * (CARD_H + CARD_GAP)).max(12);
        Rect::new(x, y, CARD_W, CARD_H)
    }

    fn more_pill_rect(vis_count: usize, sw: i32, sh: i32, st: &ShellState) -> Rect {
        let fx = if st.floating { FLOAT_MX } else { 0 };
        let x = (sw - CARD_W - fx - 4).max(12);
        let bottom = Self::base_bottom_y(sh, st);
        let y = (bottom - (vis_count as i32) * (CARD_H + CARD_GAP) - MORE_PILL_H).max(12);
        Rect::new(x, y, CARD_W, MORE_PILL_H)
    }

    fn hide_btn_rect(r: Rect) -> Rect {
        Rect::new(r.right() - 88, r.y + 10, 24, 24)
    }

    fn pause_btn_rect(r: Rect) -> Rect {
        Rect::new(r.right() - 60, r.y + 10, 24, 24)
    }

    fn cancel_btn_rect(r: Rect) -> Rect {
        Rect::new(r.right() - 32, r.y + 10, 24, 24)
    }

    pub fn push_regions(&self, out: &mut Vec<ShellRegion>, sw: i32, sh: i32, st: &ShellState) {
        if self.collapsed || st.file_ops.is_empty() {
            return;
        }
        let vis = st.file_ops.len().min(MAX_VISIBLE_CARDS);
        for i in 0..vis {
            let cr = Self::card_rect(i, sw, sh, st);
            out.push(ShellRegion {
                x: cr.x,
                y: cr.y,
                w: cr.w,
                h: cr.h,
                radius: 14,
                style: shell_region_style::TOAST,
                flags: shell_region_flags::GLASS
                    | shell_region_flags::INPUT
                    | shell_region_flags::SHADOW,
                _pad: 0,
            });
        }
        if st.file_ops.len() > MAX_VISIBLE_CARDS {
            let mr = Self::more_pill_rect(vis, sw, sh, st);
            out.push(ShellRegion {
                x: mr.x,
                y: mr.y,
                w: mr.w,
                h: mr.h,
                radius: 11,
                style: shell_region_style::TOAST,
                flags: shell_region_flags::GLASS
                    | shell_region_flags::INPUT
                    | shell_region_flags::SHADOW,
                _pad: 0,
            });
        }
    }

    pub fn on_mouse_move(&mut self, mx: i32, my: i32, sw: i32, sh: i32, st: &ShellState) -> bool {
        if self.collapsed || st.file_ops.is_empty() {
            let was = self.hover_btn.is_some() || self.hover_any;
            self.hover_btn = None;
            self.hover_any = false;
            return was;
        }
        let mut next_btn: Option<(u64, u8)> = None;
        let mut inside_any = false;
        for (i, j) in st.file_ops.iter().take(MAX_VISIBLE_CARDS).enumerate() {
            let r = Self::card_rect(i, sw, sh, st);
            if r.contains(mx, my) {
                inside_any = true;
                let active = j.state == fop_state::RUNNING || j.state == fop_state::PAUSED;
                if Self::cancel_btn_rect(r).contains(mx, my) {
                    next_btn = Some((j.id, 3));
                } else if active && Self::pause_btn_rect(r).contains(mx, my) {
                    next_btn = Some((j.id, 2));
                } else if Self::hide_btn_rect(r).contains(mx, my) {
                    next_btn = Some((j.id, 1));
                }
                break;
            }
        }
        let changed = next_btn != self.hover_btn || inside_any != self.hover_any;
        self.hover_btn = next_btn;
        self.hover_any = inside_any;
        changed
    }

    /// Handles left-clicks inside visible job cards; returns `false` for outside clicks (non-modal).
    pub fn on_click(&mut self, mx: i32, my: i32, sw: i32, sh: i32, st: &ShellState) -> bool {
        if self.collapsed || st.file_ops.is_empty() {
            return false;
        }
        for (i, j) in st.file_ops.iter().take(MAX_VISIBLE_CARDS).enumerate() {
            let r = Self::card_rect(i, sw, sh, st);
            if !r.contains(mx, my) {
                continue;
            }
            let active = j.state == fop_state::RUNNING || j.state == fop_state::PAUSED;
            if Self::cancel_btn_rect(r).contains(mx, my) {
                if active {
                    let _ = shell_mutate(&format!("fop cancel {}", j.id));
                } else {
                    let _ = shell_mutate(&format!("fop dismiss {}", j.id));
                }
                return true;
            }
            if active && Self::pause_btn_rect(r).contains(mx, my) {
                if j.state == fop_state::RUNNING {
                    let _ = shell_mutate(&format!("fop pause {}", j.id));
                } else {
                    let _ = shell_mutate(&format!("fop resume {}", j.id));
                }
                return true;
            }
            if Self::hide_btn_rect(r).contains(mx, my) {
                self.collapsed = true;
                self.hover_btn = None;
                self.hover_any = false;
                return true;
            }
            return true;
        }
        false
    }

    pub fn render(&self, canvas: &mut Canvas<'_>, theme: &Theme, sw: i32, sh: i32, st: &ShellState) {
        if self.collapsed || st.file_ops.is_empty() {
            return;
        }
        let vis = st.file_ops.len().min(MAX_VISIBLE_CARDS);
        for (i, j) in st.file_ops.iter().take(vis).enumerate() {
            let r = Self::card_rect(i, sw, sh, st);
            self.render_card(canvas, theme, r, j);
        }
        if st.file_ops.len() > MAX_VISIBLE_CARDS {
            let extra = st.file_ops.len() - MAX_VISIBLE_CARDS;
            let mr = Self::more_pill_rect(vis, sw, sh, st);
            let border = if theme.is_light {
                Color::rgba(0, 0, 0, 26)
            } else {
                Color::rgba(255, 255, 255, 28)
            };
            canvas.stroke_rounded_rect(mr, 11, border);
            let txt = tr("fop.more", "+{n} more operation(s)")
                .replace("{n}", &format!("{}", extra));
            canvas.draw_text_centered(mr, &txt, theme.text_muted, 1);
        }
    }

    fn render_card(&self, canvas: &mut Canvas<'_>, theme: &Theme, r: Rect, j: &FileOpCard) {
        let active = j.state == fop_state::RUNNING || j.state == fop_state::PAUSED;
        let accent = match j.state {
            fop_state::PAUSED => theme.warn_amber,
            fop_state::COMPLETED => theme.ok_green,
            fop_state::CANCELLED | fop_state::FAILED => theme.danger_red,
            _ => theme.accent,
        };

        let rim = if theme.is_light {
            Color::rgba(0, 0, 0, 28)
        } else {
            Color::rgba(255, 255, 255, 32)
        };
        canvas.stroke_rounded_rect(r, 14, rim);

        // Left semantic vertical accent stripe
        canvas.fill_rounded_rect(Rect::new(r.x + 3, r.y + 12, 3, r.h - 24), 2, accent);

        // Top-left icon badge (26x26)
        let badge = Rect::new(r.x + 14, r.y + 10, 26, 26);
        canvas.fill_rounded_rect(badge, 8, accent.with_alpha(if theme.is_light { 36 } else { 44 }));
        let icon = match j.state {
            fop_state::COMPLETED => IconId::CheckCircle,
            fop_state::FAILED => IconId::Error,
            fop_state::CANCELLED => IconId::Warning,
            _ => match j.kind {
                fop_kind::MOVE => IconId::Cut,
                fop_kind::DELETE | fop_kind::TRASH => IconId::Trash,
                fop_kind::ARCHIVE_CREATE => IconId::ArchiveApp,
                fop_kind::ARCHIVE_EXTRACT | fop_kind::CUSTOM => IconId::Package,
                _ => IconId::Copy,
            },
        };
        draw_icon(canvas, theme, icon, badge.x + 5, badge.y + 5, 16, 255);

        // Header title
        let title = match j.state {
            fop_state::PAUSED => tr("fop.paused", "Paused"),
            fop_state::COMPLETED => tr("fop.completed", "Completed"),
            fop_state::CANCELLED => tr("fop.cancelled", "Cancelled"),
            fop_state::FAILED => tr("fop.failed", "Failed"),
            _ => match j.kind {
                fop_kind::MOVE => tr("fop.moving", "Moving"),
                fop_kind::DELETE => tr("fop.deleting", "Deleting"),
                fop_kind::TRASH => tr("fop.trashing", "Moving to Trash"),
                fop_kind::ARCHIVE_CREATE => tr("fop.archiving", "Creating Archive"),
                fop_kind::ARCHIVE_EXTRACT => tr("fop.extracting", "Extracting Archive"),
                fop_kind::CUSTOM => tr("fop.working", "Processing"),
                _ => tr("fop.copying", "Copying"),
            },
        };
        let title_x = badge.right() + 9;
        let title_max_w = (r.right() - 96 - title_x).max(60);
        canvas.draw_text_px(title_x, r.y + 14, &title, theme.text_primary, 14, title_max_w);

        // Item counter pill (`done/total`) when multi-item
        if j.total_items > 1 {
            let tw = Canvas::measure_text_px(&title, 14).min(title_max_w);
            let cnt_txt = format!("{}/{}", j.done_items.min(j.total_items), j.total_items);
            let cw = (Canvas::measure_text_px(&cnt_txt, 11) + 12).max(32);
            let cx = title_x + tw + 8;
            if cx + cw < r.right() - 92 {
                let cr = Rect::new(cx, r.y + 13, cw, 18);
                let pill_bg = if theme.is_light {
                    Color::rgba(0, 0, 0, 16)
                } else {
                    Color::rgba(255, 255, 255, 20)
                };
                canvas.fill_rounded_rect(cr, 9, pill_bg);
                canvas.draw_text_centered(cr, &cnt_txt, theme.text_muted, 1);
            }
        }

        // Action buttons: Hide (`—`), Pause/Resume (`||`/`▶`), Cancel/Dismiss (`×`)
        let btn_bg = if theme.is_light {
            Color::rgba(0, 0, 0, 14)
        } else {
            Color::rgba(255, 255, 255, 18)
        };
        let btn_hov = if theme.is_light {
            Color::rgba(0, 0, 0, 28)
        } else {
            Color::rgba(255, 255, 255, 34)
        };

        // 1. Minimize/Hide to Panel (`—`)
        let hb = Self::hide_btn_rect(r);
        let h_hov = self.hover_btn == Some((j.id, 1));
        canvas.fill_rounded_rect(hb, 7, if h_hov { btn_hov } else { btn_bg });
        canvas.fill_rect(
            Rect::new(hb.x + 7, hb.y + hb.h / 2, 10, 2),
            theme.text_primary,
        );

        // 2. Pause / Resume (only while active or paused)
        if active {
            let pb = Self::pause_btn_rect(r);
            let p_hov = self.hover_btn == Some((j.id, 2));
            canvas.fill_rounded_rect(
                pb,
                7,
                if p_hov {
                    accent.with_alpha(72)
                } else {
                    btn_bg
                },
            );
            if j.state == fop_state::RUNNING {
                // Crisp vertical Pause bars (`||`)
                canvas.fill_rect(Rect::new(pb.x + 8, pb.y + 6, 3, 12), theme.text_primary);
                canvas.fill_rect(Rect::new(pb.x + 13, pb.y + 6, 3, 12), theme.text_primary);
            } else {
                // Crisp integer Play triangle (`▶`)
                let ox = pb.x + 9;
                let oy = pb.y + 6;
                for row in 0..12i32 {
                    let half = if row < 6 { row + 1 } else { 12 - row };
                    canvas.fill_rect(Rect::new(ox, oy + row, (half * 3) / 2, 1), accent);
                }
            }
        }

        // 3. Cancel / Dismiss (`×`)
        let xb = Self::cancel_btn_rect(r);
        let x_hov = self.hover_btn == Some((j.id, 3));
        canvas.fill_rounded_rect(
            xb,
            7,
            if x_hov {
                theme.danger_red.with_alpha(195)
            } else {
                btn_bg
            },
        );
        let x_col = if x_hov {
            Color::rgb(255, 255, 255)
        } else {
            theme.text_primary
        };
        for d in 0..9i32 {
            canvas.fill_rect(Rect::new(xb.x + 7 + d, xb.y + 7 + d, 2, 2), x_col);
            canvas.fill_rect(Rect::new(xb.x + 15 - d, xb.y + 7 + d, 2, 2), x_col);
        }

        // Middle row: current file + destination on left, percentage on right
        let detail = if !j.dest_label.is_empty()
            && matches!(
                j.kind,
                fop_kind::COPY
                    | fop_kind::MOVE
                    | fop_kind::TRASH
                    | fop_kind::ARCHIVE_CREATE
                    | fop_kind::ARCHIVE_EXTRACT
            )
        {
            format!("{} -> {}", j.current_name, j.dest_label)
        } else {
            j.current_name.clone()
        };
        let pct_txt = format!("{}%", j.pct);
        let pct_w = Canvas::measure_text_px(&pct_txt, 13) + 6;
        canvas.draw_text_px(
            r.x + 14,
            r.y + 44,
            &detail,
            theme.text_muted,
            12,
            (r.w - 32 - pct_w).max(80),
        );
        canvas.draw_text_px(
            r.right() - pct_w - 10,
            r.y + 43,
            &pct_txt,
            if j.state == fop_state::RUNNING {
                theme.text_primary
            } else {
                accent
            },
            13,
            pct_w + 4,
        );

        // Progress Bar (unified Artan UI component)
        let bar_r = Rect::new(r.x + 14, r.y + 66, r.w - 28, 10);
        draw_progress_bar(canvas, theme, bar_r, j.pct, accent);

        // Bottom row: byte progress (or item count for deletes) on left, compact state hint on right
        let left_meta = if j.total_bytes > 0 {
            format!(
                "{} / {}",
                format_bytes_int(j.done_bytes.min(j.total_bytes)),
                format_bytes_int(j.total_bytes)
            )
        } else {
            let items_word = tr("fop.items", "items");
            format!("{} / {} {}", j.done_items.min(j.total_items), j.total_items, items_word)
        };
        canvas.draw_text_px(
            r.x + 14,
            r.y + 82,
            &left_meta,
            theme.text_muted,
            11,
            (r.w - 130).max(80),
        );

        let right_hint = match j.state {
            fop_state::PAUSED => tr("fop.resume", "Resume"),
            fop_state::COMPLETED => tr("fop.completed", "Completed"),
            fop_state::CANCELLED => tr("fop.cancelled", "Cancelled"),
            fop_state::FAILED => tr("fop.failed", "Failed"),
            _ => String::new(),
        };
        if !right_hint.is_empty() {
            let hw = Canvas::measure_text_px(&right_hint, 11) + 4;
            canvas.draw_text_px(
                r.right() - hw - 12,
                r.y + 82,
                &right_hint,
                accent,
                11,
                hw + 4,
            );
        }
    }
}

/// Pure-integer byte formatter (`B`, `KiB`, `MiB`, `GiB`) with zero floating-point math.
fn format_bytes_int(b: u64) -> String {
    if b < 1024 {
        format!("{} B", b)
    } else if b < 1024 * 1024 {
        format!("{} KiB", (b + 512) / 1024)
    } else if b < 1024 * 1024 * 1024 {
        let tenths = (b.saturating_mul(10)) / (1024 * 1024);
        format!("{}.{} MiB", tenths / 10, tenths % 10)
    } else {
        let tenths = (b.saturating_mul(10)) / (1024 * 1024 * 1024);
        format!("{}.{} GiB", tenths / 10, tenths % 10)
    }
}
