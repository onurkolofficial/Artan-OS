use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan::{exec_shell, query_hw};

use crate::models::device_model::{
    DetailLiveState, DeviceSection, HardwareKind, HardwareOverview, DISPLAY_MODES,
};

pub fn query_category(cat: u64) -> String {
    query_hw(cat)
}

pub fn query_services_raw() -> String {
    exec_shell("service list")
}

fn push_unique_line(out: &mut Vec<String>, line: &str) {
    let t = line.trim();
    if t.is_empty() {
        return;
    }
    if !out.iter().any(|x| x == t) {
        out.push(String::from(t));
    }
}

fn is_storage_line(low: &str) -> bool {
    low.starts_with("[ahci")
        || low.starts_with("[nvme")
        || low.starts_with("[sata")
        || low.starts_with("[ata")
        || low.starts_with("[ide")
        || low.starts_with("[disk")
        || low.contains("virtio-blk")
        || low.contains("mass storage")
}

fn is_usb_line(low: &str) -> bool {
    low.starts_with("[usb") || low.starts_with("input:") || low.starts_with("- ")
}

/// Loads live hardware inventory lines filtered cleanly for a single-topic [`DeviceSection`].
pub fn load_section_lines(sec: DeviceSection) -> Vec<String> {
    let mut out = Vec::new();
    match sec {
        DeviceSection::Overview => {}
        DeviceSection::Cpu => {
            let raw = query_category(0);
            for line in raw.lines().map(str::trim).filter(|l| !l.is_empty()) {
                let low = line.to_ascii_lowercase();
                if !low.starts_with("battery:") && !low.starts_with("power:") {
                    push_unique_line(&mut out, line);
                }
            }
        }
        DeviceSection::Power => {
            let raw = query_category(0);
            for line in raw.lines().map(str::trim).filter(|l| !l.is_empty()) {
                let low = line.to_ascii_lowercase();
                if low.starts_with("battery:")
                    || low.starts_with("power:")
                    || low.contains("acpi")
                    || low.contains("thermal")
                {
                    push_unique_line(&mut out, line);
                }
            }
            for cmd in ["acpi", "thermal"] {
                let res = exec_shell(cmd);
                for line in res.lines().map(str::trim).filter(|l| !l.is_empty()) {
                    let low = line.to_ascii_lowercase();
                    if !low.starts_with("unknown") && !low.starts_with("usage:") {
                        push_unique_line(&mut out, line);
                    }
                }
            }
        }
        DeviceSection::Network => {
            let raw = query_category(1);
            for line in raw.lines().map(str::trim).filter(|l| !l.is_empty()) {
                let low = line.to_ascii_lowercase();
                if low.starts_with("ethernet:")
                    || low.starts_with("mac:")
                    || low.starts_with("wi-fi:")
                    || low.starts_with("wifi:")
                    || low.starts_with("ipv4:")
                    || low.starts_with("net:")
                    || low.contains("nic")
                {
                    push_unique_line(&mut out, line);
                }
            }
        }
        DeviceSection::Bluetooth => {
            let raw = query_category(1);
            for line in raw.lines().map(str::trim).filter(|l| !l.is_empty()) {
                let low = line.to_ascii_lowercase();
                if low.contains("bluetooth") || low.contains("hci") {
                    push_unique_line(&mut out, line);
                }
            }
            let bt = exec_shell("bt list");
            for line in bt.lines().map(str::trim).filter(|l| !l.is_empty()) {
                let low = line.to_ascii_lowercase();
                if !low.starts_with("unknown") && !low.starts_with("usage:") {
                    push_unique_line(&mut out, line);
                }
            }
        }
        DeviceSection::Audio => {
            let raw = query_category(1);
            for line in raw.lines().map(str::trim).filter(|l| !l.is_empty()) {
                let low = line.to_ascii_lowercase();
                if low.starts_with("audio")
                    || low.starts_with("microphone")
                    || low.starts_with("mic")
                    || low.contains("codec")
                    || low.contains("hda")
                    || low.contains("ac'97")
                {
                    push_unique_line(&mut out, line);
                }
            }
        }
        DeviceSection::Display => {
            let raw = query_category(2);
            for line in raw.lines().map(str::trim).filter(|l| !l.is_empty()) {
                let low = line.to_ascii_lowercase();
                if low.starts_with("display:")
                    || low.starts_with("monitor:")
                    || low.starts_with("gop:")
                    || low.starts_with("framebuffer:")
                {
                    push_unique_line(&mut out, line);
                }
            }
        }
        DeviceSection::Gpu => {
            let raw2 = query_category(2);
            for line in raw2.lines().map(str::trim).filter(|l| !l.is_empty()) {
                let low = line.to_ascii_lowercase();
                if low.starts_with("gpu:") || low.contains("vga") || low.contains("3d ") {
                    push_unique_line(&mut out, line);
                }
            }
            let raw3 = query_category(3);
            for line in raw3.lines().map(str::trim).filter(|l| !l.is_empty()) {
                let low = line.to_ascii_lowercase();
                if low.contains("vga")
                    || low.contains("display controller")
                    || low.contains("gpu")
                    || low.contains("virtio-gpu")
                    || low.contains("bga")
                {
                    push_unique_line(&mut out, line);
                }
            }
        }
        DeviceSection::Camera => {
            let raw = query_category(2);
            for line in raw.lines().map(str::trim).filter(|l| !l.is_empty()) {
                let low = line.to_ascii_lowercase();
                if low.starts_with("camera:") || low.contains("uvc") || low.contains("webcam") {
                    push_unique_line(&mut out, line);
                }
            }
            let cam = exec_shell("camera status");
            for line in cam.lines().map(str::trim).filter(|l| !l.is_empty()) {
                let low = line.to_ascii_lowercase();
                if !low.starts_with("unknown") && !low.starts_with("usage:") {
                    push_unique_line(&mut out, line);
                }
            }
        }
        DeviceSection::Storage => {
            let raw = query_category(3);
            for line in raw.lines().map(str::trim).filter(|l| !l.is_empty()) {
                let low = line.to_ascii_lowercase();
                if is_storage_line(&low) {
                    push_unique_line(&mut out, line);
                }
            }
        }
        DeviceSection::Usb => {
            let raw3 = query_category(3);
            for line in raw3.lines().map(str::trim).filter(|l| !l.is_empty()) {
                let low = line.to_ascii_lowercase();
                if low.starts_with("[usb") || low.contains("xhci") || low.contains("uhci") {
                    push_unique_line(&mut out, line);
                }
            }
            let raw2 = query_category(2);
            let mut in_input_block = false;
            for line in raw2.lines() {
                let t = line.trim();
                if t.is_empty() {
                    continue;
                }
                let low = t.to_ascii_lowercase();
                if low.starts_with("input:") {
                    in_input_block = true;
                    push_unique_line(&mut out, t);
                } else if in_input_block && (line.starts_with("  -") || t.starts_with("- ")) {
                    let clean = t.trim_start_matches('-').trim();
                    push_unique_line(&mut out, &format!("USB HID: {}", clean));
                } else {
                    in_input_block = false;
                }
            }
        }
        DeviceSection::Pci => {
            let raw = query_category(3);
            for line in raw.lines().map(str::trim).filter(|l| !l.is_empty()) {
                let low = line.to_ascii_lowercase();
                if !is_usb_line(&low) && !low.starts_with("[drv") && !low.starts_with("drivers:") {
                    push_unique_line(&mut out, line);
                }
            }
        }
        DeviceSection::Drivers => {
            let raw = query_services_raw();
            for line in raw.lines().map(str::trim).filter(|l| l.starts_with('[')) {
                if !line.contains("artan.desktop") && !line.contains("artan.shell") {
                    push_unique_line(&mut out, line);
                }
            }
        }
    }
    out
}

fn parse_first_int_after(haystack: &str, key: &str) -> Option<i32> {
    let idx = haystack.find(key)?;
    let rest = &haystack[idx + key.len()..];
    let digits: String = rest
        .trim_start_matches(|c: char| c == ' ' || c == '=' || c == ':')
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse::<i32>().ok()
}

/// Probes live kernel hardware settings & supplementary telemetry for the full-window Detail Page.
pub fn probe_detail_state(kind: HardwareKind) -> DetailLiveState {
    let mut st = DetailLiveState::default();
    match kind {
        HardwareKind::Cpu => {
            for cmd in ["thermal", "acpi"] {
                let out = exec_shell(cmd);
                for l in out.lines().map(str::trim).filter(|l| !l.is_empty()) {
                    let low = l.to_ascii_lowercase();
                    if !low.starts_with("unknown") && !low.starts_with("usage:") {
                        push_unique_line(&mut st.extra_lines, l);
                    }
                }
            }
        }
        HardwareKind::Power => {
            let c0 = query_category(0);
            let bat = exec_shell("battery");
            let combined = format!("{}\n{}", c0, bat);
            let low = combined.to_ascii_lowercase();
            if low.contains("saver") {
                st.power_profile = 0;
            } else if low.contains("performance") {
                st.power_profile = 2;
            } else {
                st.power_profile = 1;
            }
            for cmd in ["thermal", "acpi"] {
                let out = exec_shell(cmd);
                for l in out.lines().map(str::trim).filter(|l| !l.is_empty()) {
                    let ll = l.to_ascii_lowercase();
                    if !ll.starts_with("unknown") && !ll.starts_with("usage:") {
                        push_unique_line(&mut st.extra_lines, l);
                    }
                }
            }
        }
        HardwareKind::Network => {
            let wf = exec_shell("wifi");
            let low = wf.to_ascii_lowercase();
            st.wifi_enabled =
                low.contains("on") || low.contains("enabled") || low.contains("connected") || !low.contains("off");
            for l in wf.lines().map(str::trim).filter(|l| !l.is_empty()) {
                let ll = l.to_ascii_lowercase();
                if !ll.starts_with("unknown") && !ll.starts_with("usage:") {
                    push_unique_line(&mut st.extra_lines, l);
                }
            }
        }
        HardwareKind::Bluetooth => {
            let c1 = query_category(1);
            let bt = exec_shell("bt list");
            let low = format!("{}\n{}", c1, bt).to_ascii_lowercase();
            st.bt_enabled =
                low.contains("powered") || low.contains("ready") || low.contains("on") || !low.contains("off");
            for l in bt.lines().map(str::trim).filter(|l| !l.is_empty()) {
                let ll = l.to_ascii_lowercase();
                if !ll.starts_with("unknown") && !ll.starts_with("usage:") {
                    push_unique_line(&mut st.extra_lines, l);
                }
            }
        }
        HardwareKind::Audio => {
            let c1 = query_category(1);
            let au = exec_shell("audio");
            let combined = format!("{}\n{}", c1, au);
            let low = combined.to_ascii_lowercase();
            if let Some(v) = parse_first_int_after(&low, "vol=")
                .or_else(|| parse_first_int_after(&low, "volume:"))
                .or_else(|| parse_first_int_after(&low, "volume "))
            {
                st.audio_vol = v.clamp(0, 100);
            }
            st.audio_muted = low.contains("mute=yes")
                || low.contains("mute=on")
                || low.contains("muted=true")
                || low.contains("muted: yes");
            if low.contains("headphone") {
                st.audio_output = 2;
            } else if low.contains("speaker") {
                st.audio_output = 1;
            } else {
                st.audio_output = 0;
            }
            if let Some(mv) = parse_first_int_after(&low, "micvol=")
                .or_else(|| parse_first_int_after(&low, "mic vol"))
            {
                st.mic_vol = mv.clamp(0, 100);
            }
            st.mic_enabled = !(low.contains("mic=off") || low.contains("mic: off") || low.contains("mic muted"));
            for l in au.lines().map(str::trim).filter(|l| !l.is_empty()) {
                let ll = l.to_ascii_lowercase();
                if !ll.starts_with("unknown") && !ll.starts_with("usage:") {
                    push_unique_line(&mut st.extra_lines, l);
                }
            }
        }
        HardwareKind::Display => {
            let c2 = query_category(2);
            let disp = exec_shell("display");
            let combined = format!("{}\n{}", c2, disp);
            let low = combined.to_ascii_lowercase();
            if let Some(b) = parse_first_int_after(&low, "brightness=")
                .or_else(|| parse_first_int_after(&low, "brightness:"))
                .or_else(|| parse_first_int_after(&low, "brightness "))
            {
                st.disp_brightness = b.clamp(40, 100);
            }
            st.disp_night = low.contains("night=on")
                || low.contains("night=yes")
                || low.contains("night light: on")
                || low.contains("night=true");
            for (idx, mode) in DISPLAY_MODES.iter().enumerate() {
                if combined.contains(mode) {
                    st.disp_mode_idx = idx;
                    break;
                }
            }
            for l in disp.lines().map(str::trim).filter(|l| !l.is_empty()) {
                let ll = l.to_ascii_lowercase();
                if !ll.starts_with("unknown") && !ll.starts_with("usage:") {
                    push_unique_line(&mut st.extra_lines, l);
                }
            }
        }
        HardwareKind::Camera => {
            let cam = exec_shell("camera status");
            for l in cam.lines().map(str::trim).filter(|l| !l.is_empty()) {
                let ll = l.to_ascii_lowercase();
                if !ll.starts_with("unknown") && !ll.starts_with("usage:") {
                    push_unique_line(&mut st.extra_lines, l);
                }
            }
        }
        HardwareKind::Usb | HardwareKind::Input => {
            let kbd = exec_shell("kbd");
            let low = kbd.to_ascii_lowercase();
            if low.contains("tr-f") || low.contains("trf") {
                st.kbd_idx = 1;
            } else if low.contains("us") || low.contains("qwerty (us)") {
                st.kbd_idx = 2;
            } else {
                st.kbd_idx = 0;
            }
            let usb = exec_shell("usb");
            for l in usb.lines().map(str::trim).filter(|l| !l.is_empty()) {
                let ll = l.to_ascii_lowercase();
                if !ll.starts_with("unknown") && !ll.starts_with("usage:") {
                    push_unique_line(&mut st.extra_lines, l);
                }
            }
        }
        HardwareKind::Storage | HardwareKind::Gpu | HardwareKind::Pci | HardwareKind::Driver => {}
    }
    st
}

/// Parses a single kernel telemetry or `.artdrv` status line into structured `(Key, Value)` pairs
/// for the Hardware Inspector and Detail Page.
pub fn parse_properties(raw: &str) -> Vec<(String, String)> {
    let trimmed = raw.trim();
    let mut out: Vec<(String, String)> = Vec::new();
    if trimmed.is_empty() {
        return out;
    }

    if trimmed.starts_with('[') {
        if let Some((tag_part, rest)) = trimmed.split_once(']') {
            let tag = tag_part.trim_start_matches('[').trim();
            if !tag.is_empty() {
                out.push((String::from("Category"), String::from(tag)));
            }
            let r = rest.trim();
            if let Some((left, at_addr)) = r.rsplit_once('@') {
                if !left.trim().is_empty() {
                    out.push((String::from("Device"), String::from(left.trim())));
                }
                if !at_addr.trim().is_empty() {
                    out.push((String::from("Bus Address"), String::from(at_addr.trim())));
                }
            } else if !r.is_empty() {
                out.push((String::from("Details"), String::from(r)));
            }
        }
    }

    for (idx, seg) in trimmed.split('|').enumerate() {
        let s = seg.trim();
        if s.is_empty() {
            continue;
        }
        if idx == 0 && trimmed.starts_with('[') {
            continue;
        }
        if let Some((k, v)) = s.split_once(':') {
            let kt = k.trim();
            let vt = v.trim();
            if !kt.is_empty() && !vt.is_empty() && !kt.contains('=') {
                let kv_tokens: Vec<(&str, &str)> = vt
                    .split_whitespace()
                    .filter_map(|tok| tok.split_once('='))
                    .collect();
                if kv_tokens.len() >= 2 {
                    for (tk, tv) in kv_tokens {
                        out.push((String::from(tk.trim()), String::from(tv.trim())));
                    }
                } else {
                    out.push((String::from(kt), String::from(vt)));
                }
                continue;
            }
        }
        if let Some((k, v)) = s.split_once('=') {
            let kt = k.trim();
            let vt = v.trim();
            if !kt.is_empty() && !vt.is_empty() {
                out.push((String::from(kt), String::from(vt)));
                continue;
            }
        }
        out.push((String::from("Info"), String::from(s)));
    }

    if let Some(b0) = trimmed.rfind('[') {
        if let Some(b1) = trimmed[b0 + 1..].find(']') {
            let inner = &trimmed[b0 + 1..b0 + 1 + b1];
            if inner.len() == 9 && inner.as_bytes()[4] == b':' {
                out.push((String::from("PCI ID"), String::from(inner)));
            }
        }
    }

    out
}

/// Builds a live 12-category hardware summary snapshot for the Overview Dashboard.
pub fn build_overview() -> HardwareOverview {
    let mut ov = HardwareOverview::default();

    // Cat 0: CPU & Power
    let c0 = query_category(0);
    for line in c0.lines().map(str::trim).filter(|l| !l.is_empty()) {
        ov.total_entries += 1;
        if let Some(v) = line.strip_prefix("CPU Brand:") {
            ov.cpu_brand = String::from(v.trim());
        } else if let Some(v) = line.strip_prefix("CPU Vendor:") {
            if ov.cpu_brand.is_empty() {
                ov.cpu_brand = String::from(v.trim());
            }
        } else if let Some(v) = line.strip_prefix("SMP Cores:") {
            ov.cpu_cores = String::from(v.trim());
        } else if let Some(v) = line.strip_prefix("Battery:") {
            ov.battery_summary = String::from(v.trim());
        }
    }

    // Cat 1: Network, Bluetooth & Audio
    let c1 = query_category(1);
    for line in c1.lines().map(str::trim).filter(|l| !l.is_empty()) {
        ov.total_entries += 1;
        if let Some(v) = line.strip_prefix("Ethernet:") {
            ov.net_summary = String::from(v.trim());
            ov.net_online = v.contains("Link=UP");
        } else if let Some(v) = line.strip_prefix("Bluetooth HCI:") {
            ov.bt_summary = String::from(v.trim());
            let low = v.to_ascii_lowercase();
            ov.bt_ready = low.contains("ready") || low.contains("powered") || low.contains("on");
        } else if let Some(v) = line.strip_prefix("Audio:") {
            ov.audio_summary = String::from(v.trim());
        } else if let Some(v) = line.strip_prefix("Microphone:") {
            ov.mic_summary = String::from(v.trim());
        }
    }

    // Cat 2: Display, GPU, Camera & Input
    let c2 = query_category(2);
    for line in c2.lines().map(str::trim).filter(|l| !l.is_empty()) {
        ov.total_entries += 1;
        if let Some(v) = line.strip_prefix("Display:") {
            ov.display_summary = String::from(v.trim());
        } else if let Some(v) = line.strip_prefix("GPU:") {
            ov.gpu_count += 1;
            if ov.gpu_summary.is_empty() {
                ov.gpu_summary = String::from(v.trim());
            }
        } else if let Some(v) = line.strip_prefix("Camera:") {
            ov.camera_summary = String::from(v.trim());
            ov.camera_ready = v.contains("Ready=Yes");
        } else if let Some(v) = line.strip_prefix("Input:") {
            if ov.usb_summary.is_empty() {
                ov.usb_summary = String::from(v.trim());
            }
        }
    }

    // Cat 3: Storage, USB & PCI
    let c3 = query_category(3);
    for line in c3.lines().map(str::trim).filter(|l| !l.is_empty()) {
        ov.total_entries += 1;
        let low = line.to_ascii_lowercase();
        if is_storage_line(&low) {
            ov.storage_count += 1;
            if ov.storage_summary.is_empty() {
                ov.storage_summary = String::from(line);
            }
        } else if low.starts_with("[usb") {
            ov.usb_count += 1;
            if ov.usb_summary.is_empty() {
                ov.usb_summary = String::from(line);
            }
        } else {
            ov.pci_count += 1;
        }
    }

    // Drivers (.artdrv)
    let svcs = query_services_raw();
    for line in svcs.lines().map(str::trim).filter(|l| l.starts_with('[')) {
        if let Some((_, rest)) = line.split_once(']') {
            let mut toks = rest.split_whitespace();
            let Some(id) = toks.next() else {
                continue;
            };
            if id == "artan.desktop" || id == "artan.shell" {
                continue;
            }
            ov.drivers_total += 1;
            let state = toks.next().unwrap_or("");
            if state.eq_ignore_ascii_case("Running") {
                ov.drivers_running += 1;
            }
        }
    }

    ov
}

/// Builds a complete multi-category hardware & driver inventory report for clipboard export.
pub fn build_full_report() -> String {
    let mut out = String::from("=== Artan OS Hardware & Driver Inventory ===\n\n");
    let sections = [
        (DeviceSection::Cpu, "[Processor]"),
        (DeviceSection::Power, "[Power & Thermal]"),
        (DeviceSection::Network, "[Network]"),
        (DeviceSection::Bluetooth, "[Bluetooth]"),
        (DeviceSection::Audio, "[Audio & Microphone]"),
        (DeviceSection::Display, "[Display]"),
        (DeviceSection::Gpu, "[GPU]"),
        (DeviceSection::Camera, "[Camera]"),
        (DeviceSection::Storage, "[Storage]"),
        (DeviceSection::Usb, "[USB & Input]"),
        (DeviceSection::Pci, "[PCI Bus]"),
        (DeviceSection::Drivers, "[Modular .artdrv Drivers]"),
    ];
    for (sec, hdr) in sections {
        out.push_str(hdr);
        out.push('\n');
        let lines = load_section_lines(sec);
        for l in lines {
            out.push_str(&l);
            out.push('\n');
        }
        out.push('\n');
    }
    out
}
