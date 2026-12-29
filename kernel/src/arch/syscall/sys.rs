//! # Hardware, Configuration, Network, Driver & Location Syscalls (`kernel/src/arch/syscall/sys.rs`)

use alloc::format;
use alloc::string::String;
use core::mem::size_of;

use artan_shared::{
    drv_op, loc_op, net_op, DrvOpDesc, DrvPciDevice, LocationFix, NetOpDesc,
};

use crate::arch::idt::InterruptFrame;
use crate::drivers::rtc;
use crate::memory::vmm;

use super::{
    require_cap, PreemptibleSyscallGuard, SYSCALL_ERR, SYS_DRV_OP, SYS_LOCATION_OP, SYS_NET_OP,
    SYS_QUERY_HW, SYS_SYS_CONFIG,
};

pub(super) fn handle(f: &mut InterruptFrame) -> bool {
    if !matches!(f.rax, SYS_QUERY_HW | SYS_SYS_CONFIG | SYS_NET_OP | SYS_DRV_OP | SYS_LOCATION_OP) {
        return false;
    }
    let _uac = crate::arch::UserAccessGuard::new();
    let arg0 = f.rdi;
    let arg1 = f.rsi;
    let arg2 = f.rdx;

    match f.rax {
        SYS_QUERY_HW => {
            let cap = (arg2 as usize).min(16 * 1024);
            if !vmm::is_user_range_accessible(arg1, cap, true) {
                f.rax = SYSCALL_ERR;
                return true;
            }
            let mut out = String::new();
            match arg0 {
                0 => {
                    // Tab 0: CPU, SMP/APIC & Power
                    let c = crate::drivers::cpu::info();
                    let s = crate::drivers::apic::snapshot();
                    let bat = crate::drivers::battery::snapshot();
                    out.push_str(&format!("CPU Vendor: {}\n", c.vendor));
                    out.push_str(&format!("CPU Brand: {}\n", c.brand));
                    out.push_str(&format!(
                        "SMP Cores: {}/{} Online | IRQ: {} | HPET: {} ({} MHz)\n",
                        s.online_cores,
                        s.total_cores,
                        if s.apic_active { "LAPIC+IOAPIC" } else { "8259A PIC" },
                        if s.hpet_active { "Active" } else { "Fallback" },
                        s.hpet_freq_mhz
                    ));
                    out.push_str(&format!(
                        "Features: APIC={} x2APIC={} AVX={} SSE2={}\n",
                        c.has_apic, c.has_x2apic, c.has_avx, c.has_sse2
                    ));
                    out.push_str(&format!(
                        "Battery: {}% ({}) | Profile: {}\n",
                        bat.percent,
                        if bat.ac_online { "AC Plugged" } else { "Discharging" },
                        bat.profile.label()
                    ));
                }
                1 => {
                    // Tab 1: Net, Bluetooth & Audio
                    let n = crate::drivers::net::snapshot();
                    let bt = crate::drivers::bluetooth::snapshot();
                    out.push_str(&format!(
                        "Ethernet: {} | Link={} | IP={}.{}.{}.{}\n",
                        if n.hardware_present { n.adapter_name.as_str() } else { "None" },
                        if n.link_up { "UP" } else { "DOWN" },
                        n.ip[0], n.ip[1], n.ip[2], n.ip[3]
                    ));
                    out.push_str(&format!(
                        "MAC: {:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x} | Wi-Fi: {}\n",
                        n.mac[0], n.mac[1], n.mac[2], n.mac[3], n.mac[4], n.mac[5],
                        if n.wifi_enabled { "ON" } else { "OFF" }
                    ));
                    out.push_str(&format!(
                        "Bluetooth HCI: {} | Discoverable={}\n",
                        if bt.powered { "ON" } else { "OFF" },
                        if bt.discoverable { "Yes" } else { "No" }
                    ));
                    let aud = crate::drivers::audio::snapshot();
                    out.push_str(&format!(
                        "Audio: {} | {} | Volume={}% | Muted={}\n",
                        aud.controller_name,
                        aud.backend.label(),
                        aud.volume,
                        if aud.muted { "Yes" } else { "No" }
                    ));
                    out.push_str(&format!(
                        "Audio Output: {} (Mode={}) | Headphones Jack={} | DAC=0x{:02X} HP=0x{:02X}\n",
                        if aud.active_output_is_hp { "Headphones" } else { "Speakers" },
                        aud.output_mode.as_str(),
                        if aud.hp_plugged { "Plugged" } else { "Unplugged" },
                        aud.dac_nid,
                        aud.hp_pin_nid
                    ));
                    out.push_str(&format!(
                        "Microphone: {} | Vol={}% | Muted={} | DMA={} | ADC=0x{:02X} MIC=0x{:02X}\n",
                        if aud.mic_present { "Detected" } else { "Not Present" },
                        aud.mic_volume,
                        if aud.mic_muted { "Yes" } else { "No" },
                        if aud.mic_dma_ready { "Ready" } else { "Software" },
                        aud.adc_nid,
                        aud.mic_pin_nid
                    ));
                }
                2 => {
                    // Tab 2: Display & GPU
                    let cam = crate::drivers::camera::snapshot();
                    out.push_str(&format!(
                        "Camera: {} | {}x{} @ {}FPS | Ready={} | Streaming={}\n",
                        cam.device_name,
                        cam.width,
                        cam.height,
                        cam.fps,
                        if cam.driver_ready { "Yes" } else { "No" },
                        if cam.streaming { "Yes" } else { "No" }
                    ));
                    let d = crate::drivers::display::snapshot();
                    out.push_str(&format!(
                        "Display: {}x{} @ {}Hz ({}) | Brightness={}% | NightLight={}\n",
                        d.width,
                        d.height,
                        d.refresh_hz,
                        d.modeset_backend,
                        d.brightness,
                        if d.night_light { "ON" } else { "OFF" }
                    ));
                    let gpus = crate::drivers::gpu::adapters();
                    if gpus.is_empty() {
                        out.push_str("GPU: UEFI GOP Framebuffer (Active)\n");
                    } else {
                        for g in gpus {
                            out.push_str(&format!(
                                "GPU: {} ({}) [{:04x}:{:04x}]\n",
                                g.name, g.pci_addr, g.vendor_id, g.device_id
                            ));
                        }
                    }
                    let hids = crate::drivers::usb_xhci::hid_devices();
                    if hids.is_empty() {
                        out.push_str(&format!(
                            "Input: PS/2 Keyboard ({}) + IntelliMouse Wheel\n",
                            crate::drivers::keyboard::layout().display_name()
                        ));
                    } else {
                        out.push_str(&format!(
                            "Input: PS/2 + {} USB HID device(s) ({})\n",
                            hids.len(),
                            crate::drivers::keyboard::layout().display_name()
                        ));
                        for h in &hids {
                            out.push_str(&format!(
                                "  - {} [{:04x}:{:04x}] ({}, port {})\n",
                                h.kind.label(),
                                h.vendor_id,
                                h.product_id,
                                h.speed_str,
                                h.port
                            ));
                        }
                    }
                }
                _ => {
                    // Tab 3: Storage, USB & PCI Bus Inventory
                    for st in crate::drivers::storage::devices() {
                        out.push_str(&format!(
                            "[{}] {} ({} MiB, {}) @{}\n",
                            st.kind, st.name, st.capacity_mib, st.partition_scheme, st.pci_addr
                        ));
                    }
                    for u in crate::drivers::usb_xhci::controllers() {
                        out.push_str(&format!(
                            "[USB] {} ({}) v{}.{:02x} {} ports ({} active) @{}\n",
                            u.kind, u.vendor, u.hci_version.0, u.hci_version.1, u.max_ports, u.connected_ports, u.pci_addr
                        ));
                    }
                    for h in crate::drivers::usb_xhci::hid_devices() {
                        out.push_str(&format!(
                            "  [USB-HID] {} {:04x}:{:04x} port={} ({} pkts)\n",
                            h.kind.label(),
                            h.vendor_id,
                            h.product_id,
                            h.port,
                            h.packets
                        ));
                    }
                    let drv_inv = crate::drivers::artdrv::format_driver_inventory();
                    if !drv_inv.is_empty() {
                        out.push_str(&drv_inv);
                    }
                    for dev in crate::drivers::pci::enumerate_all() {
                        out.push_str(&format!(
                            "{:02x}:{:02x}.{} {:04x}:{:04x} {} - {}\n",
                            dev.bus,
                            dev.device,
                            dev.function,
                            dev.vendor_id,
                            dev.device_id,
                            dev.vendor_name(),
                            dev.class_name()
                        ));
                    }
                }
            }
            let b = out.as_bytes();
            let n = b.len().min(cap);
            unsafe {
                core::ptr::copy_nonoverlapping(b.as_ptr(), arg1 as *mut u8, n);
            }
            f.rax = n as u64;
        }
        SYS_SYS_CONFIG => {
            let cap = (arg1 as usize).min(4096);
            if !vmm::is_user_range_accessible(arg0, cap, true) {
                f.rax = SYSCALL_ERR;
                return true;
            }
            let fx = crate::ui::effects::config();
            let theme = crate::ui::pending_theme_mode_override()
                .unwrap_or_else(crate::ui::theme::current_theme_mode);
            let pmode = crate::ui::pending_panel_mode_override()
                .unwrap_or_else(crate::ui::panel::current_mode);
            let pfloat = crate::ui::pending_panel_floating_override()
                .unwrap_or_else(crate::ui::panel::is_floating);
            let dmode = crate::ui::pending_dock_mode_override()
                .unwrap_or_else(crate::ui::panel::current_dock_mode);
            let dwidth = crate::ui::pending_dock_width_override()
                .unwrap_or_else(crate::ui::panel::current_dock_width);
            let dalign = crate::ui::pending_dock_align_override()
                .unwrap_or_else(crate::ui::panel::current_dock_align);
            let user = crate::security::active_user();
            let pwr = crate::drivers::battery::snapshot();
            let net_snap = crate::drivers::net::snapshot();
            let bt_snap = crate::drivers::bluetooth::snapshot();
            let disp_snap = crate::drivers::display::snapshot();
            let disp_scale = crate::ui::pending_display_scale_override().unwrap_or(disp_snap.scale_pct);
            let accent = match crate::ui::pending_accent_override() {
                Some(Some(rgb)) => rgb & 0x00FF_FFFF,
                Some(None) => crate::ui::theme::ArtanTheme::for_mode(theme).accent.0 & 0x00FF_FFFF,
                None => crate::ui::ipc::current_shared_theme().accent & 0x00FF_FFFF,
            };
            let wp_cur = crate::ui::pending_wallpaper_override()
                .unwrap_or_else(|| crate::ui::theme::DesktopConfig::load().wallpaper_path)
                .unwrap_or_else(|| String::from("procedural"));
            let desk_icon_sz = {
                let p = format!("{}/Data/desktop_icon_size.cfg", user.home_dir);
                crate::fs::read_file(&p)
                    .ok()
                    .and_then(|b| core::str::from_utf8(&b).ok().map(|s| String::from(s.trim())))
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| String::from("medium"))
            };
            let (mut qs_fs, mut qs_cols) = crate::ui::shell_svc::quick_settings_config();
            if let Some((ov_fs, ov_cols)) = crate::ui::pending_quick_config_override() {
                if let Some(fs) = ov_fs {
                    qs_fs = fs;
                }
                if let Some(cols) = ov_cols {
                    qs_cols = cols;
                }
            }
            let pending_lnch = crate::ui::pending_launcher_override();
            let lnch_mode = pending_lnch
                .and_then(|u| u.display)
                .unwrap_or_else(crate::ui::start_menu::current_display_mode);
            let lnch_view = pending_lnch
                .and_then(|u| u.view)
                .unwrap_or_else(crate::ui::start_menu::current_view_mode);
            let aud_snap = crate::drivers::audio::snapshot();
            let loc_snap = crate::drivers::location::snapshot();
            let (_, caller_app_id, _) = crate::task::current_task_security();
            let loc_allowed = caller_app_id.is_empty()
                || caller_app_id == "artan.settings"
                || caller_app_id == "artan.shell"
                || caller_app_id == "artan.desktop"
                || crate::drivers::location::is_app_allowed(&caller_app_id);
            let loc_preset = if loc_allowed { loc_snap.preset.as_str() } else { "" };
            let loc_lat = if loc_allowed {
                crate::drivers::location::format_coord(loc_snap.lat_e6, 'N', 'S')
            } else {
                String::from("--")
            };
            let loc_lon = if loc_allowed {
                crate::drivers::location::format_coord(loc_snap.lon_e6, 'E', 'W')
            } else {
                String::from("--")
            };
            let loc_alt = if loc_allowed {
                crate::drivers::location::format_altitude(loc_snap.alt_dm)
            } else {
                String::from("--")
            };
            let loc_acc = if loc_allowed { loc_snap.accuracy_m } else { 0 };
            let loc_sats = if loc_allowed { loc_snap.satellites } else { 0 };
            let loc_fix = if loc_allowed { loc_snap.has_fix } else { false };
            let loc_last = if loc_allowed { loc_snap.last_access_app.as_str() } else { "" };
            let out = format!(
                "theme={}\naccent=#{:06X}\nwallpaper={}\npanel={}\nfloating={}\ndock={}\ndock_width={}\ndock_align={}\nqs_fullscreen={}\nqs_columns={}\npanel_show_kbd={}\npanel_show_battery_pct={}\nairplane={}\nhotspot={}\nhotspot_ssid={}\nhotspot_password={}\nhotspot_band={}\nhotspot_security={}\nhotspot_share_from={}\nhotspot_max_clients={}\nlocation_enabled={}\nlocation_mode={}\nlocation_preset={}\nlocation_lat={}\nlocation_lon={}\nlocation_alt={}\nlocation_acc={}\nlocation_sats={}\nlocation_fix={}\nlocation_provider={}\nlocation_last_app={}\nblur={}\nalpha={}\npanel_blur={}\npanel_alpha={}\nwindow_blur={}\nwindow_alpha={}\nlauncher_blur={}\nlauncher_alpha={}\nshadow={}\nradius={}\nanim={}\npower_profile={}\npower_saver={}\nbattery_pct={}\nbattery_ac={}\nlang={}\nlang_name={}\nkbd={}\nfont={}\nfont_id={}\nfont_size={}\nuser={}\ndisplay_name={}\nrole={}\nadmin_active={}\nboot_login={}\nsession={}\nuac_mode={}\nperm_count={}\nvolume={}\naudio_muted={}\naudio_output={}\naudio_hp_plugged={}\naudio_active_hp={}\nmic_present={}\nmic_muted={}\nmic_vol={}\nmic_recording={}\nbrightness={}\nnight_light={}\ndisplay_scale={}\ndnd={}\nwifi={}\nwifi_ssid={}\nwifi_autoconnect={}\nwifi_rand_mac={}\nwifi_band={}\neth_metered={}\neth_auto_dhcp={}\nnet_dns={}\nvpn={}\nvpn_profile={}\nvpn_protocol={}\nvpn_killswitch={}\nvpn_autoconnect={}\nvpn_dns_protect={}\nbt={}\nbt_disc={}\nbt_autoconnect={}\nbt_profile={}\nmouse_speed={}\nmouse_left={}\nmouse_natural={}\ntz_mins={}\ndate_fmt={}\ntime_fmt={}\nclock_show_seconds={}\ndesktop_icon_size={}\nipv6_enabled={}\nipv6_slaac={}\nipv6_link_local={}\nipv6_global={}\nipv6_gateway={}\nipv6_dns={}\nipv6_ndp_count={}\ntls_strict_verify={}\nroot_ca_count={}\nlauncher_mode={}\nlauncher_view={}\ncwd={}\n",
                theme.as_cfg_str(),
                accent,
                wp_cur,
                pmode.as_cfg_str(),
                pfloat,
                dmode.as_cfg_str(),
                dwidth.as_cfg_str(),
                dalign.as_cfg_str(),
                qs_fs,
                qs_cols,
                crate::ui::panel_show_kbd(),
                crate::ui::panel_show_battery_pct(),
                crate::drivers::net::airplane_mode(),
                crate::drivers::net::hotspot_enabled(),
                net_snap.hotspot_ssid,
                net_snap.hotspot_password,
                net_snap.hotspot_band,
                net_snap.hotspot_security,
                net_snap.hotspot_share_from,
                net_snap.hotspot_max_clients,
                loc_snap.enabled,
                loc_snap.mode.slug(),
                loc_preset,
                loc_lat,
                loc_lon,
                loc_alt,
                loc_acc,
                loc_sats,
                loc_fix,
                loc_snap.provider_name,
                loc_last,
                fx.window_blur,
                fx.window_alpha,
                fx.panel_blur,
                fx.panel_alpha,
                fx.window_blur,
                fx.window_alpha,
                fx.launcher_blur,
                fx.launcher_alpha,
                fx.shadow_spread,
                fx.corner_radius,
                crate::ui::animation::is_enabled(),
                pwr.profile.slug(),
                pwr.profile == crate::drivers::battery::PowerProfile::PowerSaver,
                pwr.percent,
                pwr.ac_online,
                crate::i18n::active_code(),
                crate::i18n::active_name(),
                crate::drivers::keyboard::layout().display_name(),
                crate::font::active_font_name(),
                crate::font::active_font_id(),
                crate::font::active_font_size().slug(),
                user.username,
                user.display_name,
                user.role.label(),
                crate::security::is_admin_active(),
                crate::security::require_login_on_boot(),
                crate::security::session_state().as_str(),
                crate::security::admin_auth_mode().as_str(),
                crate::security::runtime_permissions_count(),
                aud_snap.volume,
                aud_snap.muted,
                aud_snap.output_mode.as_str(),
                aud_snap.hp_plugged,
                aud_snap.active_output_is_hp,
                aud_snap.mic_present,
                aud_snap.mic_muted,
                aud_snap.mic_volume,
                aud_snap.mic_recording,
                disp_snap.brightness,
                disp_snap.night_light,
                disp_scale,
                crate::ui::notifications::is_dnd(),
                net_snap.wifi_enabled,
                net_snap.wifi_ssid,
                net_snap.wifi_autoconnect,
                net_snap.wifi_rand_mac,
                net_snap.wifi_band,
                net_snap.eth_metered,
                net_snap.eth_auto_dhcp,
                crate::drivers::net::fmt_ip(net_snap.dns),
                net_snap.vpn_enabled,
                net_snap.vpn_profile,
                net_snap.vpn_protocol,
                net_snap.vpn_killswitch,
                net_snap.vpn_autoconnect,
                net_snap.vpn_dns_protect,
                bt_snap.powered,
                bt_snap.discoverable,
                bt_snap.auto_reconnect,
                bt_snap.audio_profile,
                crate::drivers::mouse::sensitivity_percent(),
                crate::drivers::mouse::left_handed(),
                crate::drivers::mouse::natural_scroll(),
                rtc::timezone_offset_mins(),
                rtc::date_format().slug(),
                rtc::time_format().slug(),
                rtc::show_seconds(),
                desk_icon_sz,
                net_snap.ipv6.enabled,
                net_snap.ipv6.slaac_enabled,
                crate::drivers::net::ipv6::fmt_ipv6(net_snap.ipv6.link_local),
                net_snap
                    .ipv6
                    .global_ip
                    .map(crate::drivers::net::ipv6::fmt_ipv6)
                    .unwrap_or_default(),
                net_snap
                    .ipv6
                    .gateway
                    .map(crate::drivers::net::ipv6::fmt_ipv6)
                    .unwrap_or_default(),
                net_snap
                    .ipv6
                    .dns
                    .map(crate::drivers::net::ipv6::fmt_ipv6)
                    .unwrap_or_default(),
                net_snap.ipv6.ndp_count,
                net_snap.tls_strict_verify,
                net_snap.root_ca_count,
                lnch_mode.as_cfg_str(),
                lnch_view.as_cfg_str(),
                crate::shell::current_dir(),
            );
            let b = out.as_bytes();
            let n = b.len().min(cap);
            unsafe {
                core::ptr::copy_nonoverlapping(b.as_ptr(), arg0 as *mut u8, n);
            }
            f.rax = n as u64;
        }
        SYS_NET_OP => {
            let _irq = PreemptibleSyscallGuard::enter();
            if arg0 != net_op::STATUS
                && arg0 != net_op::CRYPTO_VERIFY_PKG
                && arg0 != net_op::TLS_CA_COUNT
                && !require_cap(crate::security::AppCapabilities::NETWORK, "SYS_NET_OP")
            {
                f.rax = SYSCALL_ERR;
                return true;
            }
            if !vmm::is_user_range_accessible(arg1, size_of::<NetOpDesc>(), true) {
                f.rax = SYSCALL_ERR;
                return true;
            }
            let _busy = if arg0 != net_op::STATUS {
                Some(crate::ui::BusyGuard::enter())
            } else {
                None
            };
            let mut desc = unsafe { core::ptr::read_unaligned(arg1 as *const NetOpDesc) };
            let pid = crate::task::current_pid();
            let copy_info = |src: &str, dst: &mut [u8; 48]| -> u32 {
                let b = src.as_bytes();
                let n = b.len().min(48);
                dst.fill(0);
                dst[..n].copy_from_slice(&b[..n]);
                n as u32
            };

            let result_ok: bool = match arg0 {
                net_op::STATUS => {
                    crate::drivers::net::poll_rx_all();
                    let s = crate::drivers::net::snapshot();
                    desc.ip = s.ip;
                    desc.gateway = s.gateway;
                    desc.dns = s.dns;
                    desc.mac = s.mac;
                    desc.flags = (if s.hardware_present { 1 } else { 0 })
                        | (if s.link_up { 2 } else { 0 })
                        | (if s.dhcp_leased { 4 } else { 0 });
                    desc.aux_i64 = s.speed_mbps as i64;
                    desc.port_or_status = s.active_tcp_sockets as u32;
                    desc.info_len = copy_info(&s.adapter_name, &mut desc.info);
                    true
                }
                net_op::DHCP => {
                    if crate::drivers::net::run_dhcp().is_ok() {
                        let s = crate::drivers::net::snapshot();
                        desc.ip = s.ip;
                        desc.gateway = s.gateway;
                        desc.dns = s.dns;
                        true
                    } else {
                        false
                    }
                }
                net_op::PING => match crate::drivers::net::ping(desc.ip) {
                    Ok(ms) => {
                        desc.timeout_or_rtt = ms as u32;
                        true
                    }
                    Err(_) => false,
                },
                net_op::DNS_RESOLVE => {
                    let hlen = (desc.in_len as usize).min(253);
                    if hlen == 0 || !vmm::is_user_range_accessible(desc.in_ptr, hlen, false) {
                        false
                    } else {
                        let hb = unsafe { core::slice::from_raw_parts(desc.in_ptr as *const u8, hlen) };
                        if let Ok(host) = core::str::from_utf8(hb) {
                            match crate::drivers::net::dns::resolve(host) {
                                Ok((ip, cached, rtt)) => {
                                    desc.ip = ip;
                                    desc.flags = if cached { 1 } else { 0 };
                                    desc.timeout_or_rtt = rtt as u32;
                                    true
                                }
                                Err(_) => false,
                            }
                        } else {
                            false
                        }
                    }
                }
                net_op::TCP_CONNECT => {
                    let tmo = if desc.timeout_or_rtt == 0 {
                        4000
                    } else {
                        (desc.timeout_or_rtt as u64).clamp(200, 15_000)
                    };
                    match crate::drivers::net::tcp::connect(
                        desc.ip,
                        desc.port_or_status as u16,
                        pid,
                        tmo,
                    ) {
                        Ok(h) => {
                            desc.handle = h;
                            true
                        }
                        Err(_) => false,
                    }
                }
                net_op::TCP_SEND => {
                    let len = (desc.in_len as usize).min(65_536);
                    if len > 0 && !vmm::is_user_range_accessible(desc.in_ptr, len, false) {
                        false
                    } else {
                        let data = if len == 0 {
                            &[][..]
                        } else {
                            unsafe { core::slice::from_raw_parts(desc.in_ptr as *const u8, len) }
                        };
                        match crate::drivers::net::tcp::send(desc.handle, pid, data) {
                            Ok(n) => {
                                desc.out_len = n as u64;
                                true
                            }
                            Err(_) => false,
                        }
                    }
                }
                net_op::TCP_RECV => {
                    let cap = (desc.out_cap as usize).min(65_536);
                    if cap == 0 || !vmm::is_user_range_accessible(desc.out_ptr, cap, true) {
                        false
                    } else {
                        let tmo = if desc.timeout_or_rtt == 0 {
                            3000
                        } else {
                            (desc.timeout_or_rtt as u64).clamp(10, 15_000)
                        };
                        let mut kbuf = alloc::vec![0u8; cap];
                        match crate::drivers::net::tcp::recv(desc.handle, pid, &mut kbuf, tmo) {
                            Ok(n) => {
                                if n > 0 {
                                    unsafe {
                                        core::ptr::copy_nonoverlapping(
                                            kbuf.as_ptr(),
                                            desc.out_ptr as *mut u8,
                                            n,
                                        );
                                    }
                                }
                                desc.out_len = n as u64;
                                true
                            }
                            Err(_) => false,
                        }
                    }
                }
                net_op::TCP_CLOSE => {
                    crate::drivers::net::tcp::close(desc.handle, pid).is_ok()
                }
                net_op::UDP_EXCHANGE => {
                    let in_len = (desc.in_len as usize).min(1400);
                    let out_cap = (desc.out_cap as usize).min(4096);
                    if (in_len > 0 && !vmm::is_user_range_accessible(desc.in_ptr, in_len, false))
                        || (out_cap > 0 && !vmm::is_user_range_accessible(desc.out_ptr, out_cap, true))
                    {
                        false
                    } else {
                        let payload = if in_len == 0 {
                            &[][..]
                        } else {
                            unsafe { core::slice::from_raw_parts(desc.in_ptr as *const u8, in_len) }
                        };
                        let tmo = if desc.timeout_or_rtt == 0 {
                            2000
                        } else {
                            (desc.timeout_or_rtt as u64).clamp(100, 10_000)
                        };
                        match crate::drivers::net::udp_exchange(
                            desc.ip,
                            desc.port_or_status as u16,
                            payload,
                            tmo,
                        ) {
                            Ok(reply) => {
                                let take = reply.len().min(out_cap);
                                if take > 0 {
                                    unsafe {
                                        core::ptr::copy_nonoverlapping(
                                            reply.as_ptr(),
                                            desc.out_ptr as *mut u8,
                                            take,
                                        );
                                    }
                                }
                                desc.out_len = take as u64;
                                true
                            }
                            Err(_) => false,
                        }
                    }
                }
                net_op::HTTP_GET => {
                    let ulen = (desc.in_len as usize).min(512);
                    let out_cap = (desc.out_cap as usize).min(512 * 1024);
                    if ulen == 0
                        || !vmm::is_user_range_accessible(desc.in_ptr, ulen, false)
                        || (out_cap > 0 && !vmm::is_user_range_accessible(desc.out_ptr, out_cap, true))
                    {
                        false
                    } else {
                        let ub = unsafe { core::slice::from_raw_parts(desc.in_ptr as *const u8, ulen) };
                        if let Ok(url) = core::str::from_utf8(ub) {
                            match crate::drivers::net::http::get(url) {
                                Ok(resp) => {
                                    let take = resp.body.len().min(out_cap);
                                    if take > 0 {
                                        unsafe {
                                            core::ptr::copy_nonoverlapping(
                                                resp.body.as_ptr(),
                                                desc.out_ptr as *mut u8,
                                                take,
                                            );
                                        }
                                    }
                                    desc.port_or_status = resp.status as u32;
                                    desc.ip = resp.resolved_ip;
                                    desc.out_len = take as u64;
                                    desc.flags = if resp.tls_cipher.is_some() { 1 << 3 } else { 0 };
                                    desc.info_len = copy_info(
                                        resp.tls_cipher.unwrap_or("HTTP/1.1"),
                                        &mut desc.info,
                                    );
                                    true
                                }
                                Err(_) => false,
                            }
                        } else {
                            false
                        }
                    }
                }
                net_op::NTP_SYNC => {
                    let srv_opt = if desc.in_len > 0
                        && vmm::is_user_range_accessible(desc.in_ptr, (desc.in_len as usize).min(128), false)
                    {
                        let sb = unsafe {
                            core::slice::from_raw_parts(
                                desc.in_ptr as *const u8,
                                (desc.in_len as usize).min(128),
                            )
                        };
                        core::str::from_utf8(sb).ok()
                    } else {
                        None
                    };
                    match crate::drivers::net::ntp::sync_clock(srv_opt) {
                        Ok(res) => {
                            desc.ip = res.server_ip;
                            desc.aux_i64 = res.delta_secs;
                            true
                        }
                        Err(_) => false,
                    }
                }
                net_op::CRYPTO_VERIFY_PKG => {
                    let plen = (desc.in_len as usize).min(256);
                    if plen == 0 || !vmm::is_user_range_accessible(desc.in_ptr, plen, false) {
                        false
                    } else {
                        let pb = unsafe { core::slice::from_raw_parts(desc.in_ptr as *const u8, plen) };
                        if let Ok(path) = core::str::from_utf8(pb) {
                            if let Ok(bytes) = crate::fs::read_file(path) {
                                match crate::crypto::pkg_sign::verify_artapp_bytes(&bytes) {
                                    Ok(st) => {
                                        desc.aux_i64 = st.status_code() as i64;
                                        desc.info_len = copy_info(st.short_label(), &mut desc.info);
                                        true
                                    }
                                    Err(_) => false,
                                }
                            } else {
                                false
                            }
                        } else {
                            false
                        }
                    }
                }
                net_op::IPV6_SLAAC => match crate::drivers::net::ipv6::run_slaac() {
                    Ok(msg) => {
                        desc.info_len = copy_info(&msg, &mut desc.info);
                        true
                    }
                    Err(_) => false,
                },
                net_op::IPV6_PING => {
                    let hlen = (desc.in_len as usize).min(128);
                    if hlen == 0 || !vmm::is_user_range_accessible(desc.in_ptr, hlen, false) {
                        false
                    } else {
                        let hb = unsafe { core::slice::from_raw_parts(desc.in_ptr as *const u8, hlen) };
                        if let Ok(target) = core::str::from_utf8(hb) {
                            let resolved = match crate::drivers::net::ipv6::parse_ipv6(target) {
                                Some(ip6) => Ok(ip6),
                                None => crate::drivers::net::dns::resolve_aaaa(target).map(|(ip6, _, _)| ip6),
                            };
                            match resolved.and_then(crate::drivers::net::ipv6::ping6) {
                                Ok(ms) => {
                                    desc.timeout_or_rtt = ms as u32;
                                    true
                                }
                                Err(_) => false,
                            }
                        } else {
                            false
                        }
                    }
                }
                net_op::DNS_RESOLVE_AAAA => {
                    let hlen = (desc.in_len as usize).min(253);
                    if hlen == 0 || !vmm::is_user_range_accessible(desc.in_ptr, hlen, false) {
                        false
                    } else {
                        let hb = unsafe { core::slice::from_raw_parts(desc.in_ptr as *const u8, hlen) };
                        if let Ok(host) = core::str::from_utf8(hb) {
                            match crate::drivers::net::dns::resolve_aaaa(host) {
                                Ok((ip6, cached, rtt)) => {
                                    let s = crate::drivers::net::ipv6::fmt_ipv6(ip6);
                                    desc.flags = if cached { 1 } else { 0 };
                                    desc.timeout_or_rtt = rtt as u32;
                                    desc.info_len = copy_info(&s, &mut desc.info);
                                    true
                                }
                                Err(_) => false,
                            }
                        } else {
                            false
                        }
                    }
                }
                net_op::TLS_CA_COUNT => {
                    desc.aux_i64 = crate::crypto::x509::root_ca_count() as i64;
                    desc.flags = if crate::drivers::net::tls_strict_verify() { 1 } else { 0 };
                    true
                }
                _ => false,
            };

            if result_ok {
                unsafe {
                    core::ptr::write_unaligned(arg1 as *mut NetOpDesc, desc);
                }
                f.rax = 0;
            } else {
                f.rax = SYSCALL_ERR;
            }
        }
        SYS_DRV_OP => {
            if !vmm::is_user_range_accessible(arg1, size_of::<DrvOpDesc>(), true) {
                f.rax = SYSCALL_ERR;
                return true;
            }
            let mut desc = unsafe { core::ptr::read_unaligned(arg1 as *const DrvOpDesc) };
            let pid = crate::task::current_pid();

            let is_mgmt_op = matches!(
                arg0,
                drv_op::LIST_DRIVERS
                    | drv_op::LIST_SERVICES
                    | drv_op::LOAD_DRIVER
                    | drv_op::UNLOAD_DRIVER
                    | drv_op::RESTART_DRIVER
                    | drv_op::INSTALL_DRIVER
            );
            if !is_mgmt_op
                && !require_cap(crate::security::AppCapabilities::DRIVER_HW, "SYS_DRV_OP")
            {
                f.rax = SYSCALL_ERR;
                return true;
            }
            if matches!(
                arg0,
                drv_op::LOAD_DRIVER
                    | drv_op::UNLOAD_DRIVER
                    | drv_op::RESTART_DRIVER
                    | drv_op::INSTALL_DRIVER
            ) && !require_cap(crate::security::AppCapabilities::HARDWARE, "SYS_DRV_OP_MGMT")
            {
                f.rax = SYSCALL_ERR;
                return true;
            }

            let read_in_str = |ptr: u64, len: u64, max: usize| -> Option<String> {
                let n = (len as usize).min(max);
                if n == 0 {
                    return Some(String::new());
                }
                if !vmm::is_user_range_accessible(ptr, n, false) {
                    return None;
                }
                let b = unsafe { core::slice::from_raw_parts(ptr as *const u8, n) };
                core::str::from_utf8(b).ok().map(String::from)
            };

            let ok = match arg0 {
                drv_op::REGISTER => {
                    if let Some(dev_name) = read_in_str(desc.in_ptr, desc.in_len, 96) {
                        let ex_len = (desc.extra_len as usize).min(44);
                        let bus_addr = core::str::from_utf8(&desc.extra[..ex_len]).unwrap_or("");
                        crate::drivers::artdrv::op_register(
                            pid,
                            &dev_name,
                            desc.value_or_class,
                            bus_addr,
                        )
                        .is_ok()
                    } else {
                        false
                    }
                }
                drv_op::UNREGISTER => {
                    crate::drivers::artdrv::on_pid_exit(pid, false);
                    true
                }
                drv_op::SET_STATUS => {
                    if let Some(st) = read_in_str(desc.in_ptr, desc.in_len, 128) {
                        crate::drivers::artdrv::op_set_status(pid, &st, desc.flags_or_aux as u64)
                            .is_ok()
                    } else {
                        false
                    }
                }
                drv_op::PCI_ENUM => match crate::drivers::artdrv::op_pci_enum(pid) {
                    Ok(devs) => {
                        let elem_sz = size_of::<DrvPciDevice>();
                        let max_slots = (desc.out_cap as usize) / elem_sz;
                        let count = devs.len().min(max_slots);
                        let bytes = count * elem_sz;
                        if bytes > 0 && !vmm::is_user_range_accessible(desc.out_ptr, bytes, true) {
                            false
                        } else {
                            for (i, d) in devs.iter().take(count).enumerate() {
                                unsafe {
                                    core::ptr::write_unaligned(
                                        (desc.out_ptr as usize + i * elem_sz) as *mut DrvPciDevice,
                                        *d,
                                    );
                                }
                            }
                            desc.out_len = count as u64;
                            true
                        }
                    }
                    Err(_) => false,
                },
                drv_op::PCI_CFG_READ => match crate::drivers::artdrv::op_pci_cfg_read(
                    pid,
                    desc.bus,
                    desc.device,
                    desc.function,
                    desc.port_or_offset as u8,
                ) {
                    Ok(v) => {
                        desc.value_or_class = v;
                        true
                    }
                    Err(_) => false,
                },
                drv_op::PCI_CFG_WRITE => crate::drivers::artdrv::op_pci_cfg_write(
                    pid,
                    desc.bus,
                    desc.device,
                    desc.function,
                    desc.port_or_offset as u8,
                    desc.value_or_class,
                )
                .is_ok(),
                drv_op::PCI_ENABLE_BUSMASTER => crate::drivers::artdrv::op_pci_enable_busmaster(
                    pid,
                    desc.bus,
                    desc.device,
                    desc.function,
                )
                .is_ok(),
                drv_op::MAP_BAR => match crate::drivers::artdrv::op_map_bar(
                    pid,
                    desc.bus,
                    desc.device,
                    desc.function,
                    desc.bar_or_width,
                    desc.byte_len as usize,
                ) {
                    Ok((va, pa, sz)) => {
                        desc.virt_addr = va;
                        desc.phys_addr = pa;
                        desc.byte_len = sz as u64;
                        true
                    }
                    Err(_) => false,
                },
                drv_op::DMA_ALLOC => {
                    match crate::drivers::artdrv::op_dma_alloc(pid, desc.byte_len as usize) {
                        Ok((va, pa, sz)) => {
                            desc.virt_addr = va;
                            desc.phys_addr = pa;
                            desc.byte_len = sz as u64;
                            true
                        }
                        Err(_) => false,
                    }
                }
                drv_op::DMA_FREE => crate::drivers::artdrv::op_dma_free(pid, desc.virt_addr).is_ok(),
                drv_op::IO_READ => match crate::drivers::artdrv::op_io_read(
                    pid,
                    desc.port_or_offset as u16,
                    desc.bar_or_width,
                ) {
                    Ok(v) => {
                        desc.value_or_class = v;
                        true
                    }
                    Err(_) => false,
                },
                drv_op::IO_WRITE => crate::drivers::artdrv::op_io_write(
                    pid,
                    desc.port_or_offset as u16,
                    desc.bar_or_width,
                    desc.value_or_class,
                )
                .is_ok(),
                drv_op::GET_FIRMWARE => match crate::drivers::artdrv::op_get_firmware(pid) {
                    Ok(fw) => {
                        let cap = (desc.out_cap as usize).min(512 * 1024);
                        let take = fw.len().min(cap);
                        if take > 0 && !vmm::is_user_range_accessible(desc.out_ptr, take, true) {
                            false
                        } else {
                            if take > 0 {
                                unsafe {
                                    core::ptr::copy_nonoverlapping(
                                        fw.as_ptr(),
                                        desc.out_ptr as *mut u8,
                                        take,
                                    );
                                }
                            }
                            desc.out_len = take as u64;
                            desc.byte_len = fw.len() as u64;
                            true
                        }
                    }
                    Err(_) => false,
                },
                drv_op::PUBLISH_EVENT => {
                    if let Some(msg) = read_in_str(desc.in_ptr, desc.in_len, 160) {
                        crate::drivers::artdrv::op_publish_event(pid, &msg).is_ok()
                    } else {
                        false
                    }
                }
                drv_op::LIST_DRIVERS => {
                    let inv = crate::drivers::artdrv::format_driver_inventory();
                    let cap = (desc.out_cap as usize).min(16 * 1024);
                    let take = inv.len().min(cap);
                    if take > 0 && !vmm::is_user_range_accessible(desc.out_ptr, take, true) {
                        false
                    } else {
                        if take > 0 {
                            unsafe {
                                core::ptr::copy_nonoverlapping(
                                    inv.as_ptr(),
                                    desc.out_ptr as *mut u8,
                                    take,
                                );
                            }
                        }
                        desc.out_len = take as u64;
                        true
                    }
                }
                drv_op::LOAD_DRIVER => {
                    if let Some(target) = read_in_str(desc.in_ptr, desc.in_len, 256) {
                        let res = if let Some(r) = crate::ui::shell_svc::start_by_id(&target) {
                            r
                        } else if let Some(r) = crate::task::artand::start_by_id(&target) {
                            r
                        } else {
                            crate::drivers::artdrv::load_driver(&target, desc.flags_or_aux != 0)
                        };
                        match res {
                            Ok(new_pid) => {
                                desc.out_len = new_pid;
                                true
                            }
                            Err(_) => false,
                        }
                    } else {
                        false
                    }
                }
                drv_op::UNLOAD_DRIVER => {
                    if let Some(target) = read_in_str(desc.in_ptr, desc.in_len, 128) {
                        if let Some(r) = crate::ui::shell_svc::stop_by_id(&target) {
                            r.is_ok()
                        } else if let Some(r) = crate::task::artand::stop_by_id(&target) {
                            r.is_ok()
                        } else {
                            crate::drivers::artdrv::unload_driver(&target).is_ok()
                        }
                    } else {
                        false
                    }
                }
                drv_op::INSTALL_DRIVER => {
                    if let Some(src) = read_in_str(desc.in_ptr, desc.in_len, 256) {
                        crate::drivers::artdrv::install_driver(&src).is_ok()
                    } else {
                        false
                    }
                }
                drv_op::GET_PCI_IO_BAR => match crate::drivers::artdrv::op_get_pci_io_bar(
                    pid,
                    desc.bus,
                    desc.device,
                    desc.function,
                    desc.bar_or_width,
                ) {
                    Ok(port) => {
                        desc.port_or_offset = port as u32;
                        true
                    }
                    Err(_) => false,
                },
                drv_op::PUBLISH_STATE => {
                    let in_str = if desc.in_len > 0 {
                        read_in_str(desc.in_ptr, desc.in_len, 128).unwrap_or_default()
                    } else {
                        String::new()
                    };
                    let ex_len = (desc.extra_len as usize).min(44);
                    let extra_str = core::str::from_utf8(&desc.extra[..ex_len]).unwrap_or("");
                    crate::drivers::artdrv::op_publish_state(pid, &desc, &in_str, extra_str).is_ok()
                }
                drv_op::POLL_WORK => {
                    let cap = (desc.out_cap as usize).min(65_536);
                    if cap > 0 && desc.out_ptr != 0 {
                        if !vmm::is_user_range_accessible(desc.out_ptr, cap, true) {
                            false
                        } else {
                            let slice = unsafe {
                                core::slice::from_raw_parts_mut(desc.out_ptr as *mut u8, cap)
                            };
                            crate::drivers::artdrv::op_poll_work(pid, &mut desc, Some(slice))
                                .is_ok()
                        }
                    } else {
                        crate::drivers::artdrv::op_poll_work(pid, &mut desc, None).is_ok()
                    }
                }
                drv_op::COMPLETE_WORK => {
                    let in_len = (desc.in_len as usize).min(65_536);
                    if in_len > 0 && desc.in_ptr != 0 {
                        if !vmm::is_user_range_accessible(desc.in_ptr, in_len, false) {
                            false
                        } else {
                            let bytes = unsafe {
                                core::slice::from_raw_parts(desc.in_ptr as *const u8, in_len)
                            };
                            crate::drivers::artdrv::op_complete_work(pid, &desc, Some(bytes))
                                .is_ok()
                        }
                    } else {
                        crate::drivers::artdrv::op_complete_work(pid, &desc, None).is_ok()
                    }
                }
                drv_op::RESTART_DRIVER => {
                    if let Some(target) = read_in_str(desc.in_ptr, desc.in_len, 128) {
                        let res = if let Some(r) = crate::ui::shell_svc::restart_by_id(&target) {
                            r
                        } else if let Some(r) = crate::task::artand::restart_by_id(&target) {
                            r
                        } else {
                            crate::drivers::artdrv::restart_driver(&target)
                        };
                        match res {
                            Ok(new_pid) => {
                                desc.out_len = new_pid;
                                true
                            }
                            Err(_) => false,
                        }
                    } else {
                        false
                    }
                }
                drv_op::LIST_SERVICES => {
                    let tbl = crate::drivers::artdrv::format_services_table();
                    let cap = (desc.out_cap as usize).min(16 * 1024);
                    let take = tbl.len().min(cap);
                    if take > 0 && !vmm::is_user_range_accessible(desc.out_ptr, take, true) {
                        false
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
                        true
                    }
                }
                _ => false,
            };

            if ok {
                unsafe {
                    core::ptr::write_unaligned(arg1 as *mut DrvOpDesc, desc);
                }
                f.rax = 0;
            } else {
                f.rax = SYSCALL_ERR;
            }
        }
        SYS_LOCATION_OP => {
            if !vmm::is_user_range_accessible(arg1, size_of::<LocationFix>(), true) {
                f.rax = SYSCALL_ERR;
                return true;
            }
            let app_id = crate::task::current_task_app_id();
            let res = match arg0 {
                loc_op::GET_FIX => crate::drivers::location::query_fix_for_app(&app_id, false),
                loc_op::REFRESH => crate::drivers::location::query_fix_for_app(&app_id, true),
                loc_op::STATUS => Ok(crate::drivers::location::status_for_app(&app_id)),
                _ => Err("Unknown location op"),
            };
            match res {
                Ok(fix) => {
                    unsafe {
                        core::ptr::write_unaligned(arg1 as *mut LocationFix, fix);
                    }
                    f.rax = 0;
                }
                Err(_) => f.rax = SYSCALL_ERR,
            }
        }
        _ => return false,
    }
    true
}
