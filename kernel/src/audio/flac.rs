//! # Native Lossless FLAC (`.flac`) Decoder & Tag Parser (`kernel/src/audio/flac.rs`)
//!
//! Full zero-dependency, pure-integer `#![no_std]` Free Lossless Audio Codec decoder:
//! - Parses `"fLaC"` magic, `STREAMINFO` (block 0), and `VORBIS_COMMENT` (block 4) tags.
//! - Decodes real FLAC audio frames (`0xFFF8` / `0xFFF9` sync):
//!   - All standard block sizes, sample rates, bit depths (`8..=24`-bit),
//!   - All 4 stereo channel assignments (Independent, Left-Side, Right-Side, Mid-Side),
//!   - All 4 subframe types: **CONSTANT**, **VERBATIM**, **FIXED (order 0..4)**,
//!     and **LPC (order 1..32)** with **Rice** and **Rice2** entropy coding.

use alloc::string::String;
use alloc::vec::Vec;

use super::{parse_vorbis_comments, AudioFormat, AudioInfo, DecodedPcm};

struct BitReader<'a> {
    data: &'a [u8],
    byte_pos: usize,
    bit_pos: u8, // 0..8 (bits already consumed in current byte, MSB-first)
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8], start: usize) -> Self {
        Self {
            data,
            byte_pos: start,
            bit_pos: 0,
        }
    }

    #[inline]
    fn align_byte(&mut self) {
        if self.bit_pos != 0 {
            self.bit_pos = 0;
            self.byte_pos = self.byte_pos.saturating_add(1);
        }
    }

    #[inline]
    fn read_bit(&mut self) -> Option<u32> {
        if self.byte_pos >= self.data.len() {
            return None;
        }
        let bit = ((self.data[self.byte_pos] >> (7 - self.bit_pos)) & 1) as u32;
        self.bit_pos += 1;
        if self.bit_pos == 8 {
            self.bit_pos = 0;
            self.byte_pos += 1;
        }
        Some(bit)
    }

    fn read_bits_u32(&mut self, mut n: u32) -> Option<u32> {
        if n == 0 {
            return Some(0);
        }
        if n > 32 {
            return None;
        }
        let mut out = 0u32;
        while n > 0 {
            if self.byte_pos >= self.data.len() {
                return None;
            }
            let avail = (8 - self.bit_pos) as u32;
            let take = n.min(avail);
            let shift = avail - take;
            let mask = (1u32 << take) - 1;
            let chunk = ((self.data[self.byte_pos] as u32) >> shift) & mask;
            out = (out << take) | chunk;
            self.bit_pos += take as u8;
            if self.bit_pos == 8 {
                self.bit_pos = 0;
                self.byte_pos += 1;
            }
            n -= take;
        }
        Some(out)
    }

    #[inline]
    fn read_bits_i32(&mut self, n: u32) -> Option<i32> {
        if n == 0 {
            return Some(0);
        }
        let u = self.read_bits_u32(n)?;
        if n >= 32 {
            Some(u as i32)
        } else {
            let sign = 1u32 << (n - 1);
            if (u & sign) != 0 {
                Some((u | !((1u32 << n) - 1)) as i32)
            } else {
                Some(u as i32)
            }
        }
    }

    fn read_unary(&mut self) -> Option<u32> {
        let mut count = 0u32;
        while count < 65_536 {
            if self.read_bit()? == 1 {
                return Some(count);
            }
            count += 1;
        }
        None
    }

    fn read_utf8_u64(&mut self) -> Option<u64> {
        let b0 = self.read_bits_u32(8)? as u8;
        if (b0 & 0x80) == 0 {
            return Some(b0 as u64);
        }
        let (extra, mut val) = if (b0 & 0xE0) == 0xC0 {
            (1, (b0 & 0x1F) as u64)
        } else if (b0 & 0xF0) == 0xE0 {
            (2, (b0 & 0x0F) as u64)
        } else if (b0 & 0xF8) == 0xF0 {
            (3, (b0 & 0x07) as u64)
        } else if (b0 & 0xFC) == 0xF8 {
            (4, (b0 & 0x03) as u64)
        } else if (b0 & 0xFE) == 0xFC {
            (5, (b0 & 0x01) as u64)
        } else if b0 == 0xFE {
            (6, 0u64)
        } else {
            return None;
        };
        for _ in 0..extra {
            let bx = self.read_bits_u32(8)? as u8;
            val = (val << 6) | ((bx & 0x3F) as u64);
        }
        Some(val)
    }
}

struct FlacMeta {
    sample_rate: u32,
    channels: u8,
    bits_per_sample: u8,
    total_samples: u64,
    frames_offset: usize,
    title: String,
    artist: String,
    album: String,
}

fn parse_flac_meta(bytes: &[u8]) -> Result<FlacMeta, &'static str> {
    // Allow optional leading ID3v2 tag before `"fLaC"`
    let mut pos = 0usize;
    if bytes.len() >= 10 && &bytes[0..3] == b"ID3" {
        let id3_sz = (((bytes[6] & 0x7F) as usize) << 21)
            | (((bytes[7] & 0x7F) as usize) << 14)
            | (((bytes[8] & 0x7F) as usize) << 7)
            | ((bytes[9] & 0x7F) as usize);
        pos = (10 + id3_sz).min(bytes.len());
    }
    if pos + 4 > bytes.len() || &bytes[pos..pos + 4] != b"fLaC" {
        return Err("FLAC: Missing 'fLaC' magic");
    }
    pos += 4;

    let mut sample_rate = 0u32;
    let mut channels = 0u8;
    let mut bps = 0u8;
    let mut total_samples = 0u64;
    let mut title = String::new();
    let mut artist = String::new();
    let mut album = String::new();

    while pos + 4 <= bytes.len() {
        let hdr = bytes[pos];
        let is_last = (hdr & 0x80) != 0;
        let btype = hdr & 0x7F;
        let blen = ((bytes[pos + 1] as usize) << 16)
            | ((bytes[pos + 2] as usize) << 8)
            | (bytes[pos + 3] as usize);
        pos += 4;
        if pos + blen > bytes.len() {
            return Err("FLAC: Truncated metadata block");
        }
        let body = &bytes[pos..pos + blen];
        if btype == 0 && blen >= 34 {
            // STREAMINFO: bytes 10..18 pack sample_rate(20) | ch-1(3) | bps-1(5) | total_samples(36)
            let w0 = ((body[10] as u64) << 24)
                | ((body[11] as u64) << 16)
                | ((body[12] as u64) << 8)
                | (body[13] as u64);
            let w1 = ((body[14] as u64) << 24)
                | ((body[15] as u64) << 16)
                | ((body[16] as u64) << 8)
                | (body[17] as u64);
            let packed = (w0 << 32) | w1;
            sample_rate = ((packed >> 44) & 0xF_FFFF) as u32;
            channels = (((packed >> 41) & 0x07) as u8) + 1;
            bps = (((packed >> 36) & 0x1F) as u8) + 1;
            total_samples = packed & 0xF_FFFF_FFFF;
        } else if btype == 4 {
            let (t, a, al) = parse_vorbis_comments(body);
            if !t.is_empty() {
                title = t;
            }
            if !a.is_empty() {
                artist = a;
            }
            if !al.is_empty() {
                album = al;
            }
        }
        pos += blen;
        if is_last {
            break;
        }
    }

    if sample_rate == 0 || channels == 0 {
        return Err("FLAC: Missing STREAMINFO metadata block");
    }

    Ok(FlacMeta {
        sample_rate,
        channels,
        bits_per_sample: bps,
        total_samples,
        frames_offset: pos,
        title,
        artist,
        album,
    })
}

pub fn probe_flac(bytes: &[u8]) -> Result<AudioInfo, &'static str> {
    let m = parse_flac_meta(bytes)?;
    let duration_ms = if m.sample_rate > 0 {
        (m.total_samples * 1000) / (m.sample_rate as u64)
    } else {
        0
    };
    let bitrate_kbps = if duration_ms > 0 {
        (((bytes.len() as u64) * 8) / duration_ms) as u32
    } else {
        0
    };
    let mut info = AudioInfo::empty(AudioFormat::Flac, "FLAC Lossless");
    info.sample_rate = m.sample_rate;
    info.channels = m.channels;
    info.bits_per_sample = m.bits_per_sample;
    info.bitrate_kbps = bitrate_kbps;
    info.duration_ms = duration_ms;
    info.playable = m.channels <= 2 && (8..=24).contains(&m.bits_per_sample);
    info.title = m.title;
    info.artist = m.artist;
    info.album = m.album;
    Ok(info)
}

fn decode_residuals(
    br: &mut BitReader<'_>,
    block_size: usize,
    predictor_order: usize,
    out: &mut [i32],
) -> Option<()> {
    let method = br.read_bits_u32(2)?;
    let param_bits = match method {
        0 => 4u32,
        1 => 5u32,
        _ => return None,
    };
    let escape_code = (1u32 << param_bits) - 1;
    let partition_order = br.read_bits_u32(4)?;
    let num_partitions = 1usize << partition_order;
    if block_size % num_partitions != 0 {
        return None;
    }
    let part_samples = block_size / num_partitions;
    let mut sample_idx = predictor_order;

    for p in 0..num_partitions {
        let count = if p == 0 {
            part_samples.checked_sub(predictor_order)?
        } else {
            part_samples
        };
        let rice_param = br.read_bits_u32(param_bits)?;
        if rice_param == escape_code {
            let raw_bits = br.read_bits_u32(5)?;
            for _ in 0..count {
                if sample_idx >= block_size {
                    return None;
                }
                out[sample_idx] = if raw_bits == 0 {
                    0
                } else {
                    br.read_bits_i32(raw_bits)?
                };
                sample_idx += 1;
            }
        } else {
            for _ in 0..count {
                if sample_idx >= block_size {
                    return None;
                }
                let q = br.read_unary()?;
                let r = if rice_param > 0 {
                    br.read_bits_u32(rice_param)?
                } else {
                    0
                };
                let folded = (q << rice_param) | r;
                // ZigZag unmap: even -> +folded/2, odd -> -(folded+1)/2
                let signed = if (folded & 1) == 0 {
                    (folded >> 1) as i32
                } else {
                    -((folded >> 1) as i32) - 1
                };
                out[sample_idx] = signed;
                sample_idx += 1;
            }
        }
    }
    Some(())
}

fn decode_subframe(br: &mut BitReader<'_>, block_size: usize, mut bps: u32, out: &mut [i32]) -> Option<()> {
    if br.read_bit()? != 0 {
        return None; // Padding bit must be 0
    }
    let stype = br.read_bits_u32(6)?;
    let mut wasted = 0u32;
    if br.read_bit()? == 1 {
        wasted = br.read_unary()? + 1;
        bps = bps.saturating_sub(wasted);
    }

    if stype == 0 {
        // CONSTANT
        let v = br.read_bits_i32(bps)?;
        for s in out.iter_mut().take(block_size) {
            *s = v;
        }
    } else if stype == 1 {
        // VERBATIM
        for s in out.iter_mut().take(block_size) {
            *s = br.read_bits_i32(bps)?;
        }
    } else if (8..=12).contains(&stype) {
        // FIXED Linear Prediction (order 0..4)
        let order = (stype - 8) as usize;
        if order > block_size {
            return None;
        }
        for i in 0..order {
            out[i] = br.read_bits_i32(bps)?;
        }
        decode_residuals(br, block_size, order, out)?;
        for i in order..block_size {
            let res = out[i] as i64;
            let pred: i64 = match order {
                0 => 0,
                1 => out[i - 1] as i64,
                2 => 2 * (out[i - 1] as i64) - (out[i - 2] as i64),
                3 => 3 * (out[i - 1] as i64) - 3 * (out[i - 2] as i64) + (out[i - 3] as i64),
                4 => {
                    4 * (out[i - 1] as i64)
                        - 6 * (out[i - 2] as i64)
                        + 4 * (out[i - 3] as i64)
                        - (out[i - 4] as i64)
                }
                _ => 0,
            };
            out[i] = (pred + res) as i32;
        }
    } else if stype >= 32 {
        // FIR Linear Predictive Coding (LPC, order 1..32)
        let order = (stype - 31) as usize;
        if order > block_size || order > 32 {
            return None;
        }
        for i in 0..order {
            out[i] = br.read_bits_i32(bps)?;
        }
        let qlp_prec = br.read_bits_u32(4)? + 1;
        if qlp_prec == 16 {
            return None;
        }
        let qlp_shift = br.read_bits_i32(5)?;
        let mut coeffs = [0i64; 32];
        for c in coeffs.iter_mut().take(order) {
            *c = br.read_bits_i32(qlp_prec)? as i64;
        }
        decode_residuals(br, block_size, order, out)?;
        for i in order..block_size {
            let mut acc = 0i64;
            for j in 0..order {
                acc += coeffs[j] * (out[i - 1 - j] as i64);
            }
            let pred = if qlp_shift >= 0 {
                acc >> (qlp_shift as u32)
            } else {
                acc << ((-qlp_shift) as u32)
            };
            out[i] = (pred + (out[i] as i64)) as i32;
        }
    } else {
        return None;
    }

    if wasted > 0 {
        for s in out.iter_mut().take(block_size) {
            *s <<= wasted;
        }
    }
    Some(())
}

#[inline]
fn scale_sample_to_i16(s: i32, bps: u32) -> i16 {
    if bps == 16 {
        s.clamp(-32768, 32767) as i16
    } else if bps < 16 {
        (s << (16 - bps)).clamp(-32768, 32767) as i16
    } else {
        (s >> (bps - 16)).clamp(-32768, 32767) as i16
    }
}

/// Decodes a FLAC audio stream into signed 16-bit interleaved PCM (up to `max_seconds`).
pub fn decode_flac(bytes: &[u8], max_seconds: u32) -> Result<DecodedPcm, &'static str> {
    let meta = parse_flac_meta(bytes)?;
    let info = probe_flac(bytes)?;
    if !info.playable {
        return Err("FLAC: Only mono/stereo 8..24-bit streams are playable");
    }
    let max_frames = (meta.sample_rate as usize).saturating_mul(max_seconds as usize);
    let ch_out = meta.channels as usize;
    let mut pcm_out: Vec<i16> = Vec::new();
    let mut ch_bufs: [Vec<i32>; 2] = [Vec::new(), Vec::new()];

    let mut br = BitReader::new(bytes, meta.frames_offset);

    while br.byte_pos + 6 < bytes.len() && (pcm_out.len() / ch_out) < max_frames {
        br.align_byte();
        let sync = match br.read_bits_u32(14) {
            Some(v) => v,
            None => break,
        };
        if sync != 0x3FFE {
            break;
        }
        let _rsvd = br.read_bit();
        let _blocking_strategy = br.read_bit();
        let bs_code = match br.read_bits_u32(4) {
            Some(v) => v,
            None => break,
        };
        let sr_code = match br.read_bits_u32(4) {
            Some(v) => v,
            None => break,
        };
        let ch_assign = match br.read_bits_u32(4) {
            Some(v) => v,
            None => break,
        };
        let ss_code = match br.read_bits_u32(3) {
            Some(v) => v,
            None => break,
        };
        let _rsvd2 = br.read_bit();
        if br.read_utf8_u64().is_none() {
            break;
        }

        let block_size: usize = match bs_code {
            1 => 192,
            2..=5 => 576 << (bs_code - 2),
            6 => match br.read_bits_u32(8) {
                Some(v) => (v as usize) + 1,
                None => break,
            },
            7 => match br.read_bits_u32(16) {
                Some(v) => (v as usize) + 1,
                None => break,
            },
            8..=15 => 256 << (bs_code - 8),
            _ => break,
        };
        if block_size == 0 || block_size > 65_536 {
            break;
        }

        // Skip optional custom sample rate bytes in frame header.
        match sr_code {
            12 => {
                let _ = br.read_bits_u32(8);
            }
            13 | 14 => {
                let _ = br.read_bits_u32(16);
            }
            _ => {}
        }
        let _crc8 = br.read_bits_u32(8);

        let frame_bps: u32 = match ss_code {
            0 => meta.bits_per_sample as u32,
            1 => 8,
            2 => 12,
            4 => 16,
            5 => 20,
            6 => 24,
            _ => meta.bits_per_sample as u32,
        };

        let frame_ch = if ch_assign <= 7 {
            (ch_assign + 1) as usize
        } else if ch_assign <= 10 {
            2usize
        } else {
            break;
        };
        if frame_ch > 2 {
            break;
        }

        for c in 0..frame_ch {
            if ch_bufs[c].len() < block_size {
                ch_bufs[c].resize(block_size, 0);
            }
            let extra_bit = match (ch_assign, c) {
                (8, 1) | (9, 0) | (10, 1) => 1u32, // Side channel requires +1 bit
                _ => 0u32,
            };
            if decode_subframe(&mut br, block_size, frame_bps + extra_bit, &mut ch_bufs[c]).is_none() {
                break;
            }
        }

        // Skip frame footer CRC-16 after byte alignment.
        br.align_byte();
        let _crc16 = br.read_bits_u32(16);

        // Stereo decorrelation & output packing.
        let take = block_size.min(max_frames.saturating_sub(pcm_out.len() / ch_out));
        if frame_ch == 1 {
            for i in 0..take {
                let s = scale_sample_to_i16(ch_bufs[0][i], frame_bps);
                pcm_out.push(s);
                if ch_out == 2 {
                    pcm_out.push(s);
                }
            }
        } else {
            for i in 0..take {
                let c0 = ch_bufs[0][i];
                let c1 = ch_bufs[1][i];
                let (l, r) = match ch_assign {
                    8 => (c0, c0 - c1),           // Left-Side
                    9 => (c0 + c1, c1),           // Right-Side
                    10 => {
                        // Mid-Side
                        let mid = (c0 << 1) | (c1 & 1);
                        ((mid + c1) >> 1, (mid - c1) >> 1)
                    }
                    _ => (c0, c1),                // Independent L/R
                };
                pcm_out.push(scale_sample_to_i16(l, frame_bps));
                if ch_out == 2 {
                    pcm_out.push(scale_sample_to_i16(r, frame_bps));
                }
            }
        }
    }

    if pcm_out.is_empty() {
        return Err("FLAC: No valid audio frames decoded");
    }

    Ok(DecodedPcm {
        info,
        sample_rate: meta.sample_rate,
        channels: ch_out as u8,
        samples: pcm_out,
    })
}
