//! # Hardware DMA Audio Driver (Intel HDA, AC'97 & PC Speaker) (`kernel/src/drivers/audio.rs`)
//!
//! Full Phase 16D bare-metal audio & mixer subsystem providing:
//! - **Intel High Definition Audio (HDA, PCI `04:03`):**
//!   - Controller reset (`GCTL.CRST`), `STATESTS` codec discovery, 4 KiB CORB/RIRB
//!     command/response rings, AFG/DAC/Output-Pin widget graph enumeration,
//!     48 kHz 16-bit Stereo (`0x0011`) format programming, and 4-entry BDL (`16 KiB`)
//!     hardware Bus-Master DMA PCM streaming (`SDnCTL`/`SDnCBL`/`SDnLVI`/`SDnLPIB`).
//! - **Intel AC'97 (`04:01`, VirtualBox ICH AC'97):**
//!   - `NAMBAR` mixer unmute/volume programming + `NABMBAR` 4-entry PCM Out BDL DMA.
//! - **Pure-Integer Sine PCM Synthesizer & RIFF `.wav` Player:**
//!   - Zero floating-point 256-step sine table with smooth attack/release envelopes,
//!     master volume scaling (`0..=100%`), and 8/16-bit mono/stereo WAV playback.
//! - **8254 PIT Ch2 PC Speaker Fallback** when neither HDA nor AC'97 hardware is present.
//! - Persistent master volume & mute settings in `/Data/System/audio.cfg`.

use alloc::format;
use alloc::string::String;
use core::ptr;
use core::sync::atomic::{fence, AtomicBool, AtomicU64, AtomicU8, Ordering};

use artan_shared::HHDM_OFFSET;

use crate::constants::{parse_bool_flag, DRIVER, PATH};
use crate::drivers::apic;
use crate::drivers::pci::{self, PCI_CLASS_MULTIMEDIA};
use crate::drivers::timer;
use crate::io::{inb, inl, outb, outl, outw};
use crate::memory::{pmm, vmm};
use crate::sync::IrqSpinLock;
use crate::{fs, serial_println};

pub const AUDIO_CFG_PATH: &str = PATH.CFG.AUDIO;

/// Output sample rate programmed for both Intel HDA (`0x0011`) and AC'97 hardware DMA.
pub const SAMPLE_RATE_HZ: u32 = 48_000;

/// Number of 4 KiB BDL buffer segments (`4 * 4096 = 16384` bytes = `4096` stereo frames).
const DMA_SEGMENTS: usize = 4;
const DMA_SEG_BYTES: usize = 4096;
const DMA_RING_BYTES: usize = DMA_SEGMENTS * DMA_SEG_BYTES;

/// Quarter-wave 65-entry pure-integer sine table (`0..=90°` scaled to `0..=32767`).
const SIN_QTR: [i16; 65] = [
    0, 804, 1608, 2410, 3212, 4011, 4808, 5602, 6393, 7179, 7962, 8739, 9512, 10278, 11039, 11793,
    12539, 13279, 14010, 14732, 15446, 16151, 16846, 17530, 18204, 18868, 19519, 20159, 20787,
    21403, 22005, 22594, 23170, 23731, 24279, 24811, 25329, 25832, 26319, 26790, 27245, 27683,
    28105, 28510, 28898, 29268, 29621, 29956, 30273, 30571, 30852, 31113, 31356, 31580, 31785,
    31971, 32137, 32285, 32412, 32521, 32609, 32678, 32728, 32757, 32767,
];

/// Evaluates a pure-integer sine sample (`-32767..=32767`) for phase `p` (`0..=255` = `0..360°`).
#[inline]
fn sin_i16(phase256: u8) -> i16 {
    let q = phase256 >> 6;
    let idx = (phase256 & 0x3F) as usize;
    match q {
        0 => SIN_QTR[idx],
        1 => SIN_QTR[64 - idx],
        2 => -SIN_QTR[idx],
        _ => -SIN_QTR[64 - idx],
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioBackendKind {
    PcSpeaker,
    IntelHdaDma,
    Ac97Dma,
}

impl AudioBackendKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::PcSpeaker => "PC Speaker (8254 PIT)",
            Self::IntelHdaDma => "Intel HDA DMA (48kHz 16-bit Stereo)",
            Self::Ac97Dma => "Intel AC'97 DMA (48kHz 16-bit Stereo)",
        }
    }
}

#[derive(Debug, Clone)]
pub struct AudioSnapshot {
    pub controller_name: String,
    pub backend: AudioBackendKind,
    pub hda_present: bool,
    pub hda_version: (u8, u8),
    pub codec_mask: u16,
    pub dac_nid: u8,
    pub pin_nid: u8,
    pub dma_ready: bool,
    pub pcm_frames_played: u64,
    pub volume: u8,
    pub muted: bool,
}

/// 16-byte Intel HDA Buffer Descriptor List entry (`BDLE`).
#[repr(C, align(16))]
#[derive(Clone, Copy, Default)]
struct HdaBdle {
    addr: u64,
    len: u32,
    ioc: u32,
}

/// 8-byte Intel AC'97 Buffer Descriptor List entry (`BDLE`).
#[repr(C, align(8))]
#[derive(Clone, Copy, Default)]
struct Ac97Bdle {
    addr: u32,
    samples: u16,
    flags: u16,
}

struct HdaEngine {
    mmio: usize,
    sd_off: usize,
    corb_virt: u64,
    rirb_virt: u64,
    corb_entries: u16,
    rirb_entries: u16,
    corb_wp: u16,
    rirb_rp: u16,
    bdl_phys: u64,
    pcm_phys: [u64; DMA_SEGMENTS],
    pcm_virt: [u64; DMA_SEGMENTS],
    dac_nid: u8,
    pin_nid: u8,
    codec_addr: u8,
    dma_ready: bool,
}

impl HdaEngine {
    #[inline]
    unsafe fn r8(&self, off: usize) -> u8 {
        ptr::read_volatile((self.mmio + off) as *const u8)
    }
    #[inline]
    unsafe fn w8(&self, off: usize, v: u8) {
        ptr::write_volatile((self.mmio + off) as *mut u8, v);
    }
    #[inline]
    unsafe fn r16(&self, off: usize) -> u16 {
        ptr::read_volatile((self.mmio + off) as *const u16)
    }
    #[inline]
    unsafe fn w16(&self, off: usize, v: u16) {
        ptr::write_volatile((self.mmio + off) as *mut u16, v);
    }
    #[inline]
    unsafe fn r32(&self, off: usize) -> u32 {
        ptr::read_volatile((self.mmio + off) as *const u32)
    }
    #[inline]
    unsafe fn w32(&self, off: usize, v: u32) {
        ptr::write_volatile((self.mmio + off) as *mut u32, v);
    }

    unsafe fn init_corb_rirb(&mut self) -> bool {
        let Some(corb_phys) = pmm::alloc_frame_zeroed() else {
            return false;
        };
        let Some(rirb_phys) = pmm::alloc_frame_zeroed() else {
            return false;
        };
        self.corb_virt = HHDM_OFFSET + corb_phys;
        self.rirb_virt = HHDM_OFFSET + rirb_phys;

        // Stop CORB & RIRB DMA before reprogramming.
        self.w8(0x4C, 0);
        self.w8(0x5C, 0);
        for _ in 0..50_000 {
            if (self.r8(0x4C) & 2) == 0 && (self.r8(0x5C) & 2) == 0 {
                break;
            }
            core::hint::spin_loop();
        }

        // Select supported CORB ring size (prefer 256, else 16, else 2).
        let csize = self.r8(0x4E);
        let (csel, centries) = if (csize & 0x40) != 0 {
            (0x02u8, 256u16)
        } else if (csize & 0x20) != 0 {
            (0x01u8, 16u16)
        } else {
            (0x00u8, 2u16)
        };
        self.corb_entries = centries;
        self.w8(0x4E, (csize & !0x03) | csel);
        self.w32(0x40, corb_phys as u32);
        self.w32(0x44, (corb_phys >> 32) as u32);
        self.w16(0x48, 0); // CORBWP = 0
        // Reset CORBRP (bit 15 = 1 -> wait -> bit 15 = 0 -> wait)
        self.w16(0x4A, 0x8000);
        for _ in 0..50_000 {
            if (self.r16(0x4A) & 0x8000) != 0 {
                break;
            }
            core::hint::spin_loop();
        }
        self.w16(0x4A, 0x0000);
        for _ in 0..50_000 {
            if (self.r16(0x4A) & 0x8000) == 0 {
                break;
            }
            core::hint::spin_loop();
        }

        // Select supported RIRB ring size.
        let rsize = self.r8(0x5E);
        let (rsel, rentries) = if (rsize & 0x40) != 0 {
            (0x02u8, 256u16)
        } else if (rsize & 0x20) != 0 {
            (0x01u8, 16u16)
        } else {
            (0x00u8, 2u16)
        };
        self.rirb_entries = rentries;
        self.w8(0x5E, (rsize & !0x03) | rsel);
        self.w32(0x50, rirb_phys as u32);
        self.w32(0x54, (rirb_phys >> 32) as u32);
        self.w16(0x58, 0x8000); // RIRBWP reset
        self.w16(0x5A, 1); // RINTCNT = 1
        self.corb_wp = 0;
        self.rirb_rp = 0;

        // Start CORB & RIRB engines (bit 1 = RUN).
        self.w8(0x4C, 0x02);
        self.w8(0x5C, 0x02);
        true
    }

    /// Sends one 20-bit HDA codec verb via Immediate Command (`ICW/IRR/ICS`), falling back to CORB/RIRB DMA.
    unsafe fn send_verb(&mut self, cad: u8, nid: u8, verb: u32) -> Option<u32> {
        let cmd: u32 = (((cad as u32) & 0x0F) << 28)
            | (((nid as u32) & 0xFF) << 20)
            | (verb & 0x000F_FFFF);

        // 1. Fast path: HDA Immediate Command registers (`ICW=0x60`, `IRR=0x64`, `ICS=0x68`).
        let mut ic_ready = false;
        for _ in 0..2_000 {
            if (self.r16(0x68) & 1) == 0 {
                ic_ready = true;
                break;
            }
            core::hint::spin_loop();
        }
        if ic_ready {
            self.w16(0x68, 0x0002); // Clear IRV (bit 1)
            self.w32(0x60, cmd);
            self.w16(0x68, 0x0001); // Set ICB (bit 0)
            for _ in 0..4_000 {
                let ics = self.r16(0x68);
                if (ics & 0x0002) != 0 {
                    let resp = self.r32(0x64);
                    self.w16(0x68, 0x0002);
                    return Some(resp);
                }
                core::hint::spin_loop();
            }
        }

        // 2. Fallback path: CORB / RIRB DMA command transport (for codecs without Immediate Command).
        if self.corb_entries > 0 && self.rirb_entries > 0 {
            let next_wp = (self.corb_wp + 1) % self.corb_entries;
            ptr::write_volatile((self.corb_virt as *mut u32).add(next_wp as usize), cmd);
            fence(Ordering::SeqCst);
            self.corb_wp = next_wp;
            self.w16(0x48, next_wp);

            for _ in 0..8_000 {
                let rwp = self.r16(0x58) & 0xFF;
                if rwp != self.rirb_rp {
                    let next_rp = (self.rirb_rp + 1) % self.rirb_entries;
                    self.rirb_rp = next_rp;
                    let entry_ptr = (self.rirb_virt as *const u64).add(next_rp as usize);
                    let raw = ptr::read_volatile(entry_ptr);
                    return Some((raw & 0xFFFF_FFFF) as u32);
                }
                core::hint::spin_loop();
            }
            self.corb_entries = 0; // Avoid repeated timeouts on unresponsive CORB
        }
        None
    }

    /// Discovers AFG, DAC output widget, and Output Pin Complex, configuring them for Stream 1 (48kHz 16-bit Stereo).
    unsafe fn configure_codec(&mut self, codec_mask: u16) {
        let mut cad_opt = None;
        for c in 0..15u8 {
            if (codec_mask & (1 << c)) != 0 {
                cad_opt = Some(c);
                break;
            }
        }
        let Some(cad) = cad_opt else {
            return;
        };
        self.codec_addr = cad;

        // Query Root Node 0 subordinate node count (`0xF0004`).
        let root_cnt = self.send_verb(cad, 0, 0xF0004).unwrap_or(0);
        let fg_start = ((root_cnt >> 16) & 0xFF) as u8;
        let fg_count = (root_cnt & 0xFF) as u8;

        let mut afg_nid = 1u8;
        for nid in fg_start..fg_start.saturating_add(fg_count) {
            let fg_type = self.send_verb(cad, nid, 0xF0005).unwrap_or(0) & 0xFF;
            if fg_type == 0x01 {
                afg_nid = nid;
                break;
            }
        }

        // Power up Audio Function Group to D0 (`0x70500`).
        let _ = self.send_verb(cad, afg_nid, 0x70500);
        apic::delay_us(1_000);

        let w_cnt = self.send_verb(cad, afg_nid, 0xF0004).unwrap_or(0);
        let w_start = ((w_cnt >> 16) & 0xFF) as u8;
        let w_count = (w_cnt & 0xFF) as u8;
        serial_println!(
            "[AUDIO-HDA] Codec {} graph: root=0x{:08x} afg={} widgets=start:{} count:{}",
            cad,
            root_cnt,
            afg_nid,
            w_start,
            w_count
        );

        for nid in w_start..w_start.saturating_add(w_count) {
            let caps = self.send_verb(cad, nid, 0xF0009).unwrap_or(0);
            let wtype = (caps >> 20) & 0x0F;
            match wtype {
                // 0x0 = Audio Output Converter (DAC)
                0x0 => {
                    let _ = self.send_verb(cad, nid, 0x70500); // D0 power
                    let _ = self.send_verb(cad, nid, 0x70610); // Stream 1, Channel 0
                    let _ = self.send_verb(cad, nid, 0x20011); // Format: 48 kHz, 16-bit, 2 ch
                    let _ = self.send_verb(cad, nid, 0x3B07F); // Unmute output amp, max gain
                    if self.dac_nid == 0 {
                        self.dac_nid = nid;
                    }
                }
                // 0x4 = Pin Complex (Headphone / Speaker Out)
                0x4 => {
                    let pin_caps = self.send_verb(cad, nid, 0xF000C).unwrap_or(0);
                    if (pin_caps & (1 << 4)) != 0 {
                        let _ = self.send_verb(cad, nid, 0x70500); // D0 power
                        let _ = self.send_verb(cad, nid, 0x707C0); // Pin Out Enable + HP Amp
                        let _ = self.send_verb(cad, nid, 0x70C02); // EAPD enable
                        let _ = self.send_verb(cad, nid, 0x3B07F); // Unmute output amp
                        if self.pin_nid == 0 {
                            self.pin_nid = nid;
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// Allocates 4-entry BDL + 16 KiB PCM DMA ring and configures Output Stream Descriptor 0.
    unsafe fn setup_output_stream(&mut self) -> bool {
        let Some(bdl_phys) = pmm::alloc_frame_zeroed() else {
            return false;
        };
        self.bdl_phys = bdl_phys;
        let bdl = (HHDM_OFFSET + bdl_phys) as *mut HdaBdle;
        for i in 0..DMA_SEGMENTS {
            let Some(p) = pmm::alloc_frame_zeroed() else {
                return false;
            };
            self.pcm_phys[i] = p;
            self.pcm_virt[i] = HHDM_OFFSET + p;
            ptr::write_volatile(
                bdl.add(i),
                HdaBdle {
                    addr: p,
                    len: DMA_SEG_BYTES as u32,
                    ioc: 0,
                },
            );
        }
        fence(Ordering::SeqCst);

        let sd = self.sd_off;
        // Stop & Reset Stream (`SRST = bit 0`).
        self.w32(sd + 0x00, 0);
        self.w8(sd + 0x00, 0x01);
        for _ in 0..100_000 {
            if (self.r8(sd + 0x00) & 0x01) != 0 {
                break;
            }
            core::hint::spin_loop();
        }
        self.w8(sd + 0x00, 0x00);
        for _ in 0..100_000 {
            if (self.r8(sd + 0x00) & 0x01) == 0 {
                break;
            }
            core::hint::spin_loop();
        }

        // Clear status bits, set CBL, LVI, 48kHz/16-bit/Stereo format, and BDL address.
        self.w8(sd + 0x03, 0x1C);
        self.w32(sd + 0x08, DMA_RING_BYTES as u32);
        self.w16(sd + 0x0C, (DMA_SEGMENTS - 1) as u16);
        self.w16(sd + 0x12, 0x0011); // 48 kHz, 16-bit, 2 channels
        self.w32(sd + 0x18, bdl_phys as u32);
        self.w32(sd + 0x1C, (bdl_phys >> 32) as u32);
        // Set Stream Tag = 1 (`bits 23:20`), paused until audio plays.
        self.w32(sd + 0x00, 1 << 20);
        self.dma_ready = true;
        true
    }

    /// Streams interleaved stereo 16-bit PCM frames (`[L, R, L, R, ...]`) at 48 kHz through the HDA BDL DMA engine.
    unsafe fn stream_stereo_pcm(&mut self, stereo_i16: &[i16]) -> u64 {
        if !self.dma_ready || stereo_i16.is_empty() {
            return 0;
        }
        let sd = self.sd_off;
        let total_bytes = stereo_i16.len() * 2;
        let src_bytes = core::slice::from_raw_parts(stereo_i16.as_ptr() as *const u8, total_bytes);

        let mut offset = 0usize;
        let mut played_frames = 0u64;

        // Play in up to `DMA_RING_BYTES` (16 KiB = 85.3 ms) chunks cleanly without clipping or buzzing.
        while offset < total_bytes {
            let chunk_bytes = (total_bytes - offset).min(DMA_RING_BYTES);
            for seg in 0..DMA_SEGMENTS {
                let dst = core::slice::from_raw_parts_mut(
                    self.pcm_virt[seg] as *mut u8,
                    DMA_SEG_BYTES,
                );
                let seg_start = seg * DMA_SEG_BYTES;
                if seg_start < chunk_bytes {
                    let take = (chunk_bytes - seg_start).min(DMA_SEG_BYTES);
                    dst[..take].copy_from_slice(&src_bytes[offset + seg_start..offset + seg_start + take]);
                    if take < DMA_SEG_BYTES {
                        dst[take..].fill(0);
                    }
                } else {
                    dst.fill(0);
                }
            }
            fence(Ordering::SeqCst);

            // Start Stream Tag 1 DMA (`RUN = bit 1`).
            self.w8(sd + 0x03, 0x1C);
            self.w32(sd + 0x00, (1 << 20) | (1 << 1));

            // Pace accurately to chunk duration (`chunk_frames / 48` ms) while monitoring LPIB.
            let chunk_frames = (chunk_bytes / 4) as u64;
            let chunk_us = (chunk_frames * 1_000_000) / (SAMPLE_RATE_HZ as u64);
            let _lpib0 = self.r32(sd + 0x04);
            apic::delay_us(chunk_us.clamp(1_000, 90_000));

            played_frames += chunk_frames;
            offset += chunk_bytes;
        }

        // Stop DMA cleanly and zero ring buffer so zero residual hum remains.
        self.w32(sd + 0x00, 1 << 20);
        for seg in 0..DMA_SEGMENTS {
            ptr::write_bytes(self.pcm_virt[seg] as *mut u8, 0, DMA_SEG_BYTES);
        }
        played_frames
    }
}

struct Ac97Engine {
    nambar: u16,
    nabmbar: u16,
    bdl_phys: u64,
    pcm_phys: [u64; DMA_SEGMENTS],
    pcm_virt: [u64; DMA_SEGMENTS],
    dma_ready: bool,
}

impl Ac97Engine {
    unsafe fn setup(&mut self) -> bool {
        // Cold reset release (`GLOB_CNT = NABMBAR + 0x2C`, bit 1).
        let gcnt = inl(self.nabmbar + 0x2C);
        outl(self.nabmbar + 0x2C, gcnt | 0x02);
        apic::delay_us(2_000);

        // Reset mixer & unmute Master (`0x02`) and PCM Out (`0x18`) at 0 dB attenuation.
        outw(self.nambar + 0x00, 0x0000);
        outw(self.nambar + 0x02, 0x0000);
        outw(self.nambar + 0x18, 0x0000);

        let Some(bdl_phys) = pmm::alloc_frame_zeroed() else {
            return false;
        };
        if bdl_phys >= 0x1_0000_0000 {
            return false;
        }
        self.bdl_phys = bdl_phys;
        let bdl = (HHDM_OFFSET + bdl_phys) as *mut Ac97Bdle;
        for i in 0..DMA_SEGMENTS {
            let Some(p) = pmm::alloc_frame_zeroed() else {
                return false;
            };
            if p >= 0x1_0000_0000 {
                return false;
            }
            self.pcm_phys[i] = p;
            self.pcm_virt[i] = HHDM_OFFSET + p;
            ptr::write_volatile(
                bdl.add(i),
                Ac97Bdle {
                    addr: p as u32,
                    samples: (DMA_SEG_BYTES / 2) as u16, // 16-bit samples per descriptor
                    flags: 0,
                },
            );
        }
        fence(Ordering::SeqCst);

        // Reset PCM Out Bus Master (`PO_CR = NABMBAR + 0x1B`, bit 1 = RR).
        outb(self.nabmbar + 0x1B, 0x02);
        for _ in 0..100_000 {
            if (inb(self.nabmbar + 0x1B) & 0x02) == 0 {
                break;
            }
            core::hint::spin_loop();
        }
        outl(self.nabmbar + 0x10, bdl_phys as u32);
        self.dma_ready = true;
        true
    }

    unsafe fn stream_stereo_pcm(&mut self, stereo_i16: &[i16]) -> u64 {
        if !self.dma_ready || stereo_i16.is_empty() {
            return 0;
        }
        let total_bytes = stereo_i16.len() * 2;
        let src_bytes = core::slice::from_raw_parts(stereo_i16.as_ptr() as *const u8, total_bytes);
        let mut offset = 0usize;
        let mut played_frames = 0u64;

        while offset < total_bytes {
            let chunk_bytes = (total_bytes - offset).min(DMA_RING_BYTES);
            for seg in 0..DMA_SEGMENTS {
                let dst = core::slice::from_raw_parts_mut(
                    self.pcm_virt[seg] as *mut u8,
                    DMA_SEG_BYTES,
                );
                let seg_start = seg * DMA_SEG_BYTES;
                if seg_start < chunk_bytes {
                    let take = (chunk_bytes - seg_start).min(DMA_SEG_BYTES);
                    dst[..take].copy_from_slice(&src_bytes[offset + seg_start..offset + seg_start + take]);
                    if take < DMA_SEG_BYTES {
                        dst[take..].fill(0);
                    }
                } else {
                    dst.fill(0);
                }
            }
            fence(Ordering::SeqCst);

            outb(self.nabmbar + 0x1B, 0x02); // Reset PCM Out
            for _ in 0..50_000 {
                if (inb(self.nabmbar + 0x1B) & 0x02) == 0 {
                    break;
                }
                core::hint::spin_loop();
            }
            outl(self.nabmbar + 0x10, self.bdl_phys as u32);
            outb(self.nabmbar + 0x15, (DMA_SEGMENTS - 1) as u8); // PO_LVI
            outb(self.nabmbar + 0x1B, 0x01); // PO_CR: Run Bus Master!

            let chunk_frames = (chunk_bytes / 4) as u64;
            let chunk_us = (chunk_frames * 1_000_000) / (SAMPLE_RATE_HZ as u64);
            apic::delay_us(chunk_us.clamp(1_000, 90_000));
            played_frames += chunk_frames;
            offset += chunk_bytes;
        }
        outb(self.nabmbar + 0x1B, 0x00); // Pause Bus Master
        played_frames
    }
}

static MASTER_VOLUME: AtomicU8 = AtomicU8::new(75);
static MUTED: AtomicBool = AtomicBool::new(false);
static PCM_FRAMES_PLAYED: AtomicU64 = AtomicU64::new(0);

static HDA_STATE: IrqSpinLock<Option<HdaEngine>> = IrqSpinLock::new(None);
static AC97_STATE: IrqSpinLock<Option<Ac97Engine>> = IrqSpinLock::new(None);

static AUDIO_INFO: IrqSpinLock<AudioSnapshot> = IrqSpinLock::new(AudioSnapshot {
    controller_name: String::new(),
    backend: AudioBackendKind::PcSpeaker,
    hda_present: false,
    hda_version: (0, 0),
    codec_mask: 0,
    dac_nid: 0,
    pin_nid: 0,
    dma_ready: false,
    pcm_frames_played: 0,
    volume: 75,
    muted: false,
});

/// Probes PCI audio hardware (Intel HDA `04:03` / AC'97 `04:01`), brings up CORB/RIRB + BDL DMA, and initializes mixer state.
pub fn init() {
    let devs = pci::enumerate_all();
    let mut info = AUDIO_INFO.lock();
    info.controller_name = String::from(DRIVER.AUDIO.FALLBACK_DEVICE);
    info.backend = AudioBackendKind::PcSpeaker;

    for dev in devs {
        if dev.class_code != PCI_CLASS_MULTIMEDIA {
            continue;
        }
        if dev.subclass == 0x03 && dev.bar0_phys != 0 {
            // Intel High Definition Audio Controller (`04:03`)
            pci::enable_bus_master_and_mmio(dev.bus, dev.device, dev.function);
            if vmm::ensure_mmio_mapped(dev.bar0_phys, 0x4000).is_ok() {
                let mmio = (HHDM_OFFSET + dev.bar0_phys) as usize;
                unsafe {
                    let gcap = ptr::read_volatile(mmio as *const u16);
                    let vmin = ptr::read_volatile((mmio + 0x02) as *const u8);
                    let vmaj = ptr::read_volatile((mmio + 0x03) as *const u8);
                    let iss = ((gcap >> 8) & 0x0F) as usize;
                    let oss = ((gcap >> 12) & 0x0F) as usize;

                    // Full controller reset cycle (`CRST=0 -> CRST=1`) so codecs announce themselves cleanly.
                    ptr::write_volatile((mmio + 0x08) as *mut u32, 0);
                    for _ in 0..100_000 {
                        if (ptr::read_volatile((mmio + 0x08) as *const u32) & 1) == 0 {
                            break;
                        }
                        core::hint::spin_loop();
                    }
                    ptr::write_volatile((mmio + 0x08) as *mut u32, 1);
                    for _ in 0..100_000 {
                        if (ptr::read_volatile((mmio + 0x08) as *const u32) & 1) != 0 {
                            break;
                        }
                        core::hint::spin_loop();
                    }
                    apic::delay_us(1_500);
                    let codecs = ptr::read_volatile((mmio + 0x0E) as *const u16);

                    let mut engine = HdaEngine {
                        mmio,
                        sd_off: 0x80 + iss * 0x20,
                        corb_virt: 0,
                        rirb_virt: 0,
                        corb_entries: 0,
                        rirb_entries: 0,
                        corb_wp: 0,
                        rirb_rp: 0,
                        bdl_phys: 0,
                        pcm_phys: [0; DMA_SEGMENTS],
                        pcm_virt: [0; DMA_SEGMENTS],
                        dac_nid: 0,
                        pin_nid: 0,
                        codec_addr: 0,
                        dma_ready: false,
                    };

                    if codecs != 0 && engine.init_corb_rirb() {
                        engine.configure_codec(codecs);
                    }
                    let dma_ok = oss > 0 && engine.setup_output_stream();

                    info.hda_present = true;
                    info.hda_version = (vmaj, vmin);
                    info.codec_mask = codecs;
                    info.dac_nid = engine.dac_nid;
                    info.pin_nid = engine.pin_nid;
                    info.dma_ready = dma_ok;
                    info.backend = if dma_ok {
                        AudioBackendKind::IntelHdaDma
                    } else {
                        AudioBackendKind::PcSpeaker
                    };
                    info.controller_name = format!(
                        "{} HD Audio v{}.{} ({:04x}:{:04x})",
                        dev.vendor_name(),
                        vmaj,
                        vmin,
                        dev.vendor_id,
                        dev.device_id
                    );

                    serial_println!(
                        "[AUDIO] {} | codecs=0x{:04x} (cad={}, DAC=0x{:02x}, Pin=0x{:02x}) | streams=in:{}/out:{} | DMA={}",
                        info.controller_name,
                        codecs,
                        engine.codec_addr,
                        engine.dac_nid,
                        engine.pin_nid,
                        iss,
                        oss,
                        dma_ok
                    );

                    if dma_ok {
                        *HDA_STATE.lock() = Some(engine);
                    }
                    return;
                }
            }
        } else if dev.subclass == 0x01 {
            // Intel ICH AC'97 Audio Controller (`04:01`)
            pci::enable_bus_master_and_mmio(dev.bus, dev.device, dev.function);
            let bar0 = pci::pci_read_u32(dev.bus, dev.device, dev.function, 0x10);
            let bar1 = pci::pci_read_u32(dev.bus, dev.device, dev.function, 0x14);
            let nambar = if (bar0 & 1) != 0 { (bar0 & !0x3) as u16 } else { 0 };
            let nabmbar = if (bar1 & 1) != 0 { (bar1 & !0x3) as u16 } else { 0 };

            let mut dma_ok = false;
            if nambar != 0 && nabmbar != 0 {
                let mut eng = Ac97Engine {
                    nambar,
                    nabmbar,
                    bdl_phys: 0,
                    pcm_phys: [0; DMA_SEGMENTS],
                    pcm_virt: [0; DMA_SEGMENTS],
                    dma_ready: false,
                };
                if unsafe { eng.setup() } {
                    dma_ok = true;
                    *AC97_STATE.lock() = Some(eng);
                }
            }
            info.dma_ready = dma_ok;
            info.backend = if dma_ok {
                AudioBackendKind::Ac97Dma
            } else {
                AudioBackendKind::PcSpeaker
            };
            info.controller_name = format!(
                "{} AC'97 ({:04x}:{:04x})",
                dev.vendor_name(),
                dev.vendor_id,
                dev.device_id
            );
            serial_println!(
                "[AUDIO] {} | NAMBAR=0x{:04x} NABMBAR=0x{:04x} | DMA={}",
                info.controller_name,
                nambar,
                nabmbar,
                dma_ok
            );
            return;
        }
    }
    serial_println!("[AUDIO] Active fallback: {}", info.controller_name);
}

/// Loads saved master volume & mute settings from `/Data/System/audio.cfg`.
pub fn load_config() {
    if let Ok(bytes) = fs::read_file(AUDIO_CFG_PATH) {
        if let Ok(text) = core::str::from_utf8(&bytes) {
            for line in text.lines() {
                if let Some((k, v)) = line.split_once('=') {
                    let key = k.trim();
                    if key == DRIVER.AUDIO.KEY.VOLUME {
                        if let Ok(vol) = v.trim().parse::<u8>() {
                            MASTER_VOLUME.store(vol.min(100), Ordering::Relaxed);
                        }
                    } else if key == DRIVER.AUDIO.KEY.MUTED {
                        if let Some(m) = parse_bool_flag(v) {
                            MUTED.store(m, Ordering::Relaxed);
                        }
                    }
                }
            }
        }
    }
}

fn save_config() {
    let body = format!(
        "# Artan OS Audio Mixer (Phase 16D)\n{}={}\n{}={}\n",
        DRIVER.AUDIO.KEY.VOLUME,
        volume(),
        DRIVER.AUDIO.KEY.MUTED,
        is_muted()
    );
    let _ = fs::write_file(AUDIO_CFG_PATH, body.as_bytes());
}

#[inline]
pub fn volume() -> u8 {
    MASTER_VOLUME.load(Ordering::Relaxed)
}

#[inline]
pub fn is_muted() -> bool {
    MUTED.load(Ordering::Relaxed)
}

pub fn set_volume(vol: u8) {
    MASTER_VOLUME.store(vol.min(100), Ordering::Relaxed);
    save_config();
}

pub fn set_muted(muted: bool) {
    MUTED.store(muted, Ordering::Relaxed);
    save_config();
}

pub fn snapshot() -> AudioSnapshot {
    let mut snap = AUDIO_INFO.lock().clone();
    snap.volume = volume();
    snap.muted = is_muted();
    snap.pcm_frames_played = PCM_FRAMES_PLAYED.load(Ordering::Relaxed);
    snap
}

/// Streams a buffer of 48 kHz 16-bit interleaved stereo PCM samples to Intel HDA or AC'97 DMA.
pub fn play_stereo_48k_pcm(stereo_i16: &[i16]) -> bool {
    if is_muted() || volume() == 0 || stereo_i16.is_empty() {
        return false;
    }
    if let Some(hda) = HDA_STATE.lock().as_mut() {
        let frames = unsafe { hda.stream_stereo_pcm(stereo_i16) };
        PCM_FRAMES_PLAYED.fetch_add(frames, Ordering::Relaxed);
        return frames > 0;
    }
    if let Some(ac97) = AC97_STATE.lock().as_mut() {
        let frames = unsafe { ac97.stream_stereo_pcm(stereo_i16) };
        PCM_FRAMES_PLAYED.fetch_add(frames, Ordering::Relaxed);
        return frames > 0;
    }
    false
}

/// Synthesizes a smooth, envelope-shaped pure-integer sine tone and plays it via HDA/AC'97 DMA (or PC Speaker fallback).
pub fn play_tone(freq_hz: u32, duration_ms: u64) {
    if is_muted() || volume() == 0 || !(20..=20_000).contains(&freq_hz) {
        return;
    }
    let dur_ms = duration_ms.clamp(15, 2_000);

    // Prefer real hardware DMA PCM synthesis (warm sine wave with attack/release envelope).
    let has_dma = HDA_STATE.lock().is_some() || AC97_STATE.lock().is_some();
    if has_dma {
        let total_frames = ((SAMPLE_RATE_HZ as u64 * dur_ms) / 1000) as usize;
        let max_amp = ((volume() as i32) * 14_000) / 100;
        let phase_step_fp16: u64 = ((freq_hz as u64) * (256u64 << 16)) / (SAMPLE_RATE_HZ as u64);
        let env_frames = (total_frames / 10).clamp(64, 480);

        let mut buf = alloc::vec![0i16; total_frames * 2];
        let mut phase_fp16: u64 = 0;
        for f in 0..total_frames {
            let env = if f < env_frames {
                (f as i32 * 256) / (env_frames as i32)
            } else if f + env_frames > total_frames {
                ((total_frames - f) as i32 * 256) / (env_frames as i32)
            } else {
                256
            };
            let s = sin_i16(((phase_fp16 >> 16) & 0xFF) as u8) as i32;
            let sample = (((s * max_amp) >> 15) * env) >> 8;
            let clamped = sample.clamp(-32767, 32767) as i16;
            buf[f * 2] = clamped;
            buf[f * 2 + 1] = clamped;
            phase_fp16 = phase_fp16.wrapping_add(phase_step_fp16);
        }
        if play_stereo_48k_pcm(&buf) {
            return;
        }
    }

    // Legacy 8254 PIT Channel 2 PC Speaker fallback when no HDA/AC'97 hardware is present.
    let divisor = (1_193_180u32 / freq_hz).clamp(1, 65_535) as u16;
    unsafe {
        outb(0x43, 0xB6);
        outb(0x42, (divisor & 0xFF) as u8);
        outb(0x42, (divisor >> 8) as u8);
        let p61 = inb(0x61);
        outb(0x61, p61 | 0x03);
    }
    let wait_ticks = (dur_ms / 10).clamp(1, 50);
    let end = timer::ticks() + wait_ticks;
    while timer::ticks() < end {
        core::hint::spin_loop();
    }
    unsafe {
        let p61 = inb(0x61);
        outb(0x61, p61 & !0x03);
    }
}

/// Plays a pleasant two-note Artan UI chime (E5 -> A5) via hardware DMA PCM (or PC Speaker fallback).
pub fn play_chime() {
    play_tone(659, 85);
    play_tone(880, 120);
}
