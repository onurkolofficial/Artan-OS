//! # Artan OS Intel HDA & AC'97 Hardware DMA Audio System Driver (`/System/Drivers/audio_hda.artdrv`)
//!
//! Crash-isolated Ring 3 official `.artdrv` audio driver implementing:
//! - **Intel High Definition Audio (HDA, PCI `04:03`):** `GCTL.CRST`, `STATESTS` codec
//!   discovery, Immediate Command + CORB/RIRB DMA verb transport, AFG/DAC/ADC/Pin widget
//!   configuration (`48 kHz 16-bit Stereo`, Output Stream Tag 1 & Input Stream Tag 2),
//!   **Headphone & Microphone Pin Sense Jack Detection (`0xF1C00` / `0xF0900`)**, live output
//!   pin routing (Speakers vs Headphones), 4-entry BDL (`16 KiB`) Bus-Master DMA playback,
//!   and 2-entry BDL (`8 KiB`) Intel HDA Input Stream 0 Microphone DMA capture.
//! - **Intel ICH AC'97 (PCI `04:01`):** `NAMBAR`/`NABMBAR` mixer unmute & 4-entry BDL DMA.
//! - **Asynchronous Kernel Mixer Bridge:** drains mixed PCM chunks from `kernel/src/drivers/audio.rs`
//!   via `poll_audio_work_ex` / `complete_audio_pcm_work` and pushes captured mic PCM via
//!   `push_audio_mic_pcm` without ever blocking UI/syscalls.

#![no_std]
#![no_main]

extern crate alloc;

use alloc::format;
use alloc::vec;
use alloc::vec::Vec;
use core::ptr;
use core::sync::atomic::{fence, Ordering};

use libartan_drv::{
    drv_class, ArtanDriver, DmaBuffer, DriverContext, DrvPciDevice, MmioRegion, PollAction,
};

const SAMPLE_RATE_HZ: u64 = 48_000;
const DMA_SEGMENTS: usize = 4;
const DMA_SEG_BYTES: usize = 4096;
const DMA_RING_BYTES: usize = DMA_SEGMENTS * DMA_SEG_BYTES;

const IN_SEGMENTS: usize = 2;
const IN_RING_BYTES: usize = IN_SEGMENTS * DMA_SEG_BYTES;

#[repr(C, align(16))]
#[derive(Clone, Copy, Default)]
struct HdaBdle {
    addr: u64,
    len: u32,
    ioc: u32,
}

#[repr(C, align(8))]
#[derive(Clone, Copy, Default)]
struct Ac97Bdle {
    addr: u32,
    samples: u16,
    flags: u16,
}

struct HdaEngine {
    mmio: MmioRegion,
    sd_out_off: usize,
    sd_in_off: usize,
    iss: usize,
    corb: Option<DmaBuffer>,
    rirb: Option<DmaBuffer>,
    corb_entries: u16,
    rirb_entries: u16,
    corb_wp: u16,
    rirb_rp: u16,
    bdl: DmaBuffer,
    pcm: DmaBuffer,
    in_bdl: Option<DmaBuffer>,
    in_pcm: Option<DmaBuffer>,
    in_running: bool,
    in_last_lpib: usize,
    cad: u8,
    dac_nid: u8,
    adc_nid: u8,
    pin_nid: u8,
    spk_pin_nid: u8,
    hp_pin_nid: u8,
    mic_pin_nid: u8,
    hp_pd_cap: bool,
    hp_plugged: bool,
    spk_present: bool,
    mic_present: bool,
    mic_dma_ready: bool,
    last_out_mode: u8,
    active_is_hp: bool,
    vmaj: u8,
    vmin: u8,
    codec_mask: u16,
}

impl HdaEngine {
    #[inline]
    fn r8(&self, off: usize) -> u8 {
        self.mmio.read_u8(off).unwrap_or(0)
    }
    #[inline]
    fn w8(&self, off: usize, v: u8) {
        let _ = self.mmio.write_u8(off, v);
    }
    #[inline]
    fn r16(&self, off: usize) -> u16 {
        self.mmio.read_u16(off).unwrap_or(0)
    }
    #[inline]
    fn w16(&self, off: usize, v: u16) {
        let _ = self.mmio.write_u16(off, v);
    }
    #[inline]
    fn r32(&self, off: usize) -> u32 {
        self.mmio.read_u32(off).unwrap_or(0)
    }
    #[inline]
    fn w32(&self, off: usize, v: u32) {
        let _ = self.mmio.write_u32(off, v);
    }

    fn init_corb_rirb(&mut self, ctx: &DriverContext) -> bool {
        let Ok(corb) = ctx.alloc_dma(4096) else {
            return false;
        };
        let Ok(rirb) = ctx.alloc_dma(4096) else {
            return false;
        };
        let corb_phys = corb.phys_addr();
        let rirb_phys = rirb.phys_addr();
        self.corb = Some(corb);
        self.rirb = Some(rirb);

        self.w8(0x4C, 0);
        self.w8(0x5C, 0);
        for _ in 0..50_000 {
            if (self.r8(0x4C) & 2) == 0 && (self.r8(0x5C) & 2) == 0 {
                break;
            }
            core::hint::spin_loop();
        }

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
        self.w16(0x48, 0);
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
        self.w16(0x58, 0x8000);
        self.w16(0x5A, 1);
        self.corb_wp = 0;
        self.rirb_rp = 0;

        self.w8(0x4C, 0x02);
        self.w8(0x5C, 0x02);
        true
    }

    fn send_verb(&mut self, cad: u8, nid: u8, verb: u32) -> Option<u32> {
        let cmd: u32 = (((cad as u32) & 0x0F) << 28)
            | (((nid as u32) & 0xFF) << 20)
            | (verb & 0x000F_FFFF);

        let mut ic_ready = false;
        for _ in 0..2_000 {
            if (self.r16(0x68) & 1) == 0 {
                ic_ready = true;
                break;
            }
            core::hint::spin_loop();
        }
        if ic_ready {
            self.w16(0x68, 0x0002);
            self.w32(0x60, cmd);
            self.w16(0x68, 0x0001);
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

        if self.corb_entries > 0 && self.rirb_entries > 0 {
            if let (Some(corb), Some(rirb)) = (self.corb.as_ref(), self.rirb.as_ref()) {
                let next_wp = (self.corb_wp + 1) % self.corb_entries;
                unsafe {
                    ptr::write_volatile((corb.virt_addr() as *mut u32).add(next_wp as usize), cmd);
                }
                fence(Ordering::SeqCst);
                self.corb_wp = next_wp;
                self.w16(0x48, next_wp);

                for _ in 0..8_000 {
                    let rwp = self.r16(0x58) & 0xFF;
                    if rwp != self.rirb_rp {
                        let next_rp = (self.rirb_rp + 1) % self.rirb_entries;
                        self.rirb_rp = next_rp;
                        let raw = unsafe {
                            ptr::read_volatile((rirb.virt_addr() as *const u64).add(next_rp as usize))
                        };
                        return Some((raw & 0xFFFF_FFFF) as u32);
                    }
                    core::hint::spin_loop();
                }
                self.corb_entries = 0;
            }
        }
        None
    }

    fn query_pin_sense(&mut self, pin_nid: u8) -> bool {
        if pin_nid == 0 {
            return false;
        }
        let cad = self.cad;
        if let Some(resp) = self.send_verb(cad, pin_nid, 0xF0900) {
            (resp & (1u32 << 31)) != 0
        } else {
            false
        }
    }

    fn configure_codec(&mut self, ctx: &DriverContext) {
        let mut cad_opt = None;
        for c in 0..15u8 {
            if (self.codec_mask & (1 << c)) != 0 {
                cad_opt = Some(c);
                break;
            }
        }
        let Some(cad) = cad_opt else {
            return;
        };
        self.cad = cad;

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

        let _ = self.send_verb(cad, afg_nid, 0x70500);
        ctx.sleep_ms(10);

        let w_cnt = self.send_verb(cad, afg_nid, 0xF0004).unwrap_or(0);
        let w_start = ((w_cnt >> 16) & 0xFF) as u8;
        let w_count = (w_cnt & 0xFF) as u8;

        for nid in w_start..w_start.saturating_add(w_count) {
            let caps = self.send_verb(cad, nid, 0xF0009).unwrap_or(0);
            let wtype = (caps >> 20) & 0x0F;
            match wtype {
                // Audio Output Converter (DAC)
                0x0 => {
                    let _ = self.send_verb(cad, nid, 0x70500); // Power D0
                    let _ = self.send_verb(cad, nid, 0x70610); // Stream Tag 1, Ch 0
                    let _ = self.send_verb(cad, nid, 0x20011); // 48kHz 16-bit Stereo
                    let _ = self.send_verb(cad, nid, 0x3B07F); // Unmute Out Amp
                    if self.dac_nid == 0 {
                        self.dac_nid = nid;
                    }
                }
                // Audio Input Converter (ADC)
                0x1 => {
                    let _ = self.send_verb(cad, nid, 0x70500); // Power D0
                    let _ = self.send_verb(cad, nid, 0x70620); // Stream Tag 2, Ch 0
                    let _ = self.send_verb(cad, nid, 0x20011); // 48kHz 16-bit Stereo
                    let _ = self.send_verb(cad, nid, 0x3701F); // Unmute In Amp
                    if self.adc_nid == 0 {
                        self.adc_nid = nid;
                    }
                }
                // Pin Complex (Speaker / Headphones / Microphone)
                0x4 => {
                    let pin_caps = self.send_verb(cad, nid, 0xF000C).unwrap_or(0);
                    let cfg_def = self.send_verb(cad, nid, 0xF1C00).unwrap_or(0);
                    let conn = (cfg_def >> 30) & 0x03; // 1 = No physical connection
                    let def_dev = (cfg_def >> 20) & 0x0F;
                    let pd_cap = (pin_caps & (1 << 2)) != 0;
                    let hp_cap = (pin_caps & (1 << 3)) != 0;
                    let out_cap = (pin_caps & (1 << 4)) != 0;
                    let in_cap = (pin_caps & (1 << 5)) != 0;

                    if out_cap && conn != 1 {
                        let _ = self.send_verb(cad, nid, 0x70500); // Power D0
                        let _ = self.send_verb(cad, nid, 0x70C02); // EAPD enable
                        let _ = self.send_verb(cad, nid, 0x3B07F); // Unmute Out Amp
                        if def_dev == 0x2 || (hp_cap && self.hp_pin_nid == 0 && def_dev != 0x1) {
                            let _ = self.send_verb(cad, nid, 0x707C0); // Out + HP Amp Enable
                            self.hp_pin_nid = nid;
                            self.hp_pd_cap = pd_cap;
                        } else if def_dev == 0x0 || def_dev == 0x1 || self.spk_pin_nid == 0 {
                            let _ = self.send_verb(cad, nid, 0x70740); // Out Enable
                            self.spk_pin_nid = nid;
                            self.spk_present = true;
                        }
                        if self.pin_nid == 0 {
                            self.pin_nid = nid;
                        }
                    }

                    if in_cap && conn != 1 && (def_dev == 0xA || def_dev == 0x8 || self.mic_pin_nid == 0)
                    {
                        let _ = self.send_verb(cad, nid, 0x70500); // Power D0
                        let _ = self.send_verb(cad, nid, 0x70724); // Input Enable + VRef 80%
                        let _ = self.send_verb(cad, nid, 0x3701F); // Unmute In Amp
                        self.mic_pin_nid = nid;
                        self.mic_present = true;
                    }
                }
                _ => {}
            }
        }

        if self.spk_pin_nid == 0 && self.pin_nid != 0 {
            self.spk_pin_nid = self.pin_nid;
            self.spk_present = true;
        }
        if self.hp_pin_nid != 0 && self.hp_pd_cap {
            self.hp_plugged = self.query_pin_sense(self.hp_pin_nid);
        }
        self.apply_output_routing(0);
    }

    fn apply_output_routing(&mut self, mode: u8) {
        self.last_out_mode = mode;
        let use_hp = match mode {
            1 => false,
            2 => true,
            _ => self.hp_plugged,
        };
        self.active_is_hp = use_hp;

        let cad = self.cad;
        if self.hp_pin_nid != 0 && self.spk_pin_nid != 0 && self.hp_pin_nid != self.spk_pin_nid {
            if use_hp {
                let _ = self.send_verb(cad, self.hp_pin_nid, 0x707C0);
                let _ = self.send_verb(cad, self.spk_pin_nid, 0x70700);
            } else {
                let _ = self.send_verb(cad, self.spk_pin_nid, 0x70740);
                let _ = self.send_verb(cad, self.hp_pin_nid, 0x70700);
            }
        }
    }

    fn setup_output_stream(&mut self) {
        let bdl_ptr = self.bdl.virt_addr() as *mut HdaBdle;
        let pcm_base = self.pcm.phys_addr();
        for i in 0..DMA_SEGMENTS {
            unsafe {
                ptr::write_volatile(
                    bdl_ptr.add(i),
                    HdaBdle {
                        addr: pcm_base + (i * DMA_SEG_BYTES) as u64,
                        len: DMA_SEG_BYTES as u32,
                        ioc: 0,
                    },
                );
            }
        }
        fence(Ordering::SeqCst);

        let sd = self.sd_out_off;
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

        let bdl_phys = self.bdl.phys_addr();
        self.w8(sd + 0x03, 0x1C);
        self.w32(sd + 0x08, DMA_RING_BYTES as u32);
        self.w16(sd + 0x0C, (DMA_SEGMENTS - 1) as u16);
        self.w16(sd + 0x12, 0x0011); // 48 kHz, 16-bit, 2 ch
        self.w32(sd + 0x18, bdl_phys as u32);
        self.w32(sd + 0x1C, (bdl_phys >> 32) as u32);
        self.w32(sd + 0x00, 1 << 20);
    }

    fn setup_input_stream(&mut self, ctx: &DriverContext) {
        if self.iss == 0 || self.adc_nid == 0 {
            return;
        }
        let Ok(in_bdl) = ctx.alloc_dma(4096) else {
            return;
        };
        let Ok(in_pcm) = ctx.alloc_dma(IN_RING_BYTES) else {
            return;
        };
        let bdl_ptr = in_bdl.virt_addr() as *mut HdaBdle;
        let pcm_base = in_pcm.phys_addr();
        for i in 0..IN_SEGMENTS {
            unsafe {
                ptr::write_volatile(
                    bdl_ptr.add(i),
                    HdaBdle {
                        addr: pcm_base + (i * DMA_SEG_BYTES) as u64,
                        len: DMA_SEG_BYTES as u32,
                        ioc: 0,
                    },
                );
            }
        }
        fence(Ordering::SeqCst);

        let sd = self.sd_in_off;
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

        let bdl_phys = in_bdl.phys_addr();
        self.w8(sd + 0x03, 0x1C);
        self.w32(sd + 0x08, IN_RING_BYTES as u32);
        self.w16(sd + 0x0C, (IN_SEGMENTS - 1) as u16);
        self.w16(sd + 0x12, 0x0011); // 48 kHz, 16-bit, 2 ch
        self.w32(sd + 0x18, bdl_phys as u32);
        self.w32(sd + 0x1C, (bdl_phys >> 32) as u32);
        self.w32(sd + 0x00, 2 << 20); // Stream Tag 2 (stopped)

        self.in_bdl = Some(in_bdl);
        self.in_pcm = Some(in_pcm);
        self.mic_dma_ready = true;
        self.in_running = false;
        self.in_last_lpib = 0;
    }

    fn set_mic_running(&mut self, want_run: bool) {
        if !self.mic_dma_ready {
            return;
        }
        if want_run && !self.in_running {
            if let Some(buf) = self.in_pcm.as_mut() {
                buf.as_mut_slice().fill(0);
            }
            let sd = self.sd_in_off;
            self.w8(sd + 0x03, 0x1C);
            self.w32(sd + 0x00, (2 << 20) | (1 << 1));
            self.in_last_lpib = (self.r32(sd + 0x04) as usize) % IN_RING_BYTES;
            self.in_running = true;
        } else if !want_run && self.in_running {
            self.w32(self.sd_in_off + 0x00, 2 << 20);
            self.in_running = false;
        }
    }

    /// Reads newly DMA-captured 48kHz stereo samples, downsamples 3:1 -> 16kHz mono PCM16, and computes peak (0..=100).
    fn drain_mic_capture(&mut self, out_mono_le: &mut Vec<u8>) -> u8 {
        out_mono_le.clear();
        if !self.in_running {
            return 0;
        }
        let Some(in_pcm) = self.in_pcm.as_ref() else {
            return 0;
        };
        let lpib = (self.r32(self.sd_in_off + 0x04) as usize) % IN_RING_BYTES;
        let avail = if lpib >= self.in_last_lpib {
            lpib - self.in_last_lpib
        } else {
            (IN_RING_BYTES - self.in_last_lpib) + lpib
        };
        // Need at least 12 bytes (3 stereo 16-bit frames = 1 output 16kHz mono sample)
        let take_bytes = (avail / 12) * 12;
        if take_bytes == 0 {
            return 0;
        }
        let ring = in_pcm.as_slice();
        let mut pos = self.in_last_lpib;
        let mut peak: i32 = 0;
        let out_samples = (take_bytes / 12).min(2048);
        for _ in 0..out_samples {
            let mut sum: i32 = 0;
            for _ in 0..3 {
                let l = i16::from_le_bytes([ring[pos], ring[(pos + 1) % IN_RING_BYTES]]) as i32;
                let r = i16::from_le_bytes([
                    ring[(pos + 2) % IN_RING_BYTES],
                    ring[(pos + 3) % IN_RING_BYTES],
                ]) as i32;
                sum += (l + r) >> 1;
                pos = (pos + 4) % IN_RING_BYTES;
            }
            let s = (sum / 3).clamp(-32767, 32767) as i16;
            let a = (s as i32).abs();
            if a > peak {
                peak = a;
            }
            out_mono_le.extend_from_slice(&s.to_le_bytes());
        }
        self.in_last_lpib = pos;
        ((peak * 100) / 32767).clamp(0, 100) as u8
    }

    fn poll_jack_sense(&mut self) -> bool {
        if self.hp_pin_nid != 0 && self.hp_pd_cap {
            let plugged = self.query_pin_sense(self.hp_pin_nid);
            if plugged != self.hp_plugged {
                self.hp_plugged = plugged;
                let mode = self.last_out_mode;
                self.apply_output_routing(mode);
                return true;
            }
        }
        false
    }

    fn play_chunk(&mut self, ctx: &DriverContext, data: &[u8]) -> u64 {
        let take = data.len().min(DMA_RING_BYTES);
        if take < 4 {
            return 0;
        }
        {
            let dst = self.pcm.as_mut_slice();
            dst[..take].copy_from_slice(&data[..take]);
            if take < DMA_RING_BYTES {
                dst[take..DMA_RING_BYTES].fill(0);
            }
        }
        fence(Ordering::SeqCst);

        let sd = self.sd_out_off;
        self.w8(sd + 0x03, 0x1C);
        self.w32(sd + 0x00, (1 << 20) | (1 << 1));

        let frames = (take / 4) as u64;
        let wait_ms = ((frames * 1000) / SAMPLE_RATE_HZ).clamp(10, 90);
        ctx.sleep_ms(wait_ms);

        self.w32(sd + 0x00, 1 << 20);
        self.pcm.as_mut_slice().fill(0);
        frames
    }

    fn stop(&mut self) {
        self.set_mic_running(false);
        self.w32(self.sd_out_off + 0x00, 1 << 20);
        self.pcm.as_mut_slice().fill(0);
    }
}

struct Ac97Engine {
    nambar: u16,
    nabmbar: u16,
    bdl: DmaBuffer,
    pcm: DmaBuffer,
}

impl Ac97Engine {
    fn setup(&mut self, ctx: &DriverContext) -> Result<(), &'static str> {
        let gcnt = ctx.inl(self.nabmbar + 0x2C)?;
        ctx.outl(self.nabmbar + 0x2C, gcnt | 0x02)?;
        ctx.sleep_ms(10);

        ctx.outw(self.nambar + 0x00, 0x0000)?;
        ctx.outw(self.nambar + 0x02, 0x0000)?;
        ctx.outw(self.nambar + 0x18, 0x0000)?;

        let bdl_ptr = self.bdl.virt_addr() as *mut Ac97Bdle;
        let pcm_base = self.pcm.phys_addr();
        for i in 0..DMA_SEGMENTS {
            unsafe {
                ptr::write_volatile(
                    bdl_ptr.add(i),
                    Ac97Bdle {
                        addr: (pcm_base + (i * DMA_SEG_BYTES) as u64) as u32,
                        samples: (DMA_SEG_BYTES / 2) as u16,
                        flags: 0,
                    },
                );
            }
        }
        fence(Ordering::SeqCst);

        ctx.outb(self.nabmbar + 0x1B, 0x02)?;
        for _ in 0..50_000 {
            if (ctx.inb(self.nabmbar + 0x1B).unwrap_or(0) & 0x02) == 0 {
                break;
            }
            core::hint::spin_loop();
        }
        ctx.outl(self.nabmbar + 0x10, self.bdl.phys_addr() as u32)?;
        Ok(())
    }

    fn play_chunk(&mut self, ctx: &DriverContext, data: &[u8]) -> u64 {
        let take = data.len().min(DMA_RING_BYTES);
        if take < 4 {
            return 0;
        }
        {
            let dst = self.pcm.as_mut_slice();
            dst[..take].copy_from_slice(&data[..take]);
            if take < DMA_RING_BYTES {
                dst[take..DMA_RING_BYTES].fill(0);
            }
        }
        fence(Ordering::SeqCst);

        let _ = ctx.outb(self.nabmbar + 0x1B, 0x02);
        for _ in 0..20_000 {
            if (ctx.inb(self.nabmbar + 0x1B).unwrap_or(0) & 0x02) == 0 {
                break;
            }
            core::hint::spin_loop();
        }
        let _ = ctx.outl(self.nabmbar + 0x10, self.bdl.phys_addr() as u32);
        let _ = ctx.outb(self.nabmbar + 0x15, (DMA_SEGMENTS - 1) as u8);
        let _ = ctx.outb(self.nabmbar + 0x1B, 0x01);

        let frames = (take / 4) as u64;
        let wait_ms = ((frames * 1000) / SAMPLE_RATE_HZ).clamp(10, 90);
        ctx.sleep_ms(wait_ms);
        let _ = ctx.outb(self.nabmbar + 0x1B, 0x00);
        frames
    }

    fn stop(&mut self, ctx: &DriverContext) {
        let _ = ctx.outb(self.nabmbar + 0x1B, 0x00);
    }
}

enum AudioHw {
    None,
    Hda(HdaEngine),
    Ac97(Ac97Engine),
}

struct AudioDriver {
    dev: Option<DrvPciDevice>,
    hw: AudioHw,
    staging: Vec<u8>,
    mic_staging: Vec<u8>,
    frames_played: u64,
    chunks_played: u32,
    poll_ticks: u32,
}

impl AudioDriver {
    fn new() -> Self {
        Self {
            dev: None,
            hw: AudioHw::None,
            staging: vec![0u8; DMA_RING_BYTES],
            mic_staging: Vec::with_capacity(4096),
            frames_played: 0,
            chunks_played: 0,
            poll_ticks: 0,
        }
    }

    fn vendor_name(vid: u16) -> &'static str {
        match vid {
            0x8086 => "Intel",
            0x10DE => "NVIDIA",
            0x1002 => "AMD",
            0x10EC => "Realtek",
            _ => "PCI Vendor",
        }
    }
}

impl ArtanDriver for AudioDriver {
    fn on_probe(&mut self, ctx: &mut DriverContext) -> Result<(), &'static str> {
        let devs = ctx.pci_devices();
        if let Some(hda) = devs
            .iter()
            .find(|d| d.class_code == 0x04 && d.subclass == 0x03 && d.bar0_phys != 0)
            .copied()
        {
            self.dev = Some(hda);
            return Ok(());
        }
        if let Some(ac97) = devs
            .iter()
            .find(|d| d.class_code == 0x04 && d.subclass == 0x01)
            .copied()
        {
            self.dev = Some(ac97);
            return Ok(());
        }
        Err("No Intel HDA (04:03) or AC'97 (04:01) audio controller found")
    }

    fn on_start(&mut self, ctx: &mut DriverContext) -> Result<(), &'static str> {
        let dev = self.dev.ok_or("Missing audio PCI device")?;
        let bdf = DriverContext::fmt_bdf(&dev);
        ctx.pci_enable_bus_master(&dev)?;

        if dev.subclass == 0x03 {
            let mmio = ctx.map_bar(&dev, 0, 0x4000)?;
            let gcap = mmio.read_u16(0x00).unwrap_or(0);
            let vmin = mmio.read_u8(0x02).unwrap_or(0);
            let vmaj = mmio.read_u8(0x03).unwrap_or(0);
            let iss = ((gcap >> 8) & 0x0F) as usize;
            let oss = ((gcap >> 12) & 0x0F) as usize;

            let _ = mmio.write_u32(0x08, 0);
            for _ in 0..100_000 {
                if (mmio.read_u32(0x08).unwrap_or(0) & 1) == 0 {
                    break;
                }
                core::hint::spin_loop();
            }
            let _ = mmio.write_u32(0x08, 1);
            for _ in 0..100_000 {
                if (mmio.read_u32(0x08).unwrap_or(0) & 1) != 0 {
                    break;
                }
                core::hint::spin_loop();
            }
            ctx.sleep_ms(10);
            let codecs = mmio.read_u16(0x0E).unwrap_or(0);

            let bdl = ctx.alloc_dma(4096)?;
            let pcm = ctx.alloc_dma(DMA_RING_BYTES)?;
            let mut eng = HdaEngine {
                mmio,
                sd_out_off: 0x80 + iss * 0x20,
                sd_in_off: 0x80,
                iss,
                corb: None,
                rirb: None,
                corb_entries: 0,
                rirb_entries: 0,
                corb_wp: 0,
                rirb_rp: 0,
                bdl,
                pcm,
                in_bdl: None,
                in_pcm: None,
                in_running: false,
                in_last_lpib: 0,
                cad: 0,
                dac_nid: 0,
                adc_nid: 0,
                pin_nid: 0,
                spk_pin_nid: 0,
                hp_pin_nid: 0,
                mic_pin_nid: 0,
                hp_pd_cap: false,
                hp_plugged: false,
                spk_present: true,
                mic_present: false,
                mic_dma_ready: false,
                last_out_mode: 0,
                active_is_hp: false,
                vmaj,
                vmin,
                codec_mask: codecs,
            };
            if codecs != 0 && eng.init_corb_rirb(ctx) {
                eng.configure_codec(ctx);
            }
            let dma_ok = oss > 0;
            if dma_ok {
                eng.setup_output_stream();
            }
            eng.setup_input_stream(ctx);

            let ctrl_name = format!(
                "{} HD Audio {}.{} ({:04x}:{:04x})",
                Self::vendor_name(dev.vendor_id),
                eng.vmaj,
                eng.vmin,
                dev.vendor_id,
                dev.device_id
            );
            let dac = eng.dac_nid;
            let pin = eng.pin_nid;
            let adc = eng.adc_nid;
            let hp_pin = eng.hp_pin_nid;
            let mic_pin = eng.mic_pin_nid;
            let hp_plugged = eng.hp_plugged;
            let mic_present = eng.mic_present;
            let spk_present = eng.spk_present;
            let mic_dma = eng.mic_dma_ready;
            let active_hp = eng.active_is_hp;
            let pcm_pa = eng.pcm.phys_addr();
            self.hw = AudioHw::Hda(eng);

            ctx.register_device(&ctrl_name, drv_class::AUDIO, &bdf)?;
            ctx.publish_audio_engine(&ctrl_name, 1, true, vmaj, vmin, codecs, dac, pin, dma_ok)?;
            let _ = ctx.publish_audio_endpoints(
                hp_plugged,
                mic_present,
                spk_present,
                adc,
                hp_pin,
                mic_pin,
                mic_dma,
                active_hp,
            );
            let st = format!(
                "HDA DMA=0x{:X} | DAC=0x{:02X} ADC=0x{:02X} HP={} Mic={}",
                pcm_pa,
                dac,
                adc,
                if hp_plugged { "In" } else { "Out" },
                if mic_present { "Ready" } else { "None" }
            );
            let _ = ctx.set_status(&st, 0);
            let _ = ctx.publish_event(&format!("{} online on {} ({})", ctrl_name, bdf, st));
            Ok(())
        } else {
            let nambar = ctx.pci_io_bar(&dev, 0)?;
            let nabmbar = ctx.pci_io_bar(&dev, 1)?;
            let bdl = ctx.alloc_dma(4096)?;
            let pcm = ctx.alloc_dma(DMA_RING_BYTES)?;
            let pcm_pa = pcm.phys_addr();
            let mut eng = Ac97Engine { nambar, nabmbar, bdl, pcm };
            eng.setup(ctx)?;
            self.hw = AudioHw::Ac97(eng);

            let ctrl_name = format!(
                "{} AC'97 ({:04x}:{:04x})",
                Self::vendor_name(dev.vendor_id),
                dev.vendor_id,
                dev.device_id
            );
            ctx.register_device(&ctrl_name, drv_class::AUDIO, &bdf)?;
            ctx.publish_audio_engine(&ctrl_name, 2, false, 0, 0, 0, 0, 0, true)?;
            let _ = ctx.publish_audio_endpoints(false, true, true, 0, 0, 0, false, false);
            let st = format!(
                "AC97 DMA=0x{:X} | NAMBAR=0x{:04X} NABMBAR=0x{:04X}",
                pcm_pa, nambar, nabmbar
            );
            let _ = ctx.set_status(&st, 0);
            let _ = ctx.publish_event(&format!("{} online on {} ({})", ctrl_name, bdf, st));
            Ok(())
        }
    }

    fn on_poll(&mut self, ctx: &mut DriverContext) -> PollAction {
        self.poll_ticks = self.poll_ticks.wrapping_add(1);
        let (n, _vol, muted, out_mode, mic_wanted) = ctx.poll_audio_work_ex(&mut self.staging);

        if let AudioHw::Hda(h) = &mut self.hw {
            if out_mode != h.last_out_mode {
                h.apply_output_routing(out_mode);
                let _ = ctx.publish_audio_endpoints(
                    h.hp_plugged,
                    h.mic_present,
                    h.spk_present,
                    h.adc_nid,
                    h.hp_pin_nid,
                    h.mic_pin_nid,
                    h.mic_dma_ready,
                    h.active_is_hp,
                );
            }

            // Poll HDA Pin Sense (~every 250ms) for headphone jack plug/unplug events
            if (self.poll_ticks % 12) == 0 && h.poll_jack_sense() {
                let _ = ctx.publish_audio_endpoints(
                    h.hp_plugged,
                    h.mic_present,
                    h.spk_present,
                    h.adc_nid,
                    h.hp_pin_nid,
                    h.mic_pin_nid,
                    h.mic_dma_ready,
                    h.active_is_hp,
                );
                let _ = ctx.publish_event(if h.hp_plugged {
                    "Headphones connected (Pin Sense)"
                } else {
                    "Headphones disconnected (switched to Speakers)"
                });
            }

            // Manage Intel HDA Input Stream 0 DMA Microphone capture
            h.set_mic_running(mic_wanted);
            if mic_wanted && h.mic_dma_ready {
                let peak = h.drain_mic_capture(&mut self.mic_staging);
                if !self.mic_staging.is_empty() {
                    let _ = ctx.push_audio_mic_pcm(&self.mic_staging, peak);
                }
            }
        }

        if n >= 4 && !muted {
            let played = match &mut self.hw {
                AudioHw::Hda(h) => h.play_chunk(ctx, &self.staging[..n]),
                AudioHw::Ac97(a) => a.play_chunk(ctx, &self.staging[..n]),
                AudioHw::None => 0,
            };
            if played > 0 {
                self.frames_played += played;
                self.chunks_played = self.chunks_played.wrapping_add(1);
                let _ = ctx.complete_audio_pcm_work(played);
                let st = format!(
                    "48kHz Stereo DMA | frames={} chunks={}",
                    self.frames_played, self.chunks_played
                );
                let _ = ctx.set_status(&st, self.chunks_played);
            }
            return PollAction::SleepMs(0);
        }
        PollAction::SleepMs(20)
    }

    fn on_stop(&mut self, ctx: &mut DriverContext) {
        match &mut self.hw {
            AudioHw::Hda(h) => h.stop(),
            AudioHw::Ac97(a) => a.stop(ctx),
            AudioHw::None => {}
        }
    }
}

libartan_drv::driver_main!(AudioDriver::new);
