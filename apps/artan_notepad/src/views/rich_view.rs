//! # Notepad Rich Visual Editor & Markdown Preview (`src/views/rich_view.rs`)
//!
//! Renders Markdown formatting live inside the editor (headings with scaled font sizes,
//! **bold**, *italic*, __underline__, ~~strikethrough~~, `inline code`, [links](url),
//! Left/Center/Right `<p align="...">` alignment, bullets, checklists, blockquotes, and
//! horizontal dividers) with pixel-accurate caret placement and mouse selection, plus a
//! clean read-only Markdown Preview mode.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan::cursor_kind;
use libartan_ui::{
    ArtanWindow, Canvas, Color, PointerEvent, Rect, TextBox, Theme,
};

use crate::models::notepad_model::{DefaultAlign, NotepadModel};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LineAlign {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BlockKind {
    Normal,
    Heading(u8),
    Bullet,
    Numbered,
    Check(bool),
    Quote,
    Rule,
    CodeFence,
}

#[derive(Clone, Copy)]
struct StyledRun {
    start_char: usize,
    end_char: usize,
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    code: bool,
    link: bool,
    dim_syntax: bool,
}

struct LineMeta {
    kind: BlockKind,
    align: LineAlign,
    font_px: i32,
    row_h: i32,
    prefix_chars: usize,
    suffix_chars: usize,
}

fn default_line_align(d: DefaultAlign) -> LineAlign {
    match d {
        DefaultAlign::Center => LineAlign::Center,
        DefaultAlign::Right => LineAlign::Right,
        DefaultAlign::Left => LineAlign::Left,
    }
}

fn analyze_line(line: &str, base_px: i32, def_align: DefaultAlign) -> LineMeta {
    let mut align = default_line_align(def_align);
    let mut prefix_chars = 0usize;
    let mut suffix_chars = 0usize;
    let mut inner = line;

    let trimmed = line.trim();
    for (tag, al) in [
        ("<p align=\"center\">", LineAlign::Center),
        ("<p align=\"right\">", LineAlign::Right),
        ("<p align=\"left\">", LineAlign::Left),
    ] {
        if let Some(rest) = trimmed.strip_prefix(tag) {
            if let Some(mid) = rest.strip_suffix("</p>") {
                align = al;
                let lead_ws = line.len() - line.trim_start().len();
                let trail_ws = line.len() - line.trim_end().len();
                prefix_chars = line[..lead_ws].chars().count() + tag.chars().count();
                suffix_chars = "</p>".chars().count() + line[line.len() - trail_ws..].chars().count();
                inner = mid;
                break;
            }
        }
    }

    let t = inner.trim();
    let kind = if t.starts_with("```") {
        BlockKind::CodeFence
    } else if t == "---" || t == "***" || t == "___" {
        BlockKind::Rule
    } else if inner.starts_with("### ") {
        BlockKind::Heading(3)
    } else if inner.starts_with("## ") {
        BlockKind::Heading(2)
    } else if inner.starts_with("# ") {
        BlockKind::Heading(1)
    } else if inner.trim_start().starts_with("- [x] ") || inner.trim_start().starts_with("- [X] ") {
        BlockKind::Check(true)
    } else if inner.trim_start().starts_with("- [ ] ") {
        BlockKind::Check(false)
    } else if inner.trim_start().starts_with("- ") || inner.trim_start().starts_with("* ") {
        BlockKind::Bullet
    } else if inner.trim_start().starts_with("> ") {
        BlockKind::Quote
    } else {
        let s = inner.trim_start();
        let bytes = s.as_bytes();
        let mut d = 0usize;
        while d < bytes.len() && bytes[d].is_ascii_digit() {
            d += 1;
        }
        if d > 0 && d + 1 < bytes.len() && bytes[d] == b'.' && bytes[d + 1] == b' ' {
            BlockKind::Numbered
        } else {
            BlockKind::Normal
        }
    };

    let font_px = match kind {
        BlockKind::Heading(1) => (base_px + 10).min(30),
        BlockKind::Heading(2) => (base_px + 6).min(26),
        BlockKind::Heading(3) => (base_px + 3).min(23),
        _ => base_px,
    };
    let row_h = match kind {
        BlockKind::Heading(1) => font_px + 12,
        BlockKind::Heading(2) => font_px + 10,
        BlockKind::Heading(3) => font_px + 8,
        BlockKind::Rule => 18,
        _ => (font_px + 6).max(20),
    };

    LineMeta {
        kind,
        align,
        font_px,
        row_h,
        prefix_chars,
        suffix_chars,
    }
}

/// Parses a line into contiguous character-indexed styled runs covering `0..chars.len()`.
/// Guarantees every character appears in order with zero gaps so editor hit-testing stays 1:1.
fn parse_inline_runs(line: &str, meta: &LineMeta) -> Vec<StyledRun> {
    let chars: Vec<char> = line.chars().collect();
    let n = chars.len();
    if n == 0 {
        return Vec::new();
    }

    let mut runs = Vec::new();
    let is_heading = matches!(meta.kind, BlockKind::Heading(_));

    let content_start = meta.prefix_chars.min(n);
    let content_end = n.saturating_sub(meta.suffix_chars).max(content_start);

    if content_start > 0 {
        runs.push(StyledRun {
            start_char: 0,
            end_char: content_start,
            bold: false,
            italic: false,
            underline: false,
            strike: false,
            code: false,
            link: false,
            dim_syntax: true,
        });
    }

    // Leading heading / blockquote / list syntax marker dimming
    let mut i = content_start;
    if let BlockKind::Heading(lvl) = meta.kind {
        let mlen = (lvl as usize) + 1; // "# " / "## " / "### "
        let end = (i + mlen).min(content_end);
        runs.push(StyledRun {
            start_char: i,
            end_char: end,
            bold: true,
            italic: false,
            underline: false,
            strike: false,
            code: false,
            link: false,
            dim_syntax: true,
        });
        i = end;
    } else if meta.kind == BlockKind::Quote {
        while i < content_end && chars[i] == ' ' {
            i += 1;
        }
        let m_end = (i + 2).min(content_end);
        if i > content_start {
            runs.push(StyledRun {
                start_char: content_start,
                end_char: i,
                bold: false,
                italic: false,
                underline: false,
                strike: false,
                code: false,
                link: false,
                dim_syntax: false,
            });
        }
        runs.push(StyledRun {
            start_char: i,
            end_char: m_end,
            bold: false,
            italic: false,
            underline: false,
            strike: false,
            code: false,
            link: false,
            dim_syntax: true,
        });
        i = m_end;
    }

    let push_plain = |runs: &mut Vec<StyledRun>, s: usize, e: usize| {
        if e > s {
            runs.push(StyledRun {
                start_char: s,
                end_char: e,
                bold: is_heading,
                italic: false,
                underline: false,
                strike: false,
                code: false,
                link: false,
                dim_syntax: false,
            });
        }
    };

    let mut plain_start = i;
    while i < content_end {
        // 1. Inline code: `...`
        if chars[i] == '`' {
            if let Some(rel_end) = chars[i + 1..content_end].iter().position(|&c| c == '`') {
                let end = i + 1 + rel_end;
                if end > i + 1 {
                    push_plain(&mut runs, plain_start, i);
                    runs.push(StyledRun {
                        start_char: i,
                        end_char: i + 1,
                        bold: false,
                        italic: false,
                        underline: false,
                        strike: false,
                        code: true,
                        link: false,
                        dim_syntax: true,
                    });
                    runs.push(StyledRun {
                        start_char: i + 1,
                        end_char: end,
                        bold: false,
                        italic: false,
                        underline: false,
                        strike: false,
                        code: true,
                        link: false,
                        dim_syntax: false,
                    });
                    runs.push(StyledRun {
                        start_char: end,
                        end_char: end + 1,
                        bold: false,
                        italic: false,
                        underline: false,
                        strike: false,
                        code: true,
                        link: false,
                        dim_syntax: true,
                    });
                    i = end + 1;
                    plain_start = i;
                    continue;
                }
            }
        }

        // 2. Two-char delimiters: **bold**, __underline__, ~~strike~~
        if i + 1 < content_end {
            let pair = (chars[i], chars[i + 1]);
            if matches!(pair, ('*', '*') | ('_', '_') | ('~', '~')) {
                let mut j = i + 2;
                let mut found = None;
                while j + 1 < content_end {
                    if chars[j] == pair.0 && chars[j + 1] == pair.1 {
                        found = Some(j);
                        break;
                    }
                    j += 1;
                }
                if let Some(end) = found {
                    if end > i + 2 {
                        push_plain(&mut runs, plain_start, i);
                        runs.push(StyledRun {
                            start_char: i,
                            end_char: i + 2,
                            bold: false,
                            italic: false,
                            underline: false,
                            strike: false,
                            code: false,
                            link: false,
                            dim_syntax: true,
                        });
                        runs.push(StyledRun {
                            start_char: i + 2,
                            end_char: end,
                            bold: is_heading || pair.0 == '*',
                            italic: false,
                            underline: pair.0 == '_',
                            strike: pair.0 == '~',
                            code: false,
                            link: false,
                            dim_syntax: false,
                        });
                        runs.push(StyledRun {
                            start_char: end,
                            end_char: end + 2,
                            bold: false,
                            italic: false,
                            underline: false,
                            strike: false,
                            code: false,
                            link: false,
                            dim_syntax: true,
                        });
                        i = end + 2;
                        plain_start = i;
                        continue;
                    }
                }
            }
        }

        // 3. Single-char *italic* (avoid matching ** or space after *)
        if chars[i] == '*' && i + 1 < content_end && chars[i + 1] != '*' && chars[i + 1] != ' ' {
            if let Some(rel_end) = chars[i + 1..content_end].iter().position(|&c| c == '*') {
                let end = i + 1 + rel_end;
                if end > i + 1 {
                    push_plain(&mut runs, plain_start, i);
                    runs.push(StyledRun {
                        start_char: i,
                        end_char: i + 1,
                        bold: false,
                        italic: false,
                        underline: false,
                        strike: false,
                        code: false,
                        link: false,
                        dim_syntax: true,
                    });
                    runs.push(StyledRun {
                        start_char: i + 1,
                        end_char: end,
                        bold: is_heading,
                        italic: true,
                        underline: false,
                        strike: false,
                        code: false,
                        link: false,
                        dim_syntax: false,
                    });
                    runs.push(StyledRun {
                        start_char: end,
                        end_char: end + 1,
                        bold: false,
                        italic: false,
                        underline: false,
                        strike: false,
                        code: false,
                        link: false,
                        dim_syntax: true,
                    });
                    i = end + 1;
                    plain_start = i;
                    continue;
                }
            }
        }

        // 4. Markdown hyperlink: [label](url)
        if chars[i] == '[' {
            if let Some(rb_rel) = chars[i + 1..content_end].iter().position(|&c| c == ']') {
                let rb = i + 1 + rb_rel;
                if rb + 1 < content_end && chars[rb + 1] == '(' {
                    if let Some(rp_rel) = chars[rb + 2..content_end].iter().position(|&c| c == ')') {
                        let rp = rb + 2 + rp_rel;
                        if rb > i + 1 {
                            push_plain(&mut runs, plain_start, i);
                            runs.push(StyledRun {
                                start_char: i,
                                end_char: i + 1,
                                bold: false,
                                italic: false,
                                underline: false,
                                strike: false,
                                code: false,
                                link: false,
                                dim_syntax: true,
                            });
                            runs.push(StyledRun {
                                start_char: i + 1,
                                end_char: rb,
                                bold: is_heading,
                                italic: false,
                                underline: true,
                                strike: false,
                                code: false,
                                link: true,
                                dim_syntax: false,
                            });
                            runs.push(StyledRun {
                                start_char: rb,
                                end_char: rp + 1,
                                bold: false,
                                italic: false,
                                underline: false,
                                strike: false,
                                code: false,
                                link: false,
                                dim_syntax: true,
                            });
                            i = rp + 1;
                            plain_start = i;
                            continue;
                        }
                    }
                }
            }
        }

        i += 1;
    }

    push_plain(&mut runs, plain_start, content_end);

    if content_end < n {
        runs.push(StyledRun {
            start_char: content_end,
            end_char: n,
            bold: false,
            italic: false,
            underline: false,
            strike: false,
            code: false,
            link: false,
            dim_syntax: true,
        });
    }

    runs
}

fn line_origin_x(
    line: &str,
    meta: &LineMeta,
    content_x: i32,
    content_w: i32,
    scroll_x: i32,
) -> i32 {
    let total_w = Canvas::measure_text_px(line, meta.font_px);
    match meta.align {
        LineAlign::Left => content_x - scroll_x,
        LineAlign::Center => {
            if total_w < content_w {
                content_x + (content_w - total_w) / 2
            } else {
                content_x - scroll_x
            }
        }
        LineAlign::Right => {
            if total_w < content_w {
                content_x + (content_w - total_w)
            } else {
                content_x - scroll_x
            }
        }
    }
}

fn rich_hit_pos(model: &NotepadModel, rect: Rect, mx: i32, my: i32) -> (usize, usize) {
    let ed = &model.cur().editor;
    let gw = ed.gutter_w();
    let content_x = rect.x + gw + 8;
    let content_w = (rect.w - gw - 26).max(24);
    let base_px = model.base_font_px();
    let sx_off = if ed.word_wrap { 0 } else { ed.scroll_x };

    let target_y = (my - (rect.y + 6)) + ed.scroll.offset;
    let mut y = 0i32;
    let mut hit_li = ed.lines.len().saturating_sub(1);
    let mut hit_meta = analyze_line(&ed.lines[hit_li], base_px, model.default_align);

    for (li, line) in ed.lines.iter().enumerate() {
        let meta = analyze_line(line, base_px, model.default_align);
        if target_y < y + meta.row_h || li + 1 == ed.lines.len() {
            hit_li = li;
            hit_meta = meta;
            break;
        }
        y += meta.row_h;
    }

    let line = &ed.lines[hit_li];
    let ox = line_origin_x(line, &hit_meta, content_x, content_w, sx_off);
    let rel_x = (mx - ox).max(0);
    let mut acc = 0i32;
    let mut col = line.chars().count();
    for (ci, ch) in line.chars().enumerate() {
        let mut buf = [0u8; 4];
        let cw = Canvas::measure_text_px(ch.encode_utf8(&mut buf), hit_meta.font_px);
        if rel_x < acc + cw / 2 {
            col = ci;
            break;
        }
        acc += cw;
    }
    (hit_li, col)
}

/// Interactive pointer handler for the live Rich Editor (click, drag-selection, scrollbar, I-Beam cursor).
pub fn interact_rich_editor(
    win: &mut ArtanWindow,
    model: &mut NotepadModel,
    rect: Rect,
    ev: PointerEvent,
) -> bool {
    let base_px = model.base_font_px();
    let def_align = model.default_align;
    let total_h: i32 = model
        .cur()
        .editor
        .lines
        .iter()
        .map(|l| analyze_line(l, base_px, def_align).row_h)
        .sum::<i32>()
        + 28;

    let sb_track = Rect::new(rect.right() - 12, rect.y + 4, 8, rect.h - 8);
    {
        let ed = &mut model.cur_mut().editor;
        ed.scroll.set_bounds(total_h, rect.h - 12);
        if ed.scroll.interact_scrollbar(sb_track, ev) {
            win.setCursor(cursor_kind::ARROW);
            return true;
        }
    }

    let gw = model.cur().editor.gutter_w();
    let text_area = Rect::new(rect.x + gw, rect.y, rect.w - gw - 14, rect.h);
    let (mx, my) = ev.coords();
    if text_area.contains(mx, my) {
        win.setCursor(cursor_kind::IBEAM);
    } else if !model.rich_dragging_sel {
        win.setCursor(cursor_kind::ARROW);
    }

    match ev {
        PointerEvent::Down { x, y, button: 1 } if rect.contains(x, y) => {
            let (li, col) = rich_hit_pos(model, rect, x, y);
            let ed = &mut model.cur_mut().editor;
            ed.cur_line = li;
            ed.cur_col = col;
            ed.sel_anchor = Some((li, col));
            model.rich_dragging_sel = true;
            return true;
        }
        PointerEvent::Move { x, y } if model.rich_dragging_sel => {
            let (li, col) = rich_hit_pos(model, rect, x, y);
            let ed = &mut model.cur_mut().editor;
            if li != ed.cur_line || col != ed.cur_col {
                ed.cur_line = li;
                ed.cur_col = col;
                return true;
            }
        }
        PointerEvent::Up { button: 1, .. } if model.rich_dragging_sel => {
            model.rich_dragging_sel = false;
            let ed = &mut model.cur_mut().editor;
            if ed.sel_anchor == Some((ed.cur_line, ed.cur_col)) {
                ed.sel_anchor = None;
            }
            return true;
        }
        _ => {}
    }
    false
}

/// Renders the live editable Rich Text / Markdown surface inside `rect`.
pub fn draw_rich_editor(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    model: &mut NotepadModel,
    rect: Rect,
) {
    let base_px = model.base_font_px();
    let def_align = model.default_align;
    let ed = &mut model.cur_mut().editor;
    let gw = ed.gutter_w();
    let content_x = rect.x + gw + 8;
    let content_w = (rect.w - gw - 26).max(24);

    let metas: Vec<LineMeta> = ed
        .lines
        .iter()
        .map(|l| analyze_line(l, base_px, def_align))
        .collect();
    let total_h: i32 = metas.iter().map(|m| m.row_h).sum::<i32>() + 28;
    ed.scroll.set_bounds(total_h, rect.h - 12);

    // Editor glass surface & gutter
    let editor_bg = if theme.is_light {
        Color::rgb(255, 255, 255).with_alpha(152)
    } else {
        theme.bg.with_alpha(108)
    };
    canvas.fill_rounded_rect(rect, 10, editor_bg);
    canvas.stroke_rounded_rect(
        rect,
        10,
        if theme.is_light {
            theme.border.with_alpha(72)
        } else {
            Color::rgba(255, 255, 255, 26)
        },
    );
    if ed.show_line_numbers {
        canvas.fill_rounded_rect(
            Rect::new(rect.x, rect.y, gw, rect.h),
            8,
            theme.surface_alt.with_alpha(if theme.is_light { 86 } else { 64 }),
        );
        canvas.fill_rect(
            Rect::new(rect.x + gw, rect.y + 4, 1, rect.h - 8),
            if theme.is_light {
                theme.border.with_alpha(75)
            } else {
                Color::rgba(255, 255, 255, 24)
            },
        );
    }

    let sel = ed.selection_bounds();
    let q_cmp = if ed.case_sensitive {
        ed.find_query.clone()
    } else {
        ed.find_query.to_ascii_lowercase()
    };
    let q_chars = ed.find_query.chars().count();
    let sx_off = if ed.word_wrap { 0 } else { ed.scroll_x };

    let mut y_acc = 0i32;
    for (li, line) in ed.lines.iter().enumerate() {
        let meta = &metas[li];
        let py = rect.y + 6 + y_acc - ed.scroll.offset;
        y_acc += meta.row_h;

        if py + meta.row_h < rect.y + 2 || py > rect.bottom() - 8 {
            continue;
        }

        // Active line highlight
        if li == ed.cur_line {
            canvas.fill_rect(
                Rect::new(rect.x + gw + 2, py, (rect.w - gw - 16).max(8), meta.row_h),
                theme.surface_alt.with_alpha(if theme.is_light { 90 } else { 72 }),
            );
        }

        // Gutter line number
        if ed.show_line_numbers {
            let num = format!("{}", li + 1);
            canvas.draw_text_right(
                Rect::new(rect.x, py, gw - 4, meta.row_h),
                &num,
                if li == ed.cur_line {
                    theme.accent
                } else {
                    theme.text_muted
                },
                1,
                4,
            );
        }

        // Visual block accent decorations (blockquote bar / horizontal divider)
        if meta.kind == BlockKind::Quote {
            canvas.fill_rounded_rect(
                Rect::new(content_x - 4, py + 2, 3, meta.row_h - 4),
                1,
                theme.accent.with_alpha(180),
            );
        } else if meta.kind == BlockKind::Rule {
            canvas.fill_rect(
                Rect::new(content_x, py + meta.row_h / 2, content_w, 1),
                theme.border.with_alpha(140),
            );
        }

        let ox = line_origin_x(line, meta, content_x, content_w, sx_off);
        let text_y = py + (meta.row_h - meta.font_px) / 2;

        // Find highlights
        if !q_cmp.is_empty() {
            let hay = if ed.case_sensitive {
                line.clone()
            } else {
                line.to_ascii_lowercase()
            };
            let mut pos = 0;
            while let Some(rel) = hay[pos..].find(&q_cmp) {
                let abs = pos + rel;
                let mc = hay[..abs].chars().count();
                let mb0 = TextBox::byte_index_of_char(line, mc);
                let mb1 = TextBox::byte_index_of_char(line, mc + q_chars);
                let hx = ox + Canvas::measure_text_px(&line[..mb0], meta.font_px);
                let hw = Canvas::measure_text_px(&line[mb0..mb1], meta.font_px).max(6);
                let x0 = hx.max(content_x);
                let x1 = (hx + hw).min(content_x + content_w);
                if x1 > x0 {
                    canvas.fill_rounded_rect(
                        Rect::new(x0, py + 1, x1 - x0, meta.row_h - 2),
                        3,
                        theme.warn_amber.with_alpha(85),
                    );
                }
                pos = abs + q_cmp.len().max(1);
            }
        }

        // Selection highlight
        if let Some(((l0, c0), (l1, c1))) = sel {
            if li >= l0 && li <= l1 {
                let sc0 = if li == l0 { c0 } else { 0 };
                let sc1 = if li == l1 { c1 } else { line.chars().count() };
                let b0 = TextBox::byte_index_of_char(line, sc0);
                let b1 = TextBox::byte_index_of_char(line, sc1);
                let sx = ox + Canvas::measure_text_px(&line[..b0], meta.font_px);
                let sw = if sc1 > sc0 {
                    Canvas::measure_text_px(&line[b0..b1], meta.font_px).max(6)
                } else {
                    8
                };
                let x0 = sx.max(content_x);
                let x1 = (sx + sw).min(content_x + content_w);
                if x1 > x0 {
                    canvas.fill_rounded_rect(
                        Rect::new(x0, py + 1, x1 - x0, meta.row_h - 2),
                        3,
                        theme.accent.with_alpha(95),
                    );
                }
            }
        }

        // Render inline styled runs
        let runs = parse_inline_runs(line, meta);
        let mut cursor_x = ox;
        for run in &runs {
            let b0 = TextBox::byte_index_of_char(line, run.start_char);
            let b1 = TextBox::byte_index_of_char(line, run.end_char);
            let slice = &line[b0..b1];
            let rw = Canvas::measure_text_px(slice, meta.font_px);

            if cursor_x + rw > content_x && cursor_x < content_x + content_w {
                let (vis_slice, vis_x, vis_w) = if cursor_x < content_x {
                    let mut acc = 0i32;
                    let mut start_b = slice.len();
                    let mut vx = content_x;
                    for (bi, ch) in slice.char_indices() {
                        let mut buf = [0u8; 4];
                        let cw = Canvas::measure_text_px(ch.encode_utf8(&mut buf), meta.font_px);
                        if cursor_x + acc >= content_x {
                            start_b = bi;
                            vx = cursor_x + acc;
                            break;
                        }
                        acc += cw;
                    }
                    let vs = &slice[start_b..];
                    (vs, vx, (rw - acc).max(0))
                } else {
                    (slice, cursor_x, rw)
                };

                let clip_w = (content_x + content_w - vis_x).max(0);
                if !vis_slice.is_empty() && clip_w > 0 {
                    if run.code && !run.dim_syntax && clip_w > 4 {
                        let pill_x = (vis_x - 2).max(content_x);
                        let max_pw = (content_x + content_w - pill_x).max(0);
                        let pill_w = (vis_w + 4).min(max_pw);
                        if pill_w > 0 {
                            canvas.fill_rounded_rect(
                                Rect::new(pill_x, text_y - 1, pill_w, meta.font_px + 2),
                                4,
                                if theme.is_light {
                                    theme.surface_alt.with_alpha(150)
                                } else {
                                    Color::rgba(255, 255, 255, 22)
                                },
                            );
                        }
                    }

                    let fg = if run.dim_syntax {
                        theme.text_muted.with_alpha(120)
                    } else if run.link {
                        theme.accent
                    } else if matches!(meta.kind, BlockKind::Heading(1) | BlockKind::Heading(2)) {
                        theme.text_primary.mix(theme.accent, 34)
                    } else if meta.kind == BlockKind::Quote {
                        theme.text_primary.mix(theme.text_muted, 42)
                    } else if run.code {
                        theme.accent.mix(theme.text_primary, 88)
                    } else {
                        theme.text_primary
                    };

                    let _ = canvas.draw_text_styled_px(
                        vis_x,
                        text_y,
                        vis_slice,
                        fg,
                        meta.font_px,
                        clip_w,
                        run.bold,
                        run.italic,
                    );
                    let line_w = vis_w.min(clip_w);
                    if run.underline && !run.dim_syntax && line_w > 0 {
                        canvas.fill_rect(
                            Rect::new(vis_x, text_y + meta.font_px, line_w, 1),
                            fg,
                        );
                    }
                    if run.strike && !run.dim_syntax && line_w > 0 {
                        canvas.fill_rect(
                            Rect::new(vis_x, text_y + meta.font_px / 2, line_w, 1),
                            fg,
                        );
                    }
                }
            }
            cursor_x += rw;
        }

        // Caret
        if li == ed.cur_line {
            let bi = TextBox::byte_index_of_char(line, ed.cur_col);
            let cx = ox + Canvas::measure_text_px(&line[..bi], meta.font_px);
            if cx >= content_x && cx < content_x + content_w {
                canvas.fill_rect(Rect::new(cx, py + 2, 2, meta.row_h - 4), theme.accent);
            }
        }
    }

    let sb_track = Rect::new(rect.right() - 12, rect.y + 4, 8, rect.h - 8);
    ed.scroll.draw_scrollbar(canvas, theme, sb_track);
}

/// Interactive scrollbar handler for Markdown Preview mode.
pub fn interact_md_preview(
    win: &mut ArtanWindow,
    model: &mut NotepadModel,
    rect: Rect,
    ev: PointerEvent,
) -> bool {
    let sb_track = Rect::new(rect.right() - 12, rect.y + 4, 8, rect.h - 8);
    if model.preview_scroll.interact_scrollbar(sb_track, ev) {
        win.setCursor(cursor_kind::ARROW);
        return true;
    }
    false
}

/// Renders a clean publication-style Markdown Preview with syntax tokens stripped.
pub fn draw_md_preview(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    model: &mut NotepadModel,
    rect: Rect,
) {
    let base_px = model.base_font_px();
    let def_align = model.default_align;

    let bg = if theme.is_light {
        Color::rgb(255, 255, 255).with_alpha(166)
    } else {
        theme.bg.with_alpha(124)
    };
    canvas.fill_rounded_rect(rect, 10, bg);
    canvas.stroke_rounded_rect(
        rect,
        10,
        if theme.is_light {
            theme.border.with_alpha(72)
        } else {
            Color::rgba(255, 255, 255, 26)
        },
    );

    let pad_x = 22;
    let content_x = rect.x + pad_x;
    let content_w = (rect.w - pad_x * 2 - 14).max(40);

    let lines = &model.tabs[model.active_tab.min(model.tabs.len() - 1)].editor.lines;

    // First pass: calculate total height
    let mut in_code_fence = false;
    let mut total_h = 28i32;
    for line in lines {
        let meta = analyze_line(line, base_px, def_align);
        if meta.kind == BlockKind::CodeFence {
            in_code_fence = !in_code_fence;
            total_h += 10;
            continue;
        }
        total_h += if in_code_fence {
            (base_px + 6).max(20)
        } else {
            meta.row_h + 2
        };
    }
    model.preview_scroll.set_bounds(total_h, rect.h - 16);

    // Second pass: render cleanly
    in_code_fence = false;
    let mut y_acc = 12i32;
    for line in lines {
        let meta = analyze_line(line, base_px, def_align);
        if meta.kind == BlockKind::CodeFence {
            in_code_fence = !in_code_fence;
            y_acc += 10;
            continue;
        }

        let row_h = if in_code_fence {
            (base_px + 6).max(20)
        } else {
            meta.row_h + 2
        };
        let py = rect.y + y_acc - model.preview_scroll.offset;
        y_acc += row_h;

        if py + row_h < rect.y + 4 || py > rect.bottom() - 8 {
            continue;
        }

        if in_code_fence {
            canvas.fill_rect(
                Rect::new(content_x, py, content_w, row_h),
                if theme.is_light {
                    theme.surface_alt.with_alpha(150)
                } else {
                    Color::rgba(255, 255, 255, 16)
                },
            );
            canvas.draw_text_px(
                content_x + 10,
                py + (row_h - (base_px - 1).max(12)) / 2,
                line,
                theme.accent.mix(theme.text_primary, 96),
                (base_px - 1).max(12),
                content_w - 20,
            );
            continue;
        }

        if meta.kind == BlockKind::Rule {
            canvas.fill_rect(
                Rect::new(content_x, py + row_h / 2, content_w, 1),
                theme.border.with_alpha(145),
            );
            continue;
        }

        // Compute stripped visible runs (omitting syntax tokens & list markers)
        let runs = parse_inline_runs(line, &meta);
        let mut visible_runs: Vec<(String, StyledRun)> = Vec::new();
        let mut list_prefix_skip = 0usize;

        // Determine leading list prefix to replace with clean visual badge
        let content_start = meta.prefix_chars;
        let content_end = line.chars().count().saturating_sub(meta.suffix_chars);
        let inner_b0 = TextBox::byte_index_of_char(line, content_start);
        let inner_b1 = TextBox::byte_index_of_char(line, content_end);
        let inner_str = &line[inner_b0..inner_b1];
        let trim_ws = inner_str.len() - inner_str.trim_start().len();
        let trim_ws_chars = inner_str[..trim_ws].chars().count();
        match meta.kind {
            BlockKind::Bullet => list_prefix_skip = content_start + trim_ws_chars + 2,
            BlockKind::Check(_) => list_prefix_skip = content_start + trim_ws_chars + 6,
            _ => {}
        }

        let mut total_vis_w = 0i32;
        for run in runs {
            if run.dim_syntax {
                continue;
            }
            let s_char = run.start_char.max(list_prefix_skip);
            if s_char >= run.end_char {
                continue;
            }
            let b0 = TextBox::byte_index_of_char(line, s_char);
            let b1 = TextBox::byte_index_of_char(line, run.end_char);
            let txt = String::from(&line[b0..b1]);
            total_vis_w += Canvas::measure_text_px(&txt, meta.font_px);
            visible_runs.push((txt, run));
        }

        let extra_indent = match meta.kind {
            BlockKind::Bullet | BlockKind::Check(_) | BlockKind::Quote => 22,
            _ => 0,
        };
        let mut dx = match meta.align {
            LineAlign::Left => content_x + extra_indent,
            LineAlign::Center => content_x + ((content_w - total_vis_w) / 2).max(0),
            LineAlign::Right => content_x + (content_w - total_vis_w).max(0),
        };
        let text_y = py + (row_h - meta.font_px) / 2;

        // Block decorations
        match meta.kind {
            BlockKind::Bullet => {
                canvas.fill_rounded_rect(
                    Rect::new(content_x + 7, text_y + meta.font_px / 2 - 2, 5, 5),
                    2,
                    theme.accent,
                );
            }
            BlockKind::Check(checked) => {
                let bx = Rect::new(content_x + 3, text_y + 1, 14, 14);
                canvas.fill_rounded_rect(
                    bx,
                    4,
                    if checked {
                        theme.accent
                    } else {
                        theme.surface_alt.with_alpha(120)
                    },
                );
                canvas.stroke_rounded_rect(bx, 4, theme.accent.with_alpha(170));
                if checked {
                    canvas.draw_text_px(
                        bx.x + 3,
                        bx.y + 1,
                        "v",
                        if theme.is_light {
                            Color::rgb(255, 255, 255)
                        } else {
                            Color::rgb(8, 16, 28)
                        },
                        12,
                        10,
                    );
                }
            }
            BlockKind::Quote => {
                canvas.fill_rounded_rect(
                    Rect::new(content_x + 4, py + 2, 3, row_h - 4),
                    1,
                    theme.accent,
                );
            }
            BlockKind::Heading(1) => {
                canvas.fill_rect(
                    Rect::new(content_x, py + row_h - 2, content_w, 1),
                    theme.border.with_alpha(80),
                );
            }
            _ => {}
        }

        for (txt, run) in &visible_runs {
            let max_w = (content_x + content_w - dx).max(0);
            if max_w <= 0 {
                break;
            }
            let rw = Canvas::measure_text_px(txt, meta.font_px);
            if run.code {
                canvas.fill_rounded_rect(
                    Rect::new(dx - 3, text_y - 1, rw.min(max_w) + 6, meta.font_px + 2),
                    4,
                    if theme.is_light {
                        theme.surface_alt.with_alpha(150)
                    } else {
                        Color::rgba(255, 255, 255, 22)
                    },
                );
            }
            let fg = if run.link {
                theme.accent
            } else if matches!(meta.kind, BlockKind::Heading(1) | BlockKind::Heading(2)) {
                theme.text_primary.mix(theme.accent, 28)
            } else if meta.kind == BlockKind::Quote {
                theme.text_primary.mix(theme.text_muted, 48)
            } else if run.code {
                theme.accent.mix(theme.text_primary, 85)
            } else {
                theme.text_primary
            };
            let adv = canvas.draw_text_styled_px(
                dx,
                text_y,
                txt,
                fg,
                meta.font_px,
                max_w,
                run.bold,
                run.italic,
            );
            if run.underline {
                canvas.fill_rect(Rect::new(dx, text_y + meta.font_px, adv.min(max_w), 1), fg);
            }
            if run.strike {
                canvas.fill_rect(
                    Rect::new(dx, text_y + meta.font_px / 2, adv.min(max_w), 1),
                    fg,
                );
            }
            dx += adv;
        }
    }

    let sb_track = Rect::new(rect.right() - 12, rect.y + 4, 8, rect.h - 8);
    model.preview_scroll.draw_scrollbar(canvas, theme, sb_track);
}
