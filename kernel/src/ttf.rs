//! # Pure `#![no_std]` TrueType (`.ttf`) Parser & Anti-Aliased Rasterizer (`kernel/src/ttf.rs`)
//!
//! Zero-dependency, zero-floating-point TrueType (`sfnt`) font engine built from
//! scratch for Artan OS:
//! - Parses `head`, `maxp`, `hhea`, `hmtx`, `cmap` (Format 4 BMP & Format 12 UCS-4),
//!   `loca` (16-bit & 32-bit), and `glyf` (both **Simple** and **Compound** glyphs,
//!   giving full native support for Turkish diacritics `ç, Ç, ğ, Ğ, ı, İ, ö, Ö, ş, Ş, ü, Ü`),
//! - Flattens TrueType quadratic Bézier contours in pure integer `1/16 px` subpixel space,
//! - Rasterizes 4-subscanline × 16-subpixel analytical coverage (`64` alpha levels -> `0..=255`)
//!   with non-zero winding fill and caches glyphs in RAM for fast Artan UI compositing.

use alloc::vec;
use alloc::vec::Vec;

/// Subpixel fixed-point divisor (`16` subpixels per screen pixel).
const SUB: i64 = 16;

/// Maximum cached rasterized glyphs per loaded `.ttf` font face.
const MAX_GLYPH_CACHE: usize = 384;

/// Cached anti-aliased monochrome alpha bitmap for one `(char, px_height)` glyph.
#[derive(Clone)]
pub struct RasterGlyph {
    pub ch: char,
    pub px_height: i32,
    /// Horizontal pixel offset from cursor `x` to bitmap left edge.
    pub x_off: i32,
    /// Vertical pixel offset from line top `y` to bitmap top edge.
    pub y_off: i32,
    /// Bitmap width in pixels.
    pub width: i32,
    /// Bitmap height in pixels.
    pub height: i32,
    /// Horizontal cursor advance in pixels.
    pub advance: i32,
    /// Row-major `width * height` alpha coverage (`0 = transparent .. 255 = solid`).
    pub alpha: Vec<u8>,
}

#[derive(Clone, Copy)]
struct ContourPoint {
    x: i32,
    y: i32,
    on_curve: bool,
}

#[derive(Clone, Copy)]
struct Edge {
    x0: i64,
    y0: i64,
    x1: i64,
    y1: i64,
}

/// Parsed in-memory TrueType font face with LRU-like glyph raster cache.
pub struct TrueTypeFont {
    data: Vec<u8>,
    units_per_em: i32,
    ascender: i32,
    descender: i32,
    num_glyphs: u16,
    num_hmetrics: u16,
    loca_is_long: bool,
    cmap_subtable_off: usize,
    cmap_format: u16,
    loca_off: usize,
    loca_len: usize,
    glyf_off: usize,
    glyf_len: usize,
    hmtx_off: usize,
    hmtx_len: usize,
    cache: Vec<RasterGlyph>,
}

#[inline]
fn be_u16(data: &[u8], off: usize) -> Option<u16> {
    let b = data.get(off..off + 2)?;
    Some(u16::from_be_bytes([b[0], b[1]]))
}

#[inline]
fn be_i16(data: &[u8], off: usize) -> Option<i16> {
    be_u16(data, off).map(|v| v as i16)
}

#[inline]
fn be_u32(data: &[u8], off: usize) -> Option<u32> {
    let b = data.get(off..off + 4)?;
    Some(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

impl TrueTypeFont {
    /// Parses a raw `.ttf` binary buffer into an active [`TrueTypeFont`] face.
    pub fn parse(data: Vec<u8>) -> Result<Self, &'static str> {
        if data.len() < 12 {
            return Err("TTF file too short");
        }
        let sfnt = be_u32(&data, 0).ok_or("Invalid sfnt header")?;
        if sfnt != 0x0001_0000 && sfnt != 0x7472_7565 {
            return Err("Unsupported sfnt version (expected TrueType glyf)");
        }
        let num_tables = be_u16(&data, 4).ok_or("Missing table count")? as usize;
        if 12 + num_tables * 16 > data.len() {
            return Err("Truncated TTF table directory");
        }

        let mut head = None;
        let mut maxp = None;
        let mut hhea = None;
        let mut hmtx = None;
        let mut cmap = None;
        let mut loca = None;
        let mut glyf = None;

        for i in 0..num_tables {
            let rec = 12 + i * 16;
            let tag = &data[rec..rec + 4];
            let off = be_u32(&data, rec + 8).ok_or("Bad table offset")? as usize;
            let len = be_u32(&data, rec + 12).ok_or("Bad table length")? as usize;
            if off.checked_add(len).is_none_or(|end| end > data.len()) {
                continue;
            }
            match tag {
                b"head" => head = Some((off, len)),
                b"maxp" => maxp = Some((off, len)),
                b"hhea" => hhea = Some((off, len)),
                b"hmtx" => hmtx = Some((off, len)),
                b"cmap" => cmap = Some((off, len)),
                b"loca" => loca = Some((off, len)),
                b"glyf" => glyf = Some((off, len)),
                _ => {}
            }
        }

        let (head_off, head_len) = head.ok_or("Missing 'head' table")?;
        let (maxp_off, maxp_len) = maxp.ok_or("Missing 'maxp' table")?;
        let (hhea_off, hhea_len) = hhea.ok_or("Missing 'hhea' table")?;
        let (hmtx_off, hmtx_len) = hmtx.ok_or("Missing 'hmtx' table")?;
        let (cmap_off, cmap_len) = cmap.ok_or("Missing 'cmap' table")?;
        let (loca_off, loca_len) = loca.ok_or("Missing 'loca' table")?;
        let (glyf_off, glyf_len) = glyf.ok_or("Missing 'glyf' table")?;

        if head_len < 54 || maxp_len < 6 || hhea_len < 36 || cmap_len < 4 {
            return Err("Truncated required TTF table");
        }

        let units_per_em = (be_u16(&data, head_off + 18).ok_or("head upem")? as i32).max(16);
        let loca_fmt = be_i16(&data, head_off + 50).ok_or("head loca fmt")?;
        let loca_is_long = loca_fmt != 0;

        let num_glyphs = be_u16(&data, maxp_off + 4).ok_or("maxp numGlyphs")?;
        let ascender = be_i16(&data, hhea_off + 4).ok_or("hhea ascender")? as i32;
        let descender = be_i16(&data, hhea_off + 6).ok_or("hhea descender")? as i32;
        let num_hmetrics = be_u16(&data, hhea_off + 34).ok_or("hhea numHMetrics")?;

        let (cmap_subtable_off, cmap_format) =
            Self::find_unicode_cmap(&data, cmap_off).ok_or("No Unicode cmap (Format 4/12)")?;

        Ok(Self {
            data,
            units_per_em,
            ascender,
            descender,
            num_glyphs,
            num_hmetrics,
            loca_is_long,
            cmap_subtable_off,
            cmap_format,
            loca_off,
            loca_len,
            glyf_off,
            glyf_len,
            hmtx_off,
            hmtx_len,
            cache: Vec::with_capacity(128),
        })
    }

    fn find_unicode_cmap(data: &[u8], cmap_off: usize) -> Option<(usize, u16)> {
        let num_sub = be_u16(data, cmap_off + 2)? as usize;
        let mut best: Option<(u8, usize, u16)> = None;

        for i in 0..num_sub {
            let rec = cmap_off + 4 + i * 8;
            let pid = be_u16(data, rec)?;
            let eid = be_u16(data, rec + 2)?;
            let sub_rel = be_u32(data, rec + 4)? as usize;
            let sub_off = cmap_off.checked_add(sub_rel)?;
            let fmt = be_u16(data, sub_off)?;

            let priority = match (pid, eid, fmt) {
                (3, 10, 12) | (0, 4, 12) => 4, // Full Unicode UCS-4
                (3, 1, 4) | (0, 3, 4) => 3,    // Unicode BMP (covers ASCII + all Turkish UTF-8)
                (0, _, 4) => 2,
                (_, _, 4) => 1,
                _ => 0,
            };
            if priority > 0 && best.is_none_or(|(bp, _, _)| priority > bp) {
                best = Some((priority, sub_off, fmt));
            }
        }
        best.map(|(_, off, fmt)| (off, fmt))
    }

    /// Maps a Unicode scalar `ch` to its TrueType Glyph ID (`0` = `.notdef`).
    pub fn glyph_index(&self, ch: char) -> u16 {
        let cp = ch as u32;
        match self.cmap_format {
            12 => self.cmap_lookup_f12(cp),
            4 => {
                if cp > 0xFFFF {
                    0
                } else {
                    self.cmap_lookup_f4(cp as u16)
                }
            }
            _ => 0,
        }
    }

    fn cmap_lookup_f12(&self, cp: u32) -> u16 {
        let sub = self.cmap_subtable_off;
        let Some(num_groups) = be_u32(&self.data, sub + 12) else {
            return 0;
        };
        let mut lo = 0usize;
        let mut hi = num_groups as usize;
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let g = sub + 16 + mid * 12;
            let Some(start) = be_u32(&self.data, g) else {
                return 0;
            };
            let Some(end) = be_u32(&self.data, g + 4) else {
                return 0;
            };
            if cp < start {
                hi = mid;
            } else if cp > end {
                lo = mid + 1;
            } else {
                let start_gid = be_u32(&self.data, g + 8).unwrap_or(0);
                return (start_gid.wrapping_add(cp - start)) as u16;
            }
        }
        0
    }

    fn cmap_lookup_f4(&self, cp: u16) -> u16 {
        let sub = self.cmap_subtable_off;
        let Some(seg_count_x2) = be_u16(&self.data, sub + 6) else {
            return 0;
        };
        let seg_count = (seg_count_x2 as usize) / 2;
        let end_off = sub + 14;
        let start_off = end_off + seg_count * 2 + 2;
        let delta_off = start_off + seg_count * 2;
        let range_off = delta_off + seg_count * 2;

        for i in 0..seg_count {
            let Some(end_c) = be_u16(&self.data, end_off + i * 2) else {
                return 0;
            };
            if cp > end_c {
                continue;
            }
            let Some(start_c) = be_u16(&self.data, start_off + i * 2) else {
                return 0;
            };
            if cp < start_c {
                return 0;
            }
            let delta = be_i16(&self.data, delta_off + i * 2).unwrap_or(0);
            let ro_addr = range_off + i * 2;
            let ro = be_u16(&self.data, ro_addr).unwrap_or(0) as usize;
            if ro == 0 {
                return (cp as i32 + delta as i32) as u16;
            }
            let gid_addr = ro_addr + ro + ((cp - start_c) as usize) * 2;
            let raw_gid = be_u16(&self.data, gid_addr).unwrap_or(0);
            if raw_gid == 0 {
                return 0;
            }
            return (raw_gid as i32 + delta as i32) as u16;
        }
        0
    }

    fn glyph_advance_units(&self, gid: u16) -> i32 {
        if self.num_hmetrics == 0 {
            return self.units_per_em / 2;
        }
        let idx = (gid as usize).min((self.num_hmetrics as usize) - 1);
        let off = self.hmtx_off + idx * 4;
        if off + 2 <= self.hmtx_off + self.hmtx_len {
            be_u16(&self.data, off).unwrap_or((self.units_per_em / 2) as u16) as i32
        } else {
            self.units_per_em / 2
        }
    }

    fn glyph_byte_range(&self, gid: u16) -> Option<(usize, usize)> {
        if gid >= self.num_glyphs {
            return None;
        }
        let i = gid as usize;
        let (a, b) = if self.loca_is_long {
            let o = self.loca_off + i * 4;
            if o + 8 > self.loca_off + self.loca_len {
                return None;
            }
            (
                be_u32(&self.data, o)? as usize,
                be_u32(&self.data, o + 4)? as usize,
            )
        } else {
            let o = self.loca_off + i * 2;
            if o + 4 > self.loca_off + self.loca_len {
                return None;
            }
            (
                (be_u16(&self.data, o)? as usize) * 2,
                (be_u16(&self.data, o + 2)? as usize) * 2,
            )
        };
        if b <= a || b > self.glyf_len {
            return None;
        }
        Some((self.glyf_off + a, self.glyf_off + b))
    }

    /// Extracts all contours for `gid` (supporting simple glyphs AND recursive compound glyphs).
    fn extract_contours(&self, gid: u16, depth: u8, out: &mut Vec<Vec<ContourPoint>>) {
        if depth > 4 {
            return;
        }
        let Some((start, end)) = self.glyph_byte_range(gid) else {
            return;
        };
        if end - start < 10 {
            return;
        }
        let Some(num_contours) = be_i16(&self.data, start) else {
            return;
        };
        if num_contours >= 0 {
            self.extract_simple_glyph(start, end, num_contours as usize, out);
        } else {
            self.extract_compound_glyph(start, end, depth, out);
        }
    }

    fn extract_simple_glyph(
        &self,
        start: usize,
        end: usize,
        num_contours: usize,
        out: &mut Vec<Vec<ContourPoint>>,
    ) {
        if num_contours == 0 {
            return;
        }
        let mut p = start + 10;
        let mut end_pts = Vec::with_capacity(num_contours);
        for _ in 0..num_contours {
            let Some(ep) = be_u16(&self.data, p) else {
                return;
            };
            end_pts.push(ep as usize);
            p += 2;
        }
        let num_pts = match end_pts.last() {
            Some(&last) => last + 1,
            None => return,
        };
        if num_pts > 4096 {
            return;
        }

        let Some(inst_len) = be_u16(&self.data, p) else {
            return;
        };
        p += 2 + inst_len as usize;
        if p > end {
            return;
        }

        // Decode RLE point flags
        let mut flags = Vec::with_capacity(num_pts);
        while flags.len() < num_pts && p < end {
            let fl = self.data[p];
            p += 1;
            flags.push(fl);
            if (fl & 0x08) != 0 && p < end {
                let rep = self.data[p] as usize;
                p += 1;
                for _ in 0..rep {
                    if flags.len() < num_pts {
                        flags.push(fl);
                    }
                }
            }
        }
        if flags.len() != num_pts {
            return;
        }

        // Decode X coordinates
        let mut xs = Vec::with_capacity(num_pts);
        let mut cur_x: i32 = 0;
        for &fl in &flags {
            let short = (fl & 0x02) != 0;
            let same_or_pos = (fl & 0x10) != 0;
            if short {
                if p >= end {
                    return;
                }
                let d = self.data[p] as i32;
                p += 1;
                cur_x += if same_or_pos { d } else { -d };
            } else if !same_or_pos {
                let Some(d) = be_i16(&self.data, p) else {
                    return;
                };
                p += 2;
                cur_x += d as i32;
            }
            xs.push(cur_x);
        }

        // Decode Y coordinates
        let mut ys = Vec::with_capacity(num_pts);
        let mut cur_y: i32 = 0;
        for &fl in &flags {
            let short = (fl & 0x04) != 0;
            let same_or_pos = (fl & 0x20) != 0;
            if short {
                if p >= end {
                    return;
                }
                let d = self.data[p] as i32;
                p += 1;
                cur_y += if same_or_pos { d } else { -d };
            } else if !same_or_pos {
                let Some(d) = be_i16(&self.data, p) else {
                    return;
                };
                p += 2;
                cur_y += d as i32;
            }
            ys.push(cur_y);
        }

        let mut c_start = 0usize;
        for &c_end in &end_pts {
            if c_end >= num_pts || c_end < c_start {
                break;
            }
            let mut contour = Vec::with_capacity(c_end - c_start + 1);
            for idx in c_start..=c_end {
                contour.push(ContourPoint {
                    x: xs[idx],
                    y: ys[idx],
                    on_curve: (flags[idx] & 0x01) != 0,
                });
            }
            if contour.len() >= 2 {
                out.push(contour);
            }
            c_start = c_end + 1;
        }
    }

    fn extract_compound_glyph(
        &self,
        start: usize,
        end: usize,
        depth: u8,
        out: &mut Vec<Vec<ContourPoint>>,
    ) {
        let mut p = start + 10;
        loop {
            if p + 4 > end {
                break;
            }
            let Some(flags) = be_u16(&self.data, p) else {
                break;
            };
            let Some(sub_gid) = be_u16(&self.data, p + 2) else {
                break;
            };
            p += 4;

            let args_words = (flags & 0x0001) != 0;
            let args_xy = (flags & 0x0002) != 0;
            let (arg1, arg2): (i32, i32) = if args_words {
                let (Some(a), Some(b)) = (be_i16(&self.data, p), be_i16(&self.data, p + 2)) else {
                    break;
                };
                p += 4;
                (a as i32, b as i32)
            } else {
                if p + 2 > end {
                    break;
                }
                let a = (self.data[p] as i8) as i32;
                let b = (self.data[p + 1] as i8) as i32;
                p += 2;
                (a, b)
            };

            // 2.14 fixed-point affine matrix (`16384` == 1.0)
            let (mut m00, mut m01, mut m10, mut m11) = (16384i64, 0i64, 0i64, 16384i64);
            if (flags & 0x0008) != 0 {
                let Some(s) = be_i16(&self.data, p) else {
                    break;
                };
                p += 2;
                m00 = s as i64;
                m11 = s as i64;
            } else if (flags & 0x0040) != 0 {
                let (Some(sx), Some(sy)) = (be_i16(&self.data, p), be_i16(&self.data, p + 2)) else {
                    break;
                };
                p += 4;
                m00 = sx as i64;
                m11 = sy as i64;
            } else if (flags & 0x0080) != 0 {
                let (Some(a), Some(b), Some(c), Some(d)) = (
                    be_i16(&self.data, p),
                    be_i16(&self.data, p + 2),
                    be_i16(&self.data, p + 4),
                    be_i16(&self.data, p + 6),
                ) else {
                    break;
                };
                p += 8;
                m00 = a as i64;
                m01 = b as i64;
                m10 = c as i64;
                m11 = d as i64;
            }

            let (dx, dy) = if args_xy { (arg1, arg2) } else { (0, 0) };

            let mut sub_contours = Vec::new();
            self.extract_contours(sub_gid, depth + 1, &mut sub_contours);
            for mut c in sub_contours {
                for pt in &mut c {
                    let ox = pt.x as i64;
                    let oy = pt.y as i64;
                    pt.x = (((ox * m00 + oy * m10) >> 14) as i32) + dx;
                    pt.y = (((ox * m01 + oy * m11) >> 14) as i32) + dy;
                }
                out.push(c);
            }

            if (flags & 0x0020) == 0 {
                break;
            }
        }
    }

    /// Clears all cached rasterized glyphs (invoked when system FontSize changes).
    pub fn clear_cache(&mut self) {
        self.cache.clear();
    }

    /// Computes horizontal pixel advance for `ch` scaled from `slot_px` to `render_px`.
    pub fn measure_char_scaled(&mut self, ch: char, slot_px: i32, render_px: i32) -> i32 {
        let g = self.get_or_rasterize_scaled(ch, slot_px, render_px);
        g.advance
    }

    /// Returns (and caches) the anti-aliased rasterized glyph for `(ch, slot_px)` rendered at `render_px`
    /// and vertically centered within the `slot_px` text line box.
    pub fn get_or_rasterize_scaled(
        &mut self,
        ch: char,
        slot_px: i32,
        render_px: i32,
    ) -> &RasterGlyph {
        let s_px = slot_px.clamp(8, 48);
        let r_px = render_px.clamp(10, 48);
        if let Some(pos) = self
            .cache
            .iter()
            .position(|g| g.ch == ch && g.px_height == s_px)
        {
            return &self.cache[pos];
        }

        let mut glyph = self.rasterize_glyph(ch, r_px);
        glyph.px_height = s_px;
        glyph.y_off += (s_px - r_px) / 2;
        if self.cache.len() >= MAX_GLYPH_CACHE {
            self.cache.remove(0);
        }
        self.cache.push(glyph);
        let last_idx = self.cache.len() - 1;
        &self.cache[last_idx]
    }

    fn rasterize_glyph(&self, ch: char, px_height: i32) -> RasterGlyph {
        let mut gid = self.glyph_index(ch);
        if gid == 0 && ch != ' ' {
            gid = self.glyph_index('?');
        }

        // Scale so `(ascender - descender)` maps neatly into `px_height` pixels (e.g. 15..16px).
        let line_units = (self.ascender - self.descender).max(self.units_per_em) as i64;
        let target_h = (px_height as i64).max(10);

        let adv_units = self.glyph_advance_units(gid) as i64;
        let advance = (((adv_units * target_h) + (line_units / 2)) / line_units).max(3) as i32;

        if ch == ' ' {
            return RasterGlyph {
                ch,
                px_height,
                x_off: 0,
                y_off: 0,
                width: 0,
                height: 0,
                advance,
                alpha: Vec::new(),
            };
        }

        let mut contours = Vec::new();
        self.extract_contours(gid, 0, &mut contours);
        if contours.is_empty() {
            return RasterGlyph {
                ch,
                px_height,
                x_off: 0,
                y_off: 0,
                width: 0,
                height: 0,
                advance,
                alpha: Vec::new(),
            };
        }

        // Convert font coordinates `(fx, fy)` to `1/16 px` fixed-point screen subpixels.
        let asc = self.ascender as i64;
        let to_sub = |fx: i32, fy: i32| -> (i64, i64) {
            let sx = ((fx as i64) * target_h * SUB) / line_units;
            let sy = ((asc - (fy as i64)) * target_h * SUB) / line_units;
            (sx, sy)
        };

        struct EdgeBuilder {
            edges: Vec<Edge>,
            min_x: i64,
            max_x: i64,
            min_y: i64,
            max_y: i64,
        }
        impl EdgeBuilder {
            fn push_line(&mut self, x0: i64, y0: i64, x1: i64, y1: i64) {
                self.min_x = self.min_x.min(x0).min(x1);
                self.max_x = self.max_x.max(x0).max(x1);
                self.min_y = self.min_y.min(y0).min(y1);
                self.max_y = self.max_y.max(y0).max(y1);
                if y0 != y1 {
                    self.edges.push(Edge { x0, y0, x1, y1 });
                }
            }
            fn push_quad(&mut self, p0: (i64, i64), p1: (i64, i64), p2: (i64, i64)) {
                // 4-step exact integer quadratic Bézier subdivision (`t = 1/4, 2/4, 3/4, 4/4`).
                let mut prev = p0;
                for k in 1i64..=4 {
                    let ik = 4 - k;
                    let w0 = ik * ik;
                    let w1 = 2 * ik * k;
                    let w2 = k * k;
                    let nx = (w0 * p0.0 + w1 * p1.0 + w2 * p2.0 + 8) >> 4;
                    let ny = (w0 * p0.1 + w1 * p1.1 + w2 * p2.1 + 8) >> 4;
                    self.push_line(prev.0, prev.1, nx, ny);
                    prev = (nx, ny);
                }
            }
        }

        let mut eb = EdgeBuilder {
            edges: Vec::with_capacity(64),
            min_x: i64::MAX,
            max_x: i64::MIN,
            min_y: i64::MAX,
            max_y: i64::MIN,
        };

        for contour in &contours {
            let n = contour.len();
            if n < 2 {
                continue;
            }
            // Locate starting on-curve point (or synthesize midpoint if contour begins off-curve).
            let (first_pt, start_idx) = if contour[0].on_curve {
                (to_sub(contour[0].x, contour[0].y), 1usize)
            } else if contour[n - 1].on_curve {
                (to_sub(contour[n - 1].x, contour[n - 1].y), 0usize)
            } else {
                let a = to_sub(contour[n - 1].x, contour[n - 1].y);
                let b = to_sub(contour[0].x, contour[0].y);
                (((a.0 + b.0) >> 1, (a.1 + b.1) >> 1), 0usize)
            };

            let mut cur = first_pt;
            let mut pending_ctrl: Option<(i64, i64)> = None;

            for step in 0..n {
                let pt = contour[(start_idx + step) % n];
                let sp = to_sub(pt.x, pt.y);
                if pt.on_curve {
                    if let Some(ctrl) = pending_ctrl.take() {
                        eb.push_quad(cur, ctrl, sp);
                    } else {
                        eb.push_line(cur.0, cur.1, sp.0, sp.1);
                    }
                    cur = sp;
                } else if let Some(ctrl) = pending_ctrl {
                    // Two consecutive off-curve points -> implied on-curve midpoint.
                    let mid = ((ctrl.0 + sp.0) >> 1, (ctrl.1 + sp.1) >> 1);
                    eb.push_quad(cur, ctrl, mid);
                    cur = mid;
                    pending_ctrl = Some(sp);
                } else {
                    pending_ctrl = Some(sp);
                }
            }
            // Close the loop back to `first_pt`.
            if let Some(ctrl) = pending_ctrl {
                eb.push_quad(cur, ctrl, first_pt);
            } else if cur != first_pt {
                eb.push_line(cur.0, cur.1, first_pt.0, first_pt.1);
            }
        }

        let edges = eb.edges;
        let min_x = eb.min_x;
        let max_x = eb.max_x;
        let min_y = eb.min_y;
        let max_y = eb.max_y;

        if edges.is_empty() || min_x >= max_x || min_y >= max_y {
            return RasterGlyph {
                ch,
                px_height,
                x_off: 0,
                y_off: 0,
                width: 0,
                height: 0,
                advance,
                alpha: Vec::new(),
            };
        }

        let x0_px = (min_x.div_euclid(SUB) as i32).clamp(-8, 64);
        let y0_px = (min_y.div_euclid(SUB) as i32).clamp(-8, 64);
        let x1_px = ((max_x + SUB - 1).div_euclid(SUB) as i32).clamp(x0_px, x0_px + 64);
        let y1_px = ((max_y + SUB - 1).div_euclid(SUB) as i32).clamp(y0_px, y0_px + 64);
        let w = (x1_px - x0_px).max(1);
        let h = (y1_px - y0_px).max(1);

        let mut cov = vec![0u16; (w as usize) * (h as usize)];
        let mut crossings: Vec<(i64, i32)> = Vec::with_capacity(16);

        // 4 vertical sub-scanlines per pixel row × 16 horizontal subpixels = 64 analytical levels!
        const SUB_Y_OFFS: [i64; 4] = [2, 6, 10, 14];

        for py in 0..h {
            let world_py = (y0_px + py) as i64;
            let row_base = (py as usize) * (w as usize);

            for &sy_off in &SUB_Y_OFFS {
                let y_sub = world_py * SUB + sy_off;
                crossings.clear();

                for e in &edges {
                    let (dir, y_lo, y_hi) = if e.y0 < e.y1 {
                        (1i32, e.y0, e.y1)
                    } else {
                        (-1i32, e.y1, e.y0)
                    };
                    if y_sub < y_lo || y_sub >= y_hi {
                        continue;
                    }
                    let dy = e.y1 - e.y0;
                    let x_cross = e.x0 + ((y_sub - e.y0) * (e.x1 - e.x0)) / dy;
                    crossings.push((x_cross, dir));
                }

                if crossings.len() < 2 {
                    continue;
                }
                crossings.sort_unstable_by_key(|&(x, _)| x);

                let mut winding = 0i32;
                let mut span_start = 0i64;
                for &(xc, dir) in &crossings {
                    let prev_nz = winding != 0;
                    winding += dir;
                    let now_nz = winding != 0;

                    if !prev_nz && now_nz {
                        span_start = xc;
                    } else if prev_nz && !now_nz && xc > span_start {
                        // Accumulate analytical horizontal overlap `[span_start, xc]` into pixel row.
                        let p_start = (span_start.div_euclid(SUB) as i32 - x0_px).max(0);
                        let p_end = ((xc + SUB - 1).div_euclid(SUB) as i32 - x0_px).min(w);
                        for px in p_start..p_end {
                            let cell_l = ((x0_px + px) as i64) * SUB;
                            let cell_r = cell_l + SUB;
                            let ov = (xc.min(cell_r) - span_start.max(cell_l)).clamp(0, SUB) as u16;
                            cov[row_base + (px as usize)] =
                                cov[row_base + (px as usize)].saturating_add(ov);
                        }
                    }
                }
            }
        }

        // Convert `0..=64` analytical coverage to `0..=255` alpha with gentle stem crispness boost.
        let mut alpha = Vec::with_capacity(cov.len());
        for &c in &cov {
            let a = ((c as u32 * 255 + 32) / 64).min(255) as u8;
            alpha.push(a);
        }

        RasterGlyph {
            ch,
            px_height,
            x_off: x0_px,
            y_off: y0_px,
            width: w,
            height: h,
            advance,
            alpha,
        }
    }
}
