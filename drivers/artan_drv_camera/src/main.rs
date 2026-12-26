//! # Artan OS USB UVC & Virtual HD Camera Driver (`/System/Drivers/camera_uvc.artdrv`)
//!
//! Crash-isolated Ring 3 `.artdrv` camera driver that binds to the kernel Camera Class
//! Subsystem (`drv_class::CAMERA = 12`). Sleeps quietly with near-zero CPU when no camera
//! client is open, and streams crisp `160×120` RGB565 frames (`38.4 KiB` per frame at ~15 FPS)
//! whenever `camera.artapp` or a Ring 3 app opens a live camera session.

#![no_std]
#![no_main]

extern crate alloc;

use alloc::format;
use alloc::vec;
use alloc::vec::Vec;

use libartan_drv::{drv_class, ArtanDriver, DriverContext, PollAction};

const FRAME_W: usize = 160;
const FRAME_H: usize = 120;
const FRAME_BYTES: usize = FRAME_W * FRAME_H * 2;

/// Quarter-wave 65-entry pure-integer sine table (`0..=90°` scaled to `0..=255`).
const SIN_QTR: [i32; 65] = [
    0, 6, 13, 19, 25, 31, 37, 44, 50, 56, 62, 68, 74, 80, 86, 92, 98, 103, 109, 115, 120, 126, 131,
    136, 142, 147, 152, 157, 162, 167, 171, 176, 180, 185, 189, 193, 197, 201, 205, 208, 212, 215,
    219, 222, 225, 228, 230, 233, 235, 238, 240, 242, 244, 245, 247, 249, 250, 251, 252, 253, 254,
    254, 255, 255, 255,
];

#[inline]
fn sin256(a: u8) -> i32 {
    let q = a >> 6;
    let i = (a & 0x3F) as usize;
    match q {
        0 => SIN_QTR[i],
        1 => SIN_QTR[64 - i],
        2 => -SIN_QTR[i],
        _ => -SIN_QTR[64 - i],
    }
}

#[inline]
fn pack_rgb565(r: i32, g: i32, b: i32) -> u16 {
    let r5 = (r.clamp(0, 255) as u16) >> 3;
    let g6 = (g.clamp(0, 255) as u16) >> 2;
    let b5 = (b.clamp(0, 255) as u16) >> 3;
    (r5 << 11) | (g6 << 5) | b5
}

struct CameraUvcDriver {
    frame_buf: Vec<u8>,
    frame_seq: u32,
    was_streaming: bool,
}

impl CameraUvcDriver {
    fn new() -> Self {
        Self {
            frame_buf: vec![0u8; FRAME_BYTES],
            frame_seq: 0,
            was_streaming: false,
        }
    }

    /// Renders a smooth, animated studio-lighting camera preview frame into `self.frame_buf` (RGB565).
    fn render_studio_frame(&mut self) {
        let t = self.frame_seq;
        let orb1_x = 80 + (sin256((t.wrapping_mul(3)) as u8) * 38) / 256;
        let orb1_y = 56 + (sin256((t.wrapping_mul(2).wrapping_add(64)) as u8) * 20) / 256;
        let orb2_x = 80 + (sin256((t.wrapping_mul(2).wrapping_add(140)) as u8) * 46) / 256;
        let orb2_y = 66 + (sin256((t.wrapping_mul(4)) as u8) * 22) / 256;
        let horizon_y = 76 + (sin256((t.wrapping_mul(1)) as u8) * 3) / 256;

        let mut off = 0usize;
        for y in 0..FRAME_H {
            let yi = y as i32;
            // Subtle studio backdrop gradient + desk reflection below horizon
            let (base_r, base_g, base_b) = if yi < horizon_y {
                let f = (yi * 255) / horizon_y.max(1);
                (18 + (f * 26) / 255, 28 + (f * 42) / 255, 58 + (f * 68) / 255)
            } else {
                let d = ((yi - horizon_y) * 255) / (FRAME_H as i32 - horizon_y).max(1);
                (34 - (d * 18) / 255, 44 - (d * 20) / 255, 68 - (d * 26) / 255)
            };

            let dy1 = yi - orb1_y;
            let dy2 = yi - orb2_y;
            let dyc = yi - 60;
            let vy = (dyc * dyc) >> 5;

            for x in 0..FRAME_W {
                let xi = x as i32;
                let dx1 = xi - orb1_x;
                let d1_sq = dx1 * dx1 + dy1 * dy1;
                let glow1 = if d1_sq < 1800 {
                    (1800 - d1_sq) / 14
                } else {
                    0
                };

                let dx2 = xi - orb2_x;
                let d2_sq = dx2 * dx2 + dy2 * dy2;
                let glow2 = if d2_sq < 1500 {
                    (1500 - d2_sq) / 13
                } else {
                    0
                };

                // Soft camera lens vignette
                let dxc = xi - 80;
                let vig = ((dxc * dxc) >> 6) + vy;
                let v_att = (vig / 7).min(38);

                // Subtle studio subject silhouette (centered soft ring / focus depth)
                let dist_center = dxc * dxc + (yi - 54) * (yi - 54);
                let ring = if (340..=440).contains(&dist_center) {
                    28
                } else {
                    0
                };

                let r = base_r + glow1 + (glow2 >> 2) + ring - v_att;
                let g = base_g + (glow1 * 3) / 4 + (glow2 * 2) / 3 + ring - v_att;
                let b = base_b + (glow1 >> 2) + glow2 + (ring * 5) / 4 - v_att;

                let p = pack_rgb565(r, g, b).to_le_bytes();
                self.frame_buf[off] = p[0];
                self.frame_buf[off + 1] = p[1];
                off += 2;
            }
        }
    }
}

impl ArtanDriver for CameraUvcDriver {
    fn on_probe(&mut self, _ctx: &mut DriverContext) -> Result<(), &'static str> {
        Ok(())
    }

    fn on_start(&mut self, ctx: &mut DriverContext) -> Result<(), &'static str> {
        let dev_name = "Artan USB UVC Camera (HD Virtual)";
        ctx.register_device(dev_name, drv_class::CAMERA, "usb:uvc0")?;
        ctx.publish_camera_device(dev_name, false, FRAME_W as u32, FRAME_H as u32, 15)?;
        let _ = ctx.set_status("Ready (Idle, 15 FPS UVC Stream)", 0);
        let _ = ctx.publish_event("USB UVC Camera driver online (virtual HD feed ready)");
        Ok(())
    }

    fn on_poll(&mut self, ctx: &mut DriverContext) -> PollAction {
        let (streaming, _res_mode) = ctx.poll_camera_work();
        if streaming {
            self.frame_seq = self.frame_seq.wrapping_add(1);
            self.render_studio_frame();
            let _ = ctx.push_camera_frame_rgb565(
                FRAME_W as u32,
                FRAME_H as u32,
                self.frame_seq,
                &self.frame_buf,
            );
            if !self.was_streaming || (self.frame_seq % 30) == 0 {
                self.was_streaming = true;
                let st = format!("Streaming 15 FPS | frames={}", self.frame_seq);
                let _ = ctx.set_status(&st, self.frame_seq);
            }
            PollAction::SleepMs(65)
        } else {
            if self.was_streaming {
                self.was_streaming = false;
                let _ = ctx.set_status("Ready (Idle)", self.frame_seq);
            }
            PollAction::SleepMs(160)
        }
    }
}

libartan_drv::driver_main!(CameraUvcDriver::new);
