//! # Camera Class Subsystem & `.artdrv` UVC / Virtual Webcam Bridge (`kernel/src/drivers/camera.rs`)
//!
//! Pure-integer `#![no_std]` camera subsystem powering `/System/Drivers/camera_uvc.artdrv`
//! and Ring 3 camera clients (`/System/Apps/camera.artapp`) via `SYS_CAMERA_OP (56)`:
//! - Receives live `160×120` RGB565 frames (`38.4 KiB`) from Ring 3 `camera_uvc.artdrv`,
//! - Performs crisp pure-integer bilinear upscaling (`320×240`, `480×360`, `640×480`),
//!   horizontal mirroring, and 5 real-time color filters (`Normal`, `Grayscale`, `Warm`, `Cool`, `Sepia`),
//! - Captures compressed `.png` photos via `image::png_encode::encode_framebuffer_png` into `~/Pictures/`,
//! - Records standards-compliant RIFF AVI MJPEG `.avi` clips via `video::avi::AviWriter` +
//!   `image::jpeg_encode::encode_framebuffer_jpeg` into `~/Videos/`.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};

use artan_shared::PixelFormat;

use crate::drivers::{rtc, timer};
use crate::fs;
use crate::image::{jpeg_encode, png_encode};
use crate::serial_println;
use crate::sync::IrqSpinLock;
use crate::video::avi::AviWriter;

const MAX_CAM_REC_FRAMES: usize = 300;
const MAX_CAM_REC_BYTES: usize = 12 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct CameraSnapshot {
    pub driver_ready: bool,
    pub hw_uvc: bool,
    pub streaming: bool,
    pub recording: bool,
    pub mirror_x: bool,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub frame_seq: u32,
    pub filter_id: u32,
    pub res_mode: u32,
    pub rec_frames: u32,
    pub rec_elapsed_ms: u32,
    pub device_name: String,
    pub last_saved_path: String,
}

struct CameraState {
    owner_pid: Option<u64>,
    device_name: String,
    hw_uvc: bool,
    native_w: u32,
    native_h: u32,
    fps: u32,
    streaming_clients: u32,
    res_mode: u8, // 0=320x240, 1=480x360, 2=640x480
    mirror_x: bool,
    filter_id: u8, // 0=Normal, 1=Grayscale, 2=Warm, 3=Cool, 4=Sepia
    src_w: u32,
    src_h: u32,
    src_argb: Vec<u32>,
    frame_seq: u32,
    recording: bool,
    rec_start_tick: u64,
    rec_last_tick: u64,
    rec_writer: Option<AviWriter>,
    last_saved_path: String,
}

impl CameraState {
    const fn new() -> Self {
        Self {
            owner_pid: None,
            device_name: String::new(),
            hw_uvc: false,
            native_w: 160,
            native_h: 120,
            fps: 15,
            streaming_clients: 0,
            res_mode: 0,
            mirror_x: false,
            filter_id: 0,
            src_w: 0,
            src_h: 0,
            src_argb: Vec::new(),
            frame_seq: 0,
            recording: false,
            rec_start_tick: 0,
            rec_last_tick: 0,
            rec_writer: None,
            last_saved_path: String::new(),
        }
    }

    fn target_dims(&self) -> (u32, u32) {
        match self.res_mode {
            1 => (480, 360),
            2 => (640, 480),
            _ => (320, 240),
        }
    }
}

static CAMERA_SVC: IrqSpinLock<CameraState> = IrqSpinLock::new(CameraState::new());
static CAMERA_ACTIVE_FAST: AtomicBool = AtomicBool::new(false);

/// Lock-free check used by `shell_svc` to display the live Camera privacy indicator on the Panel.
#[inline]
pub fn is_active() -> bool {
    CAMERA_ACTIVE_FAST.load(Ordering::Relaxed)
}

pub fn init() {
    let mut s = CAMERA_SVC.lock();
    s.device_name = String::from("Artan Camera (Awaiting camera_uvc.artdrv)");
    serial_println!("[CAMERA] Subsystem ready (awaiting /System/Drivers/camera_uvc.artdrv).");
}

pub fn register_artdrv(pid: u64, name: &str, hw_uvc: bool, w: u32, h: u32, fps: u32) {
    let mut s = CAMERA_SVC.lock();
    s.owner_pid = Some(pid);
    s.device_name = if name.trim().is_empty() {
        String::from("Artan USB UVC Camera")
    } else {
        String::from(name.trim())
    };
    s.hw_uvc = hw_uvc;
    s.native_w = w.clamp(64, 640);
    s.native_h = h.clamp(48, 480);
    s.fps = fps.clamp(5, 30);
    serial_println!(
        "[CAMERA] .artdrv bound (PID={}): '{}' ({}x{} @ {} FPS, hw_uvc={})",
        pid,
        s.device_name,
        s.native_w,
        s.native_h,
        s.fps,
        hw_uvc
    );
}

pub fn on_driver_exit(pid: u64) {
    let mut s = CAMERA_SVC.lock();
    if s.owner_pid == Some(pid) {
        s.owner_pid = None;
        s.hw_uvc = false;
        s.device_name = String::from("Camera Driver Stopped");
        serial_println!("[CAMERA] .artdrv unbound (PID={}).", pid);
    }
}

pub fn poll_driver_work(pid: u64) -> Option<(bool, u32)> {
    let s = CAMERA_SVC.lock();
    if s.owner_pid != Some(pid) {
        return None;
    }
    Some((s.streaming_clients > 0 || s.recording, s.res_mode as u32))
}

#[inline]
fn apply_filter(r: u8, g: u8, b: u8, filter_id: u8) -> u32 {
    let (rr, gg, bb) = match filter_id {
        // 1: Grayscale (BT.601 integer luma)
        1 => {
            let y = ((77u32 * r as u32 + 150u32 * g as u32 + 29u32 * b as u32) >> 8) as u8;
            (y, y, y)
        }
        // 2: Warm studio
        2 => (
            (r as u16 + 22).min(255) as u8,
            (g as u16 + 8).min(255) as u8,
            b.saturating_sub(14),
        ),
        // 3: Cool cinema
        3 => (
            r.saturating_sub(14),
            (g as u16 + 6).min(255) as u8,
            (b as u16 + 24).min(255) as u8,
        ),
        // 4: Sepia
        4 => {
            let ri = r as u32;
            let gi = g as u32;
            let bi = b as u32;
            let tr = ((101 * ri + 197 * gi + 48 * bi) >> 8).min(255) as u8;
            let tg = ((89 * ri + 176 * gi + 43 * bi) >> 8).min(255) as u8;
            let tb = ((70 * ri + 137 * gi + 34 * bi) >> 8).min(255) as u8;
            (tr, tg, tb)
        }
        _ => (r, g, b),
    };
    0xFF00_0000 | ((rr as u32) << 16) | ((gg as u32) << 8) | (bb as u32)
}

/// Receives a live RGB565 frame from `camera_uvc.artdrv`, unpacks to ARGB32, and appends AVI video frame if recording.
pub fn push_frame_rgb565(pid: u64, w: u32, h: u32, seq: u32, rgb565: &[u8]) -> bool {
    let px_count = (w as usize).saturating_mul(h as usize);
    if w < 16 || h < 16 || w > 320 || h > 240 || rgb565.len() < px_count * 2 {
        return false;
    }

    let mut need_rec_encode = None;
    {
        let mut s = CAMERA_SVC.lock();
        if s.owner_pid != Some(pid) {
            return false;
        }
        if s.src_argb.len() != px_count {
            s.src_argb.resize(px_count, 0xFF10_1828);
        }
        for i in 0..px_count {
            let v = u16::from_le_bytes([rgb565[i * 2], rgb565[i * 2 + 1]]);
            let r = (((v >> 11) & 0x1F) * 255 / 31) as u8;
            let g = (((v >> 5) & 0x3F) * 255 / 63) as u8;
            let b = ((v & 0x1F) * 255 / 31) as u8;
            s.src_argb[i] = 0xFF00_0000 | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32);
        }
        s.src_w = w;
        s.src_h = h;
        s.frame_seq = if seq == 0 { s.frame_seq.wrapping_add(1) } else { seq };

        if s.recording {
            let now = timer::ticks();
            if s.rec_last_tick == 0 || now.saturating_sub(s.rec_last_tick) >= 10 {
                let (tw, th) = (320u32, 240u32);
                let mut frame = vec![0u32; (tw * th) as usize];
                render_processed_into(
                    &s.src_argb,
                    s.src_w,
                    s.src_h,
                    tw,
                    th,
                    s.mirror_x,
                    s.filter_id,
                    s.frame_seq,
                    &mut frame,
                );
                s.rec_last_tick = now;
                need_rec_encode = Some((frame, tw as usize, th as usize));
            }
        }
    }

    if let Some((frame, tw, th)) = need_rec_encode {
        if let Some((jpg, ew, eh)) =
            jpeg_encode::encode_framebuffer_jpeg(&frame, tw, PixelFormat::Bgr, 0, 0, tw, th, tw, 72)
        {
            let mut s = CAMERA_SVC.lock();
            if s.recording {
                let writer = s.rec_writer.get_or_insert_with(|| AviWriter::new(ew as u32, eh as u32, 10));
                writer.push_jpeg_frame(jpg);
                if writer.frame_count() >= MAX_CAM_REC_FRAMES
                    || writer.estimated_bytes() >= MAX_CAM_REC_BYTES
                {
                    s.recording = false;
                }
            }
        }
    }

    true
}

#[allow(clippy::too_many_arguments)]
fn render_processed_into(
    src: &[u32],
    sw: u32,
    sh: u32,
    dw: u32,
    dh: u32,
    mirror_x: bool,
    filter_id: u8,
    seq: u32,
    dst: &mut [u32],
) {
    let dw_u = dw as usize;
    let dh_u = dh as usize;
    if dst.len() < dw_u * dh_u {
        return;
    }

    if src.is_empty() || sw < 4 || sh < 4 {
        // Fallback crisp studio gradient if driver hasn't delivered frame 0 yet
        let t = (seq as i32) * 3;
        for y in 0..dh_u {
            let gy = ((y as u32 * 255) / dh.max(1)) as u8;
            for x in 0..dw_u {
                let gx = (((x as i32 + t) & 0xFF) as u32 * 180 / 255) as u8;
                let r = (24u16 + (gx as u16) / 3).min(255) as u8;
                let g = (40u16 + (gy as u16) / 2).min(255) as u8;
                let b = (72u16 + (255 - gy as u16) / 2).min(255) as u8;
                dst[y * dw_u + x] = apply_filter(r, g, b, filter_id);
            }
        }
        return;
    }

    let sw_u = sw as usize;
    let sh_u = sh as usize;
    for y in 0..dh_u {
        let sy_fp = (y * (sh_u - 1) * 256) / dh_u.saturating_sub(1).max(1);
        let sy0 = (sy_fp >> 8).min(sh_u - 1);
        let sy1 = (sy0 + 1).min(sh_u - 1);
        let fy = (sy_fp & 0xFF) as u32;
        let iy = 256 - fy;

        for x in 0..dw_u {
            let mx = if mirror_x { dw_u - 1 - x } else { x };
            let sx_fp = (mx * (sw_u - 1) * 256) / dw_u.saturating_sub(1).max(1);
            let sx0 = (sx_fp >> 8).min(sw_u - 1);
            let sx1 = (sx0 + 1).min(sw_u - 1);
            let fx = (sx_fp & 0xFF) as u32;
            let ix = 256 - fx;

            let p00 = src[sy0 * sw_u + sx0];
            let p10 = src[sy0 * sw_u + sx1];
            let p01 = src[sy1 * sw_u + sx0];
            let p11 = src[sy1 * sw_u + sx1];

            let w00 = (ix * iy) >> 8;
            let w10 = (fx * iy) >> 8;
            let w01 = (ix * fy) >> 8;
            let w11 = (fx * fy) >> 8;

            let r = ((((p00 >> 16) & 0xFF) * w00
                + ((p10 >> 16) & 0xFF) * w10
                + ((p01 >> 16) & 0xFF) * w01
                + ((p11 >> 16) & 0xFF) * w11)
                >> 8) as u8;
            let g = ((((p00 >> 8) & 0xFF) * w00
                + ((p10 >> 8) & 0xFF) * w10
                + ((p01 >> 8) & 0xFF) * w01
                + ((p11 >> 8) & 0xFF) * w11)
                >> 8) as u8;
            let b = (((p00 & 0xFF) * w00
                + (p10 & 0xFF) * w10
                + (p01 & 0xFF) * w01
                + (p11 & 0xFF) * w11)
                >> 8) as u8;

            dst[y * dw_u + x] = apply_filter(r, g, b, filter_id);
        }
    }
}

pub fn open_session() {
    let mut s = CAMERA_SVC.lock();
    s.streaming_clients = s.streaming_clients.saturating_add(1);
    CAMERA_ACTIVE_FAST.store(true, Ordering::Release);
}

pub fn close_session() {
    let mut s = CAMERA_SVC.lock();
    s.streaming_clients = s.streaming_clients.saturating_sub(1);
    if s.streaming_clients == 0 && !s.recording {
        CAMERA_ACTIVE_FAST.store(false, Ordering::Release);
    }
}

pub fn set_config(res_mode: u32, mirror_x: bool, filter_id: u32) {
    let mut s = CAMERA_SVC.lock();
    s.res_mode = (res_mode as u8).min(2);
    s.mirror_x = mirror_x;
    s.filter_id = (filter_id as u8).min(4);
}

pub fn snapshot() -> CameraSnapshot {
    let s = CAMERA_SVC.lock();
    let (w, h) = s.target_dims();
    let rec_elapsed_ms = if s.recording {
        timer::ticks()
            .saturating_sub(s.rec_start_tick)
            .saturating_mul(10) as u32
    } else {
        0
    };
    let rec_frames = s
        .rec_writer
        .as_ref()
        .map(|wr| wr.frame_count() as u32)
        .unwrap_or(0);
    CameraSnapshot {
        driver_ready: s.owner_pid.is_some(),
        hw_uvc: s.hw_uvc,
        streaming: s.streaming_clients > 0,
        recording: s.recording,
        mirror_x: s.mirror_x,
        width: w,
        height: h,
        fps: s.fps,
        frame_seq: s.frame_seq,
        filter_id: s.filter_id as u32,
        res_mode: s.res_mode as u32,
        rec_frames,
        rec_elapsed_ms,
        device_name: s.device_name.clone(),
        last_saved_path: s.last_saved_path.clone(),
    }
}

pub fn grab_processed_frame(out_pixels: &mut [u32]) -> Result<(u32, u32, u32), &'static str> {
    let s = CAMERA_SVC.lock();
    let (dw, dh) = s.target_dims();
    let need = (dw as usize).saturating_mul(dh as usize);
    if out_pixels.len() < need {
        return Err("CAMERA: Output pixel buffer too small");
    }
    render_processed_into(
        &s.src_argb,
        s.src_w,
        s.src_h,
        dw,
        dh,
        s.mirror_x,
        s.filter_id,
        s.frame_seq,
        out_pixels,
    );
    Ok((dw, dh, s.frame_seq))
}

pub fn capture_photo() -> Result<String, &'static str> {
    let (frame, dw, dh) = {
        let s = CAMERA_SVC.lock();
        let (dw, dh) = s.target_dims();
        let mut frame = vec![0u32; (dw as usize) * (dh as usize)];
        render_processed_into(
            &s.src_argb,
            s.src_w,
            s.src_h,
            dw,
            dh,
            s.mirror_x,
            s.filter_id,
            s.frame_seq,
            &mut frame,
        );
        (frame, dw as usize, dh as usize)
    };

    let png = png_encode::encode_framebuffer_png(&frame, dw, PixelFormat::Bgr, 0, 0, dw, dh)
        .ok_or("CAMERA: PNG encoding failed")?;

    let home = crate::security::active_user().home_dir;
    let pic_dir = format!("{}/Pictures", home);
    let _ = fs::create_dir(&pic_dir);
    let dt = rtc::now_local();
    let mut out_path = format!(
        "{}/camera_{:04}{:02}{:02}_{:02}{:02}{:02}.png",
        pic_dir, dt.year, dt.month, dt.day, dt.hour, dt.minute, dt.second
    );
    if fs::read_file(&out_path).is_ok() {
        for n in 1..=99u32 {
            let cand = format!(
                "{}/camera_{:04}{:02}{:02}_{:02}{:02}{:02}_{}.png",
                pic_dir, dt.year, dt.month, dt.day, dt.hour, dt.minute, dt.second, n
            );
            if fs::read_file(&cand).is_err() {
                out_path = cand;
                break;
            }
        }
    }
    fs::write_file(&out_path, &png)?;
    CAMERA_SVC.lock().last_saved_path = out_path.clone();
    serial_println!("[CAMERA] Saved photo '{}' ({} bytes).", out_path, png.len());
    crate::ui::notifications::push(
        "Camera",
        &crate::i18n::tr("camera.photo_saved", "Photo Saved"),
        &out_path,
        crate::ui::notifications::NotifyTone::Success,
    );
    Ok(out_path)
}

pub fn start_video() -> Result<(), &'static str> {
    let mut s = CAMERA_SVC.lock();
    if s.recording {
        return Ok(());
    }
    s.recording = true;
    s.rec_start_tick = timer::ticks();
    s.rec_last_tick = 0;
    s.rec_writer = None;
    CAMERA_ACTIVE_FAST.store(true, Ordering::Release);
    serial_println!("[CAMERA] Video recording started (10 FPS MJPEG AVI).");
    Ok(())
}

pub fn stop_video() -> Result<String, &'static str> {
    let writer_opt = {
        let mut s = CAMERA_SVC.lock();
        if !s.recording {
            return Err("CAMERA: Not currently recording");
        }
        s.recording = false;
        if s.streaming_clients == 0 {
            CAMERA_ACTIVE_FAST.store(false, Ordering::Release);
        }
        s.rec_writer.take()
    };

    let Some(writer) = writer_opt else {
        return Err("CAMERA: Recording contained zero frames");
    };
    if writer.frame_count() == 0 {
        return Err("CAMERA: Recording contained zero frames");
    }
    let avi_bytes = writer.finish();

    let home = crate::security::active_user().home_dir;
    let vid_dir = format!("{}/Videos", home);
    let _ = fs::create_dir(&vid_dir);
    let dt = rtc::now_local();
    let mut out_path = format!(
        "{}/camera_{:04}{:02}{:02}_{:02}{:02}{:02}.avi",
        vid_dir, dt.year, dt.month, dt.day, dt.hour, dt.minute, dt.second
    );
    if fs::read_file(&out_path).is_ok() {
        for n in 1..=99u32 {
            let cand = format!(
                "{}/camera_{:04}{:02}{:02}_{:02}{:02}{:02}_{}.avi",
                vid_dir, dt.year, dt.month, dt.day, dt.hour, dt.minute, dt.second, n
            );
            if fs::read_file(&cand).is_err() {
                out_path = cand;
                break;
            }
        }
    }
    fs::write_file(&out_path, &avi_bytes)?;
    crate::video::invalidate_video_cache();
    CAMERA_SVC.lock().last_saved_path = out_path.clone();
    serial_println!("[CAMERA] Saved video '{}' ({} bytes).", out_path, avi_bytes.len());
    crate::ui::notifications::push(
        "Camera",
        &crate::i18n::tr("camera.video_saved", "Video Saved"),
        &out_path,
        crate::ui::notifications::NotifyTone::Success,
    );
    Ok(out_path)
}
