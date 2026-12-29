//! # Hardware, Diagnostics, Driver & Service Shell Commands (`kernel/src/shell/hw_cmds.rs`)

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;
use core::sync::atomic::Ordering;

use crate::framebuffer::RgbColor;
use crate::fs;
use crate::memory::{heap, pmm};
use crate::serial_println;
use crate::task;

use super::{resolve_path, ShellSink, SinkWriter, LAST_EXIT_CODE};

pub(super) fn try_exec(
    cmd: &str,
    rest: &str,
    sink: &mut dyn ShellSink,
    blocking_fg: bool,
) -> Option<Option<u64>> {
    let _ = blocking_fg;
    let text_primary = RgbColor::new(230, 237, 243);
    let ok_green = RgbColor::new(63, 185, 80);
    let dir_cyan = RgbColor::new(88, 166, 255);
    let warn_amber = RgbColor::new(210, 153, 34);
    let _ = (text_primary, ok_green, dir_cyan, warn_amber);

    match cmd {
        "dmesg" | "klog" => {
            let mut parts = rest.split_whitespace();
            match parts.next() {
                None => {
                    let log = crate::serial::klog_snapshot(None);
                    if log.is_empty() {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "(kernel log ring buffer is empty)");
                    } else {
                        sink.set_color(text_primary);
                        sink.write_text(&log);
                        if !log.ends_with('\n') {
                            sink.write_text("\n");
                        }
                    }
                }
                Some("stats") => {
                    let (used, cap, total) = crate::serial::klog_stats();
                    sink.set_color(dir_cyan);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Kernel Log Ring Buffer (dmesg): {} / {} bytes buffered ({} lifetime bytes)",
                        used, cap, total
                    );
                }
                Some("clear") => {
                    crate::serial::klog_clear();
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Cleared in-memory kernel log buffer.");
                }
                Some("-n") => {
                    if let Some(n) = parts.next().and_then(|s| s.parse::<usize>().ok()) {
                        let log = crate::serial::klog_snapshot(Some(n));
                        sink.set_color(text_primary);
                        sink.write_text(&log);
                        if !log.is_empty() && !log.ends_with('\n') {
                            sink.write_text("\n");
                        }
                    } else {
                        LAST_EXIT_CODE.store(2, Ordering::Relaxed);
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: dmesg [N | -n N | stats | clear]");
                    }
                }
                Some(arg) => {
                    if let Ok(n) = arg.parse::<usize>() {
                        let log = crate::serial::klog_snapshot(Some(n));
                        sink.set_color(text_primary);
                        sink.write_text(&log);
                        if !log.is_empty() && !log.ends_with('\n') {
                            sink.write_text("\n");
                        }
                    } else {
                        LAST_EXIT_CODE.store(2, Ordering::Relaxed);
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: dmesg [N | -n N | stats | clear]");
                    }
                }
            }
        }
        "selftest" => {
            sink.set_color(dir_cyan);
            let _ = writeln!(
                SinkWriter(sink),
                "Running Artan OS on-demand kernel self-tests (Crypto + AFS + Vault + Script)..."
            );
            let crypto_rep = crate::crypto::run_self_tests();
            let (afs_ok, vault_ok) = crate::fs::run_storage_selftests();
            let script_ok = crate::script::self_test();
            let all_ok = crypto_rep.all_ok() && afs_ok && vault_ok && script_ok;
            sink.set_color(if all_ok { ok_green } else { warn_amber });
            let _ = writeln!(
                SinkWriter(sink),
                "Self-Test Summary: {}",
                if all_ok { "ALL PASS" } else { "FAILED" }
            );
            sink.set_color(text_primary);
            let _ = writeln!(SinkWriter(sink), "  Crypto (RFC/NIST) : {}", crypto_rep.all_ok());
            let _ = writeln!(SinkWriter(sink), "  AFS Filesystem    : {}", afs_ok);
            let _ = writeln!(SinkWriter(sink), "  Artan Vault       : {}", vault_ok);
            let _ = writeln!(SinkWriter(sink), "  Script Engine     : {}", script_ok);
        }
        "mem" => {
            task::reap_zombies();
            let p = pmm::stats();
            let h = heap::stats();
            let free_mib = (p.free_frames * 4096) / (1024 * 1024);

            sink.set_color(text_primary);
            let _ = writeln!(
                SinkWriter(sink),
                "PMM  : {} / {} free ({} used, {} tracked, {} MiB)",
                p.free_frames, p.usable_frames, p.used_frames, p.tracked_frames, free_mib
            );
            let _ = writeln!(
                SinkWriter(sink),
                "Heap : {} B used, {} KiB free / {} KiB ({} allocs)",
                h.used_bytes,
                h.free_bytes / 1024,
                h.total_bytes / 1024,
                h.active_allocations
            );
            serial_println!(
                "[MEM] PMM free={}/{} (used={}), Heap used={}B",
                p.free_frames,
                p.usable_frames,
                p.used_frames,
                h.used_bytes
            );
        }
        "heaptest" => {
            let before = heap::stats();
            let peak_bytes;
            let peak_allocs;
            let sample_text: String;

            {
                let mut items: Vec<String> = Vec::with_capacity(8);
                for i in 1..=8 {
                    items.push(format!("block#{}", i));
                }
                let matrix = Box::new([42u64; 32]);
                sample_text = format!("{} + box[0]={}", items[7], matrix[0]);

                let mid = heap::stats();
                peak_bytes = mid.used_bytes;
                peak_allocs = mid.active_allocations;
            }
            drop(sample_text);

            let after = heap::stats();
            let clean = after.used_bytes == before.used_bytes;

            sink.set_color(if clean { ok_green } else { warn_amber });
            let _ = writeln!(
                SinkWriter(sink),
                "Heap test {}: peak={} B ({} allocs) -> after={} B",
                if clean { "OK" } else { "LEAK" },
                peak_bytes,
                peak_allocs,
                after.used_bytes
            );
        }
        "cpuinfo" | "smp" => {
            if cmd == "smp" && rest.trim().eq_ignore_ascii_case("ping") {
                let (acked, expected) = crate::drivers::apic::dispatch_smp_ping();
                sink.set_color(ok_green);
                let _ = writeln!(
                    SinkWriter(sink),
                    "SMP IPI Broadcast: {}/{} AP core(s) acknowledged wakeup IPI (Vector 0xFE).",
                    acked,
                    expected
                );
            }
            let c = crate::drivers::cpu::info();
            let s = crate::drivers::apic::snapshot();
            sink.set_color(ok_green);
            let _ = writeln!(SinkWriter(sink), "CPU     : {} ({})", c.brand, c.vendor);
            sink.set_color(text_primary);
            let _ = writeln!(
                SinkWriter(sink),
                "SMP     : {}/{} core(s) online | APIC IDs: {:?} | Self-Test={}",
                s.online_cores,
                s.total_cores,
                c.apic_ids,
                if s.smp_self_test_ok { "OK" } else { "PARTIAL" }
            );
            let _ = writeln!(
                SinkWriter(sink),
                "IRQ/Clk : {} | BSP=APIC#{} | LAPIC=0x{:x} ({} Hz, {} ticks/10ms) | IOAPIC=0x{:x} ({})",
                if s.apic_active { "Local APIC + I/O APIC" } else { "Legacy 8259A PIC" },
                s.bsp_apic_id,
                c.lapic_base_phys,
                s.lapic_timer_hz,
                s.lapic_ticks_10ms,
                c.ioapic_base_phys,
                if s.ioapic_active { "Active" } else { "Off" }
            );
            let _ = writeln!(
                SinkWriter(sink),
                "HPET    : {} | Base=0x{:x} ({} MHz) | Monotonic={} ms",
                if s.hpet_active { "Active" } else { "Unavailable (PIT fallback)" },
                c.hpet_base_phys,
                s.hpet_freq_mhz,
                crate::drivers::apic::hpet_ns() / 1_000_000
            );
            let _ = writeln!(
                SinkWriter(sink),
                "Flags   : SSE2={} SSE4.2={} AVX={} APIC={} x2APIC={} RDRAND={} HV={}",
                c.has_sse2, c.has_sse42, c.has_avx, c.has_apic, c.has_x2apic, c.has_rdrand, c.has_hypervisor
            );
            let sched_per_cpu = task::per_cpu_sched_stats();
            for p in &s.per_cpu {
                sink.set_color(if p.online { dir_cyan } else { warn_amber });
                let (rq, disp, steals) = sched_per_cpu
                    .iter()
                    .find(|x| x.0 == p.cpu_index)
                    .map(|x| (x.1, x.2, x.3))
                    .unwrap_or((0, 0, 0));
                let _ = writeln!(
                    SinkWriter(sink),
                    "  Core #{} ({}) | APIC ID={} | {} | TimerTicks={} | IPI={} | RQ={} | Disp={} | Steals={}",
                    p.cpu_index,
                    if p.is_bsp { "BSP" } else { "AP " },
                    p.apic_id,
                    if p.online { "ONLINE" } else { "OFFLINE" },
                    p.timer_ticks,
                    p.ipi_jobs,
                    rq,
                    disp,
                    steals
                );
            }
        }
        "crashes" => {
            let total = crate::crash::total_app_crashes();
            sink.set_color(dir_cyan);
            let _ = writeln!(
                SinkWriter(sink),
                "Crash Reports ({} captured since boot, dir={}):",
                total,
                crate::crash::CRASH_LOG_DIR
            );
            match fs::list_dir(crate::crash::CRASH_LOG_DIR) {
                Ok(entries) => {
                    let crash_files: Vec<_> = entries
                        .into_iter()
                        .filter(|e| crate::crash::is_crash_log_file(&e.name))
                        .collect();
                    if crash_files.is_empty() {
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "  (no saved crash logs)");
                    } else {
                        for ent in crash_files {
                            sink.set_color(text_primary);
                            let _ = writeln!(
                                SinkWriter(sink),
                                "  {:<32} ({} B)",
                                ent.name,
                                ent.size
                            );
                        }
                    }
                }
                Err(_) => {
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "  (no saved crash logs)");
                }
            }
        }
        "bt" => {
            let mut it = rest.split_whitespace();
            match it.next() {
                None | Some("list") => {
                    let s = crate::drivers::bluetooth::snapshot();
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Bluetooth: {} | Guc={} | Gorunur={} | Eslesmis={}",
                        s.controller_name,
                        s.powered,
                        s.discoverable,
                        s.devices.len()
                    );
                    for d in s.devices {
                        let _ = writeln!(SinkWriter(sink), "  - {} [{}] ({}) bagli={}", d.name, d.address, d.kind, d.connected);
                    }
                }
                Some("on") => {
                    crate::drivers::bluetooth::set_powered(true);
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Bluetooth acildi.");
                }
                Some("off") => {
                    crate::drivers::bluetooth::set_powered(false);
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Bluetooth kapatildi.");
                }
                Some("discoverable") | Some("disc") => {
                    let cur = crate::drivers::bluetooth::snapshot().discoverable;
                    let next = match it.next() {
                        Some(arg) => crate::constants::parse_bool_flag(arg).unwrap_or(!cur),
                        None => !cur,
                    };
                    crate::drivers::bluetooth::set_discoverable(next);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Bluetooth discoverable: {}",
                        if next { "On" } else { "Off" }
                    );
                }
                Some("pair") => {
                    let name = it.next().unwrap_or("Artan-Headset");
                    crate::drivers::bluetooth::pair_device(name, "A4:7A:00:13:C0:01", "Audio");
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Bluetooth aygiti eslestirildi: {}", name);
                }
                Some("autoconnect") => {
                    let cur = crate::drivers::bluetooth::snapshot().auto_reconnect;
                    let next = it
                        .next()
                        .and_then(crate::constants::parse_bool_flag)
                        .unwrap_or(!cur);
                    crate::drivers::bluetooth::set_auto_reconnect(next);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Bluetooth auto-reconnect: {}",
                        if next { "On" } else { "Off" }
                    );
                }
                Some("profile") => {
                    let prof = it.next().unwrap_or("a2dp");
                    crate::drivers::bluetooth::set_audio_profile(prof);
                    let s = crate::drivers::bluetooth::snapshot();
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Bluetooth audio profile: {}", s.audio_profile);
                }
                Some("clear") => {
                    crate::drivers::bluetooth::clear_devices();
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Paired Bluetooth device cache cleared.");
                }
                _ => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "Kullanim: bt [list | on | off | discoverable | pair <ad> | autoconnect | profile <a2dp|hfp> | clear]");
                }
            }
        }
        "battery" | "power" => {
            if rest.is_empty() {
                let s = crate::drivers::battery::snapshot();
                sink.set_color(ok_green);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Guc: {} | Sarj: {}% | ACPI EC={} | AML Bat={} | Profil: {}",
                    if s.ac_online { "AC Adaptor" } else { "Batarya" },
                    s.percent,
                    s.ec_detected,
                    s.has_aml_battery,
                    s.profile.label()
                );
                sink.set_color(text_primary);
                if s.design_cap_mwh > 0 || s.voltage_mv > 0 {
                    let _ = writeln!(
                        SinkWriter(sink),
                        "  AML Battery: {}/{} mWh | {} mV | rate={} mW",
                        s.remaining_cap_mwh,
                        s.design_cap_mwh,
                        s.voltage_mv,
                        s.rate_mw
                    );
                }
                if let Some(dc) = s.temp_decic {
                    let _ = writeln!(
                        SinkWriter(sink),
                        "  Thermal    : {}.{} C ({} ACPI zone(s))",
                        dc / 10,
                        (dc.abs()) % 10,
                        s.thermal_zones
                    );
                } else {
                    let _ = writeln!(
                        SinkWriter(sink),
                        "  ACPI AML   : {} table(s), {} device(s), {} thermal zone(s)",
                        s.acpi_tables,
                        s.acpi_devices,
                        s.thermal_zones
                    );
                }
            } else if let Some(p) = crate::drivers::battery::PowerProfile::from_str(rest) {
                crate::drivers::battery::set_profile(p);
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "Power profile: {}", p.label());
            } else {
                sink.set_color(warn_amber);
                let _ = writeln!(SinkWriter(sink), "Kullanim: power [performance | balanced | powersaver]");
            }
        }
        "acpi" => {
            let a = crate::drivers::acpi_aml::snapshot();
            sink.set_color(dir_cyan);
            let _ = writeln!(
                SinkWriter(sink),
                "ACPI AML Subsystem (PM Profile: {} | EC: 0x{:X}/0x{:X} alive={}):",
                crate::drivers::acpi_aml::pm_profile_label(a.pm_profile),
                a.ec_cmd_port,
                a.ec_data_port,
                a.ec_responding
            );
            for t in &a.tables {
                let sig = core::str::from_utf8(&t.sig).unwrap_or("????");
                sink.set_color(if t.checksum_ok { ok_green } else { warn_amber });
                let _ = writeln!(
                    SinkWriter(sink),
                    "  [TABLE] {} rev={} len={}B OEM='{}' ID='{}' csum={}",
                    sig,
                    t.revision,
                    t.length,
                    t.oem_id,
                    t.oem_table_id,
                    if t.checksum_ok { "OK" } else { "BAD" }
                );
            }
            sink.set_color(text_primary);
            let _ = writeln!(
                SinkWriter(sink),
                "  Discovered: {} device(s), {} thermal zone(s) | Battery(PNP0C0A)={} AC(ACPI0003)={} EC(PNP0C09)={}",
                a.devices.len(),
                a.thermal_zones.len(),
                a.has_aml_battery,
                a.has_aml_ac,
                a.has_aml_ec
            );
            for d in a.devices.iter().filter(|d| !d.hid.is_empty() || !d.methods.is_empty()).take(16) {
                sink.set_color(dir_cyan);
                let _ = writeln!(
                    SinkWriter(sink),
                    "    DEV {:<24} HID={:<10} methods=[{}]",
                    d.path,
                    if d.hid.is_empty() { "-" } else { &d.hid },
                    d.methods.join(",")
                );
            }
        }
        "thermal" => {
            let a = crate::drivers::acpi_aml::snapshot();
            sink.set_color(dir_cyan);
            let _ = writeln!(
                SinkWriter(sink),
                "ACPI Thermal Zones ({} detected):",
                a.thermal_zones.len()
            );
            if a.thermal_zones.is_empty() {
                sink.set_color(text_primary);
                let _ = writeln!(
                    SinkWriter(sink),
                    "  No ACPI ThermalZone objects exported by firmware (standard on QEMU/virtualized boards)."
                );
            } else {
                for tz in &a.thermal_zones {
                    sink.set_color(ok_green);
                    let fmt_t = |o: Option<i32>| match o {
                        Some(dc) => format!("{}.{} C", dc / 10, dc.abs() % 10),
                        None => String::from("N/A"),
                    };
                    let _ = writeln!(
                        SinkWriter(sink),
                        "  {} | _TMP={} | _CRT={} | _PSV={}",
                        tz.path,
                        fmt_t(tz.temp_decic),
                        fmt_t(tz.crit_decic),
                        fmt_t(tz.psv_decic)
                    );
                }
            }
        }
        "gpu" => {
            let list = crate::drivers::gpu::adapters();
            if list.is_empty() {
                sink.set_color(text_primary);
                let _ = writeln!(SinkWriter(sink), "No PCI GPU detected (UEFI GOP active).");
            } else {
                for g in list {
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "{} ({}) [{:04x}:{:04x} rev={}] BAR0=0x{:x} IRQ={} ({})",
                        g.name,
                        g.pci_addr,
                        g.vendor_id,
                        g.device_id,
                        g.revision,
                        g.bar0_phys,
                        g.irq_line,
                        g.backend
                    );
                }
            }
        }
        "usb" => {
            let list = crate::drivers::usb_xhci::controllers();
            if list.is_empty() {
                sink.set_color(text_primary);
                let _ = writeln!(SinkWriter(sink), "No PCI USB controllers detected.");
            } else {
                for u in list {
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "{} ({}) {} v{}.{:02x} slots={} ports={} connected={} BAR0=0x{:x}",
                        u.kind,
                        u.vendor,
                        u.pci_addr,
                        u.hci_version.0,
                        u.hci_version.1,
                        u.max_slots,
                        u.max_ports,
                        u.connected_ports,
                        u.bar0_phys
                    );
                }
                let hids = crate::drivers::usb_xhci::hid_devices();
                if hids.is_empty() {
                    sink.set_color(text_primary);
                    let _ = writeln!(SinkWriter(sink), "  USB HID: no active HID endpoints bound.");
                } else {
                    for h in hids {
                        sink.set_color(dir_cyan);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "  [HID] {} | port={} slot={} {:04x}:{:04x} ({}, max={}B, pkts={})",
                            h.kind.label(),
                            h.port,
                            h.slot_id,
                            h.vendor_id,
                            h.product_id,
                            h.speed_str,
                            h.max_packet,
                            h.packets
                        );
                    }
                    sink.set_color(text_primary);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "  Total USB HID events processed: {}",
                        crate::drivers::usb_xhci::hid_event_count()
                    );
                }
                let mscs = crate::drivers::usb_xhci::msc_devices();
                for m in &mscs {
                    sink.set_color(if m.active { ok_green } else { warn_amber });
                    let mib = (m.total_sectors.saturating_mul(512)) / (1024 * 1024);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "  [MSC] usb{} '{}' | port={} slot={} {:04x}:{:04x} ({}, {} MiB, {})",
                        m.usb_idx,
                        m.product_name,
                        m.port,
                        m.slot_id,
                        m.vendor_id,
                        m.product_id,
                        m.speed_str,
                        mib,
                        if m.active { "ONLINE" } else { "EJECTED" }
                    );
                }
                let cdevs = crate::drivers::usb_xhci::class_devices();
                for cd in &cdevs {
                    sink.set_color(dir_cyan);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "  [CLASS] {} '{}' | port={} slot={} {:04x}:{:04x} ({})",
                        cd.kind.label(),
                        cd.name,
                        cd.port,
                        cd.slot_id,
                        cd.vendor_id,
                        cd.product_id,
                        cd.speed_str
                    );
                }
            }
        }
        "lspci" => {
            for dev in crate::drivers::pci::enumerate_all() {
                sink.set_color(text_primary);
                let _ = writeln!(
                    SinkWriter(sink),
                    "{:02x}:{:02x}.{} {:04x}:{:04x} {:<16} {:<24} IRQ={}",
                    dev.bus,
                    dev.device,
                    dev.function,
                    dev.vendor_id,
                    dev.device_id,
                    dev.vendor_name(),
                    dev.class_name(),
                    dev.irq_line
                );
            }
        }
        "drv" | "driver" | "drivers" => {
            let mut parts = rest.split_whitespace();
            let sub = parts.next().unwrap_or("list");
            match sub {
                "list" | "ls" => {
                    sink.set_color(dir_cyan);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Core Ring 0 Boot Drivers: uart, cpu/apic/hpet/smp, pit/rtc, pci, ps2, ahci, nvme, ata_ide, uefi_gop"
                    );
                    let drvs = crate::drivers::artdrv::snapshot_drivers();
                    sink.set_color(dir_cyan);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Modular .artdrv Drivers ({} discovered in /System/Drivers & /Artan/Drivers):",
                        drvs.len()
                    );
                    if drvs.is_empty() {
                        sink.set_color(text_primary);
                        let _ = writeln!(SinkWriter(sink), "  (none found — run 'drv scan')");
                    } else {
                        for d in &drvs {
                            let tier = if d.is_system { "SYS" } else { "3P " };
                            let pid_str = d
                                .pid
                                .map(|p| format!("PID={}", p))
                                .unwrap_or_else(|| String::from("-"));
                            sink.set_color(match d.state {
                                crate::drivers::artdrv::DriverState::Running => ok_green,
                                crate::drivers::artdrv::DriverState::Crashed => warn_amber,
                                _ => text_primary,
                            });
                            let _ = writeln!(
                                SinkWriter(sink),
                                "  [{}] {:<26} v{:<10} {:<8} {:<9} {:<6} [{}]",
                                tier,
                                d.manifest.id,
                                d.manifest.version,
                                artan_shared::artdrv::drv_class::name(d.manifest.class_id),
                                d.state.label(),
                                pid_str,
                                d.signature.short_label()
                            );
                            sink.set_color(text_primary);
                            let dev_label = if d.registered_device.is_empty() {
                                d.manifest.name.as_str()
                            } else {
                                d.registered_device.as_str()
                            };
                            let _ = writeln!(
                                SinkWriter(sink),
                                "        {} | {} | {} ({} B, fw={} B)",
                                dev_label,
                                if d.bus_addr.is_empty() {
                                    d.manifest.bus.as_str()
                                } else {
                                    d.bus_addr.as_str()
                                },
                                d.status_line,
                                d.file_size,
                                d.firmware_bytes
                            );
                            serial_println!(
                                "[DRV LIST] [{}] {} v{} state={} {} dev='{}' status='{}'",
                                tier.trim(),
                                d.manifest.id,
                                d.manifest.version,
                                d.state.label(),
                                pid_str,
                                dev_label,
                                d.status_line
                            );
                        }
                    }
                }
                "scan" => {
                    let n = crate::drivers::artdrv::scan_installed_drivers();
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Rescanned /System/Drivers & /Artan/Drivers: {} .artdrv package(s).",
                        n
                    );
                }
                "info" => {
                    if let Some(target) = parts.next() {
                        let resolved = if target.contains('/') {
                            resolve_path(target)
                        } else {
                            String::from(target)
                        };
                        match crate::drivers::artdrv::inspect_driver(&resolved) {
                            Ok(insp) => {
                                let tier = if (insp.header.flags & artan_shared::artdrv::ARTDRV_FLAG_SYSTEM) != 0 {
                                    "System"
                                } else {
                                    "3rd-Party"
                                };
                                sink.set_color(dir_cyan);
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "ARTDRV: {} (v{}, {}, {} B, CRC32=0x{:08X} VALID)",
                                    insp.manifest.name,
                                    insp.manifest.version,
                                    tier,
                                    insp.header.total_size,
                                    insp.header.payload_crc32
                                );
                                sink.set_color(text_primary);
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "  ID: {} | Vendor: {} | Class: {} | Bus: {} | ABI: v{}",
                                    insp.manifest.id,
                                    insp.manifest.vendor,
                                    artan_shared::artdrv::drv_class::name(insp.manifest.class_id),
                                    insp.manifest.bus,
                                    insp.manifest.api_version
                                );
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "  Grants: pci='{}' mmio_bars=0x{:02X} io_bars=0x{:02X} dma_cap={} KiB io_ranges={} autoload={}",
                                    if insp.manifest.pci_match.is_empty() { "-" } else { insp.manifest.pci_match.as_str() },
                                    insp.manifest.mmio_bars,
                                    insp.manifest.pci_io_bars,
                                    insp.manifest.dma_max_kib,
                                    insp.manifest.io_ports.len(),
                                    insp.manifest.autoload
                                );
                                sink.set_color(if insp.signature.is_trusted() { ok_green } else { warn_amber });
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "  Signature: {}",
                                    insp.signature.short_label()
                                );
                                sink.set_color(text_primary);
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "  Matched PCI devices: {}",
                                    insp.matched_pci.len()
                                );
                                for p in &insp.matched_pci {
                                    let _ = writeln!(
                                        SinkWriter(sink),
                                        "    {:02x}:{:02x}.{} [{:04x}:{:04x}] {} BAR0=0x{:X}",
                                        p.bus, p.device, p.function, p.vendor_id, p.device_id, p.class_name(), p.bar0_phys
                                    );
                                }
                                for (idx, sec) in insp.sections.iter().enumerate() {
                                    let _ = writeln!(
                                        SinkWriter(sink),
                                        "  Section[{}] {:<9} off={} len={} B crc=0x{:08X}",
                                        idx,
                                        artan_shared::artdrv::drv_section::name(sec.kind),
                                        sec.offset,
                                        sec.length,
                                        sec.crc32
                                    );
                                }
                                serial_println!(
                                    "[DRV INFO] {} v{} ({}) sig={} pci_matches={} sections={}",
                                    insp.manifest.id,
                                    insp.manifest.version,
                                    tier,
                                    insp.signature.short_label(),
                                    insp.matched_pci.len(),
                                    insp.sections.len()
                                );
                            }
                            Err(err) => {
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "drv info '{}': {}", resolved, err);
                            }
                        }
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: drv info <id|path.artdrv>");
                    }
                }
                "verify" => {
                    if let Some(target) = parts.next() {
                        let resolved = if target.contains('/') {
                            resolve_path(target)
                        } else {
                            String::from(target)
                        };
                        match crate::drivers::artdrv::inspect_driver(&resolved) {
                            Ok(insp) => {
                                sink.set_color(if insp.signature.is_trusted() { ok_green } else { warn_amber });
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "VERIFIED '{}': CRC32=0x{:08X} OK | Ed25519={}",
                                    insp.manifest.id,
                                    insp.header.payload_crc32,
                                    insp.signature.short_label()
                                );
                                serial_println!(
                                    "[DRV VERIFY] {} CRC32=0x{:08X} sig={}",
                                    insp.manifest.id,
                                    insp.header.payload_crc32,
                                    insp.signature.short_label()
                                );
                            }
                            Err(err) => {
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "drv verify failed: {}", err);
                            }
                        }
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: drv verify <id|path.artdrv>");
                    }
                }
                "load" => {
                    let mut target = String::new();
                    let mut allow_unsigned = false;
                    for tok in parts {
                        if tok.eq_ignore_ascii_case("--allow-unsigned") || tok.eq_ignore_ascii_case("--force") {
                            allow_unsigned = true;
                        } else if target.is_empty() {
                            target = if tok.contains('/') {
                                resolve_path(tok)
                            } else {
                                String::from(tok)
                            };
                        }
                    }
                    if target.is_empty() {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: drv load <id|path.artdrv> [--allow-unsigned]");
                    } else {
                        match crate::drivers::artdrv::load_driver(&target, allow_unsigned) {
                            Ok(pid) => {
                                sink.set_color(ok_green);
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "Loaded .artdrv driver '{}' -> Ring 3 PID={}.",
                                    target,
                                    pid
                                );
                            }
                            Err(err) => {
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "drv load failed: {}", err);
                            }
                        }
                    }
                }
                "unload" => {
                    if let Some(target) = parts.next() {
                        match crate::drivers::artdrv::unload_driver(target) {
                            Ok(()) => {
                                sink.set_color(ok_green);
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "Unloaded driver '{}' and reclaimed MMIO/DMA grants.",
                                    target
                                );
                            }
                            Err(err) => {
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "drv unload failed: {}", err);
                            }
                        }
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: drv unload <driver_id|pid>");
                    }
                }
                "restart" => {
                    if let Some(target) = parts.next() {
                        match crate::drivers::artdrv::restart_driver(target) {
                            Ok(pid) => {
                                sink.set_color(ok_green);
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "Restarted driver service '{}' -> Ring 3 PID={}.",
                                    target,
                                    pid
                                );
                            }
                            Err(err) => {
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "drv restart failed: {}", err);
                            }
                        }
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: drv restart <driver_id|pid>");
                    }
                }
                "install" => {
                    if let Some(target) = parts.next() {
                        let resolved = resolve_path(target);
                        match crate::drivers::artdrv::install_driver(&resolved) {
                            Ok(dest) => {
                                sink.set_color(ok_green);
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "Installed 3rd-party driver '{}' -> {}",
                                    resolved,
                                    dest
                                );
                            }
                            Err(err) => {
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "drv install failed: {}", err);
                            }
                        }
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: drv install <path.artdrv>");
                    }
                }
                _ => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Usage: drv <list | info <id|path> | verify <id|path> | load <id|path> [--allow-unsigned] | unload <id|pid> | restart <id|pid> | install <path> | scan>"
                    );
                }
            }
        }
        "service" | "services" => {
            let mut parts = rest.split_whitespace();
            let sub = parts.next().unwrap_or("list");
            match sub {
                "list" | "ls" | "status" => {
                    let drvs = crate::drivers::artdrv::snapshot_drivers();
                    let shell_lines = crate::ui::shell_svc::format_service_lines();
                    let shell_count = shell_lines.lines().count();
                    sink.set_color(dir_cyan);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Artan System Services ({} total):",
                        drvs.len() + shell_count
                    );
                    for sline in shell_lines.lines() {
                        let sp: Vec<&str> = sline.trim().split('|').collect();
                        if sp.len() >= 9 {
                            sink.set_color(if sp[4] == "Running" { ok_green } else { warn_amber });
                            let spid = if sp[5] == "0" {
                                String::from("-")
                            } else {
                                format!("PID={}", sp[5])
                            };
                            let _ = writeln!(
                                SinkWriter(sink),
                                "  [SYS] {:<26} {:<9} {:<6} {}",
                                sp[0],
                                sp[4],
                                spid,
                                sp[8]
                            );
                        }
                    }
                    for d in &drvs {
                        let pid_str = d
                            .pid
                            .map(|p| format!("PID={}", p))
                            .unwrap_or_else(|| String::from("-"));
                        sink.set_color(match d.state {
                            crate::drivers::artdrv::DriverState::Running => ok_green,
                            crate::drivers::artdrv::DriverState::Crashed => warn_amber,
                            _ => text_primary,
                        });
                        let _ = writeln!(
                            SinkWriter(sink),
                            "  [{}] {:<26} {:<9} {:<6} {}",
                            if d.is_system { "SYS" } else { "3P " },
                            d.manifest.id,
                            d.state.label(),
                            pid_str,
                            d.status_line
                        );
                    }
                }
                "start" => {
                    if let Some(id) = parts.next() {
                        let res = if let Some(r) = crate::ui::shell_svc::start_by_id(id) {
                            r
                        } else {
                            crate::drivers::artdrv::load_driver(id, false)
                        };
                        match res {
                            Ok(pid) => {
                                sink.set_color(ok_green);
                                let _ = writeln!(SinkWriter(sink), "Started service '{}' (PID={}).", id, pid);
                            }
                            Err(e) => {
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "service start failed: {}", e);
                            }
                        }
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: service start <service_id>");
                    }
                }
                "stop" => {
                    if let Some(id) = parts.next() {
                        let res = if let Some(r) = crate::ui::shell_svc::stop_by_id(id) {
                            r
                        } else {
                            crate::drivers::artdrv::unload_driver(id)
                        };
                        match res {
                            Ok(()) => {
                                sink.set_color(ok_green);
                                let _ = writeln!(SinkWriter(sink), "Stopped service '{}'.", id);
                            }
                            Err(e) => {
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "service stop failed: {}", e);
                            }
                        }
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: service stop <service_id|pid>");
                    }
                }
                "restart" => {
                    if let Some(id) = parts.next() {
                        let res = if let Some(r) = crate::ui::shell_svc::restart_by_id(id) {
                            r
                        } else {
                            crate::drivers::artdrv::restart_driver(id)
                        };
                        match res {
                            Ok(pid) => {
                                sink.set_color(ok_green);
                                let _ = writeln!(SinkWriter(sink), "Restarted service '{}' (PID={}).", id, pid);
                            }
                            Err(e) => {
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "service restart failed: {}", e);
                            }
                        }
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: service restart <service_id|pid>");
                    }
                }
                _ => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Usage: service <list | start <id> | stop <id> | restart <id>>"
                    );
                }
            }
        }
        "shell" => {
            let mut it = rest.split_whitespace();
            let first = it.next().unwrap_or("status");
            let (target_panel, action) = match first {
                "panel" | "dock" | "launcher" => (true, it.next().unwrap_or("status")),
                "desktop" => (false, it.next().unwrap_or("status")),
                other => (false, other),
            };
            match action {
                "status" => {
                    sink.set_color(dir_cyan);
                    let _ = writeln!(SinkWriter(sink), "{}", crate::ui::shell_svc::status_summary());
                }
                "start" => {
                    let res = if target_panel {
                        crate::ui::shell_svc::start_panel_shell()
                    } else {
                        crate::ui::shell_svc::start_desktop_shell()
                    };
                    match res {
                        Ok(pid) => {
                            sink.set_color(ok_green);
                            let _ = writeln!(SinkWriter(sink), "Shell started (PID={}).", pid);
                        }
                        Err(e) => {
                            sink.set_color(warn_amber);
                            let _ = writeln!(SinkWriter(sink), "shell start failed: {}", e);
                        }
                    }
                }
                "stop" => {
                    let res = if target_panel {
                        crate::ui::shell_svc::stop_panel_shell()
                    } else {
                        crate::ui::shell_svc::stop_desktop_shell()
                    };
                    match res {
                        Ok(()) => {
                            sink.set_color(ok_green);
                            let _ = writeln!(SinkWriter(sink), "Shell stopped.");
                        }
                        Err(e) => {
                            sink.set_color(warn_amber);
                            let _ = writeln!(SinkWriter(sink), "shell stop failed: {}", e);
                        }
                    }
                }
                "restart" => {
                    let res = if target_panel {
                        crate::ui::shell_svc::restart_panel_shell()
                    } else {
                        crate::ui::shell_svc::restart_desktop_shell()
                    };
                    match res {
                        Ok(pid) => {
                            sink.set_color(ok_green);
                            let _ = writeln!(SinkWriter(sink), "Shell restarted (PID={}).", pid);
                        }
                        Err(e) => {
                            sink.set_color(warn_amber);
                            let _ = writeln!(SinkWriter(sink), "shell restart failed: {}", e);
                        }
                    }
                }
                "crash-test" | "crashtest" => {
                    let sent = if target_panel {
                        crate::ui::shell_svc::send_panel_cmd(artan_shared::shell_cmd::SIMULATE_CRASH)
                    } else {
                        crate::ui::shell_svc::send_shell_cmd(artan_shared::shell_cmd::SIMULATE_CRASH)
                    };
                    if sent {
                        sink.set_color(warn_amber);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "[SHELL] Sent SIMULATE_CRASH to Ring 3 '{}' -> Watchdog will auto-recover without closing windows!",
                            if target_panel { "artan.shell" } else { "artan.desktop" }
                        );
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Target shell service is not currently running.");
                    }
                }
                _ => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Usage: shell [desktop|panel] <status | start | stop | restart | crash-test>"
                    );
                }
            }
        }
        "autostart" => {
            let mut it = rest.split_whitespace();
            match it.next() {
                None | Some("list") => {
                    let entries = task::autostart::load_entries();
                    sink.set_color(dir_cyan);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Autostart Applications ({}, {} entries):",
                        task::autostart::AUTOSTART_CFG_PATH,
                        entries.len()
                    );
                    if entries.is_empty() {
                        sink.set_color(text_primary);
                        let _ = writeln!(SinkWriter(sink), "  (none registered)");
                    } else {
                        for e in &entries {
                            sink.set_color(if e.enabled { ok_green } else { text_primary });
                            let _ = writeln!(
                                SinkWriter(sink),
                                "  [{}] {:<18} {}",
                                if e.enabled { "ON " } else { "OFF" },
                                e.label,
                                e.path
                            );
                        }
                    }
                    sink.set_color(text_primary);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Usage: autostart [list | enable <app> | disable <app> | add <path> [args] | remove <app> | run]"
                    );
                }
                Some("enable") => {
                    let target = it.next().unwrap_or("");
                    match task::autostart::set_enabled(target, true) {
                        Ok(e) => {
                            sink.set_color(ok_green);
                            let _ = writeln!(SinkWriter(sink), "Autostart enabled: {} ({})", e.label, e.path);
                        }
                        Err(err) => {
                            sink.set_color(warn_amber);
                            let _ = writeln!(SinkWriter(sink), "Autostart error: {}", err);
                        }
                    }
                }
                Some("disable") => {
                    let target = it.next().unwrap_or("");
                    match task::autostart::set_enabled(target, false) {
                        Ok(e) => {
                            sink.set_color(ok_green);
                            let _ = writeln!(SinkWriter(sink), "Autostart disabled: {} ({})", e.label, e.path);
                        }
                        Err(err) => {
                            sink.set_color(warn_amber);
                            let _ = writeln!(SinkWriter(sink), "Autostart error: {}", err);
                        }
                    }
                }
                Some("add") => {
                    let path = it.next().unwrap_or("");
                    let extra_args: String = it.collect::<Vec<&str>>().join(" ");
                    let resolved = resolve_path(path);
                    match task::autostart::add_entry(&resolved, &extra_args, None, true) {
                        Ok(e) => {
                            sink.set_color(ok_green);
                            let _ = writeln!(SinkWriter(sink), "Autostart added & enabled: {} ({})", e.label, e.path);
                        }
                        Err(err) => {
                            sink.set_color(warn_amber);
                            let _ = writeln!(SinkWriter(sink), "Autostart error: {}", err);
                        }
                    }
                }
                Some("remove") | Some("rm") => {
                    let target = it.next().unwrap_or("");
                    match task::autostart::remove_entry(target) {
                        Ok(lbl) => {
                            sink.set_color(ok_green);
                            let _ = writeln!(SinkWriter(sink), "Removed autostart entry: {}", lbl);
                        }
                        Err(err) => {
                            sink.set_color(warn_amber);
                            let _ = writeln!(SinkWriter(sink), "Autostart error: {}", err);
                        }
                    }
                }
                Some("run") => {
                    let n = task::autostart::launch_enabled_entries();
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Launched {} enabled autostart app(s).", n);
                }
                _ => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Usage: autostart [list | enable <app> | disable <app> | add <path> [args] | remove <app> | run]"
                    );
                }
            }
        }
        _ => return None,
    }
    Some(None)
}
