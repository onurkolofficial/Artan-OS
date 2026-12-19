//! # Artan Shared Crate
//!
//! Defines the binary-compatible (`#[repr(C)]`) data structures and constants
//! passed from the custom UEFI bootloader (`artan-boot`) to the 64-bit kernel
//! (`artan-kernel`) during system handoff.
//!
//! This crate is strictly `#![no_std]` and has zero external dependencies so it
//! can be shared identically between `x86_64-unknown-uefi` and `x86_64-unknown-none`.

#![no_std]

pub mod artapp;
pub mod artloc;

/// Magic value placed in `BootInfo::magic` to verify a valid bootloader handoff.
/// ASCII representation of "ARTN" in little-endian (`0x4E54_5241`).
pub const BOOT_INFO_MAGIC: u32 = 0x4E54_5241;

/// Current version of the `BootInfo` ABI structure.
/// Increment whenever fields or layouts change incompatibly.
pub const BOOT_INFO_VERSION: u32 = 3;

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
    /// Virtual address (via HHDM) of a bootloader-loaded Live ISO FAT disk image, or `0`.
    pub live_disk_addr: u64,
    /// Byte length of the bootloader-loaded Live ISO FAT disk image (multiple of 512), or `0`.
    pub live_disk_len: usize,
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
    /// Report a Ring 3 application crash or panic message (`rdi=msg_ptr`, `rsi=msg_len`) -> `0`.
    pub const SYS_REPORT_CRASH: u64 = 14;
    /// Expand or query Ring 3 process heap break (`rdi=new_brk` or `0` to query) -> current/new brk.
    pub const SYS_BRK: u64 = 15;
    /// Allocate a shared-memory buffer (`rdi=size_bytes`) -> `shm_id`.
    pub const SYS_SHM_CREATE: u64 = 16;
    /// Map shared-memory buffer `rdi=shm_id` into caller's address space -> user virtual address.
    pub const SYS_SHM_MAP: u64 = 17;
    /// Unmap and release caller's reference to `rdi=shm_id` -> `0`.
    pub const SYS_SHM_UNMAP: u64 = 18;
    /// Create a Ring 3 desktop window (`rdi=*const WinCreateDesc`) -> `win_handle`.
    pub const SYS_WIN_CREATE: u64 = 20;
    /// Present updated SHM pixels for a window (`rdi=win_handle`, `rsi=shm_id`, `rdx=width`, `r10=height`) -> `0`.
    pub const SYS_WIN_PRESENT: u64 = 21;
    /// Poll next window input/lifecycle event (`rdi=win_handle`, `rsi=*mut WinEvent`) -> `1` if event, `0` if empty.
    pub const SYS_WIN_POLL_EVENT: u64 = 22;
    /// Update window title (`rdi=win_handle`, `rsi=title_ptr`, `rdx=title_len`) -> `0`.
    pub const SYS_WIN_SET_TITLE: u64 = 23;
    /// Close a Ring 3 desktop window (`rdi=win_handle`) -> `0`.
    pub const SYS_WIN_CLOSE: u64 = 24;
    /// Read active Artan UI theme colors (`rdi=*mut SharedThemeInfo`) -> `0`.
    pub const SYS_GET_THEME: u64 = 25;
    /// Read system hardware & memory telemetry (`rdi=*mut SystemInfoSnapshot`) -> `0`.
    pub const SYS_GET_SYSINFO: u64 = 26;
    /// List active scheduler tasks as lines `PID|RING|TICKS|STATE|NAME\n` (`rdi=buf`, `rsi=cap`) -> bytes written.
    pub const SYS_LIST_TASKS: u64 = 27;
    /// Terminate a Ring 3 process by PID (`rdi=pid`) -> `0` on success.
    pub const SYS_KILL_TASK: u64 = 28;
    /// Query hardware telemetry text by category (`rdi=cat`, `rsi=buf`, `rdx=cap`) -> bytes written.
    pub const SYS_QUERY_HW: u64 = 29;
    /// Spawn a Ring 3 `.artapp` or `.elf` application (`rdi=path_ptr`, `rsi=path_len`, `rdx=args_ptr`, `r10=args_len`) -> `pid`.
    pub const SYS_SPAWN_APP: u64 = 30;
    /// Query active desktop/system configuration `key=value` snapshot (`rdi=buf`, `rsi=cap`) -> bytes written.
    pub const SYS_SYS_CONFIG: u64 = 31;
    /// Execute a shell command and return captured output (`rdi=cmd_ptr`, `rsi=cmd_len`, `rdx=out_buf`, `r10=out_cap`) -> bytes written.
    pub const SYS_EXEC_SHELL: u64 = 32;
    /// Drain asynchronous Ring 3 console output (`rdi=out_buf`, `rsi=out_cap`) -> bytes written.
    pub const SYS_POLL_CONSOLE: u64 = 33;
    /// Rasterize a single glyph from the active system font (`rdi=ch`, `rsi=px_h`, `rdx=*mut SharedGlyphMetrics`, `r10=alpha_buf`) -> `0`.
    pub const SYS_GET_GLYPH: u64 = 34;
    /// Install a `.artapp` or installer `.artapp` package into `/Artan/Apps/` (`rdi=path_ptr`, `rsi=path_len`, `rdx=flags`) -> `0`.
    pub const SYS_INSTALL_APP: u64 = 35;
    /// Read active system locale code (e.g. `"en-US"` or `"tr-TR"`) (`rdi=out_ptr`, `rsi=out_cap`) -> bytes written.
    pub const SYS_GET_LOCALE: u64 = 36;
    /// Look up a system `.artloc` translation key (`rdi=key_ptr`, `rsi=key_len`, `rdx=out_ptr`, `r10=out_cap`) -> bytes written or `SYSCALL_ERR`.
    pub const SYS_TRANSLATE: u64 = 37;
    /// List discovered system `.artloc` language packs as `code|name|english_name\n` (`rdi=out_ptr`, `rsi=out_cap`) -> bytes written.
    pub const SYS_LIST_LOCALES: u64 = 38;
    /// Read the VFS executable/package path of the calling Ring 3 process (`rdi=out_ptr`, `rsi=out_cap`) -> bytes written.
    pub const SYS_GET_EXEC_PATH: u64 = 39;
    /// Write UTF-8 text or file-path payload to the system clipboard (`rdi=ptr`, `rsi=len`, `rdx=mime`) -> `0`.
    pub const SYS_CLIPBOARD_SET: u64 = 40;
    /// Read active system clipboard payload (`rdi=out_ptr`, `rsi=out_cap`, `rdx=out_mime_ptr`) -> bytes written.
    pub const SYS_CLIPBOARD_GET: u64 = 41;
    /// Initiate a cross-app drag-and-drop operation (`rdi=win_handle`, `rsi=payload_ptr`, `rdx=payload_len`, `r10=mime`) -> `0`.
    pub const SYS_DND_BEGIN: u64 = 42;
    /// Consume a delivered drag-and-drop payload for `rdi=win_handle` (`rsi=out_ptr`, `rdx=out_cap`, `r10=out_mime_ptr`) -> bytes written.
    pub const SYS_DND_TAKE_DROP: u64 = 43;
    /// Terminate calling Ring 3 process with exit code `rdi`.
    pub const SYS_EXIT: u64 = 60;
    /// Sentinel error return value (`u64::MAX`).
    pub const SYSCALL_ERR: u64 = u64::MAX;
}

/// MIME payload types supported by Artan OS System Clipboard and Drag-and-Drop IPC (`Phase 17A`).
pub mod clipboard_mime {
    pub const TEXT_UTF8: u32 = 0;
    pub const FILE_PATHS: u32 = 1;
}

/// Window event type constants delivered through `SYS_WIN_POLL_EVENT`.
pub mod win_event {
    pub const NONE: u32 = 0;
    pub const MOUSE_MOVE: u32 = 1;
    pub const MOUSE_DOWN: u32 = 2;
    pub const MOUSE_UP: u32 = 3;
    pub const MOUSE_SCROLL: u32 = 4;
    pub const KEY_CHAR: u32 = 5;
    pub const RESIZE: u32 = 6;
    pub const FOCUS: u32 = 7;
    pub const BLUR: u32 = 8;
    pub const CLOSE_REQ: u32 = 9;
    pub const THEME_CHANGED: u32 = 10;
    pub const FONT_CHANGED: u32 = 11;
    pub const LANG_CHANGED: u32 = 12;
    pub const CLIPBOARD_CHANGED: u32 = 13;
    pub const DND_DROP: u32 = 14;
}

/// Descriptor passed to `SYS_WIN_CREATE` when a Ring 3 app opens a managed Artan UI window.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct WinCreateDesc {
    pub title_ptr: u64,
    pub title_len: u64,
    pub app_id_ptr: u64,
    pub app_id_len: u64,
    pub width: u32,
    pub height: u32,
    pub min_width: u32,
    pub min_height: u32,
    pub shm_id: u64,
    pub flags: u32,
    pub _pad: u32,
}

/// Fixed-size input/lifecycle event delivered from the Artan UI Window Server to Ring 3 apps.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct WinEvent {
    /// Event kind from `artan_shared::win_event::*`.
    pub kind: u32,
    /// Primary payload: mouse X, Unicode char (`u32 as i32`), or new client width.
    pub a: i32,
    /// Secondary payload: mouse Y, scroll delta Y, or new client height.
    pub b: i32,
    /// Tertiary payload: mouse button bitmask (`bit0=left`, `bit1=right`) or modifier flags.
    pub c: i32,
    /// Reserved payload.
    pub d: i32,
    pub _pad: u32,
}

/// Active Artan UI Light/Dark theme palette shared with Ring 3 apps (`0x00RRGGBB` colors).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct SharedThemeInfo {
    pub is_light: u32,
    pub bg: u32,
    pub surface: u32,
    pub surface_alt: u32,
    pub border: u32,
    pub border_focus: u32,
    pub accent: u32,
    pub accent_hover: u32,
    pub text_primary: u32,
    pub text_muted: u32,
    pub ok_green: u32,
    pub warn_amber: u32,
    pub danger_red: u32,
}

/// Read-only system telemetry snapshot exposed via `SYS_GET_SYSINFO`.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemInfoSnapshot {
    pub total_ram_kib: u64,
    pub used_ram_kib: u64,
    pub heap_total_kib: u64,
    pub heap_used_kib: u64,
    pub heap_allocs: u64,
    pub uptime_ms: u64,
    pub context_switches: u64,
    pub syscall_count: u64,
    pub active_tasks: u32,
    pub cpu_cores: u32,
    pub disk_writes: u64,
    pub app_crashes: u64,
}

/// Metrics returned by `SYS_GET_GLYPH` alongside an anti-aliased `width * height` alpha bitmap (`0..=255`).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct SharedGlyphMetrics {
    pub width: i32,
    pub height: i32,
    pub x_off: i32,
    pub y_off: i32,
    pub advance: i32,
    pub is_ttf: u32,
}
