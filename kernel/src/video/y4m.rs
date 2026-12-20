//! # Standard `YUV4MPEG2` (`.y4m`) Video Decoder (`kernel/src/video/y4m.rs`)
//!
//! Pure `#![no_std]` integer parser and frame decoder for standard FFmpeg `.y4m`
//! video files (`C420` / `C444` planar YCbCr -> ITU-R BT.601 ARGB32).

use alloc::vec;
use alloc::vec::Vec;

use crate::image::{fit_dimensions, ImageBuffer, ImageFormat};
use crate::video::{VideoFormat, VideoInfo};

struct Y4mMeta {
    width: u32,
    height: u32,
    fps: u32,
    is_444: bool,
    frame_size: usize,
    frame_offsets: Vec<usize>,
}

fn parse_y4m(data: &[u8]) -> Result<Y4mMeta, &'static str> {
    if data.len() < 16 || !data.starts_with(b"YUV4MPEG2 ") {
        return Err("Not a YUV4MPEG2 stream");
    }
    let nl = data.iter().position(|&b| b == b'\n').ok_or("Missing Y4M header newline")?;
    let hdr = core::str::from_utf8(&data[..nl]).map_err(|_| "Invalid Y4M header UTF-8")?;

    let mut width = 0u32;
    let mut height = 0u32;
    let mut fps = 24u32;
    let mut is_444 = false;

    for tok in hdr.split_ascii_whitespace().skip(1) {
        if let Some(v) = tok.strip_prefix('W') {
            width = v.parse().unwrap_or(0);
        } else if let Some(v) = tok.strip_prefix('H') {
            height = v.parse().unwrap_or(0);
        } else if let Some(v) = tok.strip_prefix('F') {
            if let Some((num, den)) = v.split_once(':') {
                let n: u32 = num.parse().unwrap_or(24);
                let d: u32 = den.parse().unwrap_or(1).max(1);
                fps = (n / d).clamp(1, 120);
            }
        } else if let Some(v) = tok.strip_prefix('C') {
            if v.starts_with("444") {
                is_444 = true;
            }
        }
    }

    if width == 0 || height == 0 || width > 4096 || height > 4096 {
        return Err("Invalid Y4M dimensions");
    }
    let y_sz = (width as usize) * (height as usize);
    let c_sz = if is_444 {
        y_sz
    } else {
        ((width as usize + 1) / 2) * ((height as usize + 1) / 2)
    };
    let frame_size = y_sz + c_sz * 2;

    let mut frame_offsets = Vec::new();
    let mut pos = nl + 1;
    while pos + 6 <= data.len() {
        if !data[pos..].starts_with(b"FRAME") {
            break;
        }
        let Some(rel_nl) = data[pos..].iter().position(|&b| b == b'\n') else {
            break;
        };
        let payload_start = pos + rel_nl + 1;
        if payload_start + frame_size > data.len() {
            break;
        }
        frame_offsets.push(payload_start);
        pos = payload_start + frame_size;
    }

    Ok(Y4mMeta {
        width,
        height,
        fps,
        is_444,
        frame_size,
        frame_offsets,
    })
}

pub fn probe_y4m(data: &[u8]) -> Result<VideoInfo, &'static str> {
    let m = parse_y4m(data)?;
    let count = m.frame_offsets.len() as u32;
    let duration_ms = (count as u64) * 1000 / (m.fps.max(1) as u64);
    Ok(VideoInfo {
        format: VideoFormat::Y4m,
        codec: if m.is_444 { "YUV444" } else { "YUV420" },
        width: m.width,
        height: m.height,
        fps: m.fps,
        frame_count: count,
        duration_ms,
        playable: count > 0,
    })
}

pub fn decode_y4m_frame(
    data: &[u8],
    frame_idx: usize,
    max_w: u32,
    max_h: u32,
) -> Result<ImageBuffer, &'static str> {
    let m = parse_y4m(data)?;
    if m.frame_offsets.is_empty() {
        return Err("Y4M contains zero frames");
    }
    let off = m.frame_offsets[frame_idx % m.frame_offsets.len()];
    let raw = &data[off..off + m.frame_size];

    let w = m.width as usize;
    let h = m.height as usize;
    let y_sz = w * h;
    let cw = if m.is_444 { w } else { (w + 1) / 2 };
    let ch = if m.is_444 { h } else { (h + 1) / 2 };
    let c_sz = cw * ch;

    let y_plane = &raw[..y_sz];
    let cb_plane = &raw[y_sz..y_sz + c_sz];
    let cr_plane = &raw[y_sz + c_sz..y_sz + c_sz * 2];

    let (out_w, out_h) = fit_dimensions(m.width, m.height, max_w, max_h);
    let ow = out_w as usize;
    let oh = out_h as usize;
    let mut pixels = vec![0u32; ow * oh];

    for dy in 0..oh {
        let sy = (dy * h) / oh;
        let cy = if m.is_444 { sy } else { sy / 2 };
        for dx in 0..ow {
            let sx = (dx * w) / ow;
            let cx = if m.is_444 { sx } else { sx / 2 };
            let yv = y_plane[sy * w + sx] as i32;
            let cb = cb_plane[cy * cw + cx] as i32 - 128;
            let cr = cr_plane[cy * cw + cx] as i32 - 128;
            let r = (yv + ((359 * cr) >> 8)).clamp(0, 255) as u32;
            let g = (yv - ((88 * cb + 183 * cr) >> 8)).clamp(0, 255) as u32;
            let b = (yv + ((454 * cb) >> 8)).clamp(0, 255) as u32;
            pixels[dy * ow + dx] = 0xFF00_0000 | (r << 16) | (g << 8) | b;
        }
    }

    Ok(ImageBuffer {
        width: out_w,
        height: out_h,
        orig_width: m.width,
        orig_height: m.height,
        format: ImageFormat::Pnm,
        has_alpha: false,
        pixels,
    })
}
