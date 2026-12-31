//! # Capture, Video, Audio, Image & Camera Syscalls (`kernel/src/arch/syscall/media.rs`)

use alloc::string::String;
use core::mem::size_of;

use artan_shared::{
    audio_op, camera_op, capture_cmd, image_op, video_op, AudioOpDesc, CameraOpDesc,
    CaptureActionDesc, CaptureConfigDesc, CaptureStatusDesc, ImageOpDesc, VideoOpDesc,
};

use crate::arch::idt::InterruptFrame;
use crate::memory::vmm;

use super::{
    require_cap, PreemptibleSyscallGuard, IMAGE_ANIM_CACHE, SYSCALL_ERR, SYS_AUDIO_OP,
    SYS_CAMERA_OP, SYS_CAPTURE_CTL, SYS_IMAGE_OP, SYS_VIDEO_OP,
};

pub(super) fn handle(f: &mut InterruptFrame) -> bool {
    if !matches!(f.rax, SYS_CAPTURE_CTL | SYS_VIDEO_OP | SYS_AUDIO_OP | SYS_IMAGE_OP | SYS_CAMERA_OP) {
        return false;
    }
    let _uac = crate::arch::UserAccessGuard::new();
    let arg0 = f.rdi;
    let arg1 = f.rsi;

    match f.rax {
        SYS_CAPTURE_CTL => {
            if arg0 != capture_cmd::STATUS
                && !require_cap(crate::security::AppCapabilities::VIDEO_CAPTURE, "SYS_CAPTURE_CTL")
            {
                f.rax = SYSCALL_ERR;
                return true;
            }
            use crate::ui::theme::Rect;
            use crate::video::{self, CaptureRequest};
            match arg0 {
                capture_cmd::STATUS => {
                    if !vmm::is_user_range_accessible(arg1, size_of::<CaptureStatusDesc>(), true) {
                        f.rax = SYSCALL_ERR;
                        return true;
                    }
                    let snap = video::snapshot_status();
                    let mut out = CaptureStatusDesc {
                        recording: if snap.recording { 1 } else { 0 },
                        selecting_region: if snap.selecting_region { 1 } else { 0 },
                        elapsed_ms: snap.elapsed_ms,
                        frame_count: snap.frame_count,
                        est_bytes: snap.est_bytes,
                        fps: snap.fps,
                        has_region: if snap.selected_region.is_some() { 1 } else { 0 },
                        region_x: snap.selected_region.map(|r| r.x).unwrap_or(0),
                        region_y: snap.selected_region.map(|r| r.y).unwrap_or(0),
                        region_w: snap.selected_region.map(|r| r.w).unwrap_or(0),
                        region_h: snap.selected_region.map(|r| r.h).unwrap_or(0),
                        last_is_video: if snap.last_saved_is_video { 1 } else { 0 },
                        last_path_len: 0,
                        last_path: [0u8; 128],
                    };
                    let pb = snap.last_saved_path.as_bytes();
                    let n = pb.len().min(128);
                    out.last_path[..n].copy_from_slice(&pb[..n]);
                    out.last_path_len = n as u32;
                    unsafe {
                        core::ptr::write_unaligned(arg1 as *mut CaptureStatusDesc, out);
                    }
                    f.rax = 0;
                }
                capture_cmd::TAKE_SCREENSHOT => {
                    let act = if arg1 != 0
                        && vmm::is_user_range_accessible(arg1, size_of::<CaptureActionDesc>(), false)
                    {
                        unsafe { core::ptr::read_unaligned(arg1 as *const CaptureActionDesc) }
                    } else {
                        CaptureActionDesc::default()
                    };
                    let hide = act.hide_self != 0;
                    if act.use_region != 0 {
                        let explicit = if act.w >= 8 && act.h >= 8 {
                            Some(Rect::new(act.x, act.y, act.w, act.h))
                        } else {
                            video::snapshot_status().selected_region
                        };
                        if let Some(r) = explicit {
                            video::queue_request(CaptureRequest::TakeScreenshot {
                                region: Some(r),
                                hide_capture_win: hide,
                            });
                        } else {
                            video::queue_request(CaptureRequest::SelectRegion {
                                after_action: 1,
                                fps: act.fps.clamp(4, 15),
                                hide_capture_win: hide,
                            });
                        }
                    } else {
                        video::queue_request(CaptureRequest::TakeScreenshot {
                            region: None,
                            hide_capture_win: hide,
                        });
                    }
                    f.rax = 0;
                }
                capture_cmd::START_RECORD => {
                    let act = if arg1 != 0
                        && vmm::is_user_range_accessible(arg1, size_of::<CaptureActionDesc>(), false)
                    {
                        unsafe { core::ptr::read_unaligned(arg1 as *const CaptureActionDesc) }
                    } else {
                        CaptureActionDesc {
                            fps: 8,
                            ..CaptureActionDesc::default()
                        }
                    };
                    let fps = if act.fps == 0 { 8 } else { act.fps.clamp(4, 15) };
                    if act.use_region != 0 {
                        let explicit = if act.w >= 8 && act.h >= 8 {
                            Some(Rect::new(act.x, act.y, act.w, act.h))
                        } else {
                            video::snapshot_status().selected_region
                        };
                        if let Some(r) = explicit {
                            video::queue_request(CaptureRequest::StartRecording {
                                region: Some(r),
                                fps,
                            });
                        } else {
                            video::queue_request(CaptureRequest::SelectRegion {
                                after_action: 2,
                                fps,
                                hide_capture_win: false,
                            });
                        }
                    } else {
                        video::queue_request(CaptureRequest::StartRecording { region: None, fps });
                    }
                    f.rax = 0;
                }
                capture_cmd::STOP_RECORD => {
                    video::queue_request(CaptureRequest::StopRecording);
                    f.rax = 0;
                }
                capture_cmd::SELECT_REGION => {
                    let act = if arg1 != 0
                        && vmm::is_user_range_accessible(arg1, size_of::<CaptureActionDesc>(), false)
                    {
                        unsafe { core::ptr::read_unaligned(arg1 as *const CaptureActionDesc) }
                    } else {
                        CaptureActionDesc::default()
                    };
                    let fps = if act.fps == 0 { 8 } else { act.fps.clamp(4, 15) };
                    video::queue_request(CaptureRequest::SelectRegion {
                        after_action: (act.auto_action as u8).min(2),
                        fps,
                        hide_capture_win: act.hide_self != 0,
                    });
                    f.rax = 0;
                }
                capture_cmd::CLEAR_REGION => {
                    video::clear_selected_region();
                    f.rax = 0;
                }
                capture_cmd::SET_CONFIG => {
                    if !vmm::is_user_range_accessible(arg1, size_of::<CaptureConfigDesc>(), false) {
                        f.rax = SYSCALL_ERR;
                        return true;
                    }
                    let cfg = unsafe { core::ptr::read_unaligned(arg1 as *const CaptureConfigDesc) };
                    let read_user_dir = |ptr: u64, len: u64| -> String {
                        let n = (len as usize).min(256);
                        if n == 0 || ptr == 0 || !vmm::is_user_range_accessible(ptr, n, false) {
                            return String::new();
                        }
                        let bytes = unsafe { core::slice::from_raw_parts(ptr as *const u8, n) };
                        core::str::from_utf8(bytes)
                            .map(String::from)
                            .unwrap_or_default()
                    };
                    let img_dir = read_user_dir(cfg.image_dir_ptr, cfg.image_dir_len);
                    let vid_dir = read_user_dir(cfg.video_dir_ptr, cfg.video_dir_len);
                    video::set_output_config(
                        cfg.image_format,
                        cfg.video_format,
                        cfg.jpeg_quality,
                        cfg.video_max_w,
                        &img_dir,
                        &vid_dir,
                    );
                    f.rax = 0;
                }
                _ => {
                    f.rax = SYSCALL_ERR;
                }
            }
        }
        SYS_VIDEO_OP => {
            let _irq = PreemptibleSyscallGuard::enter();
            if arg0 == video_op::DECODE_FRAME {
                crate::ui::notify_background_busy(300);
            }
            if !vmm::is_user_range_accessible(arg1, size_of::<VideoOpDesc>(), true) {
                f.rax = SYSCALL_ERR;
                return true;
            }
            let mut desc = unsafe { core::ptr::read_unaligned(arg1 as *const VideoOpDesc) };
            let plen = (desc.path_len as usize).min(256);
            if plen == 0 || !vmm::is_user_range_accessible(desc.path_ptr, plen, false) {
                f.rax = SYSCALL_ERR;
                return true;
            }
            let pbytes = unsafe { core::slice::from_raw_parts(desc.path_ptr as *const u8, plen) };
            let Ok(path_str) = core::str::from_utf8(pbytes) else {
                f.rax = SYSCALL_ERR;
                return true;
            };

            match arg0 {
                video_op::PROBE => {
                    match crate::video::probe_video_vfs(path_str) {
                        Ok(info) => {
                            desc.width = info.width;
                            desc.height = info.height;
                            desc.orig_width = info.width;
                            desc.orig_height = info.height;
                            desc.fps = info.fps;
                            desc.frame_count = info.frame_count;
                            desc.duration_ms = info.duration_ms;
                            desc.playable = if info.playable { 1 } else { 0 };
                            let cb = info.codec.as_bytes();
                            let cl = cb.len().min(16);
                            desc.codec.fill(0);
                            desc.codec[..cl].copy_from_slice(&cb[..cl]);
                            desc.codec_len = cl as u32;
                            unsafe {
                                core::ptr::write_unaligned(arg1 as *mut VideoOpDesc, desc);
                            }
                            f.rax = 0;
                        }
                        Err(_) => {
                            f.rax = SYSCALL_ERR;
                        }
                    }
                }
                video_op::DECODE_FRAME => {
                    let max_w = desc.max_w.clamp(16, 1280);
                    let max_h = desc.max_h.clamp(16, 720);
                    match crate::video::decode_video_frame_vfs(
                        path_str,
                        desc.frame_idx as usize,
                        max_w,
                        max_h,
                    ) {
                        Ok(img) => {
                            let need_px = (img.width as usize).saturating_mul(img.height as usize);
                            let byte_len = need_px.saturating_mul(4);
                            if (need_px as u64) > desc.out_pixels_cap
                                || desc.out_pixels_ptr == 0
                                || !vmm::is_user_range_accessible(desc.out_pixels_ptr, byte_len, true)
                            {
                                f.rax = SYSCALL_ERR;
                                return true;
                            }
                            unsafe {
                                core::ptr::copy_nonoverlapping(
                                    img.pixels.as_ptr(),
                                    desc.out_pixels_ptr as *mut u32,
                                    need_px,
                                );
                            }
                            desc.width = img.width;
                            desc.height = img.height;
                            desc.orig_width = img.orig_width;
                            desc.orig_height = img.orig_height;
                            unsafe {
                                core::ptr::write_unaligned(arg1 as *mut VideoOpDesc, desc);
                            }
                            f.rax = 0;
                        }
                        Err(_) => {
                            f.rax = SYSCALL_ERR;
                        }
                    }
                }
                _ => {
                    f.rax = SYSCALL_ERR;
                }
            }
        }
        SYS_AUDIO_OP => {
            if arg0 != audio_op::GET_ENDPOINTS
                && arg0 != audio_op::GET_MIXER
                && arg0 != audio_op::PLAY_STATE
                && !require_cap(crate::security::AppCapabilities::AUDIO, "SYS_AUDIO_OP")
            {
                f.rax = SYSCALL_ERR;
                return true;
            }
            if !vmm::is_user_range_accessible(arg1, size_of::<AudioOpDesc>(), true) {
                f.rax = SYSCALL_ERR;
                return true;
            }
            let mut desc = unsafe { core::ptr::read_unaligned(arg1 as *const AudioOpDesc) };
            let copy_tag = |src: &str, dst: &mut [u8]| -> u32 {
                let b = src.as_bytes();
                let n = b.len().min(dst.len());
                dst.fill(0);
                dst[..n].copy_from_slice(&b[..n]);
                n as u32
            };
            match arg0 {
                audio_op::PLAY_TONE => {
                    crate::drivers::audio::play_tone(desc.freq_hz, desc.duration_ms_req as u64);
                    f.rax = 0;
                }
                audio_op::PROBE | audio_op::PLAY_FILE => {
                    let plen = (desc.path_len as usize).min(256);
                    if plen == 0 || !vmm::is_user_range_accessible(desc.path_ptr, plen, false) {
                        f.rax = SYSCALL_ERR;
                        return true;
                    }
                    let pbytes =
                        unsafe { core::slice::from_raw_parts(desc.path_ptr as *const u8, plen) };
                    let Ok(path_str) = core::str::from_utf8(pbytes) else {
                        f.rax = SYSCALL_ERR;
                        return true;
                    };
                    let res = if arg0 == audio_op::PROBE {
                        crate::audio::probe_audio_vfs(path_str).map(|i| (i, 0u64))
                    } else {
                        crate::audio::play_audio_vfs(path_str)
                    };
                    match res {
                        Ok((info, frames)) => {
                            desc.sample_rate = info.sample_rate;
                            desc.channels = info.channels as u32;
                            desc.bits_per_sample = info.bits_per_sample as u32;
                            desc.bitrate_kbps = info.bitrate_kbps;
                            desc.duration_ms = info.duration_ms;
                            desc.frames_played = frames;
                            desc.playable = if info.playable { 1 } else { 0 };
                            desc.format_len = copy_tag(info.format.as_str(), &mut desc.format);
                            desc.codec_len = copy_tag(info.codec, &mut desc.codec);
                            desc.title_len = copy_tag(&info.title, &mut desc.title);
                            desc.artist_len = copy_tag(&info.artist, &mut desc.artist);
                            unsafe {
                                core::ptr::write_unaligned(arg1 as *mut AudioOpDesc, desc);
                            }
                            f.rax = 0;
                        }
                        Err(_) => {
                            f.rax = SYSCALL_ERR;
                        }
                    }
                }
                audio_op::GET_ENDPOINTS => {
                    let s = crate::drivers::audio::snapshot();
                    desc.param0 = (if s.hp_plugged { 1 } else { 0 })
                        | (if s.mic_present { 2 } else { 0 })
                        | (if s.mic_muted { 4 } else { 0 })
                        | (if s.mic_recording { 8 } else { 0 })
                        | (if s.spk_present { 16 } else { 0 });
                    desc.param1 = (if s.active_output_is_hp { 2 } else { 1 })
                        | ((s.output_mode as u32) << 8);
                    desc.param2 = (s.mic_volume as u32) | ((s.mic_peak_level as u32) << 8);
                    desc.param3 = (s.volume as u32) | ((if s.muted { 1 } else { 0 }) << 8);
                    unsafe {
                        core::ptr::write_unaligned(arg1 as *mut AudioOpDesc, desc);
                    }
                    f.rax = 0;
                }
                audio_op::GET_MIXER => {
                    let tbl = crate::drivers::audio::format_mixer_table();
                    let cap = (desc.out_cap as usize).min(4096);
                    let take = tbl.len().min(cap);
                    if take > 0 && !vmm::is_user_range_accessible(desc.out_ptr, take, true) {
                        f.rax = SYSCALL_ERR;
                    } else {
                        if take > 0 {
                            unsafe {
                                core::ptr::copy_nonoverlapping(
                                    tbl.as_ptr(),
                                    desc.out_ptr as *mut u8,
                                    take,
                                );
                            }
                        }
                        desc.out_len = take as u64;
                        unsafe {
                            core::ptr::write_unaligned(arg1 as *mut AudioOpDesc, desc);
                        }
                        f.rax = 0;
                    }
                }
                audio_op::SET_APP_VOL => {
                    let id = desc.param0;
                    let mut ok = true;
                    if desc.param1 <= 100 {
                        ok &= crate::drivers::audio::set_channel_volume(id, desc.param1 as u8);
                    }
                    if desc.param2 == 0 || desc.param2 == 1 {
                        ok &= crate::drivers::audio::set_channel_muted(id, desc.param2 != 0);
                    }
                    f.rax = if ok { 0 } else { SYSCALL_ERR };
                }
                audio_op::SET_OUTPUT => {
                    let mode = crate::drivers::audio::AudioOutputMode::from_u8(desc.param0 as u8);
                    crate::drivers::audio::set_output_mode(mode);
                    f.rax = 0;
                }
                audio_op::SET_MIC => {
                    if desc.param0 <= 100 {
                        crate::drivers::audio::set_mic_volume(desc.param0 as u8);
                    }
                    if desc.param1 == 0 || desc.param1 == 1 {
                        crate::drivers::audio::set_mic_muted(desc.param1 != 0);
                    }
                    f.rax = 0;
                }
                audio_op::MIC_START => {
                    crate::drivers::audio::start_mic_recording();
                    f.rax = 0;
                }
                audio_op::MIC_STOP => {
                    crate::drivers::audio::stop_mic_recording();
                    f.rax = 0;
                }
                audio_op::MIC_SAVE_WAV => {
                    let opt_path = if desc.path_len > 0 && desc.path_ptr != 0 {
                        let plen = (desc.path_len as usize).min(256);
                        if vmm::is_user_range_accessible(desc.path_ptr, plen, false) {
                            let pb = unsafe {
                                core::slice::from_raw_parts(desc.path_ptr as *const u8, plen)
                            };
                            core::str::from_utf8(pb).ok().map(String::from)
                        } else {
                            None
                        }
                    } else {
                        None
                    };
                    match crate::drivers::audio::save_mic_recording_wav(opt_path.as_deref()) {
                        Ok((saved, bytes_len)) => {
                            let cap = (desc.out_cap as usize).min(256);
                            let take = saved.len().min(cap);
                            if take > 0 && vmm::is_user_range_accessible(desc.out_ptr, take, true) {
                                unsafe {
                                    core::ptr::copy_nonoverlapping(
                                        saved.as_ptr(),
                                        desc.out_ptr as *mut u8,
                                        take,
                                    );
                                }
                                desc.out_len = take as u64;
                            } else {
                                desc.out_len = 0;
                            }
                            desc.frames_played = bytes_len as u64;
                            unsafe {
                                core::ptr::write_unaligned(arg1 as *mut AudioOpDesc, desc);
                            }
                            f.rax = 0;
                        }
                        Err(_) => {
                            f.rax = SYSCALL_ERR;
                        }
                    }
                }
                audio_op::STOP => {
                    let pid = crate::task::current_pid();
                    crate::drivers::audio::stop_app_playback(pid);
                    f.rax = 0;
                }
                audio_op::SET_PAUSE => {
                    let pid = crate::task::current_pid();
                    let ok = crate::drivers::audio::set_app_paused(pid, desc.param0 != 0);
                    f.rax = if ok { 0 } else { SYSCALL_ERR };
                }
                audio_op::PLAY_STATE => {
                    let pid = crate::task::current_pid();
                    let (active, paused, rem_ms) = crate::drivers::audio::app_playback_state(pid);
                    desc.param0 = (if active { 1 } else { 0 }) | (if paused { 2 } else { 0 });
                    desc.duration_ms = rem_ms as u64;
                    unsafe {
                        core::ptr::write_unaligned(arg1 as *mut AudioOpDesc, desc);
                    }
                    f.rax = 0;
                }
                _ => {
                    f.rax = SYSCALL_ERR;
                }
            }
        }
        SYS_IMAGE_OP => {
            let _irq = PreemptibleSyscallGuard::enter();
            if !vmm::is_user_range_accessible(arg1, size_of::<ImageOpDesc>(), true) {
                f.rax = SYSCALL_ERR;
                return true;
            }
            let mut desc = unsafe { core::ptr::read_unaligned(arg1 as *const ImageOpDesc) };
            let plen = (desc.path_len as usize).min(256);
            if plen == 0 || !vmm::is_user_range_accessible(desc.path_ptr, plen, false) {
                f.rax = SYSCALL_ERR;
                return true;
            }
            let pbytes = unsafe { core::slice::from_raw_parts(desc.path_ptr as *const u8, plen) };
            let Ok(path_str) = core::str::from_utf8(pbytes) else {
                f.rax = SYSCALL_ERR;
                return true;
            };
            let copy_fmt = |src: &str, dst: &mut [u8; 16]| -> u32 {
                let b = src.as_bytes();
                let n = b.len().min(16);
                dst.fill(0);
                dst[..n].copy_from_slice(&b[..n]);
                n as u32
            };

            match arg0 {
                image_op::PROBE => {
                    let mut cache = IMAGE_ANIM_CACHE.lock();
                    let need_load = match cache.as_ref() {
                        Some((p, _)) => p != path_str,
                        None => true,
                    };
                    if need_load {
                        drop(cache);
                        match crate::image::AnimatedImage::load_from_vfs(path_str) {
                            Ok(anim) => {
                                let mut c = IMAGE_ANIM_CACHE.lock();
                                *c = Some((String::from(path_str), anim));
                            }
                            Err(_) => {
                                f.rax = SYSCALL_ERR;
                                return true;
                            }
                        }
                        cache = IMAGE_ANIM_CACHE.lock();
                    }
                    if let Some((_, anim)) = cache.as_ref() {
                        let first = anim.frames.first();
                        desc.width = anim.width;
                        desc.height = anim.height;
                        desc.orig_width = first.map(|fr| fr.image.orig_width).unwrap_or(anim.width);
                        desc.orig_height = first.map(|fr| fr.image.orig_height).unwrap_or(anim.height);
                        desc.frame_count = anim.frames.len().max(1) as u32;
                        desc.delay_ms = first.map(|fr| fr.delay_ms).unwrap_or(0);
                        desc.has_alpha = first.map(|fr| if fr.image.has_alpha { 1 } else { 0 }).unwrap_or(0);
                        desc.format_len = copy_fmt(anim.format.as_str(), &mut desc.format);
                        unsafe {
                            core::ptr::write_unaligned(arg1 as *mut ImageOpDesc, desc);
                        }
                        f.rax = 0;
                    } else {
                        f.rax = SYSCALL_ERR;
                    }
                }
                image_op::DECODE | image_op::DECODE_ANIM_FRAME => {
                    let max_w = if desc.max_w == 0 { 1600 } else { desc.max_w.clamp(8, 1920) };
                    let max_h = if desc.max_h == 0 { 1000 } else { desc.max_h.clamp(8, 1080) };

                    if arg0 == image_op::DECODE {
                        let Ok(bytes) = crate::fs::read_file(path_str) else {
                            f.rax = SYSCALL_ERR;
                            return true;
                        };
                        let Ok(img) = crate::image::ImageBuffer::decode_bounded(&bytes, max_w, max_h) else {
                            f.rax = SYSCALL_ERR;
                            return true;
                        };
                        let need_px = (img.width as usize).saturating_mul(img.height as usize);
                        let byte_len = need_px.saturating_mul(4);
                        if (need_px as u64) > desc.out_pixels_cap
                            || desc.out_pixels_ptr == 0
                            || !vmm::is_user_range_accessible(desc.out_pixels_ptr, byte_len, true)
                        {
                            f.rax = SYSCALL_ERR;
                            return true;
                        }
                        unsafe {
                            core::ptr::copy_nonoverlapping(
                                img.pixels.as_ptr(),
                                desc.out_pixels_ptr as *mut u32,
                                need_px,
                            );
                        }
                        desc.width = img.width;
                        desc.height = img.height;
                        desc.orig_width = img.orig_width;
                        desc.orig_height = img.orig_height;
                        desc.frame_count = 1;
                        desc.delay_ms = 0;
                        desc.has_alpha = if img.has_alpha { 1 } else { 0 };
                        desc.format_len = copy_fmt(img.format.as_str(), &mut desc.format);
                        unsafe {
                            core::ptr::write_unaligned(arg1 as *mut ImageOpDesc, desc);
                        }
                        f.rax = 0;
                    } else {
                        // DECODE_ANIM_FRAME: uses single-slot cache for zero-reparse GIF/WebP animation.
                        let mut cache = IMAGE_ANIM_CACHE.lock();
                        let need_load = match cache.as_ref() {
                            Some((p, _)) => p != path_str,
                            None => true,
                        };
                        if need_load {
                            drop(cache);
                            match crate::image::AnimatedImage::load_from_vfs(path_str) {
                                Ok(anim) => {
                                    let mut c = IMAGE_ANIM_CACHE.lock();
                                    *c = Some((String::from(path_str), anim));
                                }
                                Err(_) => {
                                    f.rax = SYSCALL_ERR;
                                    return true;
                                }
                            }
                            cache = IMAGE_ANIM_CACHE.lock();
                        }
                        let Some((_, anim)) = cache.as_ref() else {
                            f.rax = SYSCALL_ERR;
                            return true;
                        };
                        if anim.frames.is_empty() {
                            f.rax = SYSCALL_ERR;
                            return true;
                        }
                        let fidx = (desc.frame_idx as usize) % anim.frames.len();
                        let fr = &anim.frames[fidx];
                        let delay_ms = fr.delay_ms;
                        let frame_count = anim.frames.len() as u32;
                        let fmt_str = anim.format.as_str();
                        let scaled = if fr.image.width > max_w || fr.image.height > max_h {
                            let (tw, th) = crate::image::fit_dimensions(
                                fr.image.width,
                                fr.image.height,
                                max_w,
                                max_h,
                            );
                            Some(fr.image.scale_smooth(tw, th))
                        } else {
                            None
                        };
                        let img = scaled.as_ref().unwrap_or(&fr.image);
                        let need_px = (img.width as usize).saturating_mul(img.height as usize);
                        let byte_len = need_px.saturating_mul(4);
                        if (need_px as u64) > desc.out_pixels_cap
                            || desc.out_pixels_ptr == 0
                            || !vmm::is_user_range_accessible(desc.out_pixels_ptr, byte_len, true)
                        {
                            f.rax = SYSCALL_ERR;
                            return true;
                        }
                        unsafe {
                            core::ptr::copy_nonoverlapping(
                                img.pixels.as_ptr(),
                                desc.out_pixels_ptr as *mut u32,
                                need_px,
                            );
                        }
                        desc.width = img.width;
                        desc.height = img.height;
                        desc.orig_width = img.orig_width;
                        desc.orig_height = img.orig_height;
                        desc.frame_count = frame_count;
                        desc.delay_ms = delay_ms;
                        desc.has_alpha = if img.has_alpha { 1 } else { 0 };
                        desc.format_len = copy_fmt(fmt_str, &mut desc.format);
                        unsafe {
                            core::ptr::write_unaligned(arg1 as *mut ImageOpDesc, desc);
                        }
                        f.rax = 0;
                    }
                }
                _ => {
                    f.rax = SYSCALL_ERR;
                }
            }
        }
        SYS_CAMERA_OP => {
            if arg0 != camera_op::STATUS {
                let (_, _, caps) = crate::task::current_task_security();
                if !caps.has(crate::security::AppCapabilities::CAMERA)
                    && !caps.has(crate::security::AppCapabilities::VIDEO_CAPTURE)
                    && !require_cap(crate::security::AppCapabilities::CAMERA, "SYS_CAMERA_OP")
                {
                    f.rax = SYSCALL_ERR;
                    return true;
                }
            }
            if !vmm::is_user_range_accessible(arg1, size_of::<CameraOpDesc>(), true) {
                f.rax = SYSCALL_ERR;
                return true;
            }
            let mut desc = unsafe { core::ptr::read_unaligned(arg1 as *const CameraOpDesc) };
            let write_text = |d: &mut CameraOpDesc, s: &str| {
                let cap = (d.out_text_cap as usize).min(256);
                let take = s.len().min(cap);
                if take > 0 && vmm::is_user_range_accessible(d.out_text_ptr, take, true) {
                    unsafe {
                        core::ptr::copy_nonoverlapping(
                            s.as_ptr(),
                            d.out_text_ptr as *mut u8,
                            take,
                        );
                    }
                    d.out_text_len = take as u64;
                } else {
                    d.out_text_len = 0;
                }
            };
            let ok = match arg0 {
                camera_op::STATUS => {
                    let s = crate::drivers::camera::snapshot();
                    desc.width = s.width;
                    desc.height = s.height;
                    desc.fps = s.fps;
                    desc.frame_seq = s.frame_seq;
                    desc.filter_id = s.filter_id;
                    desc.res_mode = s.res_mode;
                    desc.rec_frames = s.rec_frames;
                    desc.rec_elapsed_ms = s.rec_elapsed_ms;
                    desc.flags = (if s.driver_ready { 1 } else { 0 })
                        | (if s.hw_uvc { 2 } else { 0 })
                        | (if s.streaming { 4 } else { 0 })
                        | (if s.recording { 8 } else { 0 })
                        | (if s.mirror_x { 16 } else { 0 });
                    let dn = s.device_name.as_bytes();
                    let n = dn.len().min(desc.device_name.len());
                    desc.device_name.fill(0);
                    desc.device_name[..n].copy_from_slice(&dn[..n]);
                    desc.device_name_len = n as u32;
                    write_text(&mut desc, &s.last_saved_path);
                    true
                }
                camera_op::OPEN => {
                    crate::drivers::camera::open_session();
                    true
                }
                camera_op::CLOSE => {
                    crate::drivers::camera::close_session();
                    true
                }
                camera_op::GRAB_FRAME => {
                    let cap_px = (desc.out_pixels_cap as usize).min(640 * 480);
                    let byte_len = cap_px.saturating_mul(4);
                    if cap_px == 0
                        || desc.out_pixels_ptr == 0
                        || !vmm::is_user_range_accessible(desc.out_pixels_ptr, byte_len, true)
                    {
                        false
                    } else {
                        let out_slice = unsafe {
                            core::slice::from_raw_parts_mut(desc.out_pixels_ptr as *mut u32, cap_px)
                        };
                        match crate::drivers::camera::grab_processed_frame(out_slice) {
                            Ok((w, h, seq)) => {
                                desc.width = w;
                                desc.height = h;
                                desc.frame_seq = seq;
                                true
                            }
                            Err(_) => false,
                        }
                    }
                }
                camera_op::CAPTURE_PHOTO => match crate::drivers::camera::capture_photo() {
                    Ok(path) => {
                        write_text(&mut desc, &path);
                        true
                    }
                    Err(_) => false,
                },
                camera_op::START_VIDEO => crate::drivers::camera::start_video().is_ok(),
                camera_op::STOP_VIDEO => match crate::drivers::camera::stop_video() {
                    Ok(path) => {
                        write_text(&mut desc, &path);
                        true
                    }
                    Err(_) => false,
                },
                camera_op::SET_CONFIG => {
                    crate::drivers::camera::set_config(
                        desc.res_mode,
                        (desc.flags & 16) != 0,
                        desc.filter_id,
                    );
                    true
                }
                _ => false,
            };
            if ok {
                unsafe {
                    core::ptr::write_unaligned(arg1 as *mut CameraOpDesc, desc);
                }
                f.rax = 0;
            } else {
                f.rax = SYSCALL_ERR;
            }
        }
        _ => return false,
    }
    true
}
