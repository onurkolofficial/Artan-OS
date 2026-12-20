//! # Video Container Support (`.artvid`, `.mjpeg`, `.mp4`/`.mov`, `.mkv`/`.webm`)
//! (`kernel/src/video/containers.rs`)
//!
//! - **`.artvid`**: Artan OS Native Lossless RLE RGB24 video container (encode & decode).
//! - **`.mjpeg` / `.mjpg`**: Raw concatenated Motion-JPEG frame stream decoder.
//! - **`.mp4` / `.mov` / `.m4v`**: ISO BMFF box parser (`ftyp`, `moov`, `mvhd`, `tkhd`, `stsd`).
//! - **`.mkv` / `.webm`**: Matroska / WebM EBML header & DocType prober.

use alloc::vec;
use alloc::vec::Vec;

use crate::image::{fit_dimensions, jpeg, ImageBuffer, ImageFormat};
use crate::video::{VideoFormat, VideoInfo};

const ARTVID_MAGIC: &[u8; 8] = b"ARTVID01";

#[inline]
fn rd_u32_be(b: &[u8], off: usize) -> u32 {
    u32::from_be_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

#[inline]
fn rd_u32_le(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

// ---------------------------------------------------------------------------
// 1. `.artvid` — Artan OS Native Lossless RLE Video
// ---------------------------------------------------------------------------

pub fn probe_artvid(data: &[u8]) -> Result<VideoInfo, &'static str> {
    if data.len() < 24 || &data[0..8] != ARTVID_MAGIC {
        return Err("Not a valid .artvid file");
    }
    let width = rd_u32_le(data, 8);
    let height = rd_u32_le(data, 12);
    let fps = rd_u32_le(data, 16).clamp(1, 60);
    let count = rd_u32_le(data, 20);
    let duration_ms = (count as u64) * 1000 / (fps as u64);
    Ok(VideoInfo {
        format: VideoFormat::ArtVid,
        codec: "ARTVID-RLE",
        width,
        height,
        fps,
        frame_count: count,
        duration_ms,
        playable: width > 0 && height > 0 && count > 0,
    })
}

pub fn decode_artvid_frame(
    data: &[u8],
    frame_idx: usize,
    max_w: u32,
    max_h: u32,
) -> Result<ImageBuffer, &'static str> {
    let info = probe_artvid(data)?;
    let count = info.frame_count as usize;
    if count == 0 {
        return Err("Empty .artvid file");
    }
    let target = frame_idx % count;
    let mut pos = 24usize;
    let mut frame_slice: &[u8] = &[];
    for i in 0..=target {
        if pos + 4 > data.len() {
            return Err("Truncated .artvid frame table");
        }
        let len = rd_u32_le(data, pos) as usize;
        pos += 4;
        if pos + len > data.len() {
            return Err("Truncated .artvid frame payload");
        }
        if i == target {
            frame_slice = &data[pos..pos + len];
            break;
        }
        pos += len;
    }

    let w = info.width as usize;
    let h = info.height as usize;
    let total_px = w * h;
    let mut raw = vec![0xFF00_0000u32; total_px];
    let mut px_i = 0usize;
    let mut rpos = 0usize;
    // Simple 4-byte RLE packets: `[count: u8 (1..=255), r, g, b]`
    while rpos + 4 <= frame_slice.len() && px_i < total_px {
        let run = frame_slice[rpos] as usize;
        let col = 0xFF00_0000
            | ((frame_slice[rpos + 1] as u32) << 16)
            | ((frame_slice[rpos + 2] as u32) << 8)
            | (frame_slice[rpos + 3] as u32);
        rpos += 4;
        let end = (px_i + run).min(total_px);
        raw[px_i..end].fill(col);
        px_i = end;
    }

    let (out_w, out_h) = fit_dimensions(info.width, info.height, max_w, max_h);
    let ow = out_w as usize;
    let oh = out_h as usize;
    let mut pixels = vec![0u32; ow * oh];
    for dy in 0..oh {
        let sy = (dy * h) / oh;
        for dx in 0..ow {
            let sx = (dx * w) / ow;
            pixels[dy * ow + dx] = raw[sy * w + sx];
        }
    }

    Ok(ImageBuffer {
        width: out_w,
        height: out_h,
        orig_width: info.width,
        orig_height: info.height,
        format: ImageFormat::Png,
        has_alpha: false,
        pixels,
    })
}

// ---------------------------------------------------------------------------
// 2. `.mjpeg` / `.mjpg` — Raw Concatenated Motion-JPEG Stream
// ---------------------------------------------------------------------------

fn index_mjpeg_frames<'a>(data: &'a [u8]) -> Vec<&'a [u8]> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i + 4 <= data.len() {
        if data[i] == 0xFF && data[i + 1] == 0xD8 {
            let start = i;
            i += 2;
            while i + 1 < data.len() {
                if data[i] == 0xFF && data[i + 1] == 0xD9 {
                    let end = i + 2;
                    out.push(&data[start..end]);
                    i = end;
                    break;
                }
                i += 1;
            }
        } else {
            i += 1;
        }
    }
    out
}

pub fn probe_mjpeg(data: &[u8]) -> Result<VideoInfo, &'static str> {
    let frames = index_mjpeg_frames(data);
    if frames.is_empty() {
        return Err("No JPEG frames found in MJPEG stream");
    }
    let first = jpeg::decode_jpeg_fit(frames[0], 64, 64)?;
    let fps = 10u32;
    let count = frames.len() as u32;
    Ok(VideoInfo {
        format: VideoFormat::Mjpeg,
        codec: "MJPEG",
        width: first.orig_width,
        height: first.orig_height,
        fps,
        frame_count: count,
        duration_ms: (count as u64) * 1000 / (fps as u64),
        playable: true,
    })
}

pub fn decode_mjpeg_frame(
    data: &[u8],
    frame_idx: usize,
    max_w: u32,
    max_h: u32,
) -> Result<ImageBuffer, &'static str> {
    let frames = index_mjpeg_frames(data);
    if frames.is_empty() {
        return Err("No frames in MJPEG stream");
    }
    jpeg::decode_jpeg_fit(frames[frame_idx % frames.len()], max_w, max_h)
}

// ---------------------------------------------------------------------------
// 3. `.mp4` / `.mov` / `.m4v` — ISO BMFF Container & Metadata Parser
// ---------------------------------------------------------------------------

pub fn probe_mp4(data: &[u8]) -> Result<VideoInfo, &'static str> {
    if data.len() < 12 {
        return Err("File too small for MP4/MOV");
    }
    let mut pos = 0usize;
    let mut valid_ftyp = false;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut duration_ms = 0u64;
    let mut codec: &'static str = "H.264/MP4";

    fn scan_boxes(
        buf: &[u8],
        start: usize,
        end: usize,
        valid_ftyp: &mut bool,
        width: &mut u32,
        height: &mut u32,
        duration_ms: &mut u64,
        codec: &mut &'static str,
    ) {
        let mut p = start;
        while p + 8 <= end {
            let sz = rd_u32_be(buf, p) as usize;
            let btype = &buf[p + 4..p + 8];
            let box_end = if sz == 0 {
                end
            } else if sz < 8 {
                break;
            } else {
                p.saturating_add(sz).min(end)
            };
            let body = p + 8;

            if btype == b"ftyp" {
                *valid_ftyp = true;
            } else if btype == b"mvhd" && body + 20 <= box_end {
                let ver = buf[body];
                if ver == 0 && body + 20 <= box_end {
                    let timescale = rd_u32_be(buf, body + 12) as u64;
                    let dur = rd_u32_be(buf, body + 16) as u64;
                    if timescale > 0 {
                        *duration_ms = dur.saturating_mul(1000) / timescale;
                    }
                }
            } else if btype == b"tkhd" && body + 84 <= box_end {
                let ver = buf[body];
                let wh_off = if ver == 1 { body + 88 } else { body + 76 };
                if wh_off + 8 <= box_end {
                    let w = rd_u32_be(buf, wh_off) >> 16;
                    let h = rd_u32_be(buf, wh_off + 4) >> 16;
                    if w > 0 && h > 0 && *width == 0 {
                        *width = w;
                        *height = h;
                    }
                }
            } else if btype == b"stsd" && body + 16 <= box_end {
                let entry_fcc = &buf[body + 12..body + 16];
                *codec = match entry_fcc {
                    b"avc1" | b"avc3" => "H.264/AVC",
                    b"hvc1" | b"hev1" => "H.265/HEVC",
                    b"vp09" => "VP9",
                    b"av01" => "AV1",
                    b"mp4v" => "MPEG-4",
                    b"jpeg" | b"mjpa" | b"mjpb" => "MJPEG",
                    _ => "MP4-Video",
                };
            } else if btype == b"moov"
                || btype == b"trak"
                || btype == b"mdia"
                || btype == b"minf"
                || btype == b"stbl"
            {
                scan_boxes(buf, body, box_end, valid_ftyp, width, height, duration_ms, codec);
            }

            if box_end <= p {
                break;
            }
            p = box_end;
        }
    }

    scan_boxes(
        data,
        pos,
        data.len(),
        &mut valid_ftyp,
        &mut width,
        &mut height,
        &mut duration_ms,
        &mut codec,
    );
    let _ = &mut pos;
    if !valid_ftyp {
        return Err("Missing ISO BMFF ftyp box");
    }

    Ok(VideoInfo {
        format: VideoFormat::Mp4,
        codec,
        width,
        height,
        fps: 30,
        frame_count: ((duration_ms * 30) / 1000) as u32,
        duration_ms,
        playable: false,
    })
}

// ---------------------------------------------------------------------------
// 4. `.mkv` / `.webm` — Matroska / WebM EBML Prober
// ---------------------------------------------------------------------------

pub fn probe_ebml(data: &[u8]) -> Result<VideoInfo, &'static str> {
    if data.len() < 16 || &data[0..4] != &[0x1A, 0x45, 0xDF, 0xA3] {
        return Err("Not an EBML (MKV/WebM) container");
    }
    let scan_len = data.len().min(96);
    let is_webm = data[..scan_len].windows(4).any(|w| w == b"webm");
    Ok(VideoInfo {
        format: if is_webm {
            VideoFormat::Webm
        } else {
            VideoFormat::Mkv
        },
        codec: if is_webm { "WebM/VPx" } else { "Matroska" },
        width: 0,
        height: 0,
        fps: 30,
        frame_count: 0,
        duration_ms: 0,
        playable: false,
    })
}
