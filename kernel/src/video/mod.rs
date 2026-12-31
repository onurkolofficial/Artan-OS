//! # Artan OS Multi-Format Video Engine & Screen Capture Service (`kernel/src/video/mod.rs`)
//!
//! Zero-dependency `#![no_std]` video codec suite & screen recording service:
//! - **Playable Decoders:** `.avi` (`MJPG` & uncompressed `BI_RGB` 24/32-bit),
//!   `.mjpeg` / `.mjpg`, `.y4m` (`YUV4MPEG2` 4:2:0 / 4:4:4), and `.artvid` (Artan Native RLE).
//! - **Container Metadata Probers:** `.mp4` / `.mov` / `.m4v` (ISO BMFF) and `.mkv` / `.webm` (EBML).
//! - **Native Encoder:** Standards-compliant **RIFF AVI (`MJPG` + `idx1`)** screen recorder
//!   saving directly to `/Artan/Users/<user>/Videos/recording_YYYYMMDD_HHMMSS.avi`.
//! - **Capture Coordinator:** Thread-safe state shared between `SYS_CAPTURE_CTL`,
//!   Ring 3 `capture.artapp`, `ArtanDesktop` region selector, and Top Panel `● REC` indicator.

pub mod avi;
pub mod containers;
pub mod y4m;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use crate::drivers::{rtc, timer};
use crate::fs;
use crate::serial_println;
use crate::sync::IrqSpinLock;
use crate::image::ImageBuffer;
use crate::ui::theme::Rect;

/// Recognized video container formats in Artan OS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoFormat {
    Avi,
    Mjpeg,
    Y4m,
    ArtVid,
    Mp4,
    Webm,
    Mkv,
}

impl VideoFormat {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Avi => "AVI",
            Self::Mjpeg => "MJPEG",
            Self::Y4m => "YUV4MPEG2",
            Self::ArtVid => "ARTVID",
            Self::Mp4 => "MP4/MOV",
            Self::Webm => "WebM",
            Self::Mkv => "MKV",
        }
    }
}

/// Probed metadata returned for any video file.
#[derive(Debug, Clone, Copy)]
pub struct VideoInfo {
    pub format: VideoFormat,
    pub codec: &'static str,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub frame_count: u32,
    pub duration_ms: u64,
    pub playable: bool,
}

/// Returns `true` if `name` has a recognized Artan OS video file extension.
pub fn is_video_extension(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    low.ends_with(".avi")
        || low.ends_with(".mp4")
        || low.ends_with(".mkv")
        || low.ends_with(".webm")
        || low.ends_with(".mov")
        || low.ends_with(".m4v")
        || low.ends_with(".mjpeg")
        || low.ends_with(".mjpg")
        || low.ends_with(".y4m")
        || low.ends_with(".artvid")
}

/// Detects format from magic bytes (falling back to filename extension) and returns [`VideoInfo`].
pub fn probe_video(bytes: &[u8], name_hint: &str) -> Result<VideoInfo, &'static str> {
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"AVI " {
        return avi::probe_avi(bytes);
    }
    if bytes.len() >= 10 && bytes.starts_with(b"YUV4MPEG2 ") {
        return y4m::probe_y4m(bytes);
    }
    if bytes.len() >= 8 && &bytes[0..8] == b"ARTVID01" {
        return containers::probe_artvid(bytes);
    }
    if bytes.len() >= 12 && &bytes[4..8] == b"ftyp" {
        return containers::probe_mp4(bytes);
    }
    if bytes.len() >= 4 && &bytes[0..4] == &[0x1A, 0x45, 0xDF, 0xA3] {
        return containers::probe_ebml(bytes);
    }
    if bytes.len() >= 4 && bytes[0] == 0xFF && bytes[1] == 0xD8 {
        return containers::probe_mjpeg(bytes);
    }

    let low = name_hint.to_ascii_lowercase();
    if low.ends_with(".avi") {
        avi::probe_avi(bytes)
    } else if low.ends_with(".y4m") {
        y4m::probe_y4m(bytes)
    } else if low.ends_with(".artvid") {
        containers::probe_artvid(bytes)
    } else if low.ends_with(".mjpeg") || low.ends_with(".mjpg") {
        containers::probe_mjpeg(bytes)
    } else if low.ends_with(".mp4") || low.ends_with(".mov") || low.ends_with(".m4v") {
        containers::probe_mp4(bytes)
    } else if low.ends_with(".mkv") || low.ends_with(".webm") {
        containers::probe_ebml(bytes)
    } else {
        Err("Unrecognized video format")
    }
}

/// Decodes video frame `frame_idx` scaled cleanly to fit within `max_w x max_h`.
pub fn decode_video_frame(
    bytes: &[u8],
    name_hint: &str,
    frame_idx: usize,
    max_w: u32,
    max_h: u32,
) -> Result<ImageBuffer, &'static str> {
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"AVI " {
        return avi::decode_avi_frame(bytes, frame_idx, max_w, max_h);
    }
    if bytes.len() >= 10 && bytes.starts_with(b"YUV4MPEG2 ") {
        return y4m::decode_y4m_frame(bytes, frame_idx, max_w, max_h);
    }
    if bytes.len() >= 8 && &bytes[0..8] == b"ARTVID01" {
        return containers::decode_artvid_frame(bytes, frame_idx, max_w, max_h);
    }
    if bytes.len() >= 4 && bytes[0] == 0xFF && bytes[1] == 0xD8 {
        return containers::decode_mjpeg_frame(bytes, frame_idx, max_w, max_h);
    }
    let _ = name_hint;
    Err("Container metadata supported, frame codec not playable yet")
}

// ---------------------------------------------------------------------------
// Single-slot RAM cache for smooth multi-frame playback without repeated FAT reads
// ---------------------------------------------------------------------------

struct VideoFileCache {
    path: String,
    bytes: Vec<u8>,
}

static VIDEO_CACHE: IrqSpinLock<Option<VideoFileCache>> = IrqSpinLock::new(None);

fn with_cached_video<R>(
    path: &str,
    f: impl FnOnce(&[u8]) -> Result<R, &'static str>,
) -> Result<R, &'static str> {
    {
        let cache = VIDEO_CACHE.lock();
        if let Some(c) = cache.as_ref() {
            if c.path == path {
                return f(&c.bytes);
            }
        }
    }
    let bytes = fs::read_file(path)?;
    let res = f(&bytes);
    if res.is_ok() {
        *VIDEO_CACHE.lock() = Some(VideoFileCache {
            path: String::from(path),
            bytes,
        });
    }
    res
}

/// Invalidates the RAM video playback cache (called after saving a newly recorded video).
pub fn invalidate_video_cache() {
    *VIDEO_CACHE.lock() = None;
}

/// Probes a video stored in VFS using the RAM playback cache.
pub fn probe_video_vfs(path: &str) -> Result<VideoInfo, &'static str> {
    with_cached_video(path, |bytes| probe_video(bytes, path))
}

/// Decodes a single video frame from a VFS video file using the RAM playback cache.
pub fn decode_video_frame_vfs(
    path: &str,
    frame_idx: usize,
    max_w: u32,
    max_h: u32,
) -> Result<ImageBuffer, &'static str> {
    with_cached_video(path, |bytes| decode_video_frame(bytes, path, frame_idx, max_w, max_h))
}

// ---------------------------------------------------------------------------
// Global Screen Capture & Screen Recorder Service (`capture.artapp` + Kernel UI)
// ---------------------------------------------------------------------------

/// Maximum recording duration safety cap (~600 frames or ~20 MiB RAM).
const MAX_RECORD_FRAMES: usize = 600;
const MAX_RECORD_BYTES: usize = 20 * 1024 * 1024;

/// Pending high-level action requested by `capture.artapp`, `shell`, or hotkeys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureRequest {
    None,
    TakeScreenshot {
        region: Option<Rect>,
        hide_capture_win: bool,
    },
    StartRecording {
        region: Option<Rect>,
        fps: u32,
    },
    StopRecording,
    SelectRegion {
        /// `0` = save region only, `1` = auto-screenshot on release, `2` = auto-record on release.
        after_action: u8,
        fps: u32,
        hide_capture_win: bool,
    },
}

#[derive(Debug, Clone)]
pub struct CaptureOutputConfig {
    pub image_format: u32,
    pub video_format: u32,
    pub jpeg_quality: u8,
    pub video_max_w: usize,
    pub image_dir: String,
    pub video_dir: String,
}

impl CaptureOutputConfig {
    const fn default_const() -> Self {
        Self {
            image_format: artan_shared::capture_img_fmt::PNG,
            video_format: artan_shared::capture_vid_fmt::AVI,
            jpeg_quality: 88,
            video_max_w: 640,
            image_dir: String::new(),
            video_dir: String::new(),
        }
    }
}

struct CaptureServiceState {
    recording: bool,
    selecting_region: bool,
    select_after_action: u8,
    select_fps: u32,
    select_hide_capture: bool,
    selected_region: Option<Rect>,
    record_region: Option<Rect>,
    record_fps: u32,
    record_start_tick: u64,
    last_frame_tick: u64,
    writer: Option<avi::AviWriter>,
    last_saved_path: String,
    last_saved_is_video: bool,
    pending: CaptureRequest,
    output_cfg: CaptureOutputConfig,
}

impl CaptureServiceState {
    const fn new() -> Self {
        Self {
            recording: false,
            selecting_region: false,
            select_after_action: 0,
            select_fps: 8,
            select_hide_capture: true,
            selected_region: None,
            record_region: None,
            record_fps: 8,
            record_start_tick: 0,
            last_frame_tick: 0,
            writer: None,
            last_saved_path: String::new(),
            last_saved_is_video: false,
            pending: CaptureRequest::None,
            output_cfg: CaptureOutputConfig::default_const(),
        }
    }
}

fn sanitize_dir(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() || !trimmed.starts_with('/') {
        return String::new();
    }
    for seg in trimmed.split('/') {
        if seg == ".." {
            return String::new();
        }
    }
    String::from(trimmed)
}

/// Ensures every directory prefix of an absolute VFS path exists.
pub fn ensure_dir_recursive(path: &str) {
    let trimmed = path.trim().trim_end_matches('/');
    if trimmed.is_empty() || !trimmed.starts_with('/') {
        return;
    }
    let mut cur = String::new();
    for seg in trimmed.split('/') {
        if seg.is_empty() {
            continue;
        }
        cur.push('/');
        cur.push_str(seg);
        let _ = fs::create_dir(&cur);
    }
}

/// Updates output format, quality, resolution, and save directories for screenshots & recordings.
pub fn set_output_config(
    image_format: u32,
    video_format: u32,
    jpeg_quality: u32,
    video_max_w: u32,
    image_dir: &str,
    video_dir: &str,
) {
    let mut s = CAPTURE_SVC.lock();
    s.output_cfg.image_format = image_format.min(artan_shared::capture_img_fmt::BMP);
    s.output_cfg.video_format = video_format.min(artan_shared::capture_vid_fmt::MJPEG);
    s.output_cfg.jpeg_quality = if jpeg_quality == 0 {
        88
    } else {
        jpeg_quality.clamp(50, 98) as u8
    };
    s.output_cfg.video_max_w = if video_max_w == 0 {
        640
    } else {
        video_max_w.clamp(480, 1280) as usize
    };
    s.output_cfg.image_dir = sanitize_dir(image_dir);
    s.output_cfg.video_dir = sanitize_dir(video_dir);
}

/// Returns a cloned snapshot of the active screen capture output configuration.
pub fn output_config() -> CaptureOutputConfig {
    CAPTURE_SVC.lock().output_cfg.clone()
}

static CAPTURE_SVC: IrqSpinLock<CaptureServiceState> = IrqSpinLock::new(CaptureServiceState::new());
static IS_RECORDING_FAST: AtomicBool = AtomicBool::new(false);
static REC_ELAPSED_SECS_FAST: AtomicU32 = AtomicU32::new(0);

/// Fast lock-free check used by `PanelManager` to render the Top Bar `● REC` pill.
#[inline]
pub fn is_recording() -> bool {
    IS_RECORDING_FAST.load(Ordering::Relaxed)
}

/// Fast lock-free elapsed recording seconds for the Top Bar `● REC MM:SS` pill.
#[inline]
pub fn recording_elapsed_secs() -> u32 {
    REC_ELAPSED_SECS_FAST.load(Ordering::Relaxed)
}

/// Snapshot returned to Ring 3 via `SYS_CAPTURE_CTL (CAPTURE_CMD_STATUS)`.
#[derive(Clone)]
pub struct CaptureSnapshot {
    pub recording: bool,
    pub selecting_region: bool,
    pub elapsed_ms: u32,
    pub frame_count: u32,
    pub est_bytes: u32,
    pub fps: u32,
    pub selected_region: Option<Rect>,
    pub last_saved_path: String,
    pub last_saved_is_video: bool,
}

pub fn snapshot_status() -> CaptureSnapshot {
    let s = CAPTURE_SVC.lock();
    let now = timer::ticks();
    let elapsed_ms = if s.recording {
        now.saturating_sub(s.record_start_tick).saturating_mul(10) as u32
    } else {
        0
    };
    let (frame_count, est_bytes) = match &s.writer {
        Some(w) => (w.frame_count() as u32, w.estimated_bytes() as u32),
        None => (0, 0),
    };
    CaptureSnapshot {
        recording: s.recording,
        selecting_region: s.selecting_region,
        elapsed_ms,
        frame_count,
        est_bytes,
        fps: s.record_fps,
        selected_region: s.selected_region,
        last_saved_path: s.last_saved_path.clone(),
        last_saved_is_video: s.last_saved_is_video,
    }
}

pub fn queue_request(req: CaptureRequest) {
    let mut s = CAPTURE_SVC.lock();
    s.pending = req;
    crate::ui::request_redraw();
}

pub fn clear_selected_region() {
    CAPTURE_SVC.lock().selected_region = None;
}

pub fn set_selecting_region(active: bool, after_action: u8, fps: u32, hide_capture: bool) {
    let mut s = CAPTURE_SVC.lock();
    s.selecting_region = active;
    s.select_after_action = after_action;
    s.select_fps = fps.clamp(4, 15);
    s.select_hide_capture = hide_capture;
}

/// Called by `ArtanDesktop` when the user finishes (or cancels) an interactive region drag.
/// Returns a follow-up [`CaptureRequest`] if the selection was triggered directly by Capture/Record.
pub fn finish_region_selection(rect: Option<Rect>) -> CaptureRequest {
    let mut s = CAPTURE_SVC.lock();
    s.selecting_region = false;
    let Some(r) = rect else {
        return CaptureRequest::None;
    };
    s.selected_region = Some(r);
    match s.select_after_action {
        1 => CaptureRequest::TakeScreenshot {
            region: Some(r),
            hide_capture_win: s.select_hide_capture,
        },
        2 => CaptureRequest::StartRecording {
            region: Some(r),
            fps: s.select_fps,
        },
        _ => CaptureRequest::None,
    }
}

pub fn take_pending_request() -> CaptureRequest {
    let mut s = CAPTURE_SVC.lock();
    let req = s.pending;
    s.pending = CaptureRequest::None;
    req
}

pub fn record_saved_file(path: &str, is_video: bool) {
    let mut s = CAPTURE_SVC.lock();
    s.last_saved_path = String::from(path);
    s.last_saved_is_video = is_video;
}

/// Begins a new RIFF AVI MJPEG screen recording session.
pub fn begin_recording(region: Option<Rect>, fps: u32, now_tick: u64) {
    let mut s = CAPTURE_SVC.lock();
    s.recording = true;
    s.record_region = region;
    s.record_fps = fps.clamp(4, 15);
    s.record_start_tick = now_tick;
    s.last_frame_tick = 0; // force immediate frame 0 capture
    s.writer = None; // initialized on first encoded frame with exact even dimensions
    IS_RECORDING_FAST.store(true, Ordering::Release);
    REC_ELAPSED_SECS_FAST.store(0, Ordering::Relaxed);
    serial_println!("[REC] Screen recording started (fps={}, region={:?}).", s.record_fps, region);
}

/// Checks whether it is time to capture the next recording frame (`Some(region_opt)` if due).
pub fn due_recording_frame(now_tick: u64) -> Option<Option<Rect>> {
    let s = CAPTURE_SVC.lock();
    if !s.recording {
        return None;
    }
    let elapsed_secs = (now_tick.saturating_sub(s.record_start_tick) / 100) as u32;
    REC_ELAPSED_SECS_FAST.store(elapsed_secs, Ordering::Relaxed);

    let step_ticks = (100 / s.record_fps.max(1) as u64).max(6);
    if s.last_frame_tick == 0 || now_tick.saturating_sub(s.last_frame_tick) >= step_ticks {
        Some(s.record_region)
    } else {
        None
    }
}

/// Appends an encoded JPEG frame to the active AVI recording. Returns `true` if safety cap hit (auto-stop).
pub fn push_recorded_frame(jpg: Vec<u8>, w: usize, h: usize, now_tick: u64) -> bool {
    let mut s = CAPTURE_SVC.lock();
    if !s.recording {
        return false;
    }
    s.last_frame_tick = now_tick;
    let fps = s.record_fps;
    let writer = s
        .writer
        .get_or_insert_with(|| avi::AviWriter::new(w as u32, h as u32, fps));
    writer.push_jpeg_frame(jpg);
    writer.frame_count() >= MAX_RECORD_FRAMES || writer.estimated_bytes() >= MAX_RECORD_BYTES
}

/// Finalizes the active screen recording and writes it as `.avi` or `.mjpeg` into the configured folder.
pub fn finish_and_save_recording() -> Result<(String, usize, usize), &'static str> {
    let (writer_opt, cfg) = {
        let mut s = CAPTURE_SVC.lock();
        if !s.recording {
            return Err("No active screen recording");
        }
        s.recording = false;
        IS_RECORDING_FAST.store(false, Ordering::Release);
        REC_ELAPSED_SECS_FAST.store(0, Ordering::Relaxed);
        (s.writer.take(), s.output_cfg.clone())
    };

    let Some(writer) = writer_opt else {
        return Err("Recording contained zero frames");
    };
    let frame_count = writer.frame_count();
    if frame_count == 0 {
        return Err("Recording contained zero frames");
    }
    let (out_bytes, ext) = if cfg.video_format == artan_shared::capture_vid_fmt::MJPEG {
        (writer.finish_mjpeg(), "mjpeg")
    } else {
        (writer.finish(), "avi")
    };

    let home = crate::security::active_user().home_dir;
    let vid_dir = if cfg.video_dir.is_empty() {
        format!("{}/Videos", home)
    } else {
        cfg.video_dir
    };
    ensure_dir_recursive(&vid_dir);
    let dt = rtc::now_local();
    let mut out_path = format!(
        "{}/recording_{:04}{:02}{:02}_{:02}{:02}{:02}.{}",
        vid_dir, dt.year, dt.month, dt.day, dt.hour, dt.minute, dt.second, ext
    );
    if fs::read_file(&out_path).is_ok() {
        for n in 1..=99u32 {
            let cand = format!(
                "{}/recording_{:04}{:02}{:02}_{:02}{:02}{:02}_{}.{}",
                vid_dir, dt.year, dt.month, dt.day, dt.hour, dt.minute, dt.second, n, ext
            );
            if fs::read_file(&cand).is_err() {
                out_path = cand;
                break;
            }
        }
    }

    fs::write_file(&out_path, &out_bytes)?;
    invalidate_video_cache();
    record_saved_file(&out_path, true);
    serial_println!(
        "[REC] Saved '{}' ({} frames, {} bytes).",
        out_path,
        frame_count,
        out_bytes.len()
    );
    Ok((out_path, frame_count, out_bytes.len()))
}
