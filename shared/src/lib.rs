//! # Artan Shared Crate
//!
//! Defines the binary-compatible (`#[repr(C)]`) data structures and constants
//! passed from the custom UEFI bootloader (`artan-boot`) to the 64-bit kernel
//! (`artan-kernel`) during system handoff.
//!
//! This crate is strictly `#![no_std]` and has zero external dependencies so it
//! can be shared identically between `x86_64-unknown-uefi` and `x86_64-unknown-none`.

#![no_std]

/// Magic value placed in `BootInfo::magic` to verify a valid bootloader handoff.
/// ASCII representation of "ARTN" in little-endian (`0x4E54_5241`).
pub const BOOT_INFO_MAGIC: u32 = 0x4E54_5241;

/// Current version of the `BootInfo` ABI structure.
/// Increment whenever fields or layouts change incompatibly.
pub const BOOT_INFO_VERSION: u32 = 2;

/// Higher-half direct map (HHDM) base virtual address where physical RAM is mapped.
/// Physical address `p` is accessible in the kernel at virtual address `HHDM_OFFSET + p`.
pub const HHDM_OFFSET: u64 = 0xFFFF_8000_0000_0000;

/// Pixel format used by the linear graphics framebuffer provided by UEFI GOP.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixelFormat {
    /// 32-bit pixels ordered as Red, Green, Blue, Reserved (`0x00BBGGRR` in LE).
    Rgb = 0,
    /// 32-bit pixels ordered as Blue, Green, Red, Reserved (`0x00RRGGBB` in LE).
    Bgr = 1,
    /// Unknown or unsupported pixel layout; kernel should fall back to serial logs.
    Unknown = 2,
}

/// Describes the linear video framebuffer configured by the bootloader.
///
/// The kernel uses these parameters to render early boot logs, diagnostics,
/// and later the Artan OS graphical desktop.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FramebufferInfo {
    /// Virtual (or identity-mapped physical) base address of the framebuffer.
    pub base_address: u64,
    /// Total size of the framebuffer memory region in bytes.
    pub size_bytes: usize,
    /// Horizontal resolution in pixels.
    pub width: u32,
    /// Vertical resolution in pixels.
    pub height: u32,
    /// Number of pixels per scanline (may exceed `width` due to alignment padding).
    pub pixels_per_scanline: u32,
    /// Color channel ordering for each 32-bit pixel.
    pub pixel_format: PixelFormat,
}

impl FramebufferInfo {
    /// Creates an empty framebuffer descriptor used when no graphical output is available.
    pub const fn empty() -> Self {
        Self {
            base_address: 0,
            size_bytes: 0,
            width: 0,
            height: 0,
            pixels_per_scanline: 0,
            pixel_format: PixelFormat::Unknown,
        }
    }

    /// Returns `true` if the framebuffer points to a valid non-zero region with positive dimensions.
    pub const fn is_available(&self) -> bool {
        self.base_address != 0 && self.width > 0 && self.height > 0
    }
}

/// Memory region classification normalized from the UEFI memory map.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemoryRegionKind {
    /// Free RAM immediately available for the kernel physical memory manager.
    Usable = 0,
    /// Reserved by firmware, MMIO, or hardware; must never be allocated.
    Reserved = 1,
    /// Reclaimable after ACPI tables have been parsed.
    AcpiReclaimable = 2,
    /// Occupied by the kernel image, page tables, or boot data structures.
    KernelAndModules = 3,
}

/// Single physical memory map entry passed to the kernel.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct MemoryRegion {
    /// Physical start address of this memory region (4 KiB page-aligned).
    pub start: u64,
    /// Length of this memory region in bytes.
    pub length: u64,
    /// Usage classification for this region.
    pub kind: MemoryRegionKind,
}

/// Top-level boot handoff structure passed from `artan-boot` to `artan-kernel`.
///
/// A pointer to this structure is passed in the `rdi` register according to the
/// System V AMD64 ABI (`extern "sysv64" fn kernel_main(boot_info: *const BootInfo) -> !`).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct BootInfo {
    /// Must equal `BOOT_INFO_MAGIC`.
    pub magic: u32,
    /// Must equal `BOOT_INFO_VERSION`.
    pub version: u32,
    /// Linear framebuffer descriptor provided by UEFI GOP.
    pub framebuffer: FramebufferInfo,
    /// Virtual address (via HHDM) of the normalized memory map array (`MemoryRegion`).
    pub memory_map_addr: u64,
    /// Number of entries in the memory map array.
    pub memory_map_len: usize,
    /// Physical address of the ACPI RSDP table, or `0` if not discovered.
    pub rsdp_addr: u64,
    /// Virtual base address of the higher-half direct physical memory mapping (HHDM).
    pub hhdm_offset: u64,
}

impl BootInfo {
    /// Validates that the handoff structure header matches the expected magic and version.
    pub const fn is_valid(&self) -> bool {
        self.magic == BOOT_INFO_MAGIC && self.version == BOOT_INFO_VERSION
    }

    /// Returns the normalized physical memory map slice passed by the bootloader.
    ///
    /// # Safety
    /// Caller must ensure `memory_map_addr` points to a valid mapped array of
    /// `memory_map_len` `MemoryRegion` entries (guaranteed after a valid handoff).
    pub unsafe fn memory_regions(&self) -> &[MemoryRegion] {
        if self.memory_map_addr == 0 || self.memory_map_len == 0 {
            return &[];
        }
        core::slice::from_raw_parts(self.memory_map_addr as *const MemoryRegion, self.memory_map_len)
    }
}

/// Wall-clock calendar timestamp shared across kernel (`Ring 0`) and user space (`Ring 3`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RtcDateTime {
    /// Full 4-digit Gregorian year (e.g. `2026`).
    pub year: u16,
    /// Month of year (`1..=12`).
    pub month: u8,
    /// Day of month (`1..=31`).
    pub day: u8,
    /// Hour in 24-hour format (`0..=23`).
    pub hour: u8,
    /// Minute (`0..=59`).
    pub minute: u8,
    /// Second (`0..=59`).
    pub second: u8,
    /// ISO-8601 day of week (`1` = Monday .. `7` = Sunday).
    pub weekday: u8,
    /// Active timezone offset east of UTC in minutes (e.g. `+180` for `UTC+03:00`).
    pub tz_offset_mins: i16,
    /// Explicit alignment padding keeping `sizeof(RtcDateTime) == 12`.
    pub _pad: u16,
}

/// System call numbers shared between `artan-kernel` (`Ring 0`) and `libartan` (`Ring 3`).
pub mod syscall {
    /// Write UTF-8 text to console (`rdi=buf_ptr`, `rsi=len`) -> bytes written.
    pub const SYS_WRITE: u64 = 1;
    /// Voluntarily yield current CPU time slice -> `0`.
    pub const SYS_YIELD: u64 = 2;
    /// Sleep calling task for `rdi` milliseconds -> `0`.
    pub const SYS_SLEEP_MS: u64 = 3;
    /// Return calling task's `PID` -> `pid`.
    pub const SYS_GETPID: u64 = 4;
    /// Return monotonic system uptime in milliseconds -> `ms`.
    pub const SYS_UPTIME_MS: u64 = 5;
    /// Read file from VFS (`rdi=path_ptr`, `rsi=path_len`, `rdx=buf_ptr`, `r10=buf_cap`) -> bytes read.
    pub const SYS_READ_FILE: u64 = 6;
    /// Write file to VFS (`rdi=path_ptr`, `rsi=path_len`, `rdx=data_ptr`, `r10=data_len`) -> bytes written.
    pub const SYS_WRITE_FILE: u64 = 7;
    /// List VFS directory as newline-separated text (`rdi=path_ptr`, `rsi=path_len`, `rdx=buf_ptr`, `r10=buf_cap`) -> bytes written.
    pub const SYS_LIST_DIR: u64 = 8;
    /// Create directory in VFS (`rdi=path_ptr`, `rsi=path_len`) -> `0` on success.
    pub const SYS_MKDIR: u64 = 9;
    /// Remove file or empty directory in VFS (`rdi=path_ptr`, `rsi=path_len`) -> `0` on success.
    pub const SYS_REMOVE: u64 = 10;
    /// Flush persistent storage caches to disk -> `0` on success.
    pub const SYS_SYNC: u64 = 11;
    /// Read local wall-clock `RtcDateTime` (`rdi=out_ptr`) -> `0` on success.
    pub const SYS_GET_DATETIME: u64 = 12;
    /// Terminate calling Ring 3 process with exit code `rdi`.
    pub const SYS_EXIT: u64 = 60;
    /// Sentinel error return value (`u64::MAX`).
    pub const SYSCALL_ERR: u64 = u64::MAX;
}
