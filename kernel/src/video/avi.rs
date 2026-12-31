//! # Standard RIFF AVI Muxer & Demuxer (`kernel/src/video/avi.rs`)
//!
//! Zero-dependency pure-Rust RIFF `AVI ` container engine supporting:
//! - **Encoding (`AviWriter`):** Builds 100% standards-compliant **Motion-JPEG (`MJPG`)**
//!   `.avi` files complete with `hdrl` (`avih`, `strl`/`strh`/`strf`), `movi` (`00dc`),
//!   and `idx1` Old Index table so recorded screen videos play natively both inside
//!   Artan OS and in VLC, FFmpeg, and Windows Media Player.
//! - **Decoding (`probe_avi`, `decode_avi_frame`):** Demuxes `MJPG` (via `image::jpeg`)
//!   and uncompressed `BI_RGB` / `DIB ` 24-bit BGR / 32-bit BGRA frames.

use alloc::vec;
use alloc::vec::Vec;

use crate::image::{fit_dimensions, jpeg, ImageBuffer, ImageFormat};
use crate::video::{VideoFormat, VideoInfo};

#[inline]
fn rd_u16_le(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}

#[inline]
fn rd_u32_le(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

#[inline]
fn rd_i32_le(b: &[u8], off: usize) -> i32 {
    i32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

/// Incremental RIFF AVI Motion-JPEG (`MJPG`) writer for Artan OS Screen Recorder.
pub struct AviWriter {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    frames: Vec<Vec<u8>>,
    total_payload_bytes: usize,
}

impl AviWriter {
    pub fn new(width: u32, height: u32, fps: u32) -> Self {
        Self {
            width: width.max(8),
            height: height.max(8),
            fps: fps.clamp(1, 30),
            frames: Vec::new(),
            total_payload_bytes: 0,
        }
    }

    pub fn push_jpeg_frame(&mut self, jpeg_bytes: Vec<u8>) {
        self.total_payload_bytes += jpeg_bytes.len();
        self.frames.push(jpeg_bytes);
    }

    #[inline]
    pub fn frame_count(&self) -> usize {
        self.frames.len()
    }

    #[inline]
    pub fn estimated_bytes(&self) -> usize {
        self.total_payload_bytes + self.frames.len() * 24 + 512
    }

    /// Serializes all recorded frames into a complete, seekable RIFF AVI (`MJPG` + `idx1`) file.
    pub fn finish(self) -> Vec<u8> {
        let frame_count = self.frames.len() as u32;
        let fps = self.fps.max(1);
        let us_per_frame = 1_000_000u32 / fps;
        let max_frame_size = self.frames.iter().map(|f| f.len() as u32).max().unwrap_or(0);
        let max_bytes_per_sec = max_frame_size.saturating_mul(fps);

        // Build `strf` (BITMAPINFOHEADER = 40 bytes)
        let mut strf = Vec::with_capacity(40);
        strf.extend_from_slice(&40u32.to_le_bytes()); // biSize
        strf.extend_from_slice(&(self.width as i32).to_le_bytes()); // biWidth
        strf.extend_from_slice(&(self.height as i32).to_le_bytes()); // biHeight
        strf.extend_from_slice(&1u16.to_le_bytes()); // biPlanes
        strf.extend_from_slice(&24u16.to_le_bytes()); // biBitCount
        strf.extend_from_slice(b"MJPG"); // biCompression
        strf.extend_from_slice(&(self.width * self.height * 3).to_le_bytes()); // biSizeImage
        strf.extend_from_slice(&0i32.to_le_bytes()); // biXPelsPerMeter
        strf.extend_from_slice(&0i32.to_le_bytes()); // biYPelsPerMeter
        strf.extend_from_slice(&0u32.to_le_bytes()); // biClrUsed
        strf.extend_from_slice(&0u32.to_le_bytes()); // biClrImportant

        // Build `strh` (AVISTREAMHEADER = 56 bytes)
        let mut strh = Vec::with_capacity(56);
        strh.extend_from_slice(b"vids"); // fccType
        strh.extend_from_slice(b"MJPG"); // fccHandler
        strh.extend_from_slice(&0u32.to_le_bytes()); // dwFlags
        strh.extend_from_slice(&0u16.to_le_bytes()); // wPriority
        strh.extend_from_slice(&0u16.to_le_bytes()); // wLanguage
        strh.extend_from_slice(&0u32.to_le_bytes()); // dwInitialFrames
        strh.extend_from_slice(&1u32.to_le_bytes()); // dwScale
        strh.extend_from_slice(&fps.to_le_bytes()); // dwRate
        strh.extend_from_slice(&0u32.to_le_bytes()); // dwStart
        strh.extend_from_slice(&frame_count.to_le_bytes()); // dwLength
        strh.extend_from_slice(&max_frame_size.to_le_bytes()); // dwSuggestedBufferSize
        strh.extend_from_slice(&0u32.to_le_bytes()); // dwQuality
        strh.extend_from_slice(&0u32.to_le_bytes()); // dwSampleSize
        strh.extend_from_slice(&0i16.to_le_bytes()); // rcFrame.left
        strh.extend_from_slice(&0i16.to_le_bytes()); // rcFrame.top
        strh.extend_from_slice(&(self.width as i16).to_le_bytes()); // rcFrame.right
        strh.extend_from_slice(&(self.height as i16).to_le_bytes()); // rcFrame.bottom

        // Build `strl` LIST
        let mut strl_body = Vec::with_capacity(4 + 8 + strh.len() + 8 + strf.len());
        strl_body.extend_from_slice(b"strl");
        strl_body.extend_from_slice(b"strh");
        strl_body.extend_from_slice(&(strh.len() as u32).to_le_bytes());
        strl_body.extend_from_slice(&strh);
        strl_body.extend_from_slice(b"strf");
        strl_body.extend_from_slice(&(strf.len() as u32).to_le_bytes());
        strl_body.extend_from_slice(&strf);

        // Build `avih` (MainAVIHeader = 56 bytes)
        let mut avih = Vec::with_capacity(56);
        avih.extend_from_slice(&us_per_frame.to_le_bytes()); // dwMicroSecPerFrame
        avih.extend_from_slice(&max_bytes_per_sec.to_le_bytes()); // dwMaxBytesPerSec
        avih.extend_from_slice(&0u32.to_le_bytes()); // dwPaddingGranularity
        avih.extend_from_slice(&0x0000_0010u32.to_le_bytes()); // dwFlags (AVIF_HASINDEX)
        avih.extend_from_slice(&frame_count.to_le_bytes()); // dwTotalFrames
        avih.extend_from_slice(&0u32.to_le_bytes()); // dwInitialFrames
        avih.extend_from_slice(&1u32.to_le_bytes()); // dwStreams
        avih.extend_from_slice(&max_frame_size.to_le_bytes()); // dwSuggestedBufferSize
        avih.extend_from_slice(&self.width.to_le_bytes()); // dwWidth
        avih.extend_from_slice(&self.height.to_le_bytes()); // dwHeight
        avih.extend_from_slice(&[0u8; 16]); // dwReserved[4]

        // Build `hdrl` LIST
        let mut hdrl_body = Vec::with_capacity(4 + 8 + avih.len() + 8 + strl_body.len());
        hdrl_body.extend_from_slice(b"hdrl");
        hdrl_body.extend_from_slice(b"avih");
        hdrl_body.extend_from_slice(&(avih.len() as u32).to_le_bytes());
        hdrl_body.extend_from_slice(&avih);
        hdrl_body.extend_from_slice(b"LIST");
        hdrl_body.extend_from_slice(&(strl_body.len() as u32).to_le_bytes());
        hdrl_body.extend_from_slice(&strl_body);

        // Compute `movi` size and `idx1` entries
        let mut movi_data_size: usize = 4; // "movi" FourCC
        let mut idx1 = Vec::with_capacity(self.frames.len() * 16);
        for frame in &self.frames {
            let rel_off = movi_data_size as u32;
            let len = frame.len() as u32;
            idx1.extend_from_slice(b"00dc");
            idx1.extend_from_slice(&0x0000_0010u32.to_le_bytes()); // AVIIF_KEYFRAME
            idx1.extend_from_slice(&rel_off.to_le_bytes());
            idx1.extend_from_slice(&len.to_le_bytes());
            movi_data_size += 8 + frame.len() + (frame.len() & 1);
        }

        let riff_payload_size = 4 + (8 + hdrl_body.len()) + (8 + movi_data_size) + (8 + idx1.len());
        let mut out = Vec::with_capacity(8 + riff_payload_size);

        // RIFF header
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(riff_payload_size as u32).to_le_bytes());
        out.extend_from_slice(b"AVI ");

        // LIST hdrl
        out.extend_from_slice(b"LIST");
        out.extend_from_slice(&(hdrl_body.len() as u32).to_le_bytes());
        out.extend_from_slice(&hdrl_body);

        // LIST movi
        out.extend_from_slice(b"LIST");
        out.extend_from_slice(&(movi_data_size as u32).to_le_bytes());
        out.extend_from_slice(b"movi");
        for frame in &self.frames {
            out.extend_from_slice(b"00dc");
            out.extend_from_slice(&(frame.len() as u32).to_le_bytes());
            out.extend_from_slice(frame);
            if (frame.len() & 1) != 0 {
                out.push(0);
            }
        }

        // idx1 Old Index
        out.extend_from_slice(b"idx1");
        out.extend_from_slice(&(idx1.len() as u32).to_le_bytes());
        out.extend_from_slice(&idx1);

        out
    }

    /// Concatenates all recorded JPEG frames into a raw Motion-JPEG (`.mjpeg`) stream.
    pub fn finish_mjpeg(self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.total_payload_bytes);
        for frame in &self.frames {
            out.extend_from_slice(frame);
        }
        out
    }
}

struct ParsedAvi<'a> {
    width: u32,
    height: u32,
    top_down: bool,
    bpp: u16,
    fps: u32,
    codec: [u8; 4],
    frames: Vec<&'a [u8]>,
}

fn parse_avi<'a>(data: &'a [u8]) -> Result<ParsedAvi<'a>, &'static str> {
    if data.len() < 32 || &data[0..4] != b"RIFF" || &data[8..12] != b"AVI " {
        return Err("Not a valid RIFF AVI file");
    }

    let mut width = 0u32;
    let mut height = 0u32;
    let mut top_down = false;
    let mut bpp = 24u16;
    let mut fps = 10u32;
    let mut codec = *b"MJPG";
    let mut frames: Vec<&'a [u8]> = Vec::new();
    let mut in_video_stream = false;

    fn walk_chunks<'a>(
        buf: &'a [u8],
        start: usize,
        end: usize,
        width: &mut u32,
        height: &mut u32,
        top_down: &mut bool,
        bpp: &mut u16,
        fps: &mut u32,
        codec: &mut [u8; 4],
        in_video_stream: &mut bool,
        frames: &mut Vec<&'a [u8]>,
    ) {
        let mut pos = start;
        while pos + 8 <= end {
            let fcc = &buf[pos..pos + 4];
            let sz = rd_u32_le(buf, pos + 4) as usize;
            let body_start = pos + 8;
            let body_end = body_start.saturating_add(sz).min(end);
            if fcc == b"LIST" && body_start + 4 <= body_end {
                let list_type = &buf[body_start..body_start + 4];
                if list_type == b"hdrl" || list_type == b"strl" || list_type == b"movi" || list_type == b"rec " {
                    walk_chunks(
                        buf,
                        body_start + 4,
                        body_end,
                        width,
                        height,
                        top_down,
                        bpp,
                        fps,
                        codec,
                        in_video_stream,
                        frames,
                    );
                }
            } else if fcc == b"avih" && body_end - body_start >= 40 {
                let us_per_frame = rd_u32_le(buf, body_start);
                if us_per_frame > 0 {
                    *fps = (1_000_000 / us_per_frame).clamp(1, 120);
                }
                if *width == 0 {
                    *width = rd_u32_le(buf, body_start + 32);
                    *height = rd_u32_le(buf, body_start + 36);
                }
            } else if fcc == b"strh" && body_end - body_start >= 28 {
                *in_video_stream = &buf[body_start..body_start + 4] == b"vids";
                if *in_video_stream {
                    codec.copy_from_slice(&buf[body_start + 4..body_start + 8]);
                    let scale = rd_u32_le(buf, body_start + 20);
                    let rate = rd_u32_le(buf, body_start + 24);
                    if scale > 0 && rate > 0 {
                        *fps = (rate / scale).clamp(1, 120);
                    }
                }
            } else if fcc == b"strf" && *in_video_stream && body_end - body_start >= 40 {
                let w = rd_i32_le(buf, body_start + 4);
                let h = rd_i32_le(buf, body_start + 8);
                if w > 0 {
                    *width = w as u32;
                }
                if h != 0 {
                    *top_down = h < 0;
                    *height = h.unsigned_abs();
                }
                *bpp = rd_u16_le(buf, body_start + 14);
                let comp = &buf[body_start + 16..body_start + 20];
                if comp == [0, 0, 0, 0] {
                    *codec = *b"DIB ";
                } else {
                    codec.copy_from_slice(comp);
                }
            } else if (fcc == b"00dc" || fcc == b"00db" || fcc == b"01dc" || fcc == b"01db")
                && body_end > body_start
            {
                frames.push(&buf[body_start..body_end]);
            }

            let advance = 8 + sz + (sz & 1);
            if advance == 0 || pos + advance <= pos {
                break;
            }
            pos += advance;
        }
    }

    walk_chunks(
        data,
        12,
        data.len(),
        &mut width,
        &mut height,
        &mut top_down,
        &mut bpp,
        &mut fps,
        &mut codec,
        &mut in_video_stream,
        &mut frames,
    );

    if width == 0 || height == 0 {
        return Err("AVI missing video dimensions");
    }

    Ok(ParsedAvi {
        width,
        height,
        top_down,
        bpp,
        fps,
        codec,
        frames,
    })
}

fn codec_label(fcc: [u8; 4]) -> (&'static str, bool) {
    let up = [
        fcc[0].to_ascii_uppercase(),
        fcc[1].to_ascii_uppercase(),
        fcc[2].to_ascii_uppercase(),
        fcc[3].to_ascii_uppercase(),
    ];
    match &up {
        b"MJPG" | b"JPEG" | b"MJPA" | b"DMB1" => ("MJPEG", true),
        b"DIB " | b"RGB " | [0, 0, 0, 0] => ("RGB/DIB", true),
        b"XVID" | b"DIVX" | b"DX50" => ("MPEG-4", false),
        b"H264" | b"X264" | b"AVC1" => ("H.264", false),
        _ => ("AVI-Video", false),
    }
}

pub fn probe_avi(data: &[u8]) -> Result<VideoInfo, &'static str> {
    let parsed = parse_avi(data)?;
    let (codec_str, supported) = codec_label(parsed.codec);
    let count = parsed.frames.len() as u32;
    let duration_ms = if parsed.fps > 0 {
        (count as u64) * 1000 / (parsed.fps as u64)
    } else {
        0
    };
    Ok(VideoInfo {
        format: VideoFormat::Avi,
        codec: codec_str,
        width: parsed.width,
        height: parsed.height,
        fps: parsed.fps,
        frame_count: count,
        duration_ms,
        playable: supported && count > 0,
    })
}

pub fn decode_avi_frame(
    data: &[u8],
    frame_idx: usize,
    max_w: u32,
    max_h: u32,
) -> Result<ImageBuffer, &'static str> {
    let parsed = parse_avi(data)?;
    if parsed.frames.is_empty() {
        return Err("AVI contains zero video frames");
    }
    let payload = parsed.frames[frame_idx % parsed.frames.len()];
    let (codec_str, supported) = codec_label(parsed.codec);
    if !supported {
        return Err("Unsupported AVI video codec");
    }

    // MJPEG frame (or any frame starting with JPEG SOI `FF D8`)
    if codec_str == "MJPEG" || (payload.len() >= 2 && payload[0] == 0xFF && payload[1] == 0xD8) {
        return jpeg::decode_jpeg_fit(payload, max_w, max_h);
    }

    // Uncompressed BI_RGB 24-bit BGR or 32-bit BGRA frame
    let w = parsed.width as usize;
    let h = parsed.height as usize;
    let bytes_pp = if parsed.bpp == 32 { 4 } else { 3 };
    let src_stride = ((w * bytes_pp + 3) / 4) * 4;
    if payload.len() < src_stride * h {
        return Err("Truncated uncompressed AVI frame");
    }

    let (out_w, out_h) = fit_dimensions(parsed.width, parsed.height, max_w, max_h);
    let ow = out_w as usize;
    let oh = out_h as usize;
    let mut pixels = vec![0u32; ow * oh];
    for dy in 0..oh {
        let sy_logical = (dy * h) / oh;
        let sy = if parsed.top_down {
            sy_logical
        } else {
            h - 1 - sy_logical
        };
        let row_off = sy * src_stride;
        for dx in 0..ow {
            let sx = (dx * w) / ow;
            let p = row_off + sx * bytes_pp;
            let b = payload[p] as u32;
            let g = payload[p + 1] as u32;
            let r = payload[p + 2] as u32;
            pixels[dy * ow + dx] = 0xFF00_0000 | (r << 16) | (g << 8) | b;
        }
    }

    Ok(ImageBuffer {
        width: out_w,
        height: out_h,
        orig_width: parsed.width,
        orig_height: parsed.height,
        format: ImageFormat::Bmp,
        has_alpha: false,
        pixels,
    })
}
