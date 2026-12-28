//! # Artan UI Unified Sortable TableView Component (`artan-ui/src/kit/tableview.rs`)
//!
//! Full-featured sortable multi-column details table shared across Ring 0 and Ring 3 apps:
//! - Clickable sortable column headers with crisp pure-integer pixel triangle sort arrows (zero font-glyph fallback `?`)
//! - Built-in vertical scrolling + scrollbar + mouse-wheel support
//! - Single selection, double-click activation, right-click row & empty-space targeting
//! - Optional multi-selection + rubber-band Marquee selection box
//! - Drag-and-drop row highlight (`drop_target_row`) & per-cell geometry lookup (`cell_rect`).

use alloc::string::String;
use alloc::vec::Vec;

use crate::color::{Color, Rect, Theme};
use crate::icons::{draw_icon, IconId};
use crate::keys;
use crate::kit::scrollview::ScrollState;
use crate::painter::UiPainter;
use crate::runtime::{ctrl_held, shift_held, uptime_ms};
use crate::state::{PointerEvent, WidgetEvent};

/// Standard legacy table row height (`44px`).
pub const TABLE_ROW_HEIGHT: i32 = 44;

/// Default compact details table header height (`34px`).
pub const TABLE_HEADER_HEIGHT: i32 = 34;

/// Default compact details table row height (`38px`).
pub const TABLE_COMPACT_ROW_HEIGHT: i32 = 38;

const DOUBLE_CLICK_MS: u64 = 380;

/// Sort ordering direction for [`TableView`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortDirection {
    #[default]
    Ascending,
    Descending,
}

impl SortDirection {
    #[inline]
    pub const fn toggle(self) -> Self {
        match self {
            Self::Ascending => Self::Descending,
            Self::Descending => Self::Ascending,
        }
    }
}

/// Column definition for [`TableView`]. Set `width = 0` for a flex column absorbing remaining width.
#[derive(Debug, Clone, Copy)]
pub struct TableColSpec<'a> {
    pub label: &'a str,
    pub width: i32,
    pub right_align: bool,
    pub sortable: bool,
}

impl<'a> TableColSpec<'a> {
    pub const fn new(label: &'a str, width: i32, right_align: bool, sortable: bool) -> Self {
        Self {
            label,
            width,
            right_align,
            sortable,
        }
    }

    pub const fn flex(label: &'a str) -> Self {
        Self {
            label,
            width: 0,
            right_align: false,
            sortable: true,
        }
    }
}

/// Single row payload rendered inside a [`TableView`].
#[derive(Debug, Clone)]
pub struct TableRowData {
    pub id: u64,
    pub icon: Option<IconId>,
    pub icon_alpha: u8,
    pub cells: Vec<String>,
    pub primary_color: Option<Color>,
    pub dimmed: bool,
}

impl TableRowData {
    pub fn new(id: u64, cells: Vec<String>) -> Self {
        Self {
            id,
            icon: None,
            icon_alpha: 255,
            cells,
            primary_color: None,
            dimmed: false,
        }
    }

    pub fn with_icon(mut self, icon: IconId) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn with_icon_alpha(mut self, alpha: u8) -> Self {
        self.icon_alpha = alpha;
        self
    }

    pub fn with_primary_color(mut self, col: Color) -> Self {
        self.primary_color = Some(col);
        self
    }

    pub fn with_dimmed(mut self, dimmed: bool) -> Self {
        self.dimmed = dimmed;
        self
    }
}

/// Action emitted by [`TableView::interact`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableAction {
    None,
    Redraw,
    HeaderClicked(usize),
    Selected(usize),
    SelectionChanged,
    Activated(usize),
    RightClicked(usize, i32, i32),
    EmptyRightClicked(i32, i32),
}

/// Draws a crisp 7×4 pure-integer pixel triangle pointing up (`Ascending`) or down (`Descending`).
pub fn draw_sort_triangle<P: UiPainter>(
    painter: &mut P,
    cx: i32,
    cy: i32,
    dir: SortDirection,
    color: Color,
) {
    match dir {
        SortDirection::Ascending => {
            for row in 0..4 {
                let half = row;
                painter.fill_rect(Rect::new(cx - half, cy - 2 + row, half * 2 + 1, 1), color);
            }
        }
        SortDirection::Descending => {
            for row in 0..4 {
                let half = 3 - row;
                painter.fill_rect(Rect::new(cx - half, cy - 2 + row, half * 2 + 1, 1), color);
            }
        }
    }
}

fn resolve_col_widths(total_w: i32, cols: &[TableColSpec<'_>]) -> Vec<i32> {
    let avail = (total_w - 14).max(120);
    let mut fixed_sum = 0i32;
    let mut flex_count = 0i32;
    for c in cols {
        if c.width > 0 {
            fixed_sum += c.width;
        } else {
            flex_count += 1;
        }
    }
    let flex_w = if flex_count > 0 {
        ((avail - fixed_sum) / flex_count).max(110)
    } else {
        0
    };
    let mut out = Vec::with_capacity(cols.len());
    let mut used = 0i32;
    for (i, c) in cols.iter().enumerate() {
        let w = if c.width > 0 {
            c.width
        } else {
            flex_w
        };
        let eff = if i + 1 == cols.len() && flex_count == 0 {
            (avail - used).max(40)
        } else {
            w
        };
        out.push(eff);
        used += eff;
    }
    out
}

fn normalized_marquee(x0: i32, y0: i32, x1: i32, y1: i32) -> Rect {
    let lx = x0.min(x1);
    let ty = y0.min(y1);
    Rect::new(lx, ty, (x0 - x1).abs(), (y0 - y1).abs())
}

fn rects_overlap(a: Rect, b: Rect) -> bool {
    a.x < b.right() && a.right() > b.x && a.y < b.bottom() && a.bottom() > b.y
}

/// Stateful, sortable Artan UI TableView with scrolling, keyboard nav, drop target, and marquee selection.
#[derive(Debug, Clone)]
pub struct TableView {
    pub rows: Vec<TableRowData>,
    pub scroll: ScrollState,
    pub header_height: i32,
    pub row_height: i32,
    pub sort_col: Option<usize>,
    pub sort_dir: SortDirection,
    pub selected: Option<usize>,
    pub multi_selected: Vec<usize>,
    pub multi_select_enabled: bool,
    pub hovered_row: Option<usize>,
    pub hovered_col: Option<usize>,
    pub drop_target_row: Option<usize>,
    pub empty_text: String,
    last_click: Option<(usize, u64)>,
    selection_anchor: Option<usize>,
    pending_collapse: Option<usize>,
    marquee: Option<(i32, i32, i32, i32)>,
    marquee_base: Vec<usize>,
    marquee_additive: bool,
}

impl Default for TableView {
    fn default() -> Self {
        Self::new()
    }
}

impl TableView {
    pub const fn new() -> Self {
        Self {
            rows: Vec::new(),
            scroll: ScrollState::new(),
            header_height: TABLE_HEADER_HEIGHT,
            row_height: TABLE_COMPACT_ROW_HEIGHT,
            sort_col: Some(0),
            sort_dir: SortDirection::Ascending,
            selected: None,
            multi_selected: Vec::new(),
            multi_select_enabled: false,
            hovered_row: None,
            hovered_col: None,
            drop_target_row: None,
            empty_text: String::new(),
            last_click: None,
            selection_anchor: None,
            pending_collapse: None,
            marquee: None,
            marquee_base: Vec::new(),
            marquee_additive: false,
        }
    }

    pub fn with_empty_text(mut self, text: impl Into<String>) -> Self {
        self.empty_text = text.into();
        self
    }

    pub const fn with_multi_select(mut self, enabled: bool) -> Self {
        self.multi_select_enabled = enabled;
        self
    }

    pub const fn with_row_height(mut self, h: i32) -> Self {
        self.row_height = h;
        self
    }

    pub fn set_rows(&mut self, rows: Vec<TableRowData>) {
        self.rows = rows;
        let len = self.rows.len();
        if let Some(s) = self.selected {
            if s >= len {
                self.selected = None;
            }
        }
        self.multi_selected.retain(|&i| i < len);
        if let Some(a) = self.selection_anchor {
            if a >= len {
                self.selection_anchor = None;
            }
        }
        self.pending_collapse = None;
        if let Some(h) = self.hovered_row {
            if h >= len {
                self.hovered_row = None;
            }
        }
        if let Some(d) = self.drop_target_row {
            if d >= len {
                self.drop_target_row = None;
            }
        }
    }

    pub fn set_sort(&mut self, col: usize, dir: SortDirection) {
        self.sort_col = Some(col);
        self.sort_dir = dir;
    }

    pub fn toggle_sort(&mut self, col: usize) -> (usize, SortDirection) {
        if self.sort_col == Some(col) {
            self.sort_dir = self.sort_dir.toggle();
        } else {
            self.sort_col = Some(col);
            self.sort_dir = SortDirection::Ascending;
        }
        (col, self.sort_dir)
    }

    #[inline]
    pub fn is_row_selected(&self, idx: usize) -> bool {
        if self.multi_select_enabled && !self.multi_selected.is_empty() {
            self.multi_selected.contains(&idx)
        } else {
            self.selected == Some(idx)
        }
    }

    pub fn selected_indices(&self) -> Vec<usize> {
        if self.multi_select_enabled && !self.multi_selected.is_empty() {
            self.multi_selected.clone()
        } else if let Some(s) = self.selected {
            alloc::vec![s]
        } else {
            Vec::new()
        }
    }

    pub fn select_single(&mut self, idx: usize) {
        if idx < self.rows.len() {
            self.selected = Some(idx);
            self.selection_anchor = Some(idx);
            self.multi_selected.clear();
            if self.multi_select_enabled {
                self.multi_selected.push(idx);
            }
        }
    }

    pub fn select_all(&mut self) {
        self.multi_selected.clear();
        for i in 0..self.rows.len() {
            self.multi_selected.push(i);
        }
        self.selected = if self.rows.is_empty() { None } else { Some(0) };
        self.selection_anchor = self.selected;
    }

    pub fn clear_selection(&mut self) {
        self.selected = None;
        self.selection_anchor = None;
        self.pending_collapse = None;
        self.multi_selected.clear();
    }

    /// Cancels deferred single-row collapse (e.g., when a multi-selection drag begins).
    #[inline]
    pub fn cancel_pending_collapse(&mut self) {
        self.pending_collapse = None;
    }

    #[inline]
    pub fn header_rect(&self, bounds: Rect) -> Rect {
        Rect::new(bounds.x, bounds.y, bounds.w, self.header_height)
    }

    #[inline]
    pub fn rows_rect(&self, bounds: Rect) -> Rect {
        Rect::new(
            bounds.x,
            bounds.y + self.header_height,
            bounds.w,
            (bounds.h - self.header_height).max(24),
        )
    }

    #[inline]
    pub fn marquee_active(&self) -> bool {
        self.marquee.is_some()
    }

    #[inline]
    pub fn cancel_marquee(&mut self) {
        self.marquee = None;
    }

    pub fn row_at(&self, bounds: Rect, x: i32, y: i32) -> Option<usize> {
        let r = self.rows_rect(bounds);
        if !r.contains(x, y) || x >= r.right() - 10 {
            return None;
        }
        let rel = y - r.y + self.scroll.offset;
        if rel < 0 {
            return None;
        }
        let idx = (rel / self.row_height.max(1)) as usize;
        if idx < self.rows.len() {
            Some(idx)
        } else {
            None
        }
    }

    pub fn cell_rect(
        &self,
        bounds: Rect,
        row_idx: usize,
        col_idx: usize,
        cols: &[TableColSpec<'_>],
    ) -> Option<Rect> {
        if row_idx >= self.rows.len() || col_idx >= cols.len() {
            return None;
        }
        let rows_r = self.rows_rect(bounds);
        let ry = rows_r.y + (row_idx as i32) * self.row_height - self.scroll.offset;
        if ry + self.row_height < rows_r.y || ry > rows_r.bottom() {
            return None;
        }
        let widths = resolve_col_widths(bounds.w, cols);
        let mut cx = rows_r.x;
        for &w in widths.iter().take(col_idx) {
            cx += w;
        }
        Some(Rect::new(cx, ry, widths[col_idx], self.row_height))
    }

    pub fn ensure_visible(&mut self, idx: usize, bounds: Rect) {
        let rows_r = self.rows_rect(bounds);
        let total_h = (self.rows.len() as i32) * self.row_height + 8;
        self.scroll.set_bounds(total_h, rows_r.h);
        let top = (idx as i32) * self.row_height;
        let bot = top + self.row_height;
        if top < self.scroll.offset {
            self.scroll.offset = top;
        } else if bot > self.scroll.offset + rows_r.h {
            self.scroll.offset = (bot - rows_r.h).max(0);
        }
        self.scroll.clamp();
    }

    pub fn on_scroll(&mut self, bounds: Rect, delta_y: i32) -> bool {
        let rows_r = self.rows_rect(bounds);
        let total_h = (self.rows.len() as i32) * self.row_height + 8;
        self.scroll.set_bounds(total_h, rows_r.h);
        self.scroll.scroll_wheel(delta_y, self.row_height * 2)
    }

    pub fn handle_key(&mut self, bounds: Rect, ch: char) -> WidgetEvent {
        let count = self.rows.len();
        if count == 0 {
            return WidgetEvent::None;
        }
        let cur = self.selected.unwrap_or(0);
        let next = match ch {
            keys::UP => cur.saturating_sub(1),
            keys::DOWN => (cur + 1).min(count - 1),
            keys::HOME => 0,
            keys::END => count - 1,
            _ => return WidgetEvent::None,
        };
        self.select_single(next);
        self.ensure_visible(next, bounds);
        WidgetEvent::Selected(next)
    }

    pub fn interact(
        &mut self,
        bounds: Rect,
        cols: &[TableColSpec<'_>],
        ev: PointerEvent,
    ) -> TableAction {
        let hdr_r = self.header_rect(bounds);
        let rows_r = self.rows_rect(bounds);
        let total_h = (self.rows.len() as i32) * self.row_height + 8;
        self.scroll.set_bounds(total_h, rows_r.h);

        let track = Rect::new(rows_r.right() - 8, rows_r.y + 4, 6, (rows_r.h - 8).max(20));
        if self.scroll.interact_scrollbar(track, ev) {
            return TableAction::Redraw;
        }

        let (mx, my) = ev.coords();

        // Active rubber-band marquee selection
        if let Some((x0, y0, _, _)) = self.marquee {
            match ev {
                PointerEvent::Move { .. } => {
                    let cx = mx.clamp(rows_r.x, rows_r.right());
                    let cy = my.clamp(rows_r.y, rows_r.bottom());
                    self.marquee = Some((x0, y0, cx, cy));
                    let mbox = normalized_marquee(x0, y0, cx, cy);
                    self.multi_selected = if self.marquee_additive {
                        self.marquee_base.clone()
                    } else {
                        Vec::new()
                    };
                    for i in 0..self.rows.len() {
                        let ry = rows_r.y + (i as i32) * self.row_height - self.scroll.offset;
                        let rr = Rect::new(rows_r.x + 6, ry + 2, (rows_r.w - 20).max(40), self.row_height - 4);
                        if rects_overlap(mbox, rr) && !self.multi_selected.contains(&i) {
                            self.multi_selected.push(i);
                        }
                    }
                    self.selected = self.multi_selected.last().copied();
                    if self.selection_anchor.is_none() {
                        self.selection_anchor = self.multi_selected.first().copied();
                    }
                    return TableAction::SelectionChanged;
                }
                PointerEvent::Up { .. } => {
                    self.marquee = None;
                    self.marquee_base.clear();
                    self.marquee_additive = false;
                    return TableAction::SelectionChanged;
                }
                _ => {}
            }
        }

        // Column header hover & click
        let widths = resolve_col_widths(bounds.w, cols);
        let mut next_hcol = None;
        if hdr_r.contains(mx, my) {
            let mut cx = hdr_r.x;
            for (i, (&cw, spec)) in widths.iter().zip(cols.iter()).enumerate() {
                if cw > 0 && mx >= cx && mx < cx + cw {
                    if spec.sortable {
                        next_hcol = Some(i);
                        if matches!(ev, PointerEvent::Down { button: 1, .. }) {
                            self.toggle_sort(i);
                            return TableAction::HeaderClicked(i);
                        }
                    }
                    break;
                }
                cx += cw;
            }
        }

        let next_hrow = self.row_at(bounds, mx, my);
        let hover_changed = next_hcol != self.hovered_col || next_hrow != self.hovered_row;
        self.hovered_col = next_hcol;
        self.hovered_row = next_hrow;

        match ev {
            PointerEvent::Down { x, y, button: 1 } => {
                let ctrl = ctrl_held();
                let shift = shift_held();
                if let Some(idx) = self.row_at(bounds, x, y) {
                    let now = uptime_ms();
                    let is_dbl = !ctrl
                        && !shift
                        && self
                            .last_click
                            .map(|(p, t)| p == idx && now.saturating_sub(t) <= DOUBLE_CLICK_MS)
                            .unwrap_or(false);
                    if is_dbl {
                        self.last_click = None;
                        self.pending_collapse = None;
                        self.select_single(idx);
                        return TableAction::Activated(idx);
                    }
                    if self.multi_select_enabled && shift {
                        let anchor = self.selection_anchor.or(self.selected).unwrap_or(idx);
                        self.selection_anchor = Some(anchor);
                        let (lo, hi) = (anchor.min(idx), anchor.max(idx));
                        if !ctrl {
                            self.multi_selected.clear();
                        }
                        for i in lo..=hi {
                            if !self.multi_selected.contains(&i) {
                                self.multi_selected.push(i);
                            }
                        }
                        self.selected = Some(idx);
                        self.last_click = None;
                        self.pending_collapse = None;
                        return TableAction::SelectionChanged;
                    }
                    if self.multi_select_enabled && ctrl {
                        if self.multi_selected.is_empty() {
                            if let Some(prev) = self.selected {
                                self.multi_selected.push(prev);
                            }
                        }
                        if let Some(pos) = self.multi_selected.iter().position(|&v| v == idx) {
                            self.multi_selected.remove(pos);
                            self.selected = self.multi_selected.last().copied();
                        } else {
                            self.multi_selected.push(idx);
                            self.selected = Some(idx);
                            self.selection_anchor = Some(idx);
                        }
                        self.last_click = None;
                        self.pending_collapse = None;
                        return TableAction::SelectionChanged;
                    }
                    self.last_click = Some((idx, now));
                    if self.multi_select_enabled
                        && self.multi_selected.len() > 1
                        && self.multi_selected.contains(&idx)
                    {
                        self.selected = Some(idx);
                        self.pending_collapse = Some(idx);
                    } else {
                        self.select_single(idx);
                        self.pending_collapse = None;
                    }
                    return TableAction::Selected(idx);
                } else if rows_r.contains(x, y) && x < rows_r.right() - 10 {
                    let additive = self.multi_select_enabled && (ctrl || shift);
                    if additive {
                        self.marquee_base = self.selected_indices();
                        self.marquee_additive = true;
                    } else {
                        self.clear_selection();
                        self.marquee_base.clear();
                        self.marquee_additive = false;
                    }
                    self.last_click = None;
                    self.pending_collapse = None;
                    if self.multi_select_enabled {
                        self.marquee = Some((x, y, x, y));
                    }
                    return TableAction::SelectionChanged;
                }
            }
            PointerEvent::Up { button: 1, .. } => {
                if let Some(idx) = self.pending_collapse.take() {
                    self.select_single(idx);
                    return TableAction::SelectionChanged;
                }
            }
            PointerEvent::Down { x, y, button: 2 } => {
                if let Some(idx) = self.row_at(bounds, x, y) {
                    if !self.is_row_selected(idx) {
                        self.select_single(idx);
                    }
                    return TableAction::RightClicked(idx, x, y);
                } else if rows_r.contains(x, y) {
                    return TableAction::EmptyRightClicked(x, y);
                }
            }
            _ => {}
        }

        if hover_changed {
            TableAction::Redraw
        } else {
            TableAction::None
        }
    }

    pub fn draw<P: UiPainter>(
        &mut self,
        painter: &mut P,
        theme: &Theme,
        bounds: Rect,
        cols: &[TableColSpec<'_>],
    ) {
        let hdr_r = self.header_rect(bounds);
        let rows_r = self.rows_rect(bounds);
        let widths = resolve_col_widths(bounds.w, cols);

        let hbg = if theme.is_light {
            Color::rgb(240, 245, 252).with_alpha(152)
        } else {
            theme.surface_alt.with_alpha(88)
        };
        let sep = if theme.is_light {
            theme.border.with_alpha(72)
        } else {
            Color::rgba(255, 255, 255, 24)
        };
        painter.fill_rect(hdr_r, hbg);
        painter.fill_rect(Rect::new(hdr_r.x, hdr_r.bottom() - 1, hdr_r.w, 1), sep);

        let mut cx = hdr_r.x;
        for (i, (&cw, spec)) in widths.iter().zip(cols.iter()).enumerate() {
            if cw <= 0 {
                continue;
            }
            let r = Rect::new(cx, hdr_r.y, cw, hdr_r.h);
            if self.hovered_col == Some(i) {
                painter.fill_rect(r, theme.accent.with_alpha(26));
            }
            let is_sorted = self.sort_col == Some(i);
            let fg = if is_sorted {
                theme.text_primary
            } else {
                theme.text_muted
            };
            let arrow_reserve = if is_sorted { 16 } else { 0 };
            if spec.right_align {
                painter.draw_text_right(
                    Rect::new(r.x, r.y + (r.h - 16) / 2, (r.w - 10 - arrow_reserve).max(16), 16),
                    spec.label,
                    fg,
                    1,
                    0,
                );
                if is_sorted {
                    draw_sort_triangle(painter, r.right() - 14, r.y + r.h / 2, self.sort_dir, theme.accent);
                }
            } else {
                let text_x = r.x + 14;
                let max_w = (r.w - 20 - arrow_reserve).max(16);
                painter.draw_text_px(text_x, r.y + (r.h - 14) / 2, spec.label, fg, 13, max_w);
                if is_sorted {
                    let lbl_est = ((spec.label.chars().count() as i32) * 8).min(max_w);
                    let tri_x = (text_x + lbl_est + 10).min(r.right() - 12);
                    draw_sort_triangle(painter, tri_x, r.y + r.h / 2, self.sort_dir, theme.accent);
                }
            }
            if i > 0 {
                painter.fill_rect(Rect::new(cx, hdr_r.y + 7, 1, hdr_r.h - 14), sep);
            }
            cx += cw;
        }

        // Scrollable rows
        let total_h = (self.rows.len() as i32) * self.row_height + 8;
        self.scroll.set_bounds(total_h, rows_r.h);

        painter.set_clip(Some(rows_r));
        if self.rows.is_empty() {
            if !self.empty_text.is_empty() {
                painter.draw_text_centered(
                    Rect::new(rows_r.x, rows_r.y + 36, rows_r.w, 28),
                    &self.empty_text,
                    theme.text_muted,
                    1,
                );
            }
        } else {
            for (i, row) in self.rows.iter().enumerate() {
                let ry = rows_r.y + (i as i32) * self.row_height - self.scroll.offset;
                if ry + self.row_height < rows_r.y || ry > rows_r.bottom() {
                    continue;
                }
                let rr = Rect::new(
                    rows_r.x + 6,
                    ry + 2,
                    (rows_r.w - 20).max(80),
                    self.row_height - 4,
                );
                let is_drop = self.drop_target_row == Some(i);
                let is_sel = self.is_row_selected(i);
                let is_hov = self.hovered_row == Some(i);

                if is_drop {
                    painter.fill_rounded_rect(rr, 8, theme.accent.with_alpha(86));
                    painter.stroke_rounded_rect(rr, 8, theme.accent.with_alpha(235));
                } else if is_sel {
                    painter.fill_rounded_rect(
                        rr,
                        8,
                        theme.accent.with_alpha(if theme.is_light { 46 } else { 64 }),
                    );
                    painter.stroke_rounded_rect(rr, 8, theme.accent.with_alpha(145));
                } else if is_hov {
                    painter.fill_rounded_rect(
                        rr,
                        8,
                        if theme.is_light {
                            Color::rgba(0, 0, 0, 12)
                        } else {
                            Color::rgba(255, 255, 255, 18)
                        },
                    );
                }

                let mut rx = rows_r.x;
                for (ci, (&cw, spec)) in widths.iter().zip(cols.iter()).enumerate() {
                    if cw <= 0 {
                        continue;
                    }
                    let txt = row.cells.get(ci).map(|s| s.as_str()).unwrap_or("");
                    if ci == 0 {
                        let mut text_x = rx + 14;
                        if let Some(ic) = row.icon {
                            let alpha = if row.dimmed { row.icon_alpha / 2 } else { row.icon_alpha };
                            draw_icon(
                                painter,
                                theme,
                                ic,
                                rx + 14,
                                ry + (self.row_height - 18) / 2,
                                18,
                                alpha,
                            );
                            text_x = rx + 40;
                        }
                        let fg = if row.dimmed {
                            theme.text_muted
                        } else {
                            row.primary_color.unwrap_or(theme.text_primary)
                        };
                        painter.draw_text_px(
                            text_x,
                            ry + (self.row_height - 15) / 2,
                            txt,
                            fg,
                            14,
                            (rx + cw - text_x - 8).max(24),
                        );
                    } else {
                        let fg = if is_sel && !row.dimmed {
                            theme.text_primary
                        } else {
                            theme.text_muted
                        };
                        if spec.right_align {
                            painter.draw_text_right(
                                Rect::new(rx, ry + (self.row_height - 14) / 2, (cw - 14).max(16), 16),
                                txt,
                                fg,
                                1,
                                0,
                            );
                        } else {
                            painter.draw_text_px(
                                rx + 14,
                                ry + (self.row_height - 14) / 2,
                                txt,
                                fg,
                                13,
                                (cw - 20).max(16),
                            );
                        }
                    }
                    rx += cw;
                }
            }
        }

        // Rubber-band marquee overlay
        if let Some((x0, y0, x1, y1)) = self.marquee {
            let m = normalized_marquee(x0, y0, x1, y1);
            if m.w > 3 || m.h > 3 {
                painter.fill_rounded_rect(m, 6, theme.accent.with_alpha(52));
                painter.stroke_rounded_rect(m, 6, theme.border_focus.with_alpha(220));
            }
        }
        painter.set_clip(None);

        let track = Rect::new(rows_r.right() - 8, rows_r.y + 4, 6, (rows_r.h - 8).max(20));
        self.scroll.draw_scrollbar(painter, theme, track);
    }
}

/// Legacy column definition for [`draw_table_header`] and [`draw_table_row`].
#[derive(Debug, Clone, Copy)]
pub struct TableColumn<'a> {
    pub label: &'a str,
    pub width: i32,
    pub right_align: bool,
}

pub fn draw_table_header<P: UiPainter>(
    painter: &mut P,
    theme: &Theme,
    rect: Rect,
    cols: &[TableColumn<'_>],
) {
    painter.fill_rounded_rect(
        rect,
        7,
        theme.surface_alt.with_alpha(if theme.is_light { 126 } else { 96 }),
    );
    let mut x = rect.x + 8;
    for (i, col) in cols.iter().enumerate() {
        let cw = if i + 1 == cols.len() {
            (rect.right() - 8 - x).max(24)
        } else {
            col.width
        };
        let cell = Rect::new(x, rect.y, cw, rect.h);
        let hdr_fg = theme.text_primary.mix(theme.text_muted, 96);
        if col.right_align {
            painter.draw_text_right(cell, col.label, hdr_fg, 1, 4);
        } else {
            painter.draw_text(cell.x, cell.y + (cell.h - 16) / 2, col.label, hdr_fg, cw - 6);
        }
        x += cw;
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_table_row<P: UiPainter>(
    painter: &mut P,
    theme: &Theme,
    rect: Rect,
    cols: &[TableColumn<'_>],
    cells: &[&str],
    selected: bool,
    hovered: bool,
    accent_first: Option<Color>,
) {
    if selected {
        painter.fill_rounded_rect(
            rect,
            7,
            theme.accent.with_alpha(if theme.is_light { 48 } else { 64 }),
        );
        painter.stroke_rounded_rect(rect, 7, theme.accent.with_alpha(135));
    } else if hovered {
        painter.fill_rounded_rect(
            rect,
            7,
            if theme.is_light {
                Color::rgb(255, 255, 255).with_alpha(128)
            } else {
                Color::rgba(255, 255, 255, 24)
            },
        );
    }
    let mut x = rect.x + 8;
    for (i, col) in cols.iter().enumerate() {
        let cw = if i + 1 == cols.len() {
            (rect.right() - 8 - x).max(24)
        } else {
            col.width
        };
        let text = cells.get(i).copied().unwrap_or("");
        let fg = if i == 0 {
            accent_first.unwrap_or(theme.text_primary)
        } else if selected {
            theme.text_primary
        } else {
            theme.text_muted
        };
        let cell = Rect::new(x, rect.y, cw, rect.h);
        if col.right_align {
            painter.draw_text_right(cell, text, fg, 1, 4);
        } else {
            painter.draw_text(cell.x, cell.y + (cell.h - 16) / 2, text, fg, cw - 6);
        }
        x += cw;
    }
}
