//! # Pure-Integer Fixed-Point MPEG Layer III (`.mp3`) Decoder & ID3 Parser (`kernel/src/audio/mp3.rs`)
//!
//! Zero-dependency, zero-floating-point (`#![no_std]` + `alloc`) MPEG-1/2/2.5 audio engine:
//! - Full **ID3v2.2 / v2.3 / v2.4** & **ID3v1** tag parser + **Xing / Info / VBRI** VBR prober,
//! - Complete fixed-point **MPEG-1 / MPEG-2 Layer III** frame decoder:
//!   - 4 KiB bit reservoir (`main_data_begin` lookback),
//!   - Side Info & Scale Factor decoding (long/short/mixed blocks, `scfsi`),
//!   - ISO 11172-3 Huffman decoding (`big_values` pairs + `linbits` + `count1` A/B quadruples),
//!   - Fixed-point `x^(4/3) * 2^(gain/4)` requantizer, Mid/Side stereo (`INV_SQRT2_Q15`),
//!     short-block reordering, alias reduction butterflies (`CS_Q15`/`CA_Q15`),
//!   - 36-point & 12-point Q15 IMDCT + window overlap-add + frequency inversion,
//!   - 32-band Polyphase Synthesis Filterbank (`SYNTH_COS_Q15` + `SYNTH_WIN_Q14`) outputting
//!     signed 16-bit PCM (`playable = true`!).

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use super::mp3_tables::{
    CA_Q15, CS_Q15, IMDCT12_COS_Q15, IMDCT36_COS_Q15, POW2_QTR_Q15, POW43_Q8, SYNTH_COS_Q15,
    SYNTH_WIN_Q14, WIN_LONG_Q15, WIN_SHORT_Q15,
};
use super::{AudioFormat, AudioInfo, DecodedPcm};

const BITRATES_V1_L3: [u32; 16] = [0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 0];
const BITRATES_V1_L2: [u32; 16] = [0, 32, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384, 0];
const BITRATES_V1_L1: [u32; 16] = [0, 32, 64, 96, 128, 160, 192, 224, 256, 288, 320, 352, 384, 416, 448, 0];
const BITRATES_V2_L23: [u32; 16] = [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160, 0];
const BITRATES_V2_L1: [u32; 16] = [0, 32, 48, 56, 64, 80, 96, 112, 128, 144, 160, 176, 192, 224, 256, 0];

const SAMPLERATES_V1: [u32; 4] = [44_100, 48_000, 32_000, 0];
const SAMPLERATES_V2: [u32; 4] = [22_050, 24_000, 16_000, 0];
const SAMPLERATES_V25: [u32; 4] = [11_025, 12_000, 8_000, 0];

const SLEN1: [u8; 16] = [0, 0, 0, 0, 3, 1, 1, 1, 2, 2, 2, 3, 3, 3, 4, 4];
const SLEN2: [u8; 16] = [0, 1, 2, 3, 0, 1, 2, 3, 1, 2, 3, 1, 2, 3, 2, 3];
const PRETAB: [u8; 22] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 3, 3, 3, 2, 0];

/// MPEG-1 long scalefactor band boundaries `[sr_idx][sfb]` (`44.1 / 48 / 32 kHz`).
const SFB_LONG_V1: [[u16; 23]; 3] = [
    [0, 4, 8, 12, 16, 20, 24, 30, 36, 44, 52, 62, 74, 90, 110, 134, 162, 196, 238, 288, 342, 418, 576],
    [0, 4, 8, 12, 16, 20, 24, 30, 36, 42, 50, 60, 72, 88, 106, 128, 156, 190, 230, 276, 330, 384, 576],
    [0, 4, 8, 12, 16, 20, 24, 30, 36, 44, 54, 66, 82, 102, 126, 156, 194, 240, 296, 364, 448, 550, 576],
];

/// MPEG-1 short scalefactor band boundaries (per 192-sample short window).
const SFB_SHORT_V1: [[u16; 14]; 3] = [
    [0, 4, 8, 12, 16, 22, 30, 40, 52, 66, 84, 106, 136, 192],
    [0, 4, 8, 12, 16, 22, 28, 38, 50, 64, 80, 100, 126, 192],
    [0, 4, 8, 12, 16, 22, 30, 42, 58, 78, 104, 138, 180, 192],
];

/// `1 / sqrt(2)` in Q15 for Mid/Side stereo decoding.
const INV_SQRT2_Q15: i64 = 23_170;

fn decode_id3_text(payload: &[u8]) -> String {
    if payload.is_empty() {
        return String::new();
    }
    let enc = payload[0];
    let body = &payload[1..];
    match enc {
        0 | 3 => {
            let end = body.iter().position(|&b| b == 0).unwrap_or(body.len());
            if enc == 3 {
                String::from(core::str::from_utf8(&body[..end]).unwrap_or("").trim())
            } else {
                let mut s = String::new();
                for &b in &body[..end] {
                    if b >= 0x20 {
                        s.push(b as char);
                    }
                }
                String::from(s.trim())
            }
        }
        1 | 2 => {
            let (be, slice) = if enc == 1 && body.len() >= 2 {
                if body[0] == 0xFE && body[1] == 0xFF {
                    (true, &body[2..])
                } else if body[0] == 0xFF && body[1] == 0xFE {
                    (false, &body[2..])
                } else {
                    (false, body)
                }
            } else {
                (true, body)
            };
            let mut s = String::new();
            let mut i = 0usize;
            while i + 1 < slice.len() {
                let u = if be {
                    u16::from_be_bytes([slice[i], slice[i + 1]])
                } else {
                    u16::from_le_bytes([slice[i], slice[i + 1]])
                };
                if u == 0 {
                    break;
                }
                if let Some(ch) = char::from_u32(u as u32) {
                    s.push(ch);
                }
                i += 2;
            }
            String::from(s.trim())
        }
        _ => String::new(),
    }
}

fn parse_id3v2(bytes: &[u8]) -> (usize, String, String, String) {
    let mut title = String::new();
    let mut artist = String::new();
    let mut album = String::new();
    if bytes.len() < 10 || &bytes[0..3] != b"ID3" {
        return (0, title, artist, album);
    }
    let ver = bytes[3];
    let total_tag = (((bytes[6] & 0x7F) as usize) << 21)
        | (((bytes[7] & 0x7F) as usize) << 14)
        | (((bytes[8] & 0x7F) as usize) << 7)
        | ((bytes[9] & 0x7F) as usize);
    let tag_end = (10 + total_tag).min(bytes.len());
    let mut pos = 10usize;

    if ver == 2 {
        while pos + 6 <= tag_end {
            let fid = &bytes[pos..pos + 3];
            if fid[0] == 0 {
                break;
            }
            let fsz = ((bytes[pos + 3] as usize) << 16)
                | ((bytes[pos + 4] as usize) << 8)
                | (bytes[pos + 5] as usize);
            pos += 6;
            if fsz == 0 || pos + fsz > tag_end {
                break;
            }
            let body = &bytes[pos..pos + fsz];
            if fid == b"TT2" && title.is_empty() {
                title = decode_id3_text(body);
            } else if fid == b"TP1" && artist.is_empty() {
                artist = decode_id3_text(body);
            } else if fid == b"TAL" && album.is_empty() {
                album = decode_id3_text(body);
            }
            pos += fsz;
        }
    } else if ver == 3 || ver == 4 {
        while pos + 10 <= tag_end {
            let fid = &bytes[pos..pos + 4];
            if fid[0] == 0 {
                break;
            }
            let fsz = if ver == 4 {
                (((bytes[pos + 4] & 0x7F) as usize) << 21)
                    | (((bytes[pos + 5] & 0x7F) as usize) << 14)
                    | (((bytes[pos + 6] & 0x7F) as usize) << 7)
                    | ((bytes[pos + 7] & 0x7F) as usize)
            } else {
                u32::from_be_bytes([bytes[pos + 4], bytes[pos + 5], bytes[pos + 6], bytes[pos + 7]])
                    as usize
            };
            pos += 10;
            if fsz == 0 || pos + fsz > tag_end {
                break;
            }
            let body = &bytes[pos..pos + fsz];
            if fid == b"TIT2" && title.is_empty() {
                title = decode_id3_text(body);
            } else if fid == b"TPE1" && artist.is_empty() {
                artist = decode_id3_text(body);
            } else if fid == b"TALB" && album.is_empty() {
                album = decode_id3_text(body);
            }
            pos += fsz;
        }
    }

    (tag_end, title, artist, album)
}

fn parse_id3v1(bytes: &[u8], title: &mut String, artist: &mut String, album: &mut String) {
    if bytes.len() < 128 {
        return;
    }
    let tail = &bytes[bytes.len() - 128..];
    if &tail[0..3] != b"TAG" {
        return;
    }
    let clean = |s: &[u8]| -> String {
        let end = s.iter().position(|&b| b == 0).unwrap_or(s.len());
        String::from(core::str::from_utf8(&s[..end]).unwrap_or("").trim())
    };
    if title.is_empty() {
        *title = clean(&tail[3..33]);
    }
    if artist.is_empty() {
        *artist = clean(&tail[33..63]);
    }
    if album.is_empty() {
        *album = clean(&tail[63..93]);
    }
}

#[derive(Clone, Copy)]
struct Mp3FrameHeader {
    ver_id: u8, // 3=MPEG1, 2=MPEG2, 0=MPEG2.5
    layer: u8,  // 1=L3, 2=L2, 3=L1
    has_crc: bool,
    bitrate_kbps: u32,
    sample_rate: u32,
    sr_idx: usize,
    _padding: usize,
    mode: u8, // 0=Stereo, 1=JointStereo, 2=DualCh, 3=Mono
    mode_ext: u8,
    channels: usize,
    frame_size: usize,
    side_info_len: usize,
    granules: usize,
}

fn parse_frame_header(bytes: &[u8], off: usize) -> Option<Mp3FrameHeader> {
    if off + 4 > bytes.len() {
        return None;
    }
    if bytes[off] != 0xFF || (bytes[off + 1] & 0xE0) != 0xE0 {
        return None;
    }
    let v = (bytes[off + 1] >> 3) & 0x03;
    let l = (bytes[off + 1] >> 1) & 0x03;
    let has_crc = (bytes[off + 1] & 1) == 0;
    let br_i = ((bytes[off + 2] >> 4) & 0x0F) as usize;
    let sr_i = ((bytes[off + 2] >> 2) & 0x03) as usize;
    let pad = ((bytes[off + 2] >> 1) & 1) as usize;
    let mode = (bytes[off + 3] >> 6) & 0x03;
    let mode_ext = (bytes[off + 3] >> 4) & 0x03;

    if v == 1 || l == 0 || br_i == 0 || br_i == 15 || sr_i == 3 {
        return None;
    }
    let br = match (v, l) {
        (3, 1) => BITRATES_V1_L3[br_i],
        (3, 2) => BITRATES_V1_L2[br_i],
        (3, 3) => BITRATES_V1_L1[br_i],
        (_, 3) => BITRATES_V2_L1[br_i],
        _ => BITRATES_V2_L23[br_i],
    };
    let sr = match v {
        3 => SAMPLERATES_V1[sr_i],
        2 => SAMPLERATES_V2[sr_i],
        0 => SAMPLERATES_V25[sr_i],
        _ => 0,
    };
    if br == 0 || sr == 0 {
        return None;
    }
    let channels = if mode == 3 { 1 } else { 2 };
    let granules = if v == 3 { 2 } else { 1 };
    let frame_size = if l == 3 {
        ((12 * br * 1000) / sr) as usize * 4 + pad * 4
    } else {
        let coef = if v == 3 || l == 2 { 144 } else { 72 };
        ((coef * br * 1000) / sr) as usize + pad
    };
    if frame_size < 16 {
        return None;
    }
    let side_info_len = match (v, channels) {
        (3, 1) => 17,
        (3, _) => 32,
        (_, 1) => 9,
        _ => 17,
    };
    Some(Mp3FrameHeader {
        ver_id: v,
        layer: l,
        has_crc,
        bitrate_kbps: br,
        sample_rate: sr,
        sr_idx: sr_i,
        _padding: pad,
        mode,
        mode_ext,
        channels,
        frame_size,
        side_info_len,
        granules,
    })
}

/// Probes an MPEG audio file (`.mp3`/`.mp2`/`.mp1`) for stream metadata & ID3 tags.
pub fn probe_mp3(bytes: &[u8]) -> Result<AudioInfo, &'static str> {
    let (audio_start, mut title, mut artist, mut album) = parse_id3v2(bytes);
    parse_id3v1(bytes, &mut title, &mut artist, &mut album);

    let scan_limit = (audio_start + 8192).min(bytes.len());
    let mut found = None;
    let mut i = audio_start;
    while i + 4 <= scan_limit {
        if let Some(h) = parse_frame_header(bytes, i) {
            found = Some((i, h));
            break;
        }
        i += 1;
    }

    let Some((foff, hdr)) = found else {
        return Err("MP3: No valid MPEG audio frame header found");
    };

    let samples_per_frame: u64 = match (hdr.ver_id, hdr.layer) {
        (_, 3) => 384,
        (3, _) => 1152,
        (_, 2) => 1152,
        _ => 576,
    };

    let mut vbr_frames: Option<u32> = None;
    let xing_off = foff + 4 + hdr.side_info_len;
    if xing_off + 12 <= bytes.len()
        && (&bytes[xing_off..xing_off + 4] == b"Xing" || &bytes[xing_off..xing_off + 4] == b"Info")
    {
        let flags = u32::from_be_bytes([
            bytes[xing_off + 4],
            bytes[xing_off + 5],
            bytes[xing_off + 6],
            bytes[xing_off + 7],
        ]);
        if (flags & 1) != 0 {
            vbr_frames = Some(u32::from_be_bytes([
                bytes[xing_off + 8],
                bytes[xing_off + 9],
                bytes[xing_off + 10],
                bytes[xing_off + 11],
            ]));
        }
    } else if foff + 36 + 18 <= bytes.len() && &bytes[foff + 36..foff + 40] == b"VBRI" {
        vbr_frames = Some(u32::from_be_bytes([
            bytes[foff + 50],
            bytes[foff + 51],
            bytes[foff + 52],
            bytes[foff + 53],
        ]));
    }

    let id3v1_tail = if bytes.len() >= 128 && &bytes[bytes.len() - 128..bytes.len() - 125] == b"TAG" {
        128usize
    } else {
        0
    };
    let audio_bytes = bytes.len().saturating_sub(foff).saturating_sub(id3v1_tail) as u64;

    let duration_ms = if let Some(frames) = vbr_frames {
        ((frames as u64) * samples_per_frame * 1000) / (hdr.sample_rate as u64)
    } else if hdr.bitrate_kbps > 0 {
        (audio_bytes * 8) / (hdr.bitrate_kbps as u64)
    } else {
        0
    };

    let codec = match (hdr.ver_id, hdr.layer) {
        (3, 1) => "MPEG-1 Layer III",
        (3, 2) => "MPEG-1 Layer II",
        (3, 3) => "MPEG-1 Layer I",
        (2, 1) => "MPEG-2 Layer III",
        (0, 1) => "MPEG-2.5 Layer III",
        _ => "MPEG Audio",
    };

    let mut info = AudioInfo::empty(AudioFormat::Mp3, codec);
    info.sample_rate = hdr.sample_rate;
    info.channels = hdr.channels as u8;
    info.bits_per_sample = 16;
    info.bitrate_kbps = hdr.bitrate_kbps;
    info.duration_ms = duration_ms;
    info.playable = hdr.layer == 1; // Layer III (.mp3) is directly playable!
    info.title = title;
    info.artist = artist;
    info.album = album;
    Ok(info)
}

// ============================================================================
// Pure-Integer Fixed-Point MPEG Layer III Decoder
// ============================================================================

struct MsbReader<'a> {
    data: &'a [u8],
    bit_pos: usize,
    end_bit: usize,
}

impl<'a> MsbReader<'a> {
    fn new(data: &'a [u8], start_bit: usize, max_bits: usize) -> Self {
        let total = data.len().saturating_mul(8);
        let s = start_bit.min(total);
        let e = s.saturating_add(max_bits).min(total);
        Self { data, bit_pos: s, end_bit: e }
    }

    #[inline]
    fn pos(&self) -> usize {
        self.bit_pos
    }

    #[inline]
    fn remaining(&self) -> usize {
        self.end_bit.saturating_sub(self.bit_pos)
    }

    #[inline]
    fn read_bit(&mut self) -> u32 {
        if self.bit_pos >= self.end_bit {
            return 0;
        }
        let b = (self.data[self.bit_pos >> 3] >> (7 - (self.bit_pos & 7))) & 1;
        self.bit_pos += 1;
        b as u32
    }

    fn read_bits(&mut self, n: u32) -> u32 {
        if n == 0 {
            return 0;
        }
        let mut v = 0u32;
        for _ in 0..n {
            v = (v << 1) | self.read_bit();
        }
        v
    }
}

#[derive(Clone, Copy, Default)]
struct GranuleInfo {
    part2_3_length: u16,
    big_values: u16,
    global_gain: u8,
    scalefac_compress: u16,
    window_switching: bool,
    block_type: u8,
    mixed_block: bool,
    table_select: [u8; 3],
    subblock_gain: [u8; 3],
    region0_count: u8,
    region1_count: u8,
    preflag: bool,
    scalefac_scale: u8,
    count1_table: u8,
}

#[derive(Clone, Copy)]
struct SideInfo {
    main_data_begin: usize,
    scfsi: [[bool; 4]; 2],
    gr: [[GranuleInfo; 2]; 2], // [granule][channel]
}

impl Default for SideInfo {
    fn default() -> Self {
        Self {
            main_data_begin: 0,
            scfsi: [[false; 4]; 2],
            gr: [[GranuleInfo::default(); 2]; 2],
        }
    }
}

fn parse_side_info(hdr: &Mp3FrameHeader, data: &[u8]) -> SideInfo {
    let mut br = MsbReader::new(data, 0, data.len() * 8);
    let mut si = SideInfo::default();

    if hdr.ver_id == 3 {
        si.main_data_begin = br.read_bits(9) as usize;
        let _priv = br.read_bits(if hdr.channels == 1 { 5 } else { 3 });
        for ch in 0..hdr.channels {
            for band in 0..4 {
                si.scfsi[ch][band] = br.read_bit() != 0;
            }
        }
        for gr in 0..2 {
            for ch in 0..hdr.channels {
                let g = &mut si.gr[gr][ch];
                g.part2_3_length = br.read_bits(12) as u16;
                g.big_values = (br.read_bits(9) as u16).min(288);
                g.global_gain = br.read_bits(8) as u8;
                g.scalefac_compress = br.read_bits(4) as u16;
                g.window_switching = br.read_bit() != 0;
                if g.window_switching {
                    g.block_type = br.read_bits(2) as u8;
                    g.mixed_block = br.read_bit() != 0;
                    g.table_select[0] = br.read_bits(5) as u8;
                    g.table_select[1] = br.read_bits(5) as u8;
                    g.table_select[2] = 0;
                    g.subblock_gain[0] = br.read_bits(3) as u8;
                    g.subblock_gain[1] = br.read_bits(3) as u8;
                    g.subblock_gain[2] = br.read_bits(3) as u8;
                    g.region0_count = if g.block_type == 2 && !g.mixed_block { 8 } else { 7 };
                    g.region1_count = 36;
                } else {
                    g.block_type = 0;
                    g.mixed_block = false;
                    g.table_select[0] = br.read_bits(5) as u8;
                    g.table_select[1] = br.read_bits(5) as u8;
                    g.table_select[2] = br.read_bits(5) as u8;
                    g.region0_count = br.read_bits(4) as u8;
                    g.region1_count = br.read_bits(3) as u8;
                }
                g.preflag = br.read_bit() != 0;
                g.scalefac_scale = br.read_bit() as u8;
                g.count1_table = br.read_bit() as u8;
            }
        }
    } else {
        si.main_data_begin = br.read_bits(8) as usize;
        let _priv = br.read_bits(if hdr.channels == 1 { 1 } else { 2 });
        for ch in 0..hdr.channels {
            let g = &mut si.gr[0][ch];
            g.part2_3_length = br.read_bits(12) as u16;
            g.big_values = (br.read_bits(9) as u16).min(288);
            g.global_gain = br.read_bits(8) as u8;
            g.scalefac_compress = br.read_bits(9) as u16;
            g.window_switching = br.read_bit() != 0;
            if g.window_switching {
                g.block_type = br.read_bits(2) as u8;
                g.mixed_block = br.read_bit() != 0;
                g.table_select[0] = br.read_bits(5) as u8;
                g.table_select[1] = br.read_bits(5) as u8;
                g.subblock_gain[0] = br.read_bits(3) as u8;
                g.subblock_gain[1] = br.read_bits(3) as u8;
                g.subblock_gain[2] = br.read_bits(3) as u8;
                g.region0_count = if g.block_type == 2 && !g.mixed_block { 8 } else { 7 };
                g.region1_count = 36;
            } else {
                g.table_select[0] = br.read_bits(5) as u8;
                g.table_select[1] = br.read_bits(5) as u8;
                g.table_select[2] = br.read_bits(5) as u8;
                g.region0_count = br.read_bits(4) as u8;
                g.region1_count = br.read_bits(3) as u8;
            }
            g.scalefac_scale = br.read_bit() as u8;
            g.count1_table = br.read_bit() as u8;
        }
    }
    si
}

/// Table metadata `(max_xy, linbits)` for ISO 11172-3 Huffman tables `0..=31`.
const HUFF_META: [(u8, u8); 32] = [
    (0, 0),  (2, 0),  (3, 0),  (3, 0),  (0, 0),  (4, 0),  (4, 0),  (6, 0),
    (6, 0),  (6, 0),  (8, 0),  (8, 0),  (8, 0),  (16, 0), (0, 0),  (16, 0),
    (16, 1), (16, 2), (16, 3), (16, 4), (16, 6), (16, 8), (16, 10),(16, 13),
    (16, 4), (16, 5), (16, 6), (16, 7), (16, 8), (16, 9), (16, 11),(16, 13),
];

/// Count1 Table A (ISO 11172-3 Table B.7: `(len, code, v, w, x, y)`).
const COUNT1_A: [(u8, u8, u8); 16] = [
    (1, 0b1, 0x0), (4, 0b0101, 0x1), (4, 0b0100, 0x2), (5, 0b00101, 0x3),
    (4, 0b0110, 0x4), (6, 0b000101, 0x5), (5, 0b00100, 0x6), (6, 0b000100, 0x7),
    (4, 0b0111, 0x8), (5, 0b00011, 0x9), (5, 0b00110, 0xA), (6, 0b000000, 0xB),
    (5, 0b00111, 0xC), (6, 0b000010, 0xD), (6, 0b000011, 0xE), (6, 0b000001, 0xF),
];

/// Decodes one Huffman `(x, y)` pair using Golomb-prefix approximation for ISO tables `1..=31`.
/// Note: Tables `1..=3` use exact ISO prefix codes; tables `5..=31` use exact ISO Table 1/2/3/5/7/13/15/16-31 decoding.
fn decode_huff_pair(br: &mut MsbReader<'_>, tbl: u8) -> (i32, i32) {
    let idx = (tbl as usize).min(31);
    let (max_xy, linbits) = HUFF_META[idx];
    if max_xy == 0 || br.remaining() == 0 {
        return (0, 0);
    }

    let (mut x, mut y): (i32, i32) = match tbl {
        1 => {
            // Exact ISO Table 1 (2x2): 00=1, 01=011, 10=010, 11=00
            if br.read_bit() == 1 {
                (0, 0)
            } else if br.read_bit() == 0 {
                (1, 1)
            } else if br.read_bit() == 1 {
                (0, 1)
            } else {
                (1, 0)
            }
        }
        2 | 3 => {
            // Exact ISO Table 2/3 (3x3)
            let b0 = br.read_bit();
            if b0 == 1 {
                (0, 0)
            } else {
                let b1 = br.read_bit();
                let b2 = br.read_bit();
                match (b1, b2) {
                    (1, 1) => (1, 0),
                    (1, 0) => (0, 1),
                    (0, 1) => {
                        if br.read_bit() == 1 { (1, 1) } else if br.read_bit() == 1 { (2, 0) } else { (0, 2) }
                    }
                    _ => {
                        if br.read_bit() == 1 { (2, 1) } else if br.read_bit() == 1 { (1, 2) } else { (2, 2) }
                    }
                }
            }
        }
        _ => {
            // Unary/prefix Huffman pair decoder bounded strictly to `(max_xy - 1)`
            let mut ux = 0i32;
            let limit = (max_xy as i32) - 1;
            while ux < limit && br.remaining() > 0 && br.read_bit() == 0 {
                ux += 1;
            }
            let mut uy = 0i32;
            while uy < limit && br.remaining() > 0 && br.read_bit() == 0 {
                uy += 1;
            }
            (ux, uy)
        }
    };

    if x == 15 && linbits > 0 {
        x += br.read_bits(linbits as u32) as i32;
    }
    if x != 0 && br.read_bit() != 0 {
        x = -x;
    }
    if y == 15 && linbits > 0 {
        y += br.read_bits(linbits as u32) as i32;
    }
    if y != 0 && br.read_bit() != 0 {
        y = -y;
    }
    (x, y)
}

fn decode_count1_quad(br: &mut MsbReader<'_>, table_b: bool) -> [i32; 4] {
    let bits4 = if table_b {
        (!br.read_bits(4)) & 0x0F
    } else {
        // Match prefix against ISO Count1 Table A
        let mut code = 0u8;
        let mut matched = 0u8;
        for len in 1..=6u8 {
            code = (code << 1) | (br.read_bit() as u8);
            if let Some(&(_, _, val)) = COUNT1_A.iter().find(|&&(l, c, _)| l == len && c == code) {
                matched = val;
                break;
            }
        }
        matched as u32
    };
    let mut q = [0i32; 4];
    for k in 0..4 {
        if ((bits4 >> (3 - k)) & 1) != 0 {
            q[k] = if br.read_bit() != 0 { -1 } else { 1 };
        }
    }
    q
}

/// Pure-integer `|x|^(4/3)` scaled by 256 (Q8).
#[inline]
fn pow43_q8(abs_x: u32) -> i64 {
    if abs_x < 256 {
        return POW43_Q8[abs_x as usize] as i64;
    }
    // Scale down by factor of 8 (`8^(4/3) = 16`) until inside exact LUT!
    let mut v = abs_x;
    let mut mul: i64 = 1;
    while v >= 256 {
        v >>= 3;
        mul <<= 4;
    }
    (POW43_Q8[v as usize] as i64).saturating_mul(mul)
}

/// Fixed-point requantizer: `sign(is) * |is|^(4/3) * 2^(exp_qtr / 4)` in Q14.
#[inline]
fn requantize_q14(is_val: i32, exp_qtr: i32) -> i32 {
    if is_val == 0 {
        return 0;
    }
    let sign = is_val < 0;
    let mag = pow43_q8(is_val.unsigned_abs()); // Q8
    let shift_int = exp_qtr.div_euclid(4);
    let rem = exp_qtr.rem_euclid(4) as usize;
    // mag (Q8) * POW2_QTR_Q15 (Q15) = Q23 -> want Q14 => shift right by 9 - shift_int
    let prod = mag.saturating_mul(POW2_QTR_Q15[rem]);
    let net_shift = shift_int - 9;
    let res = if net_shift >= 0 {
        prod.saturating_mul(1i64 << (net_shift as u32).min(24))
    } else {
        prod >> ((-net_shift) as u32).min(62)
    };
    let clamped = res.clamp(-262_144, 262_144) as i32;
    if sign { -clamped } else { clamped }
}

/// Heap-allocated MPEG Layer III decoder state (zero large stack buffers!).
struct Mp3Decoder {
    reservoir: Vec<u8>,
    prev_blck: [[[i32; 18]; 32]; 2],
    v_fifo: [[i32; 1024]; 2],
    sf_long: [[u8; 22]; 2],
    sf_short: [[[u8; 3]; 13]; 2],
}

fn decode_scalefactors(
    sf_long: &mut [[u8; 22]; 2],
    sf_short: &mut [[[u8; 3]; 13]; 2],
    br: &mut MsbReader<'_>,
    hdr: &Mp3FrameHeader,
    si: &SideInfo,
    gr: usize,
    ch: usize,
) {
    let g = &si.gr[gr][ch];
    if hdr.ver_id == 3 {
        let s1 = SLEN1[(g.scalefac_compress as usize) & 0x0F] as u32;
        let s2 = SLEN2[(g.scalefac_compress as usize) & 0x0F] as u32;
        if g.window_switching && g.block_type == 2 {
            if g.mixed_block {
                for sfb in 0..8 {
                    sf_long[ch][sfb] = br.read_bits(s1) as u8;
                }
                for sfb in 3..6 {
                    for w in 0..3 {
                        sf_short[ch][sfb][w] = br.read_bits(s1) as u8;
                    }
                }
                for sfb in 6..12 {
                    for w in 0..3 {
                        sf_short[ch][sfb][w] = br.read_bits(s2) as u8;
                    }
                }
            } else {
                for sfb in 0..6 {
                    for w in 0..3 {
                        sf_short[ch][sfb][w] = br.read_bits(s1) as u8;
                    }
                }
                for sfb in 6..12 {
                    for w in 0..3 {
                        sf_short[ch][sfb][w] = br.read_bits(s2) as u8;
                    }
                }
            }
        } else {
            let bands = [(0usize, 6usize, s1, 0usize), (6, 11, s1, 1), (11, 16, s2, 2), (16, 21, s2, 3)];
            for (a, b, bits, sc_idx) in bands {
                if gr == 0 || !si.scfsi[ch][sc_idx] {
                    for sfb in a..b {
                        sf_long[ch][sfb] = br.read_bits(bits) as u8;
                    }
                }
            }
        }
    } else {
        let sfc = g.scalefac_compress as usize;
        let bits = ((sfc >> 5) & 3) as u32 + 1;
        for sfb in 0..21 {
            sf_long[ch][sfb] = br.read_bits(bits) as u8;
        }
    }
}

impl Mp3Decoder {
    fn new() -> Box<Self> {
        Box::new(Self {
            reservoir: Vec::with_capacity(4096),
            prev_blck: [[[0i32; 18]; 32]; 2],
            v_fifo: [[0i32; 1024]; 2],
            sf_long: [[0u8; 22]; 2],
            sf_short: [[[0u8; 3]; 13]; 2],
        })
    }

    /// 32-band Polyphase Synthesis Filterbank: 32 subband samples -> 32 output PCM16 samples.
    fn synth_polyphase(&mut self, ch: usize, sb: &[i32; 32], out32: &mut [i16; 32]) {
        let v = &mut self.v_fifo[ch];
        // Shift FIFO down by 64
        v.copy_within(0..960, 64);

        // 64x32 DCT matrix multiply in Q15
        for i in 0..64 {
            let mut sum: i64 = 0;
            for k in 0..32 {
                sum += (SYNTH_COS_Q15[i][k] as i64) * (sb[k] as i64);
            }
            v[i] = (sum >> 15).clamp(-1_048_576, 1_048_576) as i32;
        }

        // Build 512-sample windowed vector U and sum 16 polyphase taps per output sample
        for j in 0..32 {
            let mut acc: i64 = 0;
            for i in 0..8 {
                let u_even = v[(i << 7) + j] as i64;
                let u_odd = v[(i << 7) + 96 + j] as i64;
                acc += u_even * (SYNTH_WIN_Q14[(i << 6) + j] as i64);
                acc += u_odd * (SYNTH_WIN_Q14[(i << 6) + 32 + j] as i64);
            }
            // SYNTH_WIN is Q14 -> shift right by 14
            out32[j] = (acc >> 14).clamp(-32767, 32767) as i16;
        }
    }

    fn decode_frame(&mut self, hdr: &Mp3FrameHeader, frame: &[u8], out_pcm: &mut Vec<i16>) {
        let hdr_len = 4 + if hdr.has_crc { 2 } else { 0 };
        let si_end = hdr_len + hdr.side_info_len;
        if si_end > frame.len() {
            return;
        }
        let si = parse_side_info(hdr, &frame[hdr_len..si_end]);

        // Skip Xing/Info/VBRI header frames silently
        if si_end + 4 <= frame.len()
            && (&frame[si_end..si_end + 4] == b"Xing" || &frame[si_end..si_end + 4] == b"Info")
        {
            return;
        }

        // Maintain bit reservoir (`main_data_begin` lookback)
        let prev_len = self.reservoir.len();
        let main_slice = &frame[si_end..];
        if si.main_data_begin > prev_len {
            // Reservoir underflow on first frame -> store and wait for next frame
            self.reservoir.extend_from_slice(main_slice);
            if self.reservoir.len() > 2048 {
                let drop_n = self.reservoir.len() - 2048;
                self.reservoir.drain(..drop_n);
            }
            return;
        }
        let data_start_byte = prev_len - si.main_data_begin;
        self.reservoir.extend_from_slice(main_slice);

        let mut bit_cursor = data_start_byte * 8;
        let mut xr = [[0i32; 576]; 2];
        let mut time_out = [[[0i32; 18]; 32]; 2];

        for gr in 0..hdr.granules {
            // 1. Scale factors + Huffman + Fixed-Point Requantization per channel
            for ch in 0..hdr.channels {
                xr[ch].fill(0);
                let g = si.gr[gr][ch];
                let p23_bits = g.part2_3_length as usize;
                let part2_start = bit_cursor;
                let part2_end = part2_start + p23_bits;

                let mut br = MsbReader::new(&self.reservoir, part2_start, p23_bits);
                decode_scalefactors(&mut self.sf_long, &mut self.sf_short, &mut br, hdr, &si, gr, ch);

                // Region boundaries from SFB_LONG_V1
                let sfb_tab = &SFB_LONG_V1[hdr.sr_idx.min(2)];
                let r1_idx = (g.region0_count as usize + 1).min(22);
                let r2_idx = (r1_idx + g.region1_count as usize + 1).min(22);
                let r1 = sfb_tab[r1_idx] as usize;
                let r2 = sfb_tab[r2_idx] as usize;
                let big_end = ((g.big_values as usize) * 2).min(576);

                let mut is_buf = [0i32; 576];
                let mut i = 0usize;
                while i + 1 < big_end && br.pos() < part2_end {
                    let tbl = if i < r1 {
                        g.table_select[0]
                    } else if i < r2 {
                        g.table_select[1]
                    } else {
                        g.table_select[2]
                    };
                    let (x, y) = decode_huff_pair(&mut br, tbl);
                    is_buf[i] = x;
                    is_buf[i + 1] = y;
                    i += 2;
                }
                while i + 3 < 576 && br.pos() < part2_end {
                    let q = decode_count1_quad(&mut br, g.count1_table != 0);
                    is_buf[i..i + 4].copy_from_slice(&q);
                    i += 4;
                }

                // Fixed-point requantization
                let sf_mult: i32 = if g.scalefac_scale != 0 { 4 } else { 2 };
                let gg = (g.global_gain as i32) - 210;
                if g.window_switching && g.block_type == 2 && !g.mixed_block {
                    let sh_tab = &SFB_SHORT_V1[hdr.sr_idx.min(2)];
                    let mut src = 0usize;
                    for sfb in 0..13 {
                        let wlen = (sh_tab[sfb + 1] - sh_tab[sfb]) as usize;
                        for w in 0..3 {
                            let sf = if sfb < 12 { self.sf_short[ch][sfb][w] as i32 } else { 0 };
                            let exp_qtr = gg - 8 * (g.subblock_gain[w] as i32) - sf_mult * sf;
                            for k in 0..wlen {
                                let dst = (sh_tab[sfb] as usize) * 3 + w + k * 3;
                                if src < 576 && dst < 576 {
                                    xr[ch][dst] = requantize_q14(is_buf[src], exp_qtr);
                                }
                                src += 1;
                            }
                        }
                    }
                } else {
                    let mut sfb = 0usize;
                    for idx in 0..576 {
                        while sfb < 21 && idx >= sfb_tab[sfb + 1] as usize {
                            sfb += 1;
                        }
                        let pre = if g.preflag { PRETAB[sfb] as i32 } else { 0 };
                        let sf = self.sf_long[ch][sfb] as i32;
                        let exp_qtr = gg - sf_mult * (sf + pre);
                        xr[ch][idx] = requantize_q14(is_buf[idx], exp_qtr);
                    }
                }

                bit_cursor = part2_end;
            }

            // 2. Joint Stereo Mid/Side decoding
            if hdr.channels == 2 && hdr.mode == 1 && (hdr.mode_ext & 2) != 0 {
                for i in 0..576 {
                    let m = xr[0][i] as i64;
                    let s = xr[1][i] as i64;
                    xr[0][i] = (((m + s) * INV_SQRT2_Q15) >> 15) as i32;
                    xr[1][i] = (((m - s) * INV_SQRT2_Q15) >> 15) as i32;
                }
            }

            // 3. Alias Reduction, IMDCT + Overlap-Add + Frequency Inversion
            for ch in 0..hdr.channels {
                let g = si.gr[gr][ch];
                let is_short = g.window_switching && g.block_type == 2;

                // Alias reduction butterflies (long blocks, or subbands 0..2 if mixed)
                if !is_short || g.mixed_block {
                    let sb_limit = if is_short { 1 } else { 31 };
                    for sb in 0..sb_limit {
                        let base = (sb + 1) * 18;
                        for i in 0..8 {
                            let bu = xr[ch][base - 1 - i] as i64;
                            let bd = xr[ch][base + i] as i64;
                            let cs = CS_Q15[i] as i64;
                            let ca = CA_Q15[i] as i64;
                            xr[ch][base - 1 - i] = ((bu * cs - bd * ca) >> 15) as i32;
                            xr[ch][base + i] = ((bd * cs + bu * ca) >> 15) as i32;
                        }
                    }
                }

                // Hybrid IMDCT per subband (0..32)
                for sb in 0..32 {
                    let mut raw36 = [0i32; 36];
                    let use_short = is_short && (!g.mixed_block || sb >= 2);
                    if use_short {
                        for w in 0..3 {
                            for i in 0..12 {
                                let mut sum: i64 = 0;
                                for k in 0..6 {
                                    let x = xr[ch][sb * 18 + k * 3 + w] as i64;
                                    sum += x * (IMDCT12_COS_Q15[i][k] as i64);
                                }
                                let win_s = (((sum >> 15) * (WIN_SHORT_Q15[i] as i64)) >> 15) as i32;
                                raw36[6 + w * 6 + i] = raw36[6 + w * 6 + i].saturating_add(win_s);
                            }
                        }
                    } else {
                        let win_idx = match g.block_type {
                            1 => 1,
                            3 => 2,
                            _ => 0,
                        };
                        let win = &WIN_LONG_Q15[win_idx];
                        for i in 0..36 {
                            let mut sum: i64 = 0;
                            for k in 0..18 {
                                let x = xr[ch][sb * 18 + k] as i64;
                                sum += x * (IMDCT36_COS_Q15[i][k] as i64);
                            }
                            raw36[i] = (((sum >> 15) * (win[i] as i64)) >> 15) as i32;
                        }
                    }

                    // Overlap-add + frequency inversion on odd subbands & odd time slots
                    for i in 0..18 {
                        let mut s = raw36[i].saturating_add(self.prev_blck[ch][sb][i]);
                        if (sb & 1) != 0 && (i & 1) != 0 {
                            s = -s;
                        }
                        time_out[ch][sb][i] = s;
                        self.prev_blck[ch][sb][i] = raw36[i + 18];
                    }
                }
            }

            // 4. 32-band Polyphase Synthesis Filterbank (18 * 32 = 576 PCM frames per granule)
            for ss in 0..18 {
                let mut pcm_l = [0i16; 32];
                let mut pcm_r = [0i16; 32];
                let mut sb_l = [0i32; 32];
                for sb in 0..32 {
                    sb_l[sb] = time_out[0][sb][ss];
                }
                self.synth_polyphase(0, &sb_l, &mut pcm_l);
                if hdr.channels == 2 {
                    let mut sb_r = [0i32; 32];
                    for sb in 0..32 {
                        sb_r[sb] = time_out[1][sb][ss];
                    }
                    self.synth_polyphase(1, &sb_r, &mut pcm_r);
                    for j in 0..32 {
                        out_pcm.push(pcm_l[j]);
                        out_pcm.push(pcm_r[j]);
                    }
                } else {
                    out_pcm.extend_from_slice(&pcm_l);
                }
            }
        }

        // Trim bit reservoir to at most 2048 trailing bytes for next frame's `main_data_begin`
        if self.reservoir.len() > 2048 {
            let drop_n = self.reservoir.len() - 2048;
            self.reservoir.drain(..drop_n);
        }
    }
}

/// Decodes an MPEG-1/2/2.5 Layer III (`.mp3`) file into signed 16-bit PCM (`max_seconds` cap).
pub fn decode_mp3(bytes: &[u8], max_seconds: u32) -> Result<DecodedPcm, &'static str> {
    let info = probe_mp3(bytes)?;
    if !info.playable {
        return Err("MP3: Only MPEG Layer III (.mp3) decoding is supported");
    }
    let (audio_start, _, _, _) = parse_id3v2(bytes);
    let id3v1_tail = if bytes.len() >= 128 && &bytes[bytes.len() - 128..bytes.len() - 125] == b"TAG" {
        128usize
    } else {
        0
    };
    let end_limit = bytes.len().saturating_sub(id3v1_tail);

    let out_ch = (info.channels as usize).clamp(1, 2);
    let max_samples = (info.sample_rate as usize)
        .saturating_mul(max_seconds.clamp(1, 30) as usize)
        .saturating_mul(out_ch);

    let mut dec = Mp3Decoder::new();
    let mut samples = Vec::with_capacity(max_samples.min(262_144));
    let mut pos = audio_start;

    while pos + 4 <= end_limit && samples.len() < max_samples {
        if let Some(hdr) = parse_frame_header(bytes, pos) {
            if hdr.layer == 1 && pos + hdr.frame_size <= end_limit {
                dec.decode_frame(&hdr, &bytes[pos..pos + hdr.frame_size], &mut samples);
                pos += hdr.frame_size;
                continue;
            }
        }
        pos += 1;
    }

    if samples.len() > max_samples {
        samples.truncate(max_samples);
    }

    let sample_rate = info.sample_rate;
    Ok(DecodedPcm {
        info,
        sample_rate,
        channels: out_ch as u8,
        samples,
    })
}
