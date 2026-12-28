//! # System Telemetry, Startup Persistence & Formatting (`src/data/system_store.rs`)

use alloc::format;
use alloc::string::String;

use libartan::query_hw;
use libartan_ui::IconId;

use crate::models::monitor_model::HardwareMeta;

impl HardwareMeta {
    pub fn probe() -> Self {
        let mut cpu_brand = String::from("x86_64 SMP Processor");
        let hw0 = query_hw(0);
        for line in hw0.lines() {
            if let Some(v) = line.trim().strip_prefix("CPU Brand:") {
                let s = v.trim();
                if !s.is_empty() {
                    cpu_brand = String::from(s);
                }
            }
        }

        let mut gpu_name = String::from("UEFI GOP Framebuffer");
        let mut display_res = String::from("1280x720");
        let mut display_backend = String::from("UEFI GOP");
        let mut display_hz = String::from("60 Hz");
        let hw2 = query_hw(2);
        for line in hw2.lines() {
            let t = line.trim();
            if let Some(v) = t.strip_prefix("GPU:") {
                let s = v.trim();
                if !s.is_empty() {
                    gpu_name = String::from(s);
                }
            } else if let Some(v) = t.strip_prefix("Display:") {
                let first = v.split('|').next().unwrap_or("").trim();
                if let Some((res_part, rest)) = first.split_once('@') {
                    let r = res_part.trim();
                    if !r.is_empty() {
                        display_res = String::from(r);
                    }
                    if let Some((hz, tail)) = rest.split_once('(') {
                        let hz_clean = hz.trim();
                        if !hz_clean.is_empty() {
                            display_hz = String::from(hz_clean);
                        }
                        let bk = tail.trim_end_matches(')').trim();
                        if !bk.is_empty() {
                            display_backend = String::from(bk);
                        }
                    }
                }
            }
        }

        let mut disk_model = String::from("AFS (ARTAN_OS) • AHCI SATA");
        let hw3 = query_hw(3);
        for line in hw3.lines() {
            let t = line.trim();
            if t.starts_with("[AHCI]") || t.starts_with("[NVMe]") || t.starts_with("[ATA]") {
                disk_model = String::from(t);
                break;
            }
        }

        Self {
            cpu_brand,
            gpu_name,
            display_res,
            display_backend,
            display_hz,
            disk_model,
        }
    }
}

pub fn format_ram_pair(used_kib: u64, total_kib: u64) -> String {
    if total_kib >= 1024 * 1024 {
        let u10 = (used_kib * 10) / (1024 * 1024);
        let t10 = ((total_kib * 10) / (1024 * 1024)).max(1);
        format!("{}.{}/{}.{} GB", u10 / 10, u10 % 10, t10 / 10, t10 % 10)
    } else {
        let u_mb = used_kib / 1024;
        let t_mb = (total_kib / 1024).max(1);
        format!("{}/{} MB", u_mb, t_mb)
    }
}

pub fn format_tenths_pct(tenths: u16) -> String {
    let clamped = tenths.min(1000);
    format!("{}.{}%", clamped / 10, clamped % 10)
}


pub fn service_icon(cls: &str) -> IconId {
    match cls {
        "Shell" => IconId::ArtanLogo,
        "Network" => IconId::Network,
        "USB" => IconId::Usb,
        "Audio" => IconId::Audio,
        "Bluetooth" => IconId::Bluetooth,
        "Power" => IconId::Battery,
        "Display" => IconId::Display,
        "Storage" => IconId::Disk,
        _ => IconId::DeviceManager,
    }
}

