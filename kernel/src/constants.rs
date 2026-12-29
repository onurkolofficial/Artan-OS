//! # Artan OS Kernel-Wide Canonical Constants (`kernel/src/constants.rs`)
//!
//! Centralizes all structured English configuration paths, keys, serialized option
//! values, CLI aliases, hardware/PCI descriptors, and system identifiers across the
//! entire Artan OS kernel (`BOOL`, `PATH`, `DRIVER`, `SYSTEM`, plus `ui::*`).
//!
//! ## Design Goals
//! - **Single Source of Truth:** Zero scattered magic strings across `drivers/*`,
//!   `font.rs`, `i18n.rs`, `recovery.rs`, `security.rs`, `task/*`, `shell.rs`, and `ui/*`.
//! - **Hierarchical Dot-Access:** Ergonomic zero-cost compile-time `const` namespaces
//!   (e.g., `DRIVER.POWER.PROFILE.POWER_SAVER`, `DRIVER.CLOCK.DATE_FMT.DMY`,
//!   `SYSTEM.BOOT.MODE.SAFE`, `PATH.CFG.CLOCK`, `ui::PANEL.SIZE.CONTENT`).
//! - **100% English Core:** Internal configs, serial logs, and descriptors remain
//!   strictly English; end-user UI translations live exclusively in `.artloc` packs.

#![allow(non_snake_case, dead_code)]

pub use crate::ui::constants as ui;

/// Case-insensitive ASCII matcher against a canonical slice of option aliases.
#[inline]
pub fn matches_any(input: &str, aliases: &[&str]) -> bool {
    let s = input.trim();
    aliases.iter().any(|&a| s.eq_ignore_ascii_case(a))
}

/// Parses standard English boolean config/CLI flags (`true`/`1`/`on` vs `false`/`0`/`off`).
#[inline]
pub fn parse_bool_flag(raw: &str) -> Option<bool> {
    let s = raw.trim();
    if matches_any(s, BOOL.TRUE_ALIASES) {
        Some(true)
    } else if matches_any(s, BOOL.FALSE_ALIASES) {
        Some(false)
    } else {
        None
    }
}

// ============================================================================
// Boolean Config & CLI Constants (`BOOL.*`)
// ============================================================================

pub struct BoolConstants {
    pub TRUE: &'static str,
    pub FALSE: &'static str,
    pub ON: &'static str,
    pub OFF: &'static str,
    pub TRUE_ALIASES: &'static [&'static str],
    pub FALSE_ALIASES: &'static [&'static str],
}

pub const BOOL: BoolConstants = BoolConstants {
    TRUE: "true",
    FALSE: "false",
    ON: "on",
    OFF: "off",
    TRUE_ALIASES: &["true", "1", "on"],
    FALSE_ALIASES: &["false", "0", "off"],
};

// ============================================================================
// Canonical VFS Paths (`PATH.CFG.*`, `PATH.DIR.*`, `PATH.APP.*`)
// ============================================================================

pub struct ConfigPathConstants {
    pub DESKTOP: &'static str,
    pub DESKTOP_ICONS: &'static str,
    pub AUDIO: &'static str,
    pub POWER: &'static str,
    pub BLUETOOTH: &'static str,
    pub DISPLAY: &'static str,
    pub INPUT: &'static str,
    pub CLOCK: &'static str,
    pub NETWORK: &'static str,
    pub LOCALE: &'static str,
    pub FONT: &'static str,
    pub BOOT_MODE: &'static str,
    pub INSTALLED: &'static str,
    pub OS_ENTRIES: &'static str,
    pub USERS: &'static str,
    pub SESSION: &'static str,
    pub AUTOSTART: &'static str,
    pub PENDING_UPDATE: &'static str,
    pub LAST_UPDATE_LOG: &'static str,
    pub ROOTS_CA: &'static str,
    pub CUSTOM_ROOTS_CA: &'static str,
}

pub struct DirPathConstants {
    pub SYSTEM_APPS: &'static str,
    pub USER_APPS: &'static str,
    pub SYSTEM_FONTS: &'static str,
    pub SYSTEM_LANGUAGES: &'static str,
    pub SYSTEM_ICONS: &'static str,
    pub SYSTEM_IMAGES: &'static str,
    pub SYSTEM_WALLPAPERS: &'static str,
    pub SYSTEM_THEMES: &'static str,
    pub SYSTEM_DRIVERS: &'static str,
    pub SYSTEM_SECURITY: &'static str,
    pub USER_DRIVERS: &'static str,
    pub DATA_ROOT: &'static str,
    pub DATA_APPS: &'static str,
    pub DATA_LOGS: &'static str,
    pub SYSTEM_LOGS: &'static str,
    pub DATA_SYSTEM: &'static str,
    pub DATA_TEMP: &'static str,
    pub CRASHES: &'static str,
    pub USERS_HOME: &'static str,
}

pub struct AppPathConstants {
    pub TERMINAL: &'static str,
    pub MONITOR: &'static str,
    pub FILE_MANAGER: &'static str,
    pub SETTINGS: &'static str,
    pub UIKIT: &'static str,
    pub DEVICES: &'static str,
    pub INSTALLER: &'static str,
    pub STORE: &'static str,
    pub CAPTURE: &'static str,
    pub NOTEPAD: &'static str,
    pub PHOTOS: &'static str,
    pub CLOCK: &'static str,
    pub VIDEO: &'static str,
    pub MEDIA: &'static str,
    pub ARCHIVE: &'static str,
}

pub struct PathConstants {
    pub CFG: ConfigPathConstants,
    pub DIR: DirPathConstants,
    pub APP: AppPathConstants,
}

pub const PATH: PathConstants = PathConstants {
    CFG: ConfigPathConstants {
        DESKTOP: "/Data/System/desktop.cfg",
        DESKTOP_ICONS: "/Data/System/desktop_icons.cfg",
        AUDIO: "/Data/System/audio.cfg",
        POWER: "/Data/System/power.cfg",
        BLUETOOTH: "/Data/System/bluetooth.cfg",
        DISPLAY: "/Data/System/display.cfg",
        INPUT: "/Data/System/input.cfg",
        CLOCK: "/Data/System/clock.cfg",
        NETWORK: "/Data/System/network.cfg",
        LOCALE: "/Data/System/locale.cfg",
        FONT: "/Data/System/font.cfg",
        BOOT_MODE: "/Data/System/boot_mode.cfg",
        INSTALLED: "/Data/System/installed.cfg",
        OS_ENTRIES: "/Data/System/os_entries.cfg",
        USERS: "/Data/System/users.cfg",
        SESSION: "/Data/System/session.cfg",
        AUTOSTART: "/Data/System/autostart.cfg",
        PENDING_UPDATE: "/Data/System/pending_update.cfg",
        LAST_UPDATE_LOG: "/Data/Logs/System/last_update.log",
        ROOTS_CA: "/System/Security/roots.ca",
        CUSTOM_ROOTS_CA: "/Data/System/custom_roots.ca",
    },
    DIR: DirPathConstants {
        SYSTEM_APPS: "/System/Apps",
        USER_APPS: "/Artan/Apps",
        SYSTEM_FONTS: "/System/Fonts",
        SYSTEM_LANGUAGES: "/System/Languages",
        SYSTEM_ICONS: "/System/ui/Icons",
        SYSTEM_IMAGES: "/System/ui/Images",
        SYSTEM_WALLPAPERS: "/System/ui/Wallpapers",
        SYSTEM_THEMES: "/System/ui/Themes",
        SYSTEM_DRIVERS: "/System/Drivers",
        SYSTEM_SECURITY: "/System/Security",
        USER_DRIVERS: "/Artan/Drivers",
        DATA_ROOT: "/Data",
        DATA_APPS: "/Data/Apps",
        DATA_LOGS: "/Data/Logs",
        SYSTEM_LOGS: "/Data/Logs/System",
        DATA_SYSTEM: "/Data/System",
        DATA_TEMP: "/Data/Temp",
        CRASHES: "/Data/Logs/System",
        USERS_HOME: "/Artan/Users",
    },
    APP: AppPathConstants {
        TERMINAL: "/System/Apps/terminal.artapp",
        MONITOR: "/System/Apps/monitor.artapp",
        FILE_MANAGER: "/System/Apps/filemanager.artapp",
        SETTINGS: "/System/Apps/settings.artapp",
        UIKIT: "/System/Apps/uikit.artapp",
        DEVICES: "/System/Apps/devices.artapp",
        INSTALLER: "/System/Apps/installer.artapp",
        STORE: "/System/Apps/store.artapp",
        CAPTURE: "/System/Apps/capture.artapp",
        NOTEPAD: "/System/Apps/notepad.artapp",
        PHOTOS: "/System/Apps/photos.artapp",
        CLOCK: "/System/Apps/clock.artapp",
        VIDEO: "/System/Apps/video.artapp",
        MEDIA: "/System/Apps/media.artapp",
        ARCHIVE: "/System/Apps/archive.artapp",
    },
};

// ============================================================================
// Hardware & Driver Subsystem Constants (`DRIVER.*`)
// ============================================================================

pub struct PowerProfileConstants {
    pub PERFORMANCE: &'static str,
    pub BALANCED: &'static str,
    pub POWER_SAVER: &'static str,
    pub PERFORMANCE_LABEL: &'static str,
    pub BALANCED_LABEL: &'static str,
    pub POWER_SAVER_LABEL: &'static str,
    pub PERFORMANCE_ALIASES: &'static [&'static str],
    pub BALANCED_ALIASES: &'static [&'static str],
    pub POWER_SAVER_ALIASES: &'static [&'static str],
}

pub struct PowerKeyConstants {
    pub PROFILE: &'static str,
}

pub struct PowerDriverConstants {
    pub PROFILE: PowerProfileConstants,
    pub KEY: PowerKeyConstants,
}

pub struct KeyboardLayoutConstants {
    pub US: &'static str,
    pub TR_Q: &'static str,
    pub TR_F: &'static str,
    pub US_BADGE: &'static str,
    pub TR_Q_BADGE: &'static str,
    pub TR_F_BADGE: &'static str,
    pub US_NAME: &'static str,
    pub TR_Q_NAME: &'static str,
    pub TR_F_NAME: &'static str,
    pub US_ALIASES: &'static [&'static str],
    pub TR_Q_ALIASES: &'static [&'static str],
    pub TR_F_ALIASES: &'static [&'static str],
}

pub struct KeyboardKeyConstants {
    pub LAYOUT: &'static str,
}

pub struct KeyboardDriverConstants {
    pub LAYOUT: KeyboardLayoutConstants,
    pub KEY: KeyboardKeyConstants,
}

pub struct ClockDateFmtConstants {
    pub DMY: &'static str,
    pub YMD: &'static str,
    pub MDY: &'static str,
    pub DMY_LABEL: &'static str,
    pub YMD_LABEL: &'static str,
    pub MDY_LABEL: &'static str,
    pub DMY_ALIASES: &'static [&'static str],
    pub YMD_ALIASES: &'static [&'static str],
    pub MDY_ALIASES: &'static [&'static str],
}

pub struct ClockTimeFmtConstants {
    pub H24: &'static str,
    pub H12: &'static str,
    pub H24_ALIASES: &'static [&'static str],
    pub H12_ALIASES: &'static [&'static str],
}

pub struct ClockKeyConstants {
    pub TZ_OFFSET_MINS: &'static str,
    pub DATE_FORMAT: &'static str,
    pub TIME_FORMAT: &'static str,
}

pub struct ClockDriverConstants {
    pub DATE_FMT: ClockDateFmtConstants,
    pub TIME_FMT: ClockTimeFmtConstants,
    pub KEY: ClockKeyConstants,
}

pub struct AudioKeyConstants {
    pub VOLUME: &'static str,
    pub MUTED: &'static str,
}

pub struct AudioDriverConstants {
    pub KEY: AudioKeyConstants,
    pub FALLBACK_DEVICE: &'static str,
}

pub struct DisplayKeyConstants {
    pub BRIGHTNESS: &'static str,
    pub NIGHT_LIGHT: &'static str,
}

pub struct DisplayPixelFmtConstants {
    pub RGBX8888: &'static str,
    pub BGRX8888: &'static str,
    pub UNKNOWN32: &'static str,
}

pub struct DisplayDriverConstants {
    pub KEY: DisplayKeyConstants,
    pub PIXEL_FMT: DisplayPixelFmtConstants,
}

pub struct BluetoothKeyConstants {
    pub POWERED: &'static str,
    pub DISCOVERABLE: &'static str,
    pub AUTO_RECONNECT: &'static str,
    pub AUDIO_PROFILE: &'static str,
    pub DEVICE: &'static str,
}

pub struct BluetoothDriverConstants {
    pub KEY: BluetoothKeyConstants,
    pub VIRTUAL_CONTROLLER: &'static str,
}

pub struct NetKeyConstants {
    pub IP: &'static str,
    pub GATEWAY: &'static str,
    pub DNS: &'static str,
    pub WIFI_ENABLED: &'static str,
    pub WIFI_SSID: &'static str,
    pub WIFI_AUTOCONNECT: &'static str,
    pub WIFI_RAND_MAC: &'static str,
    pub WIFI_BAND: &'static str,
    pub ETH_METERED: &'static str,
    pub ETH_AUTO_DHCP: &'static str,
    pub VPN_ENABLED: &'static str,
    pub VPN_PROFILE: &'static str,
    pub VPN_PROTOCOL: &'static str,
    pub VPN_KILLSWITCH: &'static str,
    pub VPN_AUTOCONNECT: &'static str,
    pub VPN_DNS_PROTECT: &'static str,
    pub IPV6_ENABLED: &'static str,
    pub IPV6_SLAAC: &'static str,
    pub TLS_STRICT_VERIFY: &'static str,
    pub HOTSPOT_SSID: &'static str,
    pub HOTSPOT_PASSWORD: &'static str,
    pub HOTSPOT_BAND: &'static str,
    pub HOTSPOT_SECURITY: &'static str,
    pub HOTSPOT_SHARE_FROM: &'static str,
    pub HOTSPOT_MAX_CLIENTS: &'static str,
}

pub struct NetDriverConstants {
    pub KEY: NetKeyConstants,
    pub FALLBACK_LOOPBACK: &'static str,
}

pub struct StorageKindConstants {
    pub AHCI_SATA: &'static str,
    pub NVME_PCIE: &'static str,
    pub ATA_IDE: &'static str,
}

pub struct StorageSchemeConstants {
    pub RAW_FAT: &'static str,
    pub FAT_PERSISTENT: &'static str,
    pub MBR: &'static str,
    pub NVME_NAMESPACE: &'static str,
}

pub struct StorageDriverConstants {
    pub KIND: StorageKindConstants,
    pub SCHEME: StorageSchemeConstants,
}

pub struct PciClassConstants {
    pub AHCI_SATA: &'static str,
    pub NVME_SSD: &'static str,
    pub ATA_IDE: &'static str,
    pub STORAGE: &'static str,
    pub ETHERNET: &'static str,
    pub WIFI: &'static str,
    pub NETWORK: &'static str,
    pub VGA_GPU: &'static str,
    pub DISPLAY_3D: &'static str,
    pub DISPLAY: &'static str,
    pub INTEL_HDA: &'static str,
    pub AC97_AUDIO: &'static str,
    pub MULTIMEDIA_AUDIO: &'static str,
    pub HOST_BRIDGE: &'static str,
    pub ISA_LPC_BRIDGE: &'static str,
    pub PCIE_BRIDGE: &'static str,
    pub SYSTEM_BRIDGE: &'static str,
    pub USB_XHCI: &'static str,
    pub USB_EHCI: &'static str,
    pub USB_UHCI: &'static str,
    pub SMBUS: &'static str,
    pub SERIAL_BUS: &'static str,
    pub BLUETOOTH_HCI: &'static str,
    pub WIRELESS: &'static str,
    pub GENERIC: &'static str,
}

pub struct PciDriverConstants {
    pub CLASS: PciClassConstants,
}

pub struct DriverConstants {
    pub POWER: PowerDriverConstants,
    pub KEYBOARD: KeyboardDriverConstants,
    pub CLOCK: ClockDriverConstants,
    pub AUDIO: AudioDriverConstants,
    pub DISPLAY: DisplayDriverConstants,
    pub BLUETOOTH: BluetoothDriverConstants,
    pub NET: NetDriverConstants,
    pub STORAGE: StorageDriverConstants,
    pub PCI: PciDriverConstants,
}

pub const DRIVER: DriverConstants = DriverConstants {
    POWER: PowerDriverConstants {
        PROFILE: PowerProfileConstants {
            PERFORMANCE: "performance",
            BALANCED: "balanced",
            POWER_SAVER: "powersaver",
            PERFORMANCE_LABEL: "Performance",
            BALANCED_LABEL: "Balanced",
            POWER_SAVER_LABEL: "Power Saver",
            PERFORMANCE_ALIASES: &["performance", "perf", "0"],
            BALANCED_ALIASES: &["balanced", "bal", "1"],
            POWER_SAVER_ALIASES: &["powersaver", "power_saver", "save", "saver", "2"],
        },
        KEY: PowerKeyConstants { PROFILE: "profile" },
    },
    KEYBOARD: KeyboardDriverConstants {
        LAYOUT: KeyboardLayoutConstants {
            US: "us",
            TR_Q: "trq",
            TR_F: "trf",
            US_BADGE: "US",
            TR_Q_BADGE: "TR-Q",
            TR_F_BADGE: "TR-F",
            US_NAME: "US QWERTY",
            TR_Q_NAME: "Turkish Q",
            TR_F_NAME: "Turkish F",
            US_ALIASES: &["us", "en", "qwerty", "0"],
            TR_Q_ALIASES: &["trq", "tr-q", "tr", "1"],
            TR_F_ALIASES: &["trf", "tr-f", "f", "2"],
        },
        KEY: KeyboardKeyConstants { LAYOUT: "layout" },
    },
    CLOCK: ClockDriverConstants {
        DATE_FMT: ClockDateFmtConstants {
            DMY: "dmy",
            YMD: "ymd",
            MDY: "mdy",
            DMY_LABEL: "DD.MM.YYYY",
            YMD_LABEL: "YYYY-MM-DD",
            MDY_LABEL: "MM/DD/YYYY",
            DMY_ALIASES: &["dmy", "dot", "0"],
            YMD_ALIASES: &["ymd", "iso", "1"],
            MDY_ALIASES: &["mdy", "us", "2"],
        },
        TIME_FMT: ClockTimeFmtConstants {
            H24: "24h",
            H12: "12h",
            H24_ALIASES: &["24h", "24", "0"],
            H12_ALIASES: &["12h", "12", "1"],
        },
        KEY: ClockKeyConstants {
            TZ_OFFSET_MINS: "tz_offset_mins",
            DATE_FORMAT: "date_format",
            TIME_FORMAT: "time_format",
        },
    },
    AUDIO: AudioDriverConstants {
        KEY: AudioKeyConstants {
            VOLUME: "volume",
            MUTED: "muted",
        },
        FALLBACK_DEVICE: "PC Speaker (8254 PIT Ch2)",
    },
    DISPLAY: DisplayDriverConstants {
        KEY: DisplayKeyConstants {
            BRIGHTNESS: "brightness",
            NIGHT_LIGHT: "night_light",
        },
        PIXEL_FMT: DisplayPixelFmtConstants {
            RGBX8888: "RGBX8888",
            BGRX8888: "BGRX8888",
            UNKNOWN32: "Unknown32",
        },
    },
    BLUETOOTH: BluetoothDriverConstants {
        KEY: BluetoothKeyConstants {
            POWERED: "powered",
            DISCOVERABLE: "discoverable",
            AUTO_RECONNECT: "auto_reconnect",
            AUDIO_PROFILE: "audio_profile",
            DEVICE: "device",
        },
        VIRTUAL_CONTROLLER: "Artan Virtual HCI 5.2 (USB/PCI)",
    },
    NET: NetDriverConstants {
        KEY: NetKeyConstants {
            IP: "ip",
            GATEWAY: "gateway",
            DNS: "dns",
            WIFI_ENABLED: "wifi_enabled",
            WIFI_SSID: "wifi_ssid",
            WIFI_AUTOCONNECT: "wifi_autoconnect",
            WIFI_RAND_MAC: "wifi_rand_mac",
            WIFI_BAND: "wifi_band",
            ETH_METERED: "eth_metered",
            ETH_AUTO_DHCP: "eth_auto_dhcp",
            VPN_ENABLED: "vpn_enabled",
            VPN_PROFILE: "vpn_profile",
            VPN_PROTOCOL: "vpn_protocol",
            VPN_KILLSWITCH: "vpn_killswitch",
            VPN_AUTOCONNECT: "vpn_autoconnect",
            VPN_DNS_PROTECT: "vpn_dns_protect",
            IPV6_ENABLED: "ipv6_enabled",
            IPV6_SLAAC: "ipv6_slaac",
            TLS_STRICT_VERIFY: "tls_strict_verify",
            HOTSPOT_SSID: "hotspot_ssid",
            HOTSPOT_PASSWORD: "hotspot_password",
            HOTSPOT_BAND: "hotspot_band",
            HOTSPOT_SECURITY: "hotspot_security",
            HOTSPOT_SHARE_FROM: "hotspot_share_from",
            HOTSPOT_MAX_CLIENTS: "hotspot_max_clients",
        },
        FALLBACK_LOOPBACK: "Virtual Loopback (No NIC)",
    },
    STORAGE: StorageDriverConstants {
        KIND: StorageKindConstants {
            AHCI_SATA: "AHCI SATA",
            NVME_PCIE: "NVMe PCIe",
            ATA_IDE: "ATA / IDE",
        },
        SCHEME: StorageSchemeConstants {
            RAW_FAT: "RAW/Superfloppy (FAT)",
            FAT_PERSISTENT: "FAT (Artan Persistent Disk)",
            MBR: "MBR Partition Table",
            NVME_NAMESPACE: "NVMe Namespace",
        },
    },
    PCI: PciDriverConstants {
        CLASS: PciClassConstants {
            AHCI_SATA: "AHCI SATA HBA",
            NVME_SSD: "NVMe SSD",
            ATA_IDE: "ATA / IDE Controller",
            STORAGE: "Storage Controller",
            ETHERNET: "Ethernet Controller",
            WIFI: "Wi-Fi / Wireless Network",
            NETWORK: "Network Controller",
            VGA_GPU: "VGA / GPU Display Adapter",
            DISPLAY_3D: "3D / Display GPU",
            DISPLAY: "Display Controller",
            INTEL_HDA: "Intel HD Audio (HDA)",
            AC97_AUDIO: "AC'97 Audio Controller",
            MULTIMEDIA_AUDIO: "Multimedia Audio",
            HOST_BRIDGE: "Host Bridge",
            ISA_LPC_BRIDGE: "ISA / LPC Bridge",
            PCIE_BRIDGE: "PCIe Bridge",
            SYSTEM_BRIDGE: "System Bridge",
            USB_XHCI: "USB 3.x xHCI",
            USB_EHCI: "USB 2.0 EHCI",
            USB_UHCI: "USB 1.1 UHCI",
            SMBUS: "SMBus Controller",
            SERIAL_BUS: "Serial Bus Controller",
            BLUETOOTH_HCI: "Bluetooth HCI",
            WIRELESS: "Wireless Controller",
            GENERIC: "PCI Device",
        },
    },
};

// ============================================================================
// Core Kernel System Constants (`SYSTEM.*`)
// ============================================================================

pub struct BootModeConstants {
    pub NORMAL: &'static str,
    pub SAFE: &'static str,
    pub RECOVERY: &'static str,
    pub NORMAL_LABEL: &'static str,
    pub SAFE_LABEL: &'static str,
    pub RECOVERY_LABEL: &'static str,
    pub NORMAL_ALIASES: &'static [&'static str],
    pub SAFE_ALIASES: &'static [&'static str],
    pub RECOVERY_ALIASES: &'static [&'static str],
}

pub struct BootKeyConstants {
    pub MODE: &'static str,
    pub ONCE: &'static str,
}

pub struct BootSystemConstants {
    pub MODE: BootModeConstants,
    pub KEY: BootKeyConstants,
}

pub struct UserRoleConstants {
    pub STANDARD: &'static str,
    pub ADMIN: &'static str,
    pub STANDARD_LABEL: &'static str,
    pub ADMIN_LABEL: &'static str,
    pub ADMIN_ALIASES: &'static [&'static str],
}

pub struct SessionStateConstants {
    pub SIGNED_OUT: &'static str,
    pub ACTIVE: &'static str,
    pub LOCKED: &'static str,
}

pub struct SecurityKeyConstants {
    pub LAST_USER: &'static str,
    pub REQUIRE_LOGIN: &'static str,
    pub UAC_MODE: &'static str,
}

pub struct SecuritySystemConstants {
    pub ROLE: UserRoleConstants,
    pub SESSION: SessionStateConstants,
    pub KEY: SecurityKeyConstants,
    pub HOME_SUBDIRS: &'static [&'static str],
    pub DEFAULT_ADMIN_USER: &'static str,
    pub DEFAULT_ADMIN_NAME: &'static str,
    pub DEFAULT_GUEST_USER: &'static str,
    pub DEFAULT_GUEST_NAME: &'static str,
}

pub struct LocaleCodeConstants {
    pub TR_TR: &'static str,
    pub EN_US: &'static str,
    pub TR_SHORT: &'static str,
    pub EN_SHORT: &'static str,
    pub TR_ALIASES: &'static [&'static str],
    pub EN_ALIASES: &'static [&'static str],
}

pub struct LocaleKeyConstants {
    pub LOCALE: &'static str,
}

pub struct LocaleSystemConstants {
    pub CODE: LocaleCodeConstants,
    pub KEY: LocaleKeyConstants,
}

pub struct FontProfileConstants {
    pub SANS: &'static str,
    pub MONO: &'static str,
    pub BOLD: &'static str,
    pub SANS_NAME: &'static str,
    pub MONO_NAME: &'static str,
    pub BOLD_NAME: &'static str,
    pub SANS_ALIASES: &'static [&'static str],
    pub MONO_ALIASES: &'static [&'static str],
    pub BOLD_ALIASES: &'static [&'static str],
}

pub struct FontStemConstants {
    pub ARTAN_SANS: &'static str,
    pub ARTAN_SANS_LIGHT: &'static str,
    pub ARTAN_SANS_MEDIUM: &'static str,
    pub ARTAN_SANS_SEMIBOLD: &'static str,
    pub ARTAN_SANS_BOLD: &'static str,
    pub LIBERATION_SANS: &'static str,
    pub LIBERATION_SANS_BOLD: &'static str,
    pub LIBERATION_SERIF: &'static str,
    pub LIBERATION_MONO: &'static str,
    pub CARLITO: &'static str,
}

pub struct FontAliasConstants {
    pub ARTAN: &'static [&'static str],
    pub ARTAN_LIGHT: &'static [&'static str],
    pub ARTAN_MEDIUM: &'static [&'static str],
    pub ARTAN_SEMIBOLD: &'static [&'static str],
    pub ARTAN_BOLD: &'static [&'static str],
    pub ARIAL: &'static [&'static str],
    pub ARIAL_BOLD: &'static [&'static str],
    pub TIMES: &'static [&'static str],
    pub TAHOMA: &'static [&'static str],
    pub COURIER: &'static [&'static str],
}

pub struct FontSizeConstants {
    pub SMALL: &'static str,
    pub MEDIUM: &'static str,
    pub LARGE: &'static str,
    pub XLARGE: &'static str,
    pub SMALL_ALIASES: &'static [&'static str],
    pub MEDIUM_ALIASES: &'static [&'static str],
    pub LARGE_ALIASES: &'static [&'static str],
    pub XLARGE_ALIASES: &'static [&'static str],
}

pub struct FontKeyConstants {
    pub FONT: &'static str,
    pub PROFILE: &'static str,
    pub SIZE: &'static str,
}

pub struct FontSystemConstants {
    pub PROFILE: FontProfileConstants,
    pub STEM: FontStemConstants,
    pub ALIAS: FontAliasConstants,
    pub SIZE: FontSizeConstants,
    pub KEY: FontKeyConstants,
}

pub struct AutostartStateConstants {
    pub ENABLED: &'static str,
    pub DISABLED: &'static str,
}

pub struct UpdateKeyConstants {
    pub VERSION: &'static str,
    pub NOTE: &'static str,
    pub PENDING: &'static str,
}

pub struct ImageFormatConstants {
    pub PNG: &'static str,
    pub JPEG: &'static str,
    pub BMP: &'static str,
    pub GIF: &'static str,
    pub WEBP: &'static str,
    pub ICO: &'static str,
    pub TGA: &'static str,
    pub PNM: &'static str,
    pub EXTS: &'static [&'static str],
}

pub struct VideoFormatConstants {
    pub AVI: &'static str,
    pub MP4: &'static str,
    pub MKV: &'static str,
    pub WEBM: &'static str,
    pub MOV: &'static str,
    pub MJPEG: &'static str,
    pub Y4M: &'static str,
    pub ARTVID: &'static str,
    pub EXTS: &'static [&'static str],
}

pub struct SystemConstants {
    pub BOOT: BootSystemConstants,
    pub SECURITY: SecuritySystemConstants,
    pub LOCALE: LocaleSystemConstants,
    pub FONT: FontSystemConstants,
    pub AUTOSTART: AutostartStateConstants,
    pub UPDATE: UpdateKeyConstants,
    pub IMAGE: ImageFormatConstants,
    pub VIDEO: VideoFormatConstants,
}

pub const SYSTEM: SystemConstants = SystemConstants {
    BOOT: BootSystemConstants {
        MODE: BootModeConstants {
            NORMAL: "normal",
            SAFE: "safe",
            RECOVERY: "recovery",
            NORMAL_LABEL: "Normal",
            SAFE_LABEL: "Safe Mode",
            RECOVERY_LABEL: "Recovery",
            NORMAL_ALIASES: &["normal", "default", "0"],
            SAFE_ALIASES: &["safe", "safemode", "safe_mode", "1"],
            RECOVERY_ALIASES: &["recovery", "rescue", "2"],
        },
        KEY: BootKeyConstants {
            MODE: "mode",
            ONCE: "once",
        },
    },
    SECURITY: SecuritySystemConstants {
        ROLE: UserRoleConstants {
            STANDARD: "standard",
            ADMIN: "admin",
            STANDARD_LABEL: "Standard",
            ADMIN_LABEL: "Administrator",
            ADMIN_ALIASES: &["admin", "administrator"],
        },
        SESSION: SessionStateConstants {
            SIGNED_OUT: "signed_out",
            ACTIVE: "active",
            LOCKED: "locked",
        },
        KEY: SecurityKeyConstants {
            LAST_USER: "last_user",
            REQUIRE_LOGIN: "require_login",
            UAC_MODE: "uac_mode",
        },
        HOME_SUBDIRS: &["Desktop", "Documents", "Downloads", "Pictures", "Videos"],
        DEFAULT_ADMIN_USER: "artan",
        DEFAULT_ADMIN_NAME: "Artan Admin",
        DEFAULT_GUEST_USER: "guest",
        DEFAULT_GUEST_NAME: "Guest User",
    },
    LOCALE: LocaleSystemConstants {
        CODE: LocaleCodeConstants {
            TR_TR: "tr-TR",
            EN_US: "en-US",
            TR_SHORT: "tr",
            EN_SHORT: "en",
            TR_ALIASES: &["tr", "tr-TR", "tr_TR", "turkish", "turkce", "0"],
            EN_ALIASES: &["en", "en-US", "en_US", "english", "1"],
        },
        KEY: LocaleKeyConstants { LOCALE: "locale" },
    },
    FONT: FontSystemConstants {
        PROFILE: FontProfileConstants {
            SANS: "sans",
            MONO: "mono",
            BOLD: "bold",
            SANS_NAME: "Artan Sans",
            MONO_NAME: "Artan Mono",
            BOLD_NAME: "Artan Bold",
            SANS_ALIASES: &["sans", "artan-sans", "Artan Sans", "0"],
            MONO_ALIASES: &["mono", "artan-mono", "Artan Mono", "1"],
            BOLD_ALIASES: &["bold", "artan-bold", "Artan Bold", "2"],
        },
        STEM: FontStemConstants {
            ARTAN_SANS: "ArtanSans",
            ARTAN_SANS_LIGHT: "ArtanSansLight",
            ARTAN_SANS_MEDIUM: "ArtanSansMedium",
            ARTAN_SANS_SEMIBOLD: "ArtanSansSemiBold",
            ARTAN_SANS_BOLD: "ArtanSansBold",
            LIBERATION_SANS: "LiberationSans",
            LIBERATION_SANS_BOLD: "LiberationSansBold",
            LIBERATION_SERIF: "LiberationSerif",
            LIBERATION_MONO: "LiberationMono",
            CARLITO: "Carlito",
        },
        ALIAS: FontAliasConstants {
            ARTAN: &["artan", "artansans", "artan_sans", "artan-sans", "sans", "regular", "default"],
            ARTAN_LIGHT: &["artan-light", "artan_light", "artanlight", "light"],
            ARTAN_MEDIUM: &["artan-medium", "artan_medium", "artanmedium", "medium"],
            ARTAN_SEMIBOLD: &["artan-semibold", "artan_semibold", "artansemibold", "semibold", "semi"],
            ARTAN_BOLD: &["artan-bold", "artan_bold", "artanbold", "bold"],
            ARIAL: &["arial"],
            ARIAL_BOLD: &["arialbold", "arial-bold"],
            TIMES: &["times", "timesnewroman", "serif"],
            TAHOMA: &["tahoma", "calibri", "verdana", "ui"],
            COURIER: &["courier", "consolas", "mono"],
        },
        SIZE: FontSizeConstants {
            SMALL: "small",
            MEDIUM: "medium",
            LARGE: "large",
            XLARGE: "xlarge",
            SMALL_ALIASES: &["small", "sm", "s", "14", "compact"],
            MEDIUM_ALIASES: &["medium", "md", "m", "normal", "default", "16"],
            LARGE_ALIASES: &["large", "lg", "l", "big", "18"],
            XLARGE_ALIASES: &["xlarge", "xl", "x-large", "extra", "huge", "20"],
        },
        KEY: FontKeyConstants {
            FONT: "font",
            PROFILE: "profile",
            SIZE: "size",
        },
    },
    AUTOSTART: AutostartStateConstants {
        ENABLED: "enabled",
        DISABLED: "disabled",
    },
    UPDATE: UpdateKeyConstants {
        VERSION: "version",
        NOTE: "note",
        PENDING: "pending",
    },
    IMAGE: ImageFormatConstants {
        PNG: "PNG",
        JPEG: "JPEG",
        BMP: "BMP",
        GIF: "GIF",
        WEBP: "WebP",
        ICO: "ICO",
        TGA: "TGA",
        PNM: "PNM",
        EXTS: &[
            "png", "jpg", "jpeg", "gif", "webp", "bmp", "ico", "cur", "tga", "ppm", "pgm", "pbm",
            "pnm",
        ],
    },
    VIDEO: VideoFormatConstants {
        AVI: "AVI",
        MP4: "MP4",
        MKV: "MKV",
        WEBM: "WebM",
        MOV: "MOV",
        MJPEG: "MJPEG",
        Y4M: "Y4M",
        ARTVID: "ARTVID",
        EXTS: &[
            "avi", "mp4", "mkv", "webm", "mov", "m4v", "mjpeg", "mjpg", "y4m", "artvid",
        ],
    },
};
