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
pub mod artcut;
pub mod artdrv;
pub mod artloc;
pub mod artupd;
pub mod font8x16;

/// Canonical Artan OS release version string standardized across kernel, SDK, and `.artapp` packages.
pub const ARTAN_OS_VERSION: &str = "1.0.0.2701";

/// Canonical Artan OS 64-bit kernel version string.
pub const ARTAN_KERNEL_VERSION: &str = "1.0.0.2701";

/// Magic value placed in `BootInfo::magic` to verify a valid bootloader handoff.
/// ASCII representation of "ARTN" in little-endian (`0x4E54_5241`).
pub const BOOT_INFO_MAGIC: u32 = 0x4E54_5241;

/// Current version of the `BootInfo` ABI structure.
/// Increment whenever fields or layouts change incompatibly.
pub const BOOT_INFO_VERSION: u32 = 4;

/// Bitflags reported in [`BootInfo::boot_flags`] by the UEFI bootloader (`artan-boot`).
pub mod boot_flags {
    /// Booted from a Live ISO (`\Boot\live.flag` present or read-only optical media).
    pub const LIVE_ISO: u32 = 1 << 0;
    /// Booted from USB or removable media (`EFI_DEVICE_PATH` USB node or `RemovableMedia != 0`).
    pub const USB_MEDIA: u32 = 1 << 1;
    /// Boot volume contains `\Boot\installed.flag` (Artan OS installed onto internal storage).
    pub const INSTALLED_MARKER: u32 = 1 << 2;
    /// The UEFI Operating System Selector menu was displayed during this boot.
    pub const BOOT_MENU_SHOWN: u32 = 1 << 3;
    /// User selected Safe Mode from the UEFI Operating System Selector.
    pub const FORCE_SAFE_MODE: u32 = 1 << 4;
    /// User selected Kernel Recovery from the UEFI Operating System Selector.
    pub const FORCE_RECOVERY: u32 = 1 << 5;
}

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
    /// Bootloader environment bitflags ([`boot_flags`]: Live ISO, USB, Installed, OS Selector).
    pub boot_flags: u32,
    /// Count of other operating systems discovered on UEFI EFI System Partitions (`0` = Artan OS only).
    pub other_os_count: u32,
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
    /// Emit a desktop toast & Notification Center entry (`rdi=*const NotifyDesc`) -> `0`.
    pub const SYS_NOTIFY: u64 = 44;
    /// Control desktop screenshot & screen video recorder (`rdi=cmd`, `rsi=*mut desc`) -> `0`.
    pub const SYS_CAPTURE_CTL: u64 = 45;
    /// Probe or decode a frame from a VFS video file (`rdi=op`, `rsi=*mut VideoOpDesc`) -> `0`.
    pub const SYS_VIDEO_OP: u64 = 46;
    /// Probe or play a multi-format VFS audio file (`rdi=op`, `rsi=*mut AudioOpDesc`) -> `0`.
    pub const SYS_AUDIO_OP: u64 = 47;
    /// Window control & client-side decoration commands (`rdi=win_handle`, `rsi=op`, `rdx=arg`) -> `0`.
    pub const SYS_WIN_CTL: u64 = 48;
    /// Probe or decode a VFS image (8 formats + animated GIF/WebP) (`rdi=op`, `rsi=*mut ImageOpDesc`) -> `0`.
    pub const SYS_IMAGE_OP: u64 = 49;
    /// Networking, sockets (TCP/UDP/DNS), TLS 1.3 HTTP/HTTPS, SNTP, and `.artapp` signature verification (`rdi=op`, `rsi=*mut NetOpDesc`).
    pub const SYS_NET_OP: u64 = 50;
    /// Artan OS Driver Framework `.artdrv` hardware grant, PCI/MMIO/DMA/Port I/O & lifecycle operations (`rdi=op`, `rsi=*mut DrvOpDesc`).
    pub const SYS_DRV_OP: u64 = 51;
    /// Artan OS Hybrid Desktop Shell IPC (`rdi=op`, `rsi=*mut ShellOpDesc`) for Layer-Shell Ring 3 services.
    pub const SYS_SHELL_OP: u64 = 52;
    /// Open or poll an asynchronous native Ring 0 System Dialog (`rdi=op`, `rsi=*mut SysDialogDesc`).
    pub const SYS_DIALOG: u64 = 53;
    /// Poll low-latency raw keyboard scancode bitmask & relative mouse deltas for games (`rdi=*mut RawInputState`).
    pub const SYS_INPUT_POLL: u64 = 54;
    /// Extended VFS operations: `STAT`, `RENAME`, `READ_RANGE`, `WRITE_CHUNK` (`rdi=op`, `rsi=*mut FsOpDesc`).
    pub const SYS_FS_OP: u64 = 55;
    /// Camera subsystem control, live viewfinder frame grab, photo PNG & video AVI recording (`rdi=op`, `rsi=*mut CameraOpDesc`).
    pub const SYS_CAMERA_OP: u64 = 56;
    /// GPS / GNSS & Location Services query (`rdi=op`, `rsi=*mut LocationFix`).
    pub const SYS_LOCATION_OP: u64 = 57;
    /// Present a dirty sub-rectangle of an SHM window framebuffer (`rdi=handle, rsi=shm_id, rdx=w, r10=h, r8=x<<32|y, r9=rw<<32|rh`).
    pub const SYS_WIN_PRESENT_RECT: u64 = 58;
    /// Terminate calling Ring 3 process with exit code `rdi`.
    pub const SYS_EXIT: u64 = 60;
    /// Sentinel error return value (`u64::MAX`).
    pub const SYSCALL_ERR: u64 = u64::MAX;
    /// Sentinel error indicating an operation was blocked by system service protection (`u64::MAX - 1`).
    pub const SYSCALL_ERR_PROTECTED: u64 = u64::MAX - 1;
}

/// Visual tone constants for Artan OS Desktop Notifications (`Phase 17B`, `SYS_NOTIFY`).
pub mod notify_tone {
    pub const INFO: u32 = 0;
    pub const SUCCESS: u32 = 1;
    pub const WARNING: u32 = 2;
    pub const ERROR: u32 = 3;
}

/// Descriptor passed to `SYS_NOTIFY` by Ring 3 applications to emit a notification toast.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct NotifyDesc {
    pub title_ptr: u64,
    pub title_len: u64,
    pub body_ptr: u64,
    pub body_len: u64,
    pub tone: u32,
    pub _pad: u32,
}

/// Command IDs for `SYS_CAPTURE_CTL` (Screen Capture & Video Recorder control).
pub mod capture_cmd {
    pub const STATUS: u64 = 0;
    pub const TAKE_SCREENSHOT: u64 = 1;
    pub const START_RECORD: u64 = 2;
    pub const STOP_RECORD: u64 = 3;
    pub const SELECT_REGION: u64 = 4;
    pub const CLEAR_REGION: u64 = 5;
    pub const SET_CONFIG: u64 = 6;
}

/// Screenshot output format IDs for [`CaptureConfigDesc::image_format`].
pub mod capture_img_fmt {
    pub const PNG: u32 = 0;
    pub const JPEG: u32 = 1;
    pub const BMP: u32 = 2;
}

/// Screen recording output format IDs for [`CaptureConfigDesc::video_format`].
pub mod capture_vid_fmt {
    pub const AVI: u32 = 0;
    pub const MJPEG: u32 = 1;
}

/// Output format & save directory configuration passed to `SYS_CAPTURE_CTL (capture_cmd::SET_CONFIG)`.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct CaptureConfigDesc {
    /// `0 = PNG`, `1 = JPEG`, `2 = BMP`.
    pub image_format: u32,
    /// `0 = AVI (MJPEG)`, `1 = Raw MJPEG (.mjpeg)`.
    pub video_format: u32,
    /// JPEG / MJPEG encoding quality (`50..=98`, `0` = default `88`).
    pub jpeg_quality: u32,
    /// Maximum encoded video frame width (`480..=1280`, `0` = default `640`).
    pub video_max_w: u32,
    /// Optional UTF-8 directory path for screenshots (empty = default `~/Pictures`).
    pub image_dir_ptr: u64,
    pub image_dir_len: u64,
    /// Optional UTF-8 directory path for recordings (empty = default `~/Videos`).
    pub video_dir_ptr: u64,
    pub video_dir_len: u64,
}

/// Action descriptor passed to `SYS_CAPTURE_CTL` (`TAKE_SCREENSHOT`, `START_RECORD`, `SELECT_REGION`).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct CaptureActionDesc {
    /// `0` = Full Screen, `1` = Selected Region (or triggers interactive region drag).
    pub use_region: u32,
    /// Target recording FPS (`4..=15`, default `8`).
    pub fps: u32,
    /// `1` = temporarily hide `artan.capture` window during full-screen screenshot capture.
    pub hide_self: u32,
    /// For `SELECT_REGION`: `0` = save region only, `1` = auto-screenshot on release, `2` = auto-record on release.
    pub auto_action: u32,
    /// Optional explicit region coordinates (`w >= 8 && h >= 8` overrides stored selection).
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// Status snapshot filled by `SYS_CAPTURE_CTL (capture_cmd::STATUS)`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct CaptureStatusDesc {
    pub recording: u32,
    pub selecting_region: u32,
    pub elapsed_ms: u32,
    pub frame_count: u32,
    pub est_bytes: u32,
    pub fps: u32,
    pub has_region: u32,
    pub region_x: i32,
    pub region_y: i32,
    pub region_w: i32,
    pub region_h: i32,
    pub last_is_video: u32,
    pub last_path_len: u32,
    pub last_path: [u8; 128],
}

impl Default for CaptureStatusDesc {
    fn default() -> Self {
        Self {
            recording: 0,
            selecting_region: 0,
            elapsed_ms: 0,
            frame_count: 0,
            est_bytes: 0,
            fps: 8,
            has_region: 0,
            region_x: 0,
            region_y: 0,
            region_w: 0,
            region_h: 0,
            last_is_video: 0,
            last_path_len: 0,
            last_path: [0u8; 128],
        }
    }
}

/// Operation IDs for `SYS_VIDEO_OP`.
pub mod video_op {
    pub const PROBE: u64 = 0;
    pub const DECODE_FRAME: u64 = 1;
}

/// Request/response descriptor for `SYS_VIDEO_OP` (video probing and frame decoding into Ring 3 ARGB32 buffers).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct VideoOpDesc {
    pub path_ptr: u64,
    pub path_len: u64,
    pub frame_idx: u32,
    pub max_w: u32,
    pub max_h: u32,
    pub _pad0: u32,
    pub out_pixels_ptr: u64,
    /// Capacity of `out_pixels_ptr` in `u32` pixels (not bytes).
    pub out_pixels_cap: u64,
    pub width: u32,
    pub height: u32,
    pub orig_width: u32,
    pub orig_height: u32,
    pub fps: u32,
    pub frame_count: u32,
    pub duration_ms: u64,
    pub playable: u32,
    pub codec_len: u32,
    pub codec: [u8; 16],
}

impl Default for VideoOpDesc {
    fn default() -> Self {
        Self {
            path_ptr: 0,
            path_len: 0,
            frame_idx: 0,
            max_w: 0,
            max_h: 0,
            _pad0: 0,
            out_pixels_ptr: 0,
            out_pixels_cap: 0,
            width: 0,
            height: 0,
            orig_width: 0,
            orig_height: 0,
            fps: 0,
            frame_count: 0,
            duration_ms: 0,
            playable: 0,
            codec_len: 0,
            codec: [0u8; 16],
        }
    }
}

/// Operation IDs for `SYS_AUDIO_OP` (multi-format audio probing, DMA playback, mixer & microphone).
pub mod audio_op {
    pub const PROBE: u64 = 0;
    pub const PLAY_FILE: u64 = 1;
    pub const PLAY_TONE: u64 = 2;
    pub const GET_MIXER: u64 = 3;
    pub const SET_APP_VOL: u64 = 4;
    pub const SET_OUTPUT: u64 = 5;
    pub const SET_MIC: u64 = 6;
    pub const MIC_START: u64 = 7;
    pub const MIC_STOP: u64 = 8;
    pub const MIC_SAVE_WAV: u64 = 9;
    pub const GET_ENDPOINTS: u64 = 10;
    pub const STOP: u64 = 11;
    pub const SET_PAUSE: u64 = 12;
    pub const PLAY_STATE: u64 = 13;
}

/// Request/response descriptor for `SYS_AUDIO_OP` (`.wav`, `.flac`, `.mp3`, `.ogg`, `.opus`, `.aiff`, `.au`, `.m4a`, `.aac`, `.artau`, mixer & mic).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct AudioOpDesc {
    pub path_ptr: u64,
    pub path_len: u64,
    pub out_ptr: u64,
    pub out_cap: u64,
    pub out_len: u64,
    pub param0: u32,
    pub param1: u32,
    pub param2: u32,
    pub param3: u32,
    pub freq_hz: u32,
    pub duration_ms_req: u32,
    pub sample_rate: u32,
    pub channels: u32,
    pub bits_per_sample: u32,
    pub bitrate_kbps: u32,
    pub duration_ms: u64,
    pub frames_played: u64,
    pub playable: u32,
    pub format_len: u32,
    pub format: [u8; 16],
    pub codec_len: u32,
    pub codec: [u8; 24],
    pub title_len: u32,
    pub title: [u8; 48],
    pub artist_len: u32,
    pub artist: [u8; 48],
}

impl Default for AudioOpDesc {
    fn default() -> Self {
        Self {
            path_ptr: 0,
            path_len: 0,
            out_ptr: 0,
            out_cap: 0,
            out_len: 0,
            param0: 0,
            param1: 0,
            param2: 0,
            param3: 0,
            freq_hz: 0,
            duration_ms_req: 0,
            sample_rate: 0,
            channels: 0,
            bits_per_sample: 0,
            bitrate_kbps: 0,
            duration_ms: 0,
            frames_played: 0,
            playable: 0,
            format_len: 0,
            format: [0u8; 16],
            codec_len: 0,
            codec: [0u8; 24],
            title_len: 0,
            title: [0u8; 48],
            artist_len: 0,
            artist: [0u8; 48],
        }
    }
}

/// Operation IDs for `SYS_CAMERA_OP` (live UVC/virtual camera preview, photo PNG & video AVI recording).
pub mod camera_op {
    pub const STATUS: u64 = 0;
    pub const OPEN: u64 = 1;
    pub const CLOSE: u64 = 2;
    pub const GRAB_FRAME: u64 = 3;
    pub const CAPTURE_PHOTO: u64 = 4;
    pub const START_VIDEO: u64 = 5;
    pub const STOP_VIDEO: u64 = 6;
    pub const SET_CONFIG: u64 = 7;
}

/// Request/response descriptor for `SYS_CAMERA_OP (56)`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct CameraOpDesc {
    pub out_pixels_ptr: u64,
    /// Capacity of `out_pixels_ptr` in `u32` ARGB pixels (not bytes).
    pub out_pixels_cap: u64,
    pub out_text_ptr: u64,
    pub out_text_cap: u64,
    pub out_text_len: u64,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub frame_seq: u32,
    /// Bitflags: `bit0=driver_ready, bit1=hw_uvc, bit2=streaming, bit3=recording, bit4=mirror_x`.
    pub flags: u32,
    pub filter_id: u32,
    pub res_mode: u32,
    pub rec_frames: u32,
    pub rec_elapsed_ms: u32,
    pub device_name: [u8; 48],
    pub device_name_len: u32,
    pub _pad: u32,
}

impl Default for CameraOpDesc {
    fn default() -> Self {
        Self {
            out_pixels_ptr: 0,
            out_pixels_cap: 0,
            out_text_ptr: 0,
            out_text_cap: 0,
            out_text_len: 0,
            width: 320,
            height: 240,
            fps: 15,
            frame_seq: 0,
            flags: 0,
            filter_id: 0,
            res_mode: 0,
            rec_frames: 0,
            rec_elapsed_ms: 0,
            device_name: [0u8; 48],
            device_name_len: 0,
            _pad: 0,
        }
    }
}

/// MIME payload types supported by Artan OS System Clipboard and Drag-and-Drop IPC (`Phase 17A`).
pub mod clipboard_mime {
    pub const TEXT_UTF8: u32 = 0;
    pub const FILE_PATHS: u32 = 1;
    /// Application shortcut drag payload (`"vfs_path|display_name|icon_name"` -> drops `.artcut` onto Desktop).
    pub const APP_SHORTCUT: u32 = 2;
    /// Newline-separated VFS paths marked for Cut+Paste move semantics (`Ctrl+X` -> `Ctrl+V`).
    pub const FILE_CUT: u32 = 3;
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
    /// Active desktop WorkArea changed (`a=x, b=y, c=w, d=h`) due to resolution or panel-mode update.
    pub const WORK_AREA_CHANGED: u32 = 15;
    /// Kernel shell command forwarded to a Layer-Shell surface (`a=shell_cmd::*`, `b/c/d=args`).
    pub const SHELL_CMD: u32 = 16;
    /// Asynchronous System Dialog closed (`a=dialog_accepted (1/0)`, `b=color_rgb24_or_tag`, `c=payload_len`).
    pub const DIALOG_RESULT: u32 = 17;
    /// Window entered (`a=1`) or exited (`a=0`) edge-to-edge F11 Fullscreen mode.
    pub const FULLSCREEN_CHANGED: u32 = 18;
    /// Single-instance application received fresh launch arguments (`a=payload_len`; fetch via `TAKE_OPEN_ARGS`).
    pub const OPEN_ARGS: u32 = 19;
}

/// Window control operation IDs passed to `SYS_WIN_CTL` (`Phase 19A`).
pub mod win_ctl {
    /// Start native compositor window dragging from the current pointer position (supports Snap Preview & unmaximize).
    pub const BEGIN_DRAG: u64 = 0;
    /// Minimize the window to the Dockbar.
    pub const MINIMIZE: u64 = 1;
    /// Toggle between Normal and Maximized window state.
    pub const TOGGLE_MAXIMIZE: u64 = 2;
    /// Request clean window teardown via Window Manager (`onSaveState -> onClose`).
    pub const CLOSE: u64 = 3;
    /// Set dynamic pointer cursor shape (`arg = cursor_kind::*`) while hovering this window's client surface.
    pub const SET_CURSOR: u64 = 4;
    /// Toggle Always-on-Top window pinning.
    pub const TOGGLE_ALWAYS_ON_TOP: u64 = 5;
    /// Open the native Window Actions context menu at the current pointer position.
    pub const OPEN_WINDOW_MENU: u64 = 6;
    /// Toggle edge-to-edge F11 Fullscreen mode for this window.
    pub const TOGGLE_FULLSCREEN: u64 = 7;
    /// Enable (`arg=1`) or disable (`arg=0`) focus-scoped relative Pointer Lock for games.
    pub const SET_POINTER_LOCK: u64 = 8;
}

/// Dynamic pointer cursor shapes selectable by Ring 3 apps (`SYS_WIN_CTL (SET_CURSOR)`).
pub mod cursor_kind {
    pub const ARROW: u32 = 0;
    pub const IBEAM: u32 = 1;
    pub const HAND: u32 = 2;
    pub const RESIZE_H: u32 = 3;
    pub const RESIZE_V: u32 = 4;
    pub const RESIZE_NWSE: u32 = 5;
    pub const RESIZE_NESW: u32 = 6;
    /// Pointer arrow accompanied by an animated spinning ring (app launching / background work).
    pub const APP_STARTING: u32 = 7;
    /// Standalone animated spinning ring (blocking wait).
    pub const WAIT: u32 = 8;
}

/// Operation IDs for `SYS_IMAGE_OP` (8-format kernel image decoder & animated GIF/WebP playback).
pub mod image_op {
    pub const PROBE: u64 = 0;
    pub const DECODE: u64 = 1;
    pub const DECODE_ANIM_FRAME: u64 = 2;
}

/// Request/response descriptor for `SYS_IMAGE_OP` (`PNG`, `JPEG`, `GIF`, `WebP`, `BMP`, `ICO`, `TGA`, `PNM`).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct ImageOpDesc {
    pub path_ptr: u64,
    pub path_len: u64,
    pub frame_idx: u32,
    pub max_w: u32,
    pub max_h: u32,
    pub _pad0: u32,
    pub out_pixels_ptr: u64,
    /// Capacity of `out_pixels_ptr` in `u32` ARGB pixels (not bytes).
    pub out_pixels_cap: u64,
    pub width: u32,
    pub height: u32,
    pub orig_width: u32,
    pub orig_height: u32,
    pub frame_count: u32,
    pub delay_ms: u32,
    pub has_alpha: u32,
    pub format_len: u32,
    pub format: [u8; 16],
}

impl Default for ImageOpDesc {
    fn default() -> Self {
        Self {
            path_ptr: 0,
            path_len: 0,
            frame_idx: 0,
            max_w: 0,
            max_h: 0,
            _pad0: 0,
            out_pixels_ptr: 0,
            out_pixels_cap: 0,
            width: 0,
            height: 0,
            orig_width: 0,
            orig_height: 0,
            frame_count: 1,
            delay_ms: 0,
            has_alpha: 0,
            format_len: 0,
            format: [0u8; 16],
        }
    }
}

/// Window creation flags passed in [`WinCreateDesc::flags`].
pub mod win_flags {
    /// Hide the system titlebar & window chrome (full window rect = app client surface).
    pub const BORDERLESS: u32 = 1 << 0;
    /// Float above regular desktop windows (Always-on-Top).
    pub const ALWAYS_ON_TOP: u32 = 1 << 1;
    /// Spawn horizontally centered near the top edge of the active work area (floating toolbar).
    pub const TOP_CENTER: u32 = 1 << 2;
    /// Disable interactive 8-way edge/corner resizing.
    pub const NO_RESIZE: u32 = 1 << 3;
    /// Omit from Dockbar running pills and `Alt+Tab` switcher (transient overlay bar).
    pub const SKIP_TASKBAR: u32 = 1 << 4;
    /// Client-Side Decorations (CSD): hide system titlebar so app draws custom Chrome-style
    /// header/tabs, while retaining rounded frosted frame, 8-way resize, Dockbar, and Alt+Tab.
    pub const HIDE_TITLEBAR: u32 = 1 << 5;
    /// Hybrid Layer-Shell (`Layer 1`): always below regular windows, tracks `WorkArea` automatically,
    /// renders transparent ARGB32 over Layer 0 wallpaper, never appears in Dockbar/Alt+Tab.
    pub const LAYER_BACKGROUND: u32 = 1 << 6;
    /// Hybrid Layer-Shell (`Layer 3`): reserved for Ring 3 system panels / dockbars.
    pub const LAYER_PANEL: u32 = 1 << 7;
    /// Hybrid Layer-Shell (`Layer 4`): reserved for Ring 3 launcher / popup overlays.
    pub const LAYER_OVERLAY: u32 = 1 << 8;
    /// Ask the Ring 3 application to confirm close via `CLOSE_REQ` (`onCloseRequest`) before destroying the window.
    pub const CONFIRM_CLOSE: u32 = 1 << 9;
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
    /// Secondary payload: mouse Y or new client height.
    pub b: i32,
    /// Tertiary payload: mouse button bitmask (`bit0=left`, `bit1=right`), scroll delta Y (`MOUSE_SCROLL`), or modifier flags.
    pub c: i32,
    /// Auxiliary payload: mouse button bitmask for `MOUSE_SCROLL`.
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
    pub launcher_blur: u32,
    pub launcher_alpha: u32,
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

/// Operation IDs for `SYS_NET_OP` (Phase 18A/18B networking, sockets, TLS 1.3 HTTPS, NTP & package crypto).
pub mod net_op {
    pub const STATUS: u64 = 0;
    pub const DHCP: u64 = 1;
    pub const PING: u64 = 2;
    pub const DNS_RESOLVE: u64 = 3;
    pub const TCP_CONNECT: u64 = 4;
    pub const TCP_SEND: u64 = 5;
    pub const TCP_RECV: u64 = 6;
    pub const TCP_CLOSE: u64 = 7;
    pub const UDP_EXCHANGE: u64 = 8;
    pub const HTTP_GET: u64 = 9;
    pub const NTP_SYNC: u64 = 10;
    pub const CRYPTO_VERIFY_PKG: u64 = 11;
    pub const IPV6_SLAAC: u64 = 12;
    pub const IPV6_PING: u64 = 13;
    pub const DNS_RESOLVE_AAAA: u64 = 14;
    pub const TLS_CA_COUNT: u64 = 15;
}

/// Unified request/response descriptor passed to `SYS_NET_OP (50)`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct NetOpDesc {
    /// Socket handle (TCP) or return handle for `TCP_CONNECT`.
    pub handle: u32,
    /// Target port (TCP/UDP) or HTTP status code on `HTTP_GET` response.
    pub port_or_status: u32,
    /// IPv4 address input (connect/ping/udp) or output (DNS resolve / STATUS ip).
    pub ip: [u8; 4],
    /// Gateway IPv4 (`STATUS`) or secondary IPv4.
    pub gateway: [u8; 4],
    /// DNS IPv4 (`STATUS`).
    pub dns: [u8; 4],
    /// Hardware MAC address (`STATUS`).
    pub mac: [u8; 6],
    /// Flags (`bit0=hw_present, bit1=link_up, bit2=dhcp_leased, bit3=tls_used`).
    pub flags: u16,
    /// Timeout in milliseconds (input) or RTT ms / signed status code (output).
    pub timeout_or_rtt: u32,
    /// Link speed Mbps (`STATUS`), Ed25519 trust code (`CRYPTO_VERIFY_PKG`), or delta seconds (`NTP_SYNC`).
    pub aux_i64: i64,
    /// Input string/payload buffer pointer (hostname, URL, VFS path, TX bytes).
    pub in_ptr: u64,
    pub in_len: u64,
    /// Output buffer pointer (RX bytes, HTTP body, adapter/cipher label).
    pub out_ptr: u64,
    pub out_cap: u64,
    /// Actual bytes written to `out_ptr` (or TX bytes sent).
    pub out_len: u64,
    /// Optional auxiliary text output (adapter name on `STATUS`, TLS cipher on `HTTP_GET`).
    pub info_len: u32,
    pub info: [u8; 48],
}

impl Default for NetOpDesc {
    fn default() -> Self {
        Self {
            handle: 0,
            port_or_status: 0,
            ip: [0; 4],
            gateway: [0; 4],
            dns: [0; 4],
            mac: [0; 6],
            flags: 0,
            timeout_or_rtt: 0,
            aux_i64: 0,
            in_ptr: 0,
            in_len: 0,
            out_ptr: 0,
            out_cap: 0,
            out_len: 0,
            info_len: 0,
            info: [0u8; 48],
        }
    }
}

/// Operation IDs for `SYS_DRV_OP (51)` (Artan OS `.artdrv` Driver Framework).
pub mod drv_op {
    pub const REGISTER: u64 = 0;
    pub const UNREGISTER: u64 = 1;
    pub const SET_STATUS: u64 = 2;
    pub const PCI_ENUM: u64 = 3;
    pub const PCI_CFG_READ: u64 = 4;
    pub const PCI_CFG_WRITE: u64 = 5;
    pub const PCI_ENABLE_BUSMASTER: u64 = 6;
    pub const MAP_BAR: u64 = 7;
    pub const DMA_ALLOC: u64 = 8;
    pub const DMA_FREE: u64 = 9;
    pub const IO_READ: u64 = 10;
    pub const IO_WRITE: u64 = 11;
    pub const GET_FIRMWARE: u64 = 12;
    pub const PUBLISH_EVENT: u64 = 13;
    pub const LIST_DRIVERS: u64 = 14;
    pub const LOAD_DRIVER: u64 = 15;
    pub const UNLOAD_DRIVER: u64 = 16;
    pub const INSTALL_DRIVER: u64 = 17;
    pub const PUBLISH_STATE: u64 = 18;
    pub const POLL_WORK: u64 = 19;
    pub const COMPLETE_WORK: u64 = 20;
    pub const GET_PCI_IO_BAR: u64 = 21;
    pub const RESTART_DRIVER: u64 = 22;
    pub const LIST_SERVICES: u64 = 23;
}

/// Binary PCI device descriptor returned to authorized `.artdrv` Ring 3 drivers via `drv_op::PCI_ENUM`.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct DrvPciDevice {
    pub bus: u8,
    pub device: u8,
    pub function: u8,
    pub irq_line: u8,
    pub vendor_id: u16,
    pub device_id: u16,
    pub class_code: u8,
    pub subclass: u8,
    pub prog_if: u8,
    pub revision: u8,
    pub _pad: u32,
    pub bar0_phys: u64,
}

/// Unified request/response descriptor passed to `SYS_DRV_OP (51)`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct DrvOpDesc {
    /// PCI Bus / Device / Function / Register or BAR index.
    pub bus: u8,
    pub device: u8,
    pub function: u8,
    pub bar_or_width: u8,
    /// PCI config offset (`0x00..0xFC`) or x86 I/O port address (`0x0000..0xFFFF`).
    pub port_or_offset: u32,
    /// Value written/read (`PCI_CFG_*`, `IO_*`) or `drv_class::*` on `REGISTER`.
    pub value_or_class: u32,
    /// Flags / auxiliary counter (`ops_count` on `SET_STATUS`, `allow_unsigned` on `LOAD_DRIVER`).
    pub flags_or_aux: u32,
    /// Mapped Ring 3 virtual address (returned by `MAP_BAR` / `DMA_ALLOC`, or input to `DMA_FREE`).
    pub virt_addr: u64,
    /// Backing physical address (returned by `MAP_BAR` / `DMA_ALLOC` for hardware DMA programming).
    pub phys_addr: u64,
    /// Requested or mapped byte length (`MAP_BAR` / `DMA_ALLOC`).
    pub byte_len: u64,
    /// Input UTF-8 string buffer (device name, status text, event text, driver path/id).
    pub in_ptr: u64,
    pub in_len: u64,
    /// Output buffer pointer (`PCI_ENUM` `DrvPciDevice[]`, `GET_FIRMWARE`, `LIST_DRIVERS`).
    pub out_ptr: u64,
    pub out_cap: u64,
    /// Actual bytes (or device count for `PCI_ENUM`) written to `out_ptr`.
    pub out_len: u64,
    /// Secondary input string (e.g. `bus_addr` on `REGISTER`).
    pub extra_len: u32,
    pub extra: [u8; 44],
}

impl Default for DrvOpDesc {
    fn default() -> Self {
        Self {
            bus: 0,
            device: 0,
            function: 0,
            bar_or_width: 0,
            port_or_offset: 0,
            value_or_class: 0,
            flags_or_aux: 0,
            virt_addr: 0,
            phys_addr: 0,
            byte_len: 0,
            in_ptr: 0,
            in_len: 0,
            out_ptr: 0,
            out_cap: 0,
            out_len: 0,
            extra_len: 0,
            extra: [0u8; 44],
        }
    }
}

/// Operation IDs for `SYS_SHELL_OP (52)` — Hybrid Desktop Shell IPC (`Phase 22`).
pub mod shell_op {
    /// Query current desktop WorkArea & screen geometry (`a=x, b=y, c=w, d=h`, `aux0=sw, aux1=sh`).
    pub const GET_WORK_AREA: u64 = 0;
    /// Query active username & desktop folder path (`out_ptr` -> `"username|/Artan/Users/username/Desktop"`).
    pub const GET_ACTIVE_USER: u64 = 1;
    /// Open a VFS path, `.artcut`, `.artapp`, or folder via the kernel MIME/launcher router (`in_ptr`/`in_len`).
    pub const OPEN_PATH: u64 = 2;
    /// Open native Artan OS frosted desktop context menu (`a=screen_x, b=screen_y, c=on_shortcut_flag`).
    pub const OPEN_DESKTOP_MENU: u64 = 3;
    /// Register calling Ring 3 process as the active protected Desktop Shell service (`artan.desktop`).
    pub const REGISTER_DESKTOP: u64 = 4;
    /// Query monotonic desktop sync generation (`aux0 = fs_gen`, `aux1 = user_gen`, `aux2 = reset_gen`).
    pub const GET_DESKTOP_GEN: u64 = 5;
    /// List installed `.artapp` metadata (`path|localized_name|icon_name\n` into `out_ptr`).
    pub const LIST_INSTALLED_APPS: u64 = 6;
    /// Trigger a system shell action (`a = shell_action::*`).
    pub const TRIGGER_ACTION: u64 = 7;
    /// List open desktop windows for Layer 3 Dock/Panel shells (`id|ws|focused|minimized|app_id|title\n`).
    pub const LIST_WINDOWS: u64 = 8;
    /// Focus, minimize, maximize, or close a managed window (`a = win_id, b = op`).
    pub const CONTROL_WINDOW: u64 = 9;
    /// Fetch complete live Stage B shell snapshot (`panel/dock/ws/tray/windows/notifications/toasts`).
    pub const GET_SHELL_STATE: u64 = 10;
    /// Declare active Layer 3/4 frosted-glass & input hit regions (`in_ptr = *const ShellRegion`, `in_len = count`, `a = modal_open`, `b = pointer_capture`).
    pub const SET_REGIONS: u64 = 11;
    /// Execute a shell panel / quick-settings / launcher / notification mutation (`in_ptr` UTF-8 command).
    pub const SHELL_MUTATE: u64 = 12;
    /// Spotlight file/folder search inside active user's home directory (`in_ptr` query -> `out_ptr` `F|path|name\n` / `D|path|name\n`).
    pub const SEARCH_FILES: u64 = 13;
    /// Register calling Ring 3 process as the protected Panel/Dock/Launcher Shell service (`artan.shell`).
    pub const REGISTER_SHELL: u64 = 14;
    /// Register or update an application System Tray icon beside Quick Settings (`aux0=win_handle`, `in_ptr="icon|tooltip"`).
    pub const TRAY_REGISTER: u64 = 15;
    /// Remove an application System Tray icon (`aux0=win_handle`).
    pub const TRAY_UNREGISTER: u64 = 16;
    /// Hit-test whether screen point `(a=screen_x, b=screen_y)` lies over a visible Ring 3 app window (`a=1/0`).
    pub const HIT_TEST_WINDOW: u64 = 17;
    /// List registered application context-menu extensions (`app_id|app_path|group|group_icon|item_id|target|icon|label|args\n`).
    pub const LIST_CONTEXT_MENUS: u64 = 18;
}

/// Command IDs delivered inside [`win_event::SHELL_CMD`] (`ev.a`).
pub mod shell_cmd {
    pub const OPEN_SELECTED: i32 = 1;
    pub const RESET_SHORTCUTS: i32 = 2;
    pub const RELOAD_DESKTOP: i32 = 3;
    pub const COPY_SELECTED: i32 = 4;
    pub const CUT_SELECTED: i32 = 5;
    pub const PASTE_AT_DESKTOP: i32 = 6;
    pub const RENAME_SELECTED: i32 = 7;
    pub const DELETE_SELECTED: i32 = 8;
    pub const NEW_FOLDER_INLINE: i32 = 9;
    pub const NEW_TEXT_INLINE: i32 = 10;
    /// Stage B Panel/Launcher overlay controls forwarded to `artan.shell`.
    pub const TOGGLE_START_MENU: i32 = 10;
    pub const TOGGLE_CALENDAR: i32 = 11;
    pub const TOGGLE_QUICK_SETTINGS: i32 = 12;
    pub const TOGGLE_NOTIFICATIONS: i32 = 13;
    pub const DISMISS_OVERLAYS: i32 = 14;
    pub const STATE_CHANGED: i32 = 15;
    /// Open native Properties dialog for the selected desktop file or shortcut.
    pub const PROPERTIES_SELECTED: i32 = 16;
    /// Open the selected desktop file (e.g. `.artsc` script or text file) in Notepad for editing.
    pub const EDIT_SELECTED: i32 = 17;
    /// Open native Open With system dialog for the selected desktop file.
    pub const OPEN_WITH_SELECTED: i32 = 18;
    /// Launch the selected desktop shortcut/app with `--admin` after UAC elevation.
    pub const OPEN_SELECTED_ADMIN: i32 = 19;
    /// Delivered to an app window when the user clicks its registered System Tray icon.
    pub const TRAY_ACTIVATED: i32 = 20;
    /// Delivered to the source window after a cross-app file drag-and-drop finishes on another window.
    pub const DND_SOURCE_REFRESH: i32 = 21;
    /// Diagnostic command (`shell crash-test` / `shell panel crash-test`) instructing the Ring 3 shell
    /// to trigger a deliberate fault so the kernel Shell Watchdog auto-recovery can be verified live.
    pub const SIMULATE_CRASH: i32 = 99;
}

/// Region glass & input flags used inside [`ShellRegion::flags`].
pub mod shell_region_flags {
    /// Apply live Ring 0 frosted-glass backdrop blur & soft shadow underneath this region before blitting.
    pub const GLASS: u32 = 1 << 0;
    /// Route pointer events inside this region to `artan.shell`.
    pub const INPUT: u32 = 1 << 1;
    /// Render soft drop shadow around this region.
    pub const SHADOW: u32 = 1 << 2;
}

/// Visual blur profile selector for [`ShellRegion::style`].
pub mod shell_region_style {
    pub const PANEL: u32 = 0;
    pub const LAUNCHER: u32 = 1;
    pub const POPUP: u32 = 2;
    pub const TOAST: u32 = 3;
}

/// Declared Layer 3/4 frosted-glass & input region submitted by `artan.shell` (`SET_REGIONS`).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ShellRegion {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub radius: i32,
    pub style: u32,
    pub flags: u32,
    pub _pad: u32,
}

/// High-level system shell actions invoked via `shell_op::TRIGGER_ACTION`.
pub mod shell_action {
    pub const LOCK_SESSION: i32 = 1;
    pub const SWITCH_USER: i32 = 2;
    pub const SIGN_OUT: i32 = 3;
    pub const TOGGLE_THEME: i32 = 4;
    pub const TOGGLE_FLOATING: i32 = 5;
    pub const TAKE_SCREENSHOT: i32 = 6;
    pub const NEW_FOLDER_DIALOG: i32 = 7;
    pub const ABOUT_DIALOG: i32 = 8;
    pub const TOGGLE_START_MENU: i32 = 9;
}

/// Unified request/response descriptor passed to `SYS_SHELL_OP (52)`.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct ShellOpDesc {
    pub a: i32,
    pub b: i32,
    pub c: i32,
    pub d: i32,
    pub aux0: u64,
    pub aux1: u64,
    pub aux2: u64,
    pub in_ptr: u64,
    pub in_len: u64,
    pub out_ptr: u64,
    pub out_cap: u64,
    pub out_len: u64,
}

/// Operation IDs for `SYS_DIALOG (53)`.
pub mod dialog_op {
    pub const OPEN: u64 = 0;
    pub const TAKE_RESULT: u64 = 1;
    pub const TAKE_OPEN_ARGS: u64 = 2;
}

/// Native System Dialog kinds supported by `SYS_DIALOG (53)`.
pub mod dialog_kind {
    pub const MESSAGE: u32 = 0;
    pub const CONFIRM: u32 = 1;
    pub const INPUT: u32 = 2;
    pub const FILE_OPEN: u32 = 3;
    pub const FILE_SAVE: u32 = 4;
    pub const ADMIN_AUTH: u32 = 5;
    pub const COLOR_PICKER: u32 = 6;
    pub const PROPERTIES: u32 = 7;
    pub const OPEN_WITH: u32 = 8;
    pub const DELETE_CONFIRM: u32 = 9;
}

/// Descriptor passed to `SYS_DIALOG (53)` (`OPEN` and `TAKE_RESULT`).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct SysDialogDesc {
    pub win_handle: u64,
    pub kind: u32,
    /// `0=Info`, `1=Warning`, `2=Error`, `3=Question`, `4=Security`.
    pub tone: u32,
    /// Correlation tag echoed back on `DIALOG_RESULT`.
    pub tag: u32,
    /// Initial color (`0x00RRGGBB`) for `COLOR_PICKER` or result color/flag on `TAKE_RESULT`.
    pub color_rgb: u32,
    pub title_ptr: u64,
    pub title_len: u64,
    pub body_ptr: u64,
    pub body_len: u64,
    pub init_ptr: u64,
    pub init_len: u64,
    pub out_ptr: u64,
    pub out_cap: u64,
    pub out_len: u64,
    pub accepted: u32,
    pub _pad: u32,
}

/// Low-latency raw game input snapshot filled by `SYS_INPUT_POLL (54)`.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct RawInputState {
    /// Pressed IBM PC Set 1 scancodes `0x00..=0x3F`.
    pub keys_lo: u64,
    /// Pressed IBM PC Set 1 scancodes `0x40..=0x7F`.
    pub keys_hi: u64,
    /// Accumulated relative mouse X delta since last poll.
    pub mouse_dx: i32,
    /// Accumulated relative mouse Y delta since last poll.
    pub mouse_dy: i32,
    /// Live mouse button mask (`bit0=left`, `bit1=right`, `bit2=middle`).
    pub mouse_buttons: u32,
    /// `1` if focus-scoped Pointer Lock is currently active.
    pub pointer_locked: u32,
}

/// Operation IDs for `SYS_FS_OP (55)` (fast O(1) stat/rename, chunked file I/O, and async file operations).
pub mod fs_op {
    pub const STAT: u64 = 0;
    pub const RENAME: u64 = 1;
    pub const READ_RANGE: u64 = 2;
    pub const WRITE_CHUNK: u64 = 3;
    pub const JOB_SUBMIT: u64 = 4;
    pub const JOB_CTL: u64 = 5;
    pub const JOB_STATUS: u64 = 6;
    pub const JOB_BEGIN_EXT: u64 = 7;
    pub const JOB_UPDATE_EXT: u64 = 8;
}

/// Asynchronous background file operation kinds (`SYS_FS_OP::JOB_SUBMIT` / `JOB_BEGIN_EXT`).
pub mod fop_kind {
    pub const COPY: u32 = 1;
    pub const MOVE: u32 = 2;
    pub const DELETE: u32 = 3;
    pub const TRASH: u32 = 4;
    pub const ARCHIVE_CREATE: u32 = 5;
    pub const ARCHIVE_EXTRACT: u32 = 6;
    pub const CUSTOM: u32 = 7;
}

/// Control commands for background file operation jobs (`SYS_FS_OP::JOB_CTL`).
pub mod fop_ctl {
    pub const PAUSE: u32 = 1;
    pub const RESUME: u32 = 2;
    pub const CANCEL: u32 = 3;
    pub const DISMISS: u32 = 4;
}

/// Lifecycle states of background file operation jobs.
pub mod fop_state {
    pub const RUNNING: u32 = 0;
    pub const PAUSED: u32 = 1;
    pub const COMPLETED: u32 = 2;
    pub const CANCELLED: u32 = 3;
    pub const FAILED: u32 = 4;
}

/// Operation IDs for `SYS_LOCATION_OP (57)` — GPS / GNSS & Location Access.
pub mod loc_op {
    /// Query current GPS/GNSS fix (enforces master toggle + per-app location permission).
    pub const GET_FIX: u64 = 0;
    /// Query location service enabled/mode status (zeroes coordinates if disabled or blocked).
    pub const STATUS: u64 = 1;
    /// Trigger a live GNSS fix refresh and return updated coordinates.
    pub const REFRESH: u64 = 2;
}

/// Pure-integer fixed-point GPS/GNSS coordinate fix returned by `SYS_LOCATION_OP (57)`.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct LocationFix {
    /// `1` if system Location Services are currently enabled.
    pub enabled: u32,
    /// `1` if a valid GNSS coordinate fix is locked.
    pub has_fix: u32,
    /// Accuracy mode (`0=HighAccuracy`, `1=BatterySaving`, `2=DeviceOnly`).
    pub mode: u32,
    /// Active satellites contributing to the fix.
    pub satellites: u32,
    /// Signed latitude in microdegrees (`1e-6 deg`, positive = North, negative = South).
    pub lat_e6: i32,
    /// Signed longitude in microdegrees (`1e-6 deg`, positive = East, negative = West).
    pub lon_e6: i32,
    /// Altitude above mean sea level in decimeters (`1e-1 m`, e.g. `400` = `40.0 m`).
    pub alt_dm: i32,
    /// Estimated horizontal accuracy radius in meters.
    pub accuracy_m: u32,
    /// Horizontal dilution of precision × 10 (e.g. `9` = `0.9`).
    pub hdop_x10: u32,
    pub _pad: u32,
    /// UTC Unix timestamp (seconds) of the last fix update.
    pub timestamp_utc: i64,
}

/// Unified descriptor passed to `SYS_FS_OP (55)`.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct FsOpDesc {
    pub path_ptr: u64,
    pub path_len: u64,
    pub path2_ptr: u64,
    pub path2_len: u64,
    pub buf_ptr: u64,
    pub buf_len: u64,
    pub offset: u64,
    pub total_size: u64,
    /// Bit 0 on `WRITE_CHUNK`: `truncate_first` (pre-allocates `total_size` extents on chunk 0).
    pub flags: u32,
    /// Output on `STAT`: `1=File`, `2=Directory`, `3=Symlink`.
    pub node_kind: u32,
    /// Output on `STAT`: POSIX permission bits.
    pub mode: u32,
    pub _pad: u32,
}
