//! # Artan OS UEFI Multi-OS Discovery & Operating System Selector (`boot/src/boot_menu.rs`)
//!
//! Pure `#![no_std]` (zero `alloc`, zero floating-point) UEFI Boot Manager that:
//! 1. Detects USB / removable boot media via `EFI_DEVICE_PATH_PROTOCOL` & `EFI_BLOCK_IO_PROTOCOL`.
//! 2. Scans every EFI System Partition (`EFI_SIMPLE_FILE_SYSTEM_PROTOCOL`) for other
//!    installed operating systems (Windows, Ubuntu, Fedora, Debian, Arch, Manjaro, openSUSE,
//!    Pop!_OS, Linux Mint, Kali, systemd-boot, GRUB, OpenCore/macOS, FreeBSD, and generic
//!    `\EFI\<Vendor>\*.efi` loaders).
//! 3. When Artan OS is installed and at least one other OS is present (or `boot_menu=always`
//!    / `F10`), displays a modern, double-buffered, mouse- & keyboard-driven graphical
//!    **Artan OS Operating System Selector** capable of chainloading any discovered OS
//!    via UEFI `LoadImage` + `StartImage`.

use core::ffi::c_void;

use artan_shared::font8x16::{glyph_16_for, GLYPH_HEIGHT_16, GLYPH_WIDTH};
use artan_shared::{FramebufferInfo, PixelFormat};

use crate::boot_log;
use crate::uefi::{
    is_error, EfiAbsolutePointerProtocol, EfiAbsolutePointerState, EfiBlockIoProtocol,
    EfiBootServices, EfiDevicePathHeader, EfiFileInfoHeader, EfiFileProtocol, EfiHandle,
    EfiInputKey, EfiSimpleFileSystemProtocol, EfiSimplePointerProtocol, EfiSimplePointerState,
    EfiStatus, EfiSystemTable, ALLOCATE_ANY_PAGES, EFI_ABSOLUTE_POINTER_PROTOCOL_GUID,
    EFI_BLOCK_IO_PROTOCOL_GUID, EFI_BY_PROTOCOL, EFI_DEVICE_PATH_PROTOCOL_GUID,
    EFI_FILE_DIRECTORY, EFI_FILE_MODE_READ, EFI_LOADER_DATA, EFI_RESET_COLD, EFI_RESET_SHUTDOWN,
    EFI_SIMPLE_FILE_SYSTEM_PROTOCOL_GUID, EFI_SIMPLE_POINTER_PROTOCOL_GUID,
};

/// Maximum OS entries shown in the UEFI Operating System Selector (Entry 0 = Artan OS).
pub const MAX_OS_ENTRIES: usize = 12;

/// Display policy parsed from `\Boot\boot.cfg` (`boot_menu=auto|always|never`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BootMenuMode {
    /// Show OS Selector only when Artan OS is installed AND another OS is discovered.
    Auto,
    /// Always show OS Selector when Artan OS is installed (even if Artan OS is the only OS).
    Always,
    /// Skip OS Selector automatically (unless F10 is pressed).
    Never,
}

/// Optional bootloader preferences parsed from `\Boot\boot.cfg`.
#[derive(Debug, Clone, Copy)]
pub struct BootConfig {
    pub menu_mode: BootMenuMode,
    pub timeout_secs: u32,
    pub lang_tr: bool,
    pub default_index: usize,
}

impl BootConfig {
    pub const fn defaults() -> Self {
        Self {
            menu_mode: BootMenuMode::Auto,
            timeout_secs: 10,
            lang_tr: true,
            default_index: 0,
        }
    }
}

/// Parses `boot_menu`, `boot_timeout`, `boot_lang`, and `boot_default` from `\Boot\boot.cfg`.
pub fn parse_boot_cfg(bytes: &[u8]) -> BootConfig {
    let mut cfg = BootConfig::defaults();
    let Ok(txt) = core::str::from_utf8(bytes) else {
        return cfg;
    };
    for raw_line in txt.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim();
        if key.eq_ignore_ascii_case("boot_menu") {
            if val.eq_ignore_ascii_case("always") || val.eq_ignore_ascii_case("force") {
                cfg.menu_mode = BootMenuMode::Always;
            } else if val.eq_ignore_ascii_case("never") || val.eq_ignore_ascii_case("off") {
                cfg.menu_mode = BootMenuMode::Never;
            } else {
                cfg.menu_mode = BootMenuMode::Auto;
            }
        } else if key.eq_ignore_ascii_case("boot_timeout") {
            if let Some(secs) = parse_u32_ascii(val) {
                cfg.timeout_secs = secs.min(60);
            }
        } else if key.eq_ignore_ascii_case("boot_lang") {
            if val.eq_ignore_ascii_case("en") || val.eq_ignore_ascii_case("en-us") {
                cfg.lang_tr = false;
            } else if val.eq_ignore_ascii_case("tr") || val.eq_ignore_ascii_case("tr-tr") {
                cfg.lang_tr = true;
            }
        } else if key.eq_ignore_ascii_case("boot_default") {
            if let Some(idx) = parse_u32_ascii(val) {
                cfg.default_index = (idx as usize).min(MAX_OS_ENTRIES.saturating_sub(1));
            }
        }
    }
    cfg
}

fn parse_u32_ascii(s: &str) -> Option<u32> {
    if s.is_empty() {
        return None;
    }
    let mut val = 0u32;
    for b in s.bytes() {
        if !b.is_ascii_digit() {
            return None;
        }
        val = val.saturating_mul(10).saturating_add((b - b'0') as u32);
    }
    Some(val)
}

/// Classification of a bootable OS entry for distinct vector badge rendering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OsKind {
    Artan,
    Windows,
    Linux,
    MacOs,
    Bsd,
    Other,
}

impl OsKind {
    fn from_str(s: &str) -> Self {
        let t = s.trim();
        if t.eq_ignore_ascii_case("windows") || t.eq_ignore_ascii_case("win") {
            Self::Windows
        } else if t.eq_ignore_ascii_case("linux") {
            Self::Linux
        } else if t.eq_ignore_ascii_case("macos") || t.eq_ignore_ascii_case("mac") {
            Self::MacOs
        } else if t.eq_ignore_ascii_case("bsd") {
            Self::Bsd
        } else if t.eq_ignore_ascii_case("artan") {
            Self::Artan
        } else {
            Self::Other
        }
    }
}

fn contains_ascii_ci(haystack: &str, needle: &str) -> bool {
    let hb = haystack.as_bytes();
    let nb = needle.as_bytes();
    if nb.is_empty() || nb.len() > hb.len() {
        return false;
    }
    for i in 0..=(hb.len() - nb.len()) {
        let mut ok = true;
        for j in 0..nb.len() {
            if !hb[i + j].eq_ignore_ascii_case(&nb[j]) {
                ok = false;
                break;
            }
        }
        if ok {
            return true;
        }
    }
    false
}

fn infer_os_kind(vendor: &str, file: &str) -> OsKind {
    if contains_ascii_ci(vendor, "microsoft")
        || contains_ascii_ci(vendor, "windows")
        || contains_ascii_ci(file, "bootmgfw")
    {
        OsKind::Windows
    } else if contains_ascii_ci(vendor, "apple")
        || contains_ascii_ci(vendor, "opencore")
        || vendor.eq_ignore_ascii_case("oc")
    {
        OsKind::MacOs
    } else if contains_ascii_ci(vendor, "bsd") {
        OsKind::Bsd
    } else if contains_ascii_ci(vendor, "linux")
        || contains_ascii_ci(vendor, "grub")
        || contains_ascii_ci(vendor, "systemd")
        || contains_ascii_ci(vendor, "ubuntu")
        || contains_ascii_ci(vendor, "fedora")
        || contains_ascii_ci(vendor, "debian")
        || contains_ascii_ci(vendor, "arch")
        || contains_ascii_ci(vendor, "manjaro")
        || contains_ascii_ci(vendor, "suse")
        || contains_ascii_ci(vendor, "nixos")
        || contains_ascii_ci(vendor, "gentoo")
        || contains_ascii_ci(vendor, "kali")
        || contains_ascii_ci(vendor, "mint")
        || contains_ascii_ci(vendor, "alpine")
        || contains_ascii_ci(vendor, "void")
        || contains_ascii_ci(vendor, "refind")
        || contains_ascii_ci(file, "grub")
        || contains_ascii_ci(file, "shim")
        || contains_ascii_ci(file, "systemd-boot")
    {
        OsKind::Linux
    } else {
        OsKind::Other
    }
}

/// Single discovered bootable operating system entry (stack-allocated, zero heap).
#[derive(Clone, Copy)]
pub struct OsEntry {
    pub name: [u8; 48],
    pub name_len: usize,
    pub path_ascii: [u8; 96],
    pub path_ascii_len: usize,
    pub path_utf16: [u16; 96],
    pub path_utf16_len: usize, // includes trailing NUL
    pub kind: OsKind,
    pub fs_handle: EfiHandle,
}

impl OsEntry {
    const fn empty() -> Self {
        Self {
            name: [0u8; 48],
            name_len: 0,
            path_ascii: [0u8; 96],
            path_ascii_len: 0,
            path_utf16: [0u16; 96],
            path_utf16_len: 0,
            kind: OsKind::Other,
            fs_handle: core::ptr::null_mut(),
        }
    }

    fn from_ascii(name: &str, path: &str, kind: OsKind, fs_handle: EfiHandle) -> Self {
        let mut e = Self::empty();
        let nb = name.as_bytes();
        e.name_len = nb.len().min(e.name.len());
        e.name[..e.name_len].copy_from_slice(&nb[..e.name_len]);

        let pb = path.as_bytes();
        e.path_ascii_len = pb.len().min(e.path_ascii.len());
        e.path_ascii[..e.path_ascii_len].copy_from_slice(&pb[..e.path_ascii_len]);

        let u16_cap = e.path_utf16.len() - 1;
        let u16_n = pb.len().min(u16_cap);
        for i in 0..u16_n {
            e.path_utf16[i] = pb[i] as u16;
        }
        e.path_utf16[u16_n] = 0;
        e.path_utf16_len = u16_n + 1;
        e.kind = kind;
        e.fs_handle = fs_handle;
        e
    }

    pub fn name_str(&self) -> &str {
        core::str::from_utf8(&self.name[..self.name_len]).unwrap_or("OS")
    }

    pub fn path_str(&self) -> &str {
        core::str::from_utf8(&self.path_ascii[..self.path_ascii_len]).unwrap_or("")
    }
}

/// Fixed-capacity list of bootable OS entries (index 0 is always Artan OS).
pub struct OsList {
    pub entries: [OsEntry; MAX_OS_ENTRIES],
    pub count: usize,
}

impl OsList {
    pub fn with_artan(boot_device: EfiHandle) -> Self {
        let mut entries = [OsEntry::empty(); MAX_OS_ENTRIES];
        entries[0] = OsEntry::from_ascii(
            "Artan OS",
            "\\Boot\\kernel.elf",
            OsKind::Artan,
            boot_device,
        );
        Self { entries, count: 1 }
    }

    pub fn other_os_count(&self) -> u32 {
        self.count.saturating_sub(1) as u32
    }

    fn push_unique(&mut self, entry: OsEntry) {
        if self.count >= MAX_OS_ENTRIES {
            return;
        }
        // Avoid duplicates matching the exact same ESP handle + EFI path.
        for i in 1..self.count {
            let ex = &self.entries[i];
            if ex.fs_handle == entry.fs_handle
                && ex.path_str().eq_ignore_ascii_case(entry.path_str())
            {
                return;
            }
        }
        self.entries[self.count] = entry;
        self.count += 1;
    }
}

/// Outcome returned when the user chooses an Artan OS entry inside the UEFI OS Selector.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectorOutcome {
    BootArtanNormal,
    BootArtanSafe,
    BootArtanRecovery,
}

/// Detects whether `device_handle` is backed by a USB controller or removable media.
pub unsafe fn is_usb_or_removable_boot(device_handle: EfiHandle, bs: &EfiBootServices) -> bool {
    // 1. Check BlockIo `removable_media` flag.
    let mut blk_ptr: *mut c_void = core::ptr::null_mut();
    let st = (bs.handle_protocol)(device_handle, &EFI_BLOCK_IO_PROTOCOL_GUID, &mut blk_ptr);
    if !is_error(st) && !blk_ptr.is_null() {
        let blk = &*(blk_ptr as *const EfiBlockIoProtocol);
        if !blk.media.is_null() && (*blk.media).removable_media != 0 {
            return true;
        }
    }

    // 2. Walk `EFI_DEVICE_PATH_PROTOCOL` nodes looking for USB Messaging nodes (`ty == 3`).
    let mut dp_ptr: *mut c_void = core::ptr::null_mut();
    let st = (bs.handle_protocol)(device_handle, &EFI_DEVICE_PATH_PROTOCOL_GUID, &mut dp_ptr);
    if is_error(st) || dp_ptr.is_null() {
        return false;
    }

    let mut cur = dp_ptr as *const u8;
    for _ in 0..64 {
        let hdr = &*(cur as *const EfiDevicePathHeader);
        let node_len = u16::from_le_bytes(hdr.length) as usize;
        if node_len < 4 {
            break;
        }
        if hdr.ty == 0x7F && hdr.sub_type == 0xFF {
            break;
        }
        // Messaging Device Path (0x03): USB (0x05), USB Class (0x0F), USB WWID (0x10).
        if hdr.ty == 0x03 && (hdr.sub_type == 0x05 || hdr.sub_type == 0x0F || hdr.sub_type == 0x10)
        {
            return true;
        }
        cur = cur.add(node_len);
    }

    false
}

/// Non-blockingly drains `con_in` and returns `true` if `F10` (`scan_code == 0x14`) was pressed.
pub unsafe fn poll_early_f10(st: &EfiSystemTable) -> bool {
    if st.con_in.is_null() {
        return false;
    }
    let con_in = &mut *st.con_in;
    let mut hit = false;
    for _ in 0..16 {
        let mut key = EfiInputKey::default();
        let status = (con_in.read_key_stroke)(con_in, &mut key);
        if is_error(status) {
            break;
        }
        if key.scan_code == 0x14 {
            hit = true;
        }
    }
    hit
}

/// Curated well-known UEFI OS loaders probed across every EFI System Partition.
struct KnownLoader {
    vendor: &'static str,
    name: &'static str,
    path: &'static str,
    kind: OsKind,
}

const KNOWN_LOADERS: &[KnownLoader] = &[
    KnownLoader {
        vendor: "Microsoft",
        name: "Windows Boot Manager",
        path: "\\EFI\\Microsoft\\Boot\\bootmgfw.efi",
        kind: OsKind::Windows,
    },
    KnownLoader {
        vendor: "ubuntu",
        name: "Ubuntu Linux",
        path: "\\EFI\\ubuntu\\shimx64.efi",
        kind: OsKind::Linux,
    },
    KnownLoader {
        vendor: "ubuntu",
        name: "Ubuntu Linux",
        path: "\\EFI\\ubuntu\\grubx64.efi",
        kind: OsKind::Linux,
    },
    KnownLoader {
        vendor: "fedora",
        name: "Fedora Linux",
        path: "\\EFI\\fedora\\shimx64.efi",
        kind: OsKind::Linux,
    },
    KnownLoader {
        vendor: "fedora",
        name: "Fedora Linux",
        path: "\\EFI\\fedora\\grubx64.efi",
        kind: OsKind::Linux,
    },
    KnownLoader {
        vendor: "debian",
        name: "Debian GNU/Linux",
        path: "\\EFI\\debian\\shimx64.efi",
        kind: OsKind::Linux,
    },
    KnownLoader {
        vendor: "debian",
        name: "Debian GNU/Linux",
        path: "\\EFI\\debian\\grubx64.efi",
        kind: OsKind::Linux,
    },
    KnownLoader {
        vendor: "arch",
        name: "Arch Linux",
        path: "\\EFI\\arch\\grubx64.efi",
        kind: OsKind::Linux,
    },
    KnownLoader {
        vendor: "manjaro",
        name: "Manjaro Linux",
        path: "\\EFI\\manjaro\\grubx64.efi",
        kind: OsKind::Linux,
    },
    KnownLoader {
        vendor: "opensuse",
        name: "openSUSE Linux",
        path: "\\EFI\\opensuse\\shim.efi",
        kind: OsKind::Linux,
    },
    KnownLoader {
        vendor: "opensuse",
        name: "openSUSE Linux",
        path: "\\EFI\\opensuse\\grubx64.efi",
        kind: OsKind::Linux,
    },
    KnownLoader {
        vendor: "pop",
        name: "Pop!_OS",
        path: "\\EFI\\pop\\grubx64.efi",
        kind: OsKind::Linux,
    },
    KnownLoader {
        vendor: "linuxmint",
        name: "Linux Mint",
        path: "\\EFI\\linuxmint\\shimx64.efi",
        kind: OsKind::Linux,
    },
    KnownLoader {
        vendor: "kali",
        name: "Kali Linux",
        path: "\\EFI\\kali\\grubx64.efi",
        kind: OsKind::Linux,
    },
    KnownLoader {
        vendor: "systemd",
        name: "Linux (systemd-boot)",
        path: "\\EFI\\systemd\\systemd-bootx64.efi",
        kind: OsKind::Linux,
    },
    KnownLoader {
        vendor: "grub",
        name: "GRUB Bootloader",
        path: "\\EFI\\grub\\grubx64.efi",
        kind: OsKind::Linux,
    },
    KnownLoader {
        vendor: "OC",
        name: "macOS (OpenCore)",
        path: "\\EFI\\OC\\OpenCore.efi",
        kind: OsKind::MacOs,
    },
    KnownLoader {
        vendor: "FreeBSD",
        name: "FreeBSD",
        path: "\\EFI\\FreeBSD\\loader.efi",
        kind: OsKind::Bsd,
    },
    KnownLoader {
        vendor: "endeavouros",
        name: "EndeavourOS",
        path: "\\EFI\\endeavouros\\grubx64.efi",
        kind: OsKind::Linux,
    },
    KnownLoader {
        vendor: "nixos",
        name: "NixOS",
        path: "\\EFI\\nixos\\grubx64.efi",
        kind: OsKind::Linux,
    },
    KnownLoader {
        vendor: "gentoo",
        name: "Gentoo Linux",
        path: "\\EFI\\gentoo\\grubx64.efi",
        kind: OsKind::Linux,
    },
    KnownLoader {
        vendor: "alpine",
        name: "Alpine Linux",
        path: "\\EFI\\alpine\\grubx64.efi",
        kind: OsKind::Linux,
    },
    KnownLoader {
        vendor: "void",
        name: "Void Linux",
        path: "\\EFI\\void\\grubx64.efi",
        kind: OsKind::Linux,
    },
    KnownLoader {
        vendor: "rocky",
        name: "Rocky Linux",
        path: "\\EFI\\rocky\\shimx64.efi",
        kind: OsKind::Linux,
    },
    KnownLoader {
        vendor: "almalinux",
        name: "AlmaLinux",
        path: "\\EFI\\almalinux\\shimx64.efi",
        kind: OsKind::Linux,
    },
    KnownLoader {
        vendor: "elementary",
        name: "elementary OS",
        path: "\\EFI\\elementary\\shimx64.efi",
        kind: OsKind::Linux,
    },
    KnownLoader {
        vendor: "zorin",
        name: "Zorin OS",
        path: "\\EFI\\zorin\\shimx64.efi",
        kind: OsKind::Linux,
    },
    KnownLoader {
        vendor: "cachyos",
        name: "CachyOS",
        path: "\\EFI\\cachyos\\grubx64.efi",
        kind: OsKind::Linux,
    },
    KnownLoader {
        vendor: "nobara",
        name: "Nobara Linux",
        path: "\\EFI\\nobara\\shimx64.efi",
        kind: OsKind::Linux,
    },
    KnownLoader {
        vendor: "bazzite",
        name: "Bazzite Linux",
        path: "\\EFI\\bazzite\\shimx64.efi",
        kind: OsKind::Linux,
    },
    KnownLoader {
        vendor: "steamos",
        name: "SteamOS",
        path: "\\EFI\\steamos\\steamcl.efi",
        kind: OsKind::Linux,
    },
    KnownLoader {
        vendor: "refind",
        name: "rEFInd Boot Manager",
        path: "\\EFI\\refind\\refind_x64.efi",
        kind: OsKind::Linux,
    },
    KnownLoader {
        vendor: "OpenBSD",
        name: "OpenBSD",
        path: "\\EFI\\OpenBSD\\BOOTX64.EFI",
        kind: OsKind::Bsd,
    },
    KnownLoader {
        vendor: "NetBSD",
        name: "NetBSD",
        path: "\\EFI\\NetBSD\\bootx64.efi",
        kind: OsKind::Bsd,
    },
    KnownLoader {
        vendor: "Haiku",
        name: "Haiku OS",
        path: "\\EFI\\Haiku\\BOOTX64.EFI",
        kind: OsKind::Other,
    },
    KnownLoader {
        vendor: "ReactOS",
        name: "ReactOS",
        path: "\\EFI\\ReactOS\\freeldr.efi",
        kind: OsKind::Windows,
    },
];

/// Verifies that `path` exists on `root_dir` AND begins with a valid PE32+ (`MZ` / `PE\0\0` / `0x020B`)
/// x86_64 UEFI binary header so corrupt files or text stubs are never shown as bootable OSes.
unsafe fn valid_efi_file_ascii(root_dir: *mut EfiFileProtocol, path: &str) -> bool {
    let mut u16_buf = [0u16; 96];
    let bytes = path.as_bytes();
    if bytes.is_empty() || bytes.len() >= u16_buf.len() {
        return false;
    }
    for (i, &b) in bytes.iter().enumerate() {
        u16_buf[i] = b as u16;
    }
    u16_buf[bytes.len()] = 0;

    let mut f: *mut EfiFileProtocol = core::ptr::null_mut();
    let st = ((*root_dir).open)(root_dir, &mut f, u16_buf.as_ptr(), EFI_FILE_MODE_READ, 0);
    if is_error(st) || f.is_null() {
        return false;
    }

    let mut hdr = [0u8; 512];
    let mut sz = hdr.len();
    let rst = ((*f).read)(f, &mut sz, hdr.as_mut_ptr() as *mut c_void);
    let _ = ((*f).close)(f);
    if is_error(rst) || sz < 64 || hdr[0] != b'M' || hdr[1] != b'Z' {
        return false;
    }
    let pe_off = u32::from_le_bytes([hdr[60], hdr[61], hdr[62], hdr[63]]) as usize;
    if pe_off < 64 || pe_off >= 65536 {
        return false;
    }
    if pe_off + 26 <= sz {
        if &hdr[pe_off..pe_off + 4] != b"PE\0\0" {
            return false;
        }
        let opt_magic = u16::from_le_bytes([hdr[pe_off + 24], hdr[pe_off + 25]]);
        if opt_magic != 0x020B {
            return false;
        }
    }
    true
}

fn build_efi_path(vendor: &str, subdir: Option<&str>, file: &str, out_buf: &mut [u8; 96]) -> usize {
    let mut fp = 0usize;
    let push_bytes = |dst: &mut [u8; 96], pos: &mut usize, src: &[u8]| {
        for &b in src {
            if *pos < 95 {
                dst[*pos] = b;
                *pos += 1;
            }
        }
    };
    push_bytes(out_buf, &mut fp, b"\\EFI\\");
    push_bytes(out_buf, &mut fp, vendor.as_bytes());
    if let Some(sd) = subdir {
        push_bytes(out_buf, &mut fp, b"\\");
        push_bytes(out_buf, &mut fp, sd.as_bytes());
    }
    push_bytes(out_buf, &mut fp, b"\\");
    push_bytes(out_buf, &mut fp, file.as_bytes());
    fp
}

/// Searches `dir_handle` for the first valid PE32+ `*.efi` binary; optionally records up to 4
/// nested subdirectory names for a 2nd-level probe (`\EFI\<Vendor>\<SubDir>\*.efi`).
unsafe fn scan_efi_subdir_for_binary(
    root_dir: *mut EfiFileProtocol,
    dir_handle: *mut EfiFileProtocol,
    vendor: &str,
    subdir: Option<&str>,
    fs_handle: EfiHandle,
    out: &mut OsList,
    mut nested_dirs: Option<&mut ([[u8; 24]; 4], usize)>,
) -> bool {
    let mut sub_buf = [0u8; 320];
    let mut found = false;
    loop {
        let mut ssz = sub_buf.len();
        let srst = ((*dir_handle).read)(dir_handle, &mut ssz, sub_buf.as_mut_ptr() as *mut c_void);
        if is_error(srst) || ssz == 0 {
            break;
        }
        if ssz <= core::mem::size_of::<EfiFileInfoHeader>() {
            continue;
        }
        let sinfo = &*(sub_buf.as_ptr() as *const EfiFileInfoHeader);
        let is_dir = (sinfo.attribute & EFI_FILE_DIRECTORY) != 0;
        let fn_u16_ptr =
            sub_buf.as_ptr().add(core::mem::size_of::<EfiFileInfoHeader>()) as *const u16;
        let fn_max = (ssz - core::mem::size_of::<EfiFileInfoHeader>()) / 2;
        let mut fname = [0u8; 40];
        let mut flen = 0usize;
        for i in 0..fn_max.min(fname.len()) {
            let ch = core::ptr::read_unaligned(fn_u16_ptr.add(i));
            if ch == 0 {
                break;
            }
            fname[flen] = if ch < 128 { ch as u8 } else { b'_' };
            flen += 1;
        }
        let Ok(fstr) = core::str::from_utf8(&fname[..flen]) else {
            continue;
        };
        if is_dir {
            if fstr != "." && fstr != ".." && !fstr.is_empty() {
                if let Some(ref mut nd) = nested_dirs {
                    if nd.1 < nd.0.len() {
                        let n = flen.min(23);
                        nd.0[nd.1][..n].copy_from_slice(&fname[..n]);
                        nd.0[nd.1][n] = 0;
                        nd.1 += 1;
                    }
                }
            }
            continue;
        }
        if fstr.len() > 4 && fstr[fstr.len() - 4..].eq_ignore_ascii_case(".efi") {
            let mut full_path = [0u8; 96];
            let fp = build_efi_path(vendor, subdir, fstr, &mut full_path);
            if let Ok(full_str) = core::str::from_utf8(&full_path[..fp]) {
                if valid_efi_file_ascii(root_dir, full_str) {
                    let kind = infer_os_kind(vendor, fstr);
                    out.push_unique(OsEntry::from_ascii(vendor, full_str, kind, fs_handle));
                    found = true;
                    break;
                }
            }
        }
    }
    found
}

/// Scans `\EFI\<Vendor>\*.efi` and nested `\EFI\<Vendor>\<SubDir>\*.efi` dynamically for
/// third-party OSes not already matched by [`KNOWN_LOADERS`].
unsafe fn scan_generic_efi_dirs(
    root_dir: *mut EfiFileProtocol,
    fs_handle: EfiHandle,
    matched_vendors: &[[u8; 24]; 16],
    matched_count: usize,
    out: &mut OsList,
) {
    let efi_u16: [u16; 5] = [b'\\' as u16, b'E' as u16, b'F' as u16, b'I' as u16, 0];
    let mut efi_dir: *mut EfiFileProtocol = core::ptr::null_mut();
    let st = ((*root_dir).open)(
        root_dir,
        &mut efi_dir,
        efi_u16.as_ptr(),
        EFI_FILE_MODE_READ,
        0,
    );
    if is_error(st) || efi_dir.is_null() {
        return;
    }

    let mut entry_buf = [0u8; 320];
    loop {
        let mut sz = entry_buf.len();
        let rst = ((*efi_dir).read)(efi_dir, &mut sz, entry_buf.as_mut_ptr() as *mut c_void);
        if is_error(rst) || sz == 0 {
            break;
        }
        if sz <= core::mem::size_of::<EfiFileInfoHeader>() {
            continue;
        }
        let info = &*(entry_buf.as_ptr() as *const EfiFileInfoHeader);
        if (info.attribute & EFI_FILE_DIRECTORY) == 0 {
            continue;
        }

        // Extract UTF-16 directory name into ASCII buffer.
        let name_u16_ptr =
            entry_buf.as_ptr().add(core::mem::size_of::<EfiFileInfoHeader>()) as *const u16;
        let max_u16 = (sz - core::mem::size_of::<EfiFileInfoHeader>()) / 2;
        let mut dir_name = [0u8; 24];
        let mut dlen = 0usize;
        for i in 0..max_u16.min(dir_name.len()) {
            let ch = core::ptr::read_unaligned(name_u16_ptr.add(i));
            if ch == 0 {
                break;
            }
            dir_name[dlen] = if ch < 128 { ch as u8 } else { b'_' };
            dlen += 1;
        }
        let Ok(dname) = core::str::from_utf8(&dir_name[..dlen]) else {
            continue;
        };
        if dname.is_empty()
            || dname == "."
            || dname == ".."
            || dname.eq_ignore_ascii_case("BOOT")
            || dname.eq_ignore_ascii_case("ARTAN")
        {
            continue;
        }
        // Skip vendors already matched by curated probes.
        let mut already = false;
        for mv in &matched_vendors[..matched_count] {
            let mlen = mv.iter().position(|&b| b == 0).unwrap_or(mv.len());
            if let Ok(ms) = core::str::from_utf8(&mv[..mlen]) {
                if ms.eq_ignore_ascii_case(dname) {
                    already = true;
                    break;
                }
            }
        }
        if already {
            continue;
        }

        // Open `\EFI\<dname>` and probe direct `*.efi` files, then 1 nested subdirectory level.
        let mut sub_u16 = [0u16; 32];
        for i in 0..dlen.min(31) {
            sub_u16[i] = dir_name[i] as u16;
        }
        sub_u16[dlen.min(31)] = 0;

        let mut sub_dir: *mut EfiFileProtocol = core::ptr::null_mut();
        let sst = ((*efi_dir).open)(
            efi_dir,
            &mut sub_dir,
            sub_u16.as_ptr(),
            EFI_FILE_MODE_READ,
            0,
        );
        if is_error(sst) || sub_dir.is_null() {
            continue;
        }

        let mut nested = ([[0u8; 24]; 4], 0usize);
        let found_direct = scan_efi_subdir_for_binary(
            root_dir,
            sub_dir,
            dname,
            None,
            fs_handle,
            out,
            Some(&mut nested),
        );
        if !found_direct {
            for ni in 0..nested.1 {
                let nlen = nested.0[ni].iter().position(|&b| b == 0).unwrap_or(24);
                let Ok(nstr) = core::str::from_utf8(&nested.0[ni][..nlen]) else {
                    continue;
                };
                let mut n_u16 = [0u16; 32];
                for i in 0..nlen.min(31) {
                    n_u16[i] = nested.0[ni][i] as u16;
                }
                n_u16[nlen.min(31)] = 0;
                let mut child_dir: *mut EfiFileProtocol = core::ptr::null_mut();
                let cst = ((*sub_dir).open)(
                    sub_dir,
                    &mut child_dir,
                    n_u16.as_ptr(),
                    EFI_FILE_MODE_READ,
                    0,
                );
                if is_error(cst) || child_dir.is_null() {
                    continue;
                }
                let found_nested = scan_efi_subdir_for_binary(
                    root_dir,
                    child_dir,
                    dname,
                    Some(nstr),
                    fs_handle,
                    out,
                    None,
                );
                let _ = ((*child_dir).close)(child_dir);
                if found_nested {
                    break;
                }
            }
        }
        let _ = ((*sub_dir).close)(sub_dir);
    }

    let _ = ((*efi_dir).close)(efi_dir);
}

/// Scans every UEFI SimpleFileSystem handle (all ESP partitions) for other installed OSes.
pub unsafe fn discover_other_oses(bs: &EfiBootServices, boot_device: EfiHandle) -> OsList {
    let mut list = OsList::with_artan(boot_device);

    let mut handle_count: usize = 0;
    let mut handle_buf: *mut EfiHandle = core::ptr::null_mut();
    let st = (bs.locate_handle_buffer)(
        EFI_BY_PROTOCOL,
        &EFI_SIMPLE_FILE_SYSTEM_PROTOCOL_GUID,
        core::ptr::null_mut(),
        &mut handle_count,
        &mut handle_buf,
    );
    if is_error(st) || handle_buf.is_null() || handle_count == 0 {
        return list;
    }

    for hi in 0..handle_count {
        let fs_handle = *handle_buf.add(hi);
        let mut fs_ptr: *mut c_void = core::ptr::null_mut();
        let pst = (bs.handle_protocol)(
            fs_handle,
            &EFI_SIMPLE_FILE_SYSTEM_PROTOCOL_GUID,
            &mut fs_ptr,
        );
        if is_error(pst) || fs_ptr.is_null() {
            continue;
        }
        let fs = &mut *(fs_ptr as *mut EfiSimpleFileSystemProtocol);
        let mut root_dir: *mut EfiFileProtocol = core::ptr::null_mut();
        let ost = (fs.open_volume)(fs, &mut root_dir);
        if is_error(ost) || root_dir.is_null() {
            continue;
        }

        let mut matched_vendors = [[0u8; 24]; 16];
        let mut matched_count = 0usize;

        for kl in KNOWN_LOADERS {
            // Skip duplicate vendor loaders on the same ESP (e.g. both shimx64 and grubx64).
            let mut vendor_seen = false;
            for mv in &matched_vendors[..matched_count] {
                let mlen = mv.iter().position(|&b| b == 0).unwrap_or(mv.len());
                if let Ok(ms) = core::str::from_utf8(&mv[..mlen]) {
                    if ms.eq_ignore_ascii_case(kl.vendor) {
                        vendor_seen = true;
                        break;
                    }
                }
            }
            if vendor_seen {
                continue;
            }
            if valid_efi_file_ascii(root_dir, kl.path) {
                list.push_unique(OsEntry::from_ascii(kl.name, kl.path, kl.kind, fs_handle));
                if matched_count < matched_vendors.len() {
                    let vb = kl.vendor.as_bytes();
                    let n = vb.len().min(23);
                    matched_vendors[matched_count][..n].copy_from_slice(&vb[..n]);
                    matched_count += 1;
                }
            }
        }

        scan_generic_efi_dirs(root_dir, fs_handle, &matched_vendors, matched_count, &mut list);
        let _ = ((*root_dir).close)(root_dir);
    }

    let _ = (bs.free_pool)(handle_buf as *mut c_void);
    list
}

/// Loads extra OS entries registered by `os-detector` in `\Boot\os_entries.cfg` on `boot_device`,
/// verifying each `.efi` loader exists as a valid PE32+ binary on an attached UEFI ESP before adding.
pub unsafe fn load_os_entries_cfg(
    bs: &EfiBootServices,
    boot_device: EfiHandle,
    out: &mut OsList,
) {
    let mut fs_ptr: *mut c_void = core::ptr::null_mut();
    let st = (bs.handle_protocol)(
        boot_device,
        &EFI_SIMPLE_FILE_SYSTEM_PROTOCOL_GUID,
        &mut fs_ptr,
    );
    if is_error(st) || fs_ptr.is_null() {
        return;
    }
    let fs = &mut *(fs_ptr as *mut EfiSimpleFileSystemProtocol);
    let mut root_dir: *mut EfiFileProtocol = core::ptr::null_mut();
    if is_error((fs.open_volume)(fs, &mut root_dir)) || root_dir.is_null() {
        return;
    }

    const CFG_PATH_U16: &[u16] = &[
        b'\\' as u16, b'B' as u16, b'o' as u16, b'o' as u16, b't' as u16, b'\\' as u16,
        b'o' as u16, b's' as u16, b'_' as u16, b'e' as u16, b'n' as u16, b't' as u16,
        b'r' as u16, b'i' as u16, b'e' as u16, b's' as u16, b'.' as u16, b'c' as u16,
        b'f' as u16, b'g' as u16, 0,
    ];
    let mut cfg_file: *mut EfiFileProtocol = core::ptr::null_mut();
    let ost = ((*root_dir).open)(
        root_dir,
        &mut cfg_file,
        CFG_PATH_U16.as_ptr(),
        EFI_FILE_MODE_READ,
        0,
    );
    if is_error(ost) || cfg_file.is_null() {
        let _ = ((*root_dir).close)(root_dir);
        return;
    }

    let mut cfg_buf = [0u8; 4096];
    let mut cfg_sz = cfg_buf.len();
    let rst = ((*cfg_file).read)(cfg_file, &mut cfg_sz, cfg_buf.as_mut_ptr() as *mut c_void);
    let _ = ((*cfg_file).close)(cfg_file);
    let _ = ((*root_dir).close)(root_dir);
    if is_error(rst) || cfg_sz == 0 {
        return;
    }
    let Ok(txt) = core::str::from_utf8(&cfg_buf[..cfg_sz]) else {
        return;
    };

    let mut handle_count: usize = 0;
    let mut handle_buf: *mut EfiHandle = core::ptr::null_mut();
    let hst = (bs.locate_handle_buffer)(
        EFI_BY_PROTOCOL,
        &EFI_SIMPLE_FILE_SYSTEM_PROTOCOL_GUID,
        core::ptr::null_mut(),
        &mut handle_count,
        &mut handle_buf,
    );
    if is_error(hst) || handle_buf.is_null() || handle_count == 0 {
        return;
    }

    for raw_line in txt.lines() {
        let line = raw_line.trim();
        let Some(rest) = line.strip_prefix("entry=") else {
            continue;
        };
        let mut parts = rest.split('|');
        let kind_s = parts.next().unwrap_or("other").trim();
        let _mode_s = parts.next().unwrap_or("auto").trim();
        let name_s = parts.next().unwrap_or("").trim();
        let path_s = parts.next().unwrap_or("").trim();
        if name_s.is_empty()
            || path_s.len() < 5
            || !path_s.starts_with('\\')
            || !path_s[path_s.len() - 4..].eq_ignore_ascii_case(".efi")
        {
            continue;
        }
        let kind = OsKind::from_str(kind_s);

        // Locate which attached ESP contains this verified PE32+ EFI loader.
        for hi in 0..handle_count {
            let esp_handle = *handle_buf.add(hi);
            let mut efs_ptr: *mut c_void = core::ptr::null_mut();
            if is_error((bs.handle_protocol)(
                esp_handle,
                &EFI_SIMPLE_FILE_SYSTEM_PROTOCOL_GUID,
                &mut efs_ptr,
            )) || efs_ptr.is_null()
            {
                continue;
            }
            let efs = &mut *(efs_ptr as *mut EfiSimpleFileSystemProtocol);
            let mut eroot: *mut EfiFileProtocol = core::ptr::null_mut();
            if is_error((efs.open_volume)(efs, &mut eroot)) || eroot.is_null() {
                continue;
            }
            let ok = valid_efi_file_ascii(eroot, path_s);
            let _ = ((*eroot).close)(eroot);
            if ok {
                out.push_unique(OsEntry::from_ascii(name_s, path_s, kind, esp_handle));
                break;
            }
        }
    }

    let _ = (bs.free_pool)(handle_buf as *mut c_void);
}

/// Chainloads an external OS `.efi` bootloader via UEFI `LoadImage` + `StartImage`.
unsafe fn chainload_os(
    image_handle: EfiHandle,
    bs: &EfiBootServices,
    entry: &OsEntry,
) -> Result<(), EfiStatus> {
    let mut part_dp_ptr: *mut c_void = core::ptr::null_mut();
    let st = (bs.handle_protocol)(
        entry.fs_handle,
        &EFI_DEVICE_PATH_PROTOCOL_GUID,
        &mut part_dp_ptr,
    );
    if is_error(st) || part_dp_ptr.is_null() {
        return Err(st);
    }

    // Build combined DevicePath = [partition nodes] + [Media FilePath node] + [End node].
    let mut dp_buf = [0u8; 1024];
    let mut pos = 0usize;

    let mut cur = part_dp_ptr as *const u8;
    for _ in 0..64 {
        let hdr = &*(cur as *const EfiDevicePathHeader);
        let nlen = u16::from_le_bytes(hdr.length) as usize;
        if nlen < 4 {
            return Err(1);
        }
        if hdr.ty == 0x7F && hdr.sub_type == 0xFF {
            break;
        }
        if pos + nlen + 256 > dp_buf.len() {
            return Err(2);
        }
        core::ptr::copy_nonoverlapping(cur, dp_buf.as_mut_ptr().add(pos), nlen);
        pos += nlen;
        cur = cur.add(nlen);
    }

    // Media File Path node: Type=0x04, SubType=0x04, Length = 4 + path_utf16_len * 2
    let fp_bytes = entry.path_utf16_len * 2;
    let fp_node_len = 4 + fp_bytes;
    if pos + fp_node_len + 4 > dp_buf.len() {
        return Err(3);
    }
    dp_buf[pos] = 0x04;
    dp_buf[pos + 1] = 0x04;
    let len_le = (fp_node_len as u16).to_le_bytes();
    dp_buf[pos + 2] = len_le[0];
    dp_buf[pos + 3] = len_le[1];
    pos += 4;
    for i in 0..entry.path_utf16_len {
        let ch_le = entry.path_utf16[i].to_le_bytes();
        dp_buf[pos] = ch_le[0];
        dp_buf[pos + 1] = ch_le[1];
        pos += 2;
    }

    // End of Entire Device Path node: Type=0x7F, SubType=0xFF, Length=4
    dp_buf[pos] = 0x7F;
    dp_buf[pos + 1] = 0xFF;
    dp_buf[pos + 2] = 0x04;
    dp_buf[pos + 3] = 0x00;

    let mut child_handle: EfiHandle = core::ptr::null_mut();
    let lst = (bs.load_image)(
        false,
        image_handle,
        dp_buf.as_ptr() as *const c_void,
        core::ptr::null(),
        0,
        &mut child_handle,
    );
    if is_error(lst) || child_handle.is_null() {
        return Err(lst);
    }

    let sst = (bs.start_image)(child_handle, core::ptr::null_mut(), core::ptr::null_mut());
    if is_error(sst) {
        let _ = (bs.unload_image)(child_handle);
        return Err(sst);
    }
    Ok(())
}

// ============================================================================
// Pure-Integer Double-Buffered UEFI GOP Canvas & Mouse/Keyboard OS Selector
// ============================================================================

struct BootFb {
    vram_phys: u64,
    back_phys: u64,
    back_pages: usize,
    w: i32,
    h: i32,
    pps: usize,
    fmt: PixelFormat,
}

impl BootFb {
    unsafe fn alloc(fb_phys: u64, info: FramebufferInfo, bs: &EfiBootServices) -> Option<Self> {
        if fb_phys == 0 || info.width == 0 || info.height == 0 {
            return None;
        }
        let w = info.width as usize;
        let h = info.height as usize;
        let bytes = w.saturating_mul(h).saturating_mul(4);
        let pages = (bytes + 4095) / 4096;
        let mut back_phys: u64 = 0;
        let st = (bs.allocate_pages)(ALLOCATE_ANY_PAGES, EFI_LOADER_DATA, pages, &mut back_phys);
        if is_error(st) || back_phys == 0 {
            return None;
        }
        Some(Self {
            vram_phys: fb_phys,
            back_phys,
            back_pages: pages,
            w: info.width as i32,
            h: info.height as i32,
            pps: info.pixels_per_scanline as usize,
            fmt: info.pixel_format,
        })
    }

    unsafe fn free(self, bs: &EfiBootServices) {
        let _ = (bs.free_pages)(self.back_phys, self.back_pages);
    }

    #[inline]
    fn pack(&self, r: u8, g: u8, b: u8) -> u32 {
        match self.fmt {
            PixelFormat::Rgb => ((b as u32) << 16) | ((g as u32) << 8) | (r as u32),
            PixelFormat::Bgr | PixelFormat::Unknown => {
                ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
            }
        }
    }

    #[inline]
    fn put_px(&self, x: i32, y: i32, col: u32) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return;
        }
        let idx = (y as usize) * (self.w as usize) + (x as usize);
        unsafe {
            *(self.back_phys as *mut u32).add(idx) = col;
        }
    }

    fn clear_gradient(&self) {
        let ptr = self.back_phys as *mut u32;
        let w = self.w as usize;
        let h = self.h.max(1);
        for y in 0..self.h {
            // Deep obsidian-navy vertical gradient `#090E1B` -> `#0D1528`
            let r = (9 + (y * 5) / h) as u8;
            let g = (14 + (y * 9) / h) as u8;
            let b = (27 + (y * 15) / h) as u8;
            let px = self.pack(r, g, b);
            let row = unsafe { core::slice::from_raw_parts_mut(ptr.add((y as usize) * w), w) };
            row.fill(px);
        }
    }

    fn fill_rect(&self, x: i32, y: i32, w: i32, h: i32, col: u32) {
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x + w).min(self.w);
        let y1 = (y + h).min(self.h);
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let ptr = self.back_phys as *mut u32;
        let sw = self.w as usize;
        let span = (x1 - x0) as usize;
        for py in y0..y1 {
            let row = unsafe {
                core::slice::from_raw_parts_mut(ptr.add((py as usize) * sw + (x0 as usize)), span)
            };
            row.fill(col);
        }
    }

    fn fill_rounded_rect(&self, x: i32, y: i32, w: i32, h: i32, r: i32, col: u32) {
        if w <= 0 || h <= 0 {
            return;
        }
        let rad = r.min(w / 2).min(h / 2).max(0);
        if rad == 0 {
            self.fill_rect(x, y, w, h, col);
            return;
        }
        let r2 = rad * rad;
        for dy in 0..h {
            let mut inset = 0i32;
            if dy < rad {
                let cy = rad - 1 - dy;
                while inset < rad && (rad - 1 - inset) * (rad - 1 - inset) + cy * cy > r2 {
                    inset += 1;
                }
            } else if dy >= h - rad {
                let cy = dy - (h - rad);
                while inset < rad && (rad - 1 - inset) * (rad - 1 - inset) + cy * cy > r2 {
                    inset += 1;
                }
            }
            self.fill_rect(x + inset, y + dy, w - inset * 2, 1, col);
        }
    }

    fn stroke_rounded_rect(&self, x: i32, y: i32, w: i32, h: i32, r: i32, col: u32) {
        if w < 2 || h < 2 {
            return;
        }
        let rad = r.min(w / 2).min(h / 2).max(0);
        self.fill_rect(x + rad, y, w - rad * 2, 1, col);
        self.fill_rect(x + rad, y + h - 1, w - rad * 2, 1, col);
        self.fill_rect(x, y + rad, 1, h - rad * 2, col);
        self.fill_rect(x + w - 1, y + rad, 1, h - rad * 2, col);
        let r2 = rad * rad;
        for dy in 0..rad {
            let cy = rad - 1 - dy;
            let mut inset = 0i32;
            while inset < rad && (rad - 1 - inset) * (rad - 1 - inset) + cy * cy > r2 {
                inset += 1;
            }
            self.put_px(x + inset, y + dy, col);
            self.put_px(x + w - 1 - inset, y + dy, col);
            self.put_px(x + inset, y + h - 1 - dy, col);
            self.put_px(x + w - 1 - inset, y + h - 1 - dy, col);
        }
    }

    fn draw_text(&self, mut x: i32, y: i32, text: &str, col: u32, scale: i32) {
        let adv = (GLYPH_WIDTH as i32 + 1) * scale;
        for ch in text.chars() {
            if x + adv > self.w - 8 {
                break;
            }
            if ch != ' ' {
                let glyph = glyph_16_for(ch);
                for (row, &bits) in glyph.iter().enumerate() {
                    if bits == 0 {
                        continue;
                    }
                    for c in 0..GLYPH_WIDTH {
                        if ((bits >> (7 - c)) & 1) != 0 {
                            self.fill_rect(
                                x + (c as i32) * scale,
                                y + (row as i32) * scale,
                                scale,
                                scale,
                                col,
                            );
                        }
                    }
                }
            }
            x += adv;
        }
    }

    fn text_width(&self, text: &str, scale: i32) -> i32 {
        (text.chars().count() as i32) * (GLYPH_WIDTH as i32 + 1) * scale
    }

    fn draw_text_centered(&self, cx: i32, y: i32, text: &str, col: u32, scale: i32) {
        let tw = self.text_width(text, scale);
        self.draw_text(cx - tw / 2, y, text, col, scale);
    }

    fn draw_artan_chevron(&self, cx: i32, cy: i32, size: i32) {
        let half = size / 2;
        let thick = (size / 5).max(4);
        let teal = self.pack(14, 148, 152);
        let cyan = self.pack(56, 189, 248);
        for row in 0..size {
            let py = cy - half + row;
            let spread = (row * (half - thick / 2)) / size.max(1);
            self.fill_rect(cx - spread - thick, py, thick, 1, teal);
            self.fill_rect(cx + spread, py, thick, 1, cyan);
        }
    }

    fn draw_os_badge(&self, x: i32, y: i32, size: i32, kind: OsKind) {
        let (bg, fg) = match kind {
            OsKind::Artan => (self.pack(14, 44, 68), self.pack(56, 189, 248)),
            OsKind::Windows => (self.pack(16, 40, 74), self.pack(59, 130, 246)),
            OsKind::Linux => (self.pack(46, 36, 18), self.pack(251, 191, 36)),
            OsKind::MacOs => (self.pack(38, 42, 54), self.pack(226, 232, 240)),
            OsKind::Bsd => (self.pack(56, 22, 26), self.pack(248, 113, 113)),
            OsKind::Other => (self.pack(30, 41, 59), self.pack(148, 163, 184)),
        };
        self.fill_rounded_rect(x, y, size, size, 10, bg);
        self.stroke_rounded_rect(x, y, size, size, 10, fg);

        match kind {
            OsKind::Artan => {
                self.draw_artan_chevron(x + size / 2, y + size / 2, size - 14);
            }
            OsKind::Windows => {
                // Clean 4-pane window emblem
                let pad = 10;
                let gap = 3;
                let pane = (size - pad * 2 - gap) / 2;
                self.fill_rect(x + pad, y + pad, pane, pane, fg);
                self.fill_rect(x + pad + pane + gap, y + pad, pane, pane, fg);
                self.fill_rect(x + pad, y + pad + pane + gap, pane, pane, fg);
                self.fill_rect(x + pad + pane + gap, y + pad + pane + gap, pane, pane, fg);
            }
            OsKind::Linux => {
                self.draw_text_centered(
                    x + size / 2,
                    y + (size - GLYPH_HEIGHT_16 as i32) / 2,
                    ">_",
                    fg,
                    1,
                );
            }
            OsKind::MacOs => {
                self.draw_text_centered(
                    x + size / 2,
                    y + (size - GLYPH_HEIGHT_16 as i32) / 2,
                    "OS",
                    fg,
                    1,
                );
            }
            OsKind::Bsd => {
                self.draw_text_centered(
                    x + size / 2,
                    y + (size - GLYPH_HEIGHT_16 as i32) / 2,
                    "BSD",
                    fg,
                    1,
                );
            }
            OsKind::Other => {
                self.draw_text_centered(
                    x + size / 2,
                    y + (size - GLYPH_HEIGHT_16 as i32) / 2,
                    "EFI",
                    fg,
                    1,
                );
            }
        }
    }

    fn draw_cursor(&self, mx: i32, my: i32) {
        const ARROW: [&str; 16] = [
            "X...............",
            "XX..............",
            "XOX.............",
            "XOOX............",
            "XOOOX...........",
            "XOOOOX..........",
            "XOOOOOX.........",
            "XOOOOOOX........",
            "XOOOOOOOX.......",
            "XOOOOOOOOX......",
            "XOOOOOXXXXX.....",
            "XOOXOOX.........",
            "XOX.XOOX........",
            "XX..XOOX........",
            "X....XOOX.......",
            ".....XXXX.......",
        ];
        let black = self.pack(10, 15, 26);
        let white = self.pack(248, 250, 252);
        for (ry, row) in ARROW.iter().enumerate() {
            for (rx, b) in row.bytes().enumerate() {
                match b {
                    b'X' => self.put_px(mx + rx as i32, my + ry as i32, black),
                    b'O' => self.put_px(mx + rx as i32, my + ry as i32, white),
                    _ => {}
                }
            }
        }
    }

    unsafe fn present(&self) {
        let src = self.back_phys as *const u32;
        let dst = self.vram_phys as *mut u32;
        let w = self.w as usize;
        let h = self.h as usize;
        for y in 0..h {
            core::ptr::copy_nonoverlapping(src.add(y * w), dst.add(y * self.pps), w);
        }
    }
}

#[inline]
fn rect_contains(r: (i32, i32, i32, i32), x: i32, y: i32) -> bool {
    x >= r.0 && y >= r.1 && x < r.0 + r.2 && y < r.1 + r.3
}

/// Interactive mouse + keyboard UEFI Operating System Selector (`artan-boot`).
pub unsafe fn run_os_selector(
    image_handle: EfiHandle,
    st: &EfiSystemTable,
    bs: &EfiBootServices,
    fb_phys: u64,
    fb_info: FramebufferInfo,
    os_list: &mut OsList,
    cfg: BootConfig,
) -> SelectorOutcome {
    let Some(fb) = BootFb::alloc(fb_phys, fb_info, bs) else {
        boot_log!("[BOOT] OS Selector skipped: GOP backbuffer unavailable.");
        return SelectorOutcome::BootArtanNormal;
    };

    let boot_device = os_list.entries[0].fs_handle;
    boot_log!(
        "[BOOT] Launching Artan OS UEFI Boot Manager (OS Selector: {} entries, timeout={}s).",
        os_list.count,
        cfg.timeout_secs
    );

    // Probe optional UEFI pointer protocols (both relative mouse & absolute tablet).
    let mut sp_ptr: *mut c_void = core::ptr::null_mut();
    let simple_ptr = if !is_error((bs.locate_protocol)(
        &EFI_SIMPLE_POINTER_PROTOCOL_GUID,
        core::ptr::null_mut(),
        &mut sp_ptr,
    )) && !sp_ptr.is_null()
    {
        Some(sp_ptr as *mut EfiSimplePointerProtocol)
    } else {
        None
    };

    let mut ap_ptr: *mut c_void = core::ptr::null_mut();
    let abs_ptr = if !is_error((bs.locate_protocol)(
        &EFI_ABSOLUTE_POINTER_PROTOCOL_GUID,
        core::ptr::null_mut(),
        &mut ap_ptr,
    )) && !ap_ptr.is_null()
    {
        Some(ap_ptr as *mut EfiAbsolutePointerProtocol)
    } else {
        None
    };

    let mut lang_tr = cfg.lang_tr;
    let mut selected: usize = cfg.default_index.min(os_list.count.saturating_sub(1));
    let mut mx = fb.w / 2;
    let mut my = fb.h / 2;
    let mut prev_left = false;
    let mut pointer_active = false;
    let mut countdown_ticks: u32 = cfg.timeout_secs.saturating_mul(50); // 20 ms per loop tick
    let mut countdown_active = cfg.timeout_secs > 0;
    let mut error_msg: [u8; 96] = [0u8; 96];
    let mut error_len: usize = 0;
    let mut info_msg: [u8; 96] = [0u8; 96];
    let mut info_len: usize = 0;
    let mut dirty = true;

    let card_w = (fb.w - 160).clamp(520, 760);
    let card_x = (fb.w - card_w) / 2;
    let list_y = 148;
    let row_h = 62;
    let lang_rect = (fb.w - 122, 24, 90, 32);
    let rescan_rect = (fb.w - 282, 24, 150, 32);

    loop {
        let visible_rows = os_list.count.clamp(1, 6);
        let list_h = (visible_rows as i32) * row_h + 16;
        let footer_y = (list_y + list_h + 26).min(fb.h - 110);
        let btn_w = (card_w - 36) / 4;
        let btn_safe = (card_x, footer_y, btn_w, 38);
        let btn_rec = (card_x + btn_w + 12, footer_y, btn_w, 38);
        let btn_reb = (card_x + (btn_w + 12) * 2, footer_y, btn_w, 38);
        let btn_off = (card_x + (btn_w + 12) * 3, footer_y, card_w - (btn_w + 12) * 3, 38);

        // 1. Poll UEFI Absolute Pointer (QEMU usb-tablet / touchscreen).
        let mut left_now = prev_left;
        if let Some(ap) = abs_ptr {
            let mut state = EfiAbsolutePointerState::default();
            if !is_error(((*ap).get_state)(ap, &mut state)) && !(*ap).mode.is_null() {
                let mode = &*(*ap).mode;
                let span_x = mode.absolute_max_x.saturating_sub(mode.absolute_min_x).max(1);
                let span_y = mode.absolute_max_y.saturating_sub(mode.absolute_min_y).max(1);
                let nx = (((state.current_x.saturating_sub(mode.absolute_min_x)) * (fb.w as u64))
                    / span_x) as i32;
                let ny = (((state.current_y.saturating_sub(mode.absolute_min_y)) * (fb.h as u64))
                    / span_y) as i32;
                let nx = nx.clamp(0, fb.w - 1);
                let ny = ny.clamp(0, fb.h - 1);
                if nx != mx || ny != my {
                    mx = nx;
                    my = ny;
                    pointer_active = true;
                    countdown_active = false;
                    dirty = true;
                }
                left_now = (state.active_buttons & 1) != 0;
            }
        }

        // 2. Poll UEFI Simple Pointer (relative PS/2 or USB mouse).
        if let Some(sp) = simple_ptr {
            let mut state = EfiSimplePointerState::default();
            if !is_error(((*sp).get_state)(sp, &mut state)) {
                let mut div_x = 1i32;
                let mut div_y = 1i32;
                if !(*sp).mode.is_null() {
                    let m = &*(*sp).mode;
                    if m.resolution_x > 4 {
                        div_x = ((m.resolution_x / 4) as i32).max(1);
                    }
                    if m.resolution_y > 4 {
                        div_y = ((m.resolution_y / 4) as i32).max(1);
                    }
                }
                let dx = state.relative_movement_x / div_x;
                let dy = state.relative_movement_y / div_y;
                if dx != 0 || dy != 0 {
                    mx = (mx + dx).clamp(0, fb.w - 1);
                    my = (my + dy).clamp(0, fb.h - 1);
                    pointer_active = true;
                    countdown_active = false;
                    dirty = true;
                }
                left_now = state.left_button != 0;
            }
        }

        let clicked = left_now && !prev_left;
        prev_left = left_now;

        let mut trigger_idx: Option<usize> = None;
        let mut rescan_requested = false;

        if pointer_active {
            for i in 0..visible_rows {
                let ry = list_y + 8 + (i as i32) * row_h;
                let r = (card_x + 10, ry, card_w - 20, row_h - 8);
                if rect_contains(r, mx, my) {
                    if selected != i {
                        selected = i;
                        dirty = true;
                    }
                    if clicked {
                        trigger_idx = Some(i);
                    }
                }
            }
            if clicked {
                if rect_contains(rescan_rect, mx, my) {
                    rescan_requested = true;
                } else if rect_contains(lang_rect, mx, my) {
                    lang_tr = !lang_tr;
                    countdown_active = false;
                    dirty = true;
                } else if rect_contains(btn_safe, mx, my) {
                    fb.free(bs);
                    return SelectorOutcome::BootArtanSafe;
                } else if rect_contains(btn_rec, mx, my) {
                    fb.free(bs);
                    return SelectorOutcome::BootArtanRecovery;
                } else if rect_contains(btn_reb, mx, my) {
                    if !st.runtime_services.is_null() {
                        ((*st.runtime_services).reset_system)(
                            EFI_RESET_COLD,
                            0,
                            0,
                            core::ptr::null(),
                        );
                    }
                } else if rect_contains(btn_off, mx, my) {
                    if !st.runtime_services.is_null() {
                        ((*st.runtime_services).reset_system)(
                            EFI_RESET_SHUTDOWN,
                            0,
                            0,
                            core::ptr::null(),
                        );
                    }
                }
            }
        }

        // 3. Poll UEFI Keyboard input (`con_in`).
        if !st.con_in.is_null() {
            let con_in = &mut *st.con_in;
            let mut key = EfiInputKey::default();
            if !is_error((con_in.read_key_stroke)(con_in, &mut key)) {
                countdown_active = false;
                dirty = true;
                match key.scan_code {
                    0x01 => {
                        // Up
                        selected = if selected == 0 {
                            os_list.count - 1
                        } else {
                            selected - 1
                        };
                    }
                    0x02 => {
                        // Down
                        selected = (selected + 1) % os_list.count;
                    }
                    0x0F => {
                        // F5 -> Rescan all UEFI ESPs & `\Boot\os_entries.cfg`
                        rescan_requested = true;
                    }
                    0x12 => {
                        // F8 -> Safe Mode
                        fb.free(bs);
                        return SelectorOutcome::BootArtanSafe;
                    }
                    0x13 => {
                        // F9 -> Recovery
                        fb.free(bs);
                        return SelectorOutcome::BootArtanRecovery;
                    }
                    _ => match key.unicode_char {
                        0x0D | 0x0A | 0x20 => trigger_idx = Some(selected),
                        c if c >= b'1' as u16 && c <= b'9' as u16 => {
                            let idx = (c - b'1' as u16) as usize;
                            if idx < os_list.count {
                                selected = idx;
                                trigger_idx = Some(idx);
                            }
                        }
                        c if c == b'l' as u16 || c == b'L' as u16 => {
                            lang_tr = !lang_tr;
                        }
                        c if c == b'r' as u16 || c == b'R' as u16 => {
                            if !st.runtime_services.is_null() {
                                ((*st.runtime_services).reset_system)(
                                    EFI_RESET_COLD,
                                    0,
                                    0,
                                    core::ptr::null(),
                                );
                            }
                        }
                        c if c == b's' as u16 || c == b'S' as u16 => {
                            if !st.runtime_services.is_null() {
                                ((*st.runtime_services).reset_system)(
                                    EFI_RESET_SHUTDOWN,
                                    0,
                                    0,
                                    core::ptr::null(),
                                );
                            }
                        }
                        _ => {}
                    },
                }
            }
        }

        // 3b. Handle interactive `[F5] Rescan` across all ESPs + `\Boot\os_entries.cfg`.
        if rescan_requested {
            *os_list = discover_other_oses(bs, boot_device);
            load_os_entries_cfg(bs, boot_device, os_list);
            selected = selected.min(os_list.count.saturating_sub(1));
            countdown_active = false;
            error_len = 0;
            boot_log!(
                "[BOOT] Manual OS rescan complete: {} total entry/entries ({} external).",
                os_list.count,
                os_list.other_os_count()
            );
            let mut n = 0usize;
            let prefix = if lang_tr {
                "Yeniden tarama tamamlandı: "
            } else {
                "Rescan complete: "
            };
            for &b in prefix.as_bytes() {
                if n < info_msg.len() {
                    info_msg[n] = b;
                    n += 1;
                }
            }
            let cnt = os_list.count;
            if cnt >= 10 && n < info_msg.len() {
                info_msg[n] = b'0' + ((cnt / 10) % 10) as u8;
                n += 1;
            }
            if n < info_msg.len() {
                info_msg[n] = b'0' + (cnt % 10) as u8;
                n += 1;
            }
            let suffix = if lang_tr {
                " işletim sistemi bulundu"
            } else {
                " OS(es) found"
            };
            for &b in suffix.as_bytes() {
                if n < info_msg.len() {
                    info_msg[n] = b;
                    n += 1;
                }
            }
            info_len = n;
            dirty = true;
            continue;
        }

        // 4. Countdown timer -> auto-boots default selected entry.
        if countdown_active {
            if countdown_ticks == 0 {
                trigger_idx = Some(selected);
            } else {
                let prev_sec = (countdown_ticks + 49) / 50;
                countdown_ticks -= 1;
                let new_sec = (countdown_ticks + 49) / 50;
                if new_sec != prev_sec {
                    dirty = true;
                }
            }
        }

        // 5. Execute chosen OS entry!
        if let Some(idx) = trigger_idx {
            let entry = &os_list.entries[idx];
            if entry.kind == OsKind::Artan {
                fb.free(bs);
                return SelectorOutcome::BootArtanNormal;
            }
            boot_log!(
                "[BOOT] Chainloading external OS '{}' ({})...",
                entry.name_str(),
                entry.path_str()
            );
            match chainload_os(image_handle, bs, entry) {
                Ok(()) => {
                    // External loader returned cleanly to Boot Manager.
                    dirty = true;
                }
                Err(code) => {
                    boot_log!(
                        "[BOOT] Chainload failed for '{}' (EFI_STATUS=0x{:x})",
                        entry.name_str(),
                        code
                    );
                    let msg = if lang_tr {
                        b"Secilen EFI yukleyici baslatilamadi (gecersiz veya eksik ikili)." as &[u8]
                    } else {
                        b"Failed to chainload selected EFI image (invalid or missing binary)."
                            as &[u8]
                    };
                    error_len = msg.len().min(error_msg.len());
                    error_msg[..error_len].copy_from_slice(&msg[..error_len]);
                    countdown_active = false;
                    dirty = true;
                }
            }
        }

        // 6. Render double-buffered UI frame on change.
        if dirty {
            fb.clear_gradient();

            let text_hi = fb.pack(241, 245, 249);
            let text_muted = fb.pack(148, 163, 184);
            let accent = fb.pack(56, 189, 248);
            let card_bg = fb.pack(18, 26, 44);
            let card_border = fb.pack(46, 63, 94);
            let row_sel_bg = fb.pack(26, 46, 76);
            let row_idle_bg = fb.pack(22, 32, 52);
            let pill_bg = fb.pack(24, 35, 56);
            let pill_hover = fb.pack(34, 52, 82);
            let danger_border = fb.pack(239, 68, 68);
            let danger_bg = fb.pack(56, 22, 28);

            // Top Artan chevron + title
            fb.draw_artan_chevron(fb.w / 2, 46, 36);
            let title = if lang_tr {
                "ARTAN OS  —  İŞLETİM SİSTEMİ SEÇİCİ"
            } else {
                "ARTAN OS  —  BOOT MANAGER"
            };
            let subtitle = if lang_tr {
                "Başlatmak istediğiniz işletim sistemini seçin (Fare veya Yön Tuşları + Enter)"
            } else {
                "Choose an operating system to start (Mouse or Arrow Keys + Enter)"
            };
            fb.draw_text_centered(fb.w / 2, 74, title, text_hi, 2);
            fb.draw_text_centered(fb.w / 2, 112, subtitle, text_muted, 1);

            // Top-right [F5] Rescan pill + TR | EN toggle pill
            let rescan_hov = pointer_active && rect_contains(rescan_rect, mx, my);
            fb.fill_rounded_rect(
                rescan_rect.0,
                rescan_rect.1,
                rescan_rect.2,
                rescan_rect.3,
                10,
                if rescan_hov { pill_hover } else { pill_bg },
            );
            fb.stroke_rounded_rect(
                rescan_rect.0,
                rescan_rect.1,
                rescan_rect.2,
                rescan_rect.3,
                10,
                if rescan_hov { accent } else { card_border },
            );
            fb.draw_text_centered(
                rescan_rect.0 + rescan_rect.2 / 2,
                rescan_rect.1 + 8,
                if lang_tr { "[F5] Tara" } else { "[F5] Rescan" },
                if rescan_hov { accent } else { text_hi },
                1,
            );

            let lang_hov = pointer_active && rect_contains(lang_rect, mx, my);
            fb.fill_rounded_rect(
                lang_rect.0,
                lang_rect.1,
                lang_rect.2,
                lang_rect.3,
                10,
                if lang_hov { pill_hover } else { pill_bg },
            );
            fb.stroke_rounded_rect(
                lang_rect.0,
                lang_rect.1,
                lang_rect.2,
                lang_rect.3,
                10,
                if lang_hov { accent } else { card_border },
            );
            fb.draw_text_centered(
                lang_rect.0 + lang_rect.2 / 2,
                lang_rect.1 + 8,
                if lang_tr { "TR | en" } else { "tr | EN" },
                accent,
                1,
            );

            // Main OS List Container Card
            fb.fill_rounded_rect(card_x, list_y, card_w, list_h, 16, card_bg);
            fb.stroke_rounded_rect(card_x, list_y, card_w, list_h, 16, card_border);

            for i in 0..visible_rows {
                let entry = &os_list.entries[i];
                let ry = list_y + 8 + (i as i32) * row_h;
                let rx = card_x + 10;
                let rw = card_w - 20;
                let rh = row_h - 8;
                let is_sel = i == selected;

                fb.fill_rounded_rect(
                    rx,
                    ry,
                    rw,
                    rh,
                    12,
                    if is_sel { row_sel_bg } else { row_idle_bg },
                );
                fb.stroke_rounded_rect(
                    rx,
                    ry,
                    rw,
                    rh,
                    12,
                    if is_sel { accent } else { card_border },
                );
                if is_sel {
                    fb.fill_rounded_rect(rx + 4, ry + 10, 4, rh - 20, 2, accent);
                }

                fb.draw_os_badge(rx + 16, ry + 7, 40, entry.kind);
                fb.draw_text(rx + 68, ry + 10, entry.name_str(), text_hi, 1);
                fb.draw_text(rx + 68, ry + 30, entry.path_str(), text_muted, 1);

                // Right-aligned tag
                let tag = if i == 0 {
                    if lang_tr { "Varsayılan" } else { "Default" }
                } else {
                    "UEFI"
                };
                let tw = fb.text_width(tag, 1);
                fb.draw_text(
                    rx + rw - tw - 18,
                    ry + 19,
                    tag,
                    if is_sel { accent } else { text_muted },
                    1,
                );
            }

            // Countdown status bar, Rescan info, or Chainload error banner
            let status_y = list_y + list_h + 6;
            if error_len > 0 {
                if let Ok(emsg) = core::str::from_utf8(&error_msg[..error_len]) {
                    fb.fill_rounded_rect(card_x, status_y - 2, card_w, 22, 6, danger_bg);
                    fb.draw_text_centered(fb.w / 2, status_y + 1, emsg, danger_border, 1);
                }
            } else if info_len > 0 {
                if let Ok(imsg) = core::str::from_utf8(&info_msg[..info_len]) {
                    fb.draw_text_centered(fb.w / 2, status_y, imsg, accent, 1);
                }
            } else if countdown_active {
                let secs = (countdown_ticks + 49) / 50;
                let mut msg = [0u8; 64];
                let mut n = 0usize;
                let prefix = if lang_tr {
                    "Artan OS otomatik başlatılıyor: "
                } else {
                    "Auto-booting Artan OS in "
                };
                for &b in prefix.as_bytes() {
                    msg[n] = b;
                    n += 1;
                }
                if secs >= 10 {
                    msg[n] = b'0' + ((secs / 10) % 10) as u8;
                    n += 1;
                }
                msg[n] = b'0' + (secs % 10) as u8;
                n += 1;
                let suffix = if lang_tr { " sn" } else { "s" };
                for &b in suffix.as_bytes() {
                    msg[n] = b;
                    n += 1;
                }
                if let Ok(s) = core::str::from_utf8(&msg[..n]) {
                    fb.draw_text_centered(fb.w / 2, status_y, s, accent, 1);
                }
            }

            // Bottom utility pills
            let btns: [((i32, i32, i32, i32), &str, bool); 4] = [
                (
                    btn_safe,
                    if lang_tr { "[F8] Güvenli Mod" } else { "[F8] Safe Mode" },
                    false,
                ),
                (
                    btn_rec,
                    if lang_tr { "[F9] Kurtarma" } else { "[F9] Recovery" },
                    false,
                ),
                (
                    btn_reb,
                    if lang_tr { "[R] Yeniden Başlat" } else { "[R] Reboot" },
                    false,
                ),
                (
                    btn_off,
                    if lang_tr { "[S] Kapat" } else { "[S] Power Off" },
                    true,
                ),
            ];
            for &(rect, lbl, is_danger) in &btns {
                let hov = pointer_active && rect_contains(rect, mx, my);
                let bg = if hov {
                    if is_danger { danger_bg } else { pill_hover }
                } else {
                    pill_bg
                };
                let bd = if hov {
                    if is_danger { danger_border } else { accent }
                } else {
                    card_border
                };
                fb.fill_rounded_rect(rect.0, rect.1, rect.2, rect.3, 10, bg);
                fb.stroke_rounded_rect(rect.0, rect.1, rect.2, rect.3, 10, bd);
                fb.draw_text_centered(
                    rect.0 + rect.2 / 2,
                    rect.1 + 11,
                    lbl,
                    if is_danger && hov { danger_border } else { text_hi },
                    1,
                );
            }

            if pointer_active {
                fb.draw_cursor(mx, my);
            }
            fb.present();
            dirty = false;
        }

        // Sleep ~20 ms (50 Hz UI polling & countdown tick).
        let _ = (bs.stall)(20_000);
    }
}
