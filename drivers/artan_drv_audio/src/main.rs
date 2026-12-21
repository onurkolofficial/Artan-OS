//! # Artan OS Intel HDA & AC'97 Hardware DMA Audio System Driver (`/System/Drivers/audio_hda.artdrv`)
//!
//! Crash-isolated Ring 3 official `.artdrv` audio driver implementing:
//! - **Intel High Definition Audio (HDA, PCI `04:03`):** `GCTL.CRST`, `STATESTS` codec
//!   discovery, Immediate Command + CORB/RIRB DMA verb transport, AFG/DAC/Pin widget
//!   configuration (`48 kHz 16-bit Stereo`, Stream Tag 1), and 4-entry BDL (`16 KiB`)
//!   Bus-Master DMA streaming from Ring 3 `< 4 GiB` DMA buffers.
//! - **Intel ICH AC'97 (PCI `04:01`):** `NAMBAR`/`NABMBAR` mixer unmute & 4-entry BDL DMA.
//! - **Asynchronous Kernel Mixer Bridge:** drains queued PCM chunks from `kernel/src/drivers/audio.rs`
//!   via `poll_audio_pcm_work` / `complete_audio_pcm_work` without ever blocking UI/syscalls.

#![no_std]
#![no_main]

extern crate alloc;

use alloc::format;
use alloc::vec;
use alloc::vec::Vec;
use core::ptr;
use core::sync::atomic::{fence, Ordering};

use libartan_drv::{drv_class, ArtanDriver, DmaBuffer, DriverContext, DrvPciDevice, MmioRegion, PollAction};

const SAMPLE_RATE_HZ: u64 = 48_000;
const DMA_SEGMENTS: usize = 4;
const DMA_SEG_BYTES: usize = 4096;
const DMA_RING_BYTES: usize = DMA_SEGMENTS * DMA_SEG_BYTES;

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
    sd_off: usize,
    corb: Option<DmaBuffer>,
    rirb: Option<DmaBuffer>,
    corb_entries: u16,
    rirb_entries: u16,
    corb_wp: u16,
    rirb_rp: u16,
    bdl: DmaBuffer,
    pcm: DmaBuffer,
    dac_nid: u8,
    pin_nid: u8,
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
                0x0 => {
                    let _ = self.send_verb(cad, nid, 0x70500);
                    let _ = self.send_verb(cad, nid, 0x70610);
                    let _ = self.send_verb(cad, nid, 0x20011);
                    let _ = self.send_verb(cad, nid, 0x3B07F);
                    if self.dac_nid == 0 {
                        self.dac_nid = nid;
                    }
                }
                0x4 => {
                    let pin_caps = self.send_verb(cad, nid, 0xF000C).unwrap_or(0);
                    if (pin_caps & (1 << 4)) != 0 {
                        let _ = self.send_verb(cad, nid, 0x70500);
                        let _ = self.send_verb(cad, nid, 0x707C0);
                        let _ = self.send_verb(cad, nid, 0x70C02);
                        let _ = self.send_verb(cad, nid, 0x3B07F);
                        if self.pin_nid == 0 {
                            self.pin_nid = nid;
                        }
                    }
                }
                _ => {}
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

        let sd = self.sd_off;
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

        let sd = self.sd_off;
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
        self.w32(self.sd_off + 0x00, 1 << 20);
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
    frames_played: u64,
    chunks_played: u32,
}

impl AudioDriver {
    fn new() -> Self {
        Self {
            dev: None,
            hw: AudioHw::None,
            staging: vec![0u8; DMA_RING_BYTES],
            frames_played: 0,
            chunks_played: 0,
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
                sd_off: 0x80 + iss * 0x20,
                corb: None,
                rirb: None,
                corb_entries: 0,
                rirb_entries: 0,
                corb_wp: 0,
                rirb_rp: 0,
                bdl,
                pcm,
                dac_nid: 0,
                pin_nid: 0,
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

            let ctrl_name = format!(
                "{} HD Audio v{}.{} ({:04x}:{:04x})",
                Self::vendor_name(dev.vendor_id),
                eng.vmaj,
                eng.vmin,
                dev.vendor_id,
                dev.device_id
            );
            let dac = eng.dac_nid;
            let pin = eng.pin_nid;
            let pcm_pa = eng.pcm.phys_addr();
            self.hw = AudioHw::Hda(eng);

            ctx.register_device(&ctrl_name, drv_class::AUDIO, &bdf)?;
            ctx.publish_audio_engine(&ctrl_name, 1, true, vmaj, vmin, codecs, dac, pin, dma_ok)?;
            let st = format!(
                "HDA DMA=0x{:X} | codecs=0x{:04X} DAC=0x{:02X} Pin=0x{:02X}",
                pcm_pa, codecs, dac, pin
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
        let (n, _vol, muted) = ctx.poll_audio_pcm_work(&mut self.staging);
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
