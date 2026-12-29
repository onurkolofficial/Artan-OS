//! # Artan OS Bootloader (`artan-boot`)
//!
//! Custom UEFI bootloader written completely from scratch in pure Rust with zero
//! external UEFI crates.
//!
//! ## Boot Sequence
//! 1. Disables UEFI watchdog timer and initializes COM1 serial logging.
//! 2. Configures the GOP linear video framebuffer.
//! 3. Loads `\EFI\ARTAN\kernel.elf` from the EFI System Partition (ESP).
//! 4. Parses ELF64 segments into UEFI-allocated physical pages.
//! 5. Discovers the ACPI RSDP pointer from the UEFI Configuration Table.
//! 6. Builds 4-level x86_64 page tables (identity map + HHDM + higher-half kernel + stack).
//! 7. Captures and normalizes the memory map, then exits UEFI Boot Services.
//! 8. Switches `CR3` and `RSP`, passing `&BootInfo` to `kernel_main`.

#![no_std]
#![no_main]

mod boot_menu;
mod elf;
mod paging;
mod serial;
mod uefi;

use core::ffi::c_void;
use core::panic::PanicInfo;

use artan_shared::{
    boot_flags, BootInfo, FramebufferInfo, MemoryRegion, MemoryRegionKind, PixelFormat,
    BOOT_INFO_MAGIC, BOOT_INFO_VERSION, HHDM_OFFSET,
};

use crate::uefi::{
    is_error, EfiBlockIoProtocol, EfiBootServices, EfiFileInfoHeader, EfiFileProtocol,
    EfiGraphicsOutputProtocol, EfiHandle, EfiLoadedImageProtocol, EfiMemoryDescriptor,
    EfiMemoryType, EfiSimpleFileSystemProtocol, EfiSimpleTextOutputProtocol, EfiStatus,
    EfiSystemTable, ACPI_10_TABLE_GUID, ACPI_20_TABLE_GUID, ALLOCATE_ANY_PAGES,
    EFI_BLOCK_IO_PROTOCOL_GUID, EFI_FILE_INFO_GUID, EFI_FILE_MODE_READ,
    EFI_GRAPHICS_OUTPUT_PROTOCOL_GUID, EFI_LOADER_DATA, EFI_LOADED_IMAGE_PROTOCOL_GUID,
    EFI_SIMPLE_FILE_SYSTEM_PROTOCOL_GUID, EFI_SUCCESS,
};

/// Maximum number of normalized `MemoryRegion` entries passed to the kernel.
const MAX_MEMORY_REGIONS: usize = 256;

/// UTF-16 NUL-terminated path to the kernel ELF inside Artan OS's `/Boot` directory.
const KERNEL_PATH_UTF16: &[u16] = &[
    b'\\' as u16, b'B' as u16, b'o' as u16, b'o' as u16, b't' as u16, b'\\' as u16, b'k' as u16,
    b'e' as u16, b'r' as u16, b'n' as u16, b'e' as u16, b'l' as u16, b'.' as u16, b'e' as u16,
    b'l' as u16, b'f' as u16, 0,
];

/// UTF-16 marker file present only inside Live ISO El Torito images (`\Boot\live.flag`).
const LIVE_FLAG_PATH_UTF16: &[u16] = &[
    b'\\' as u16, b'B' as u16, b'o' as u16, b'o' as u16, b't' as u16, b'\\' as u16, b'l' as u16,
    b'i' as u16, b'v' as u16, b'e' as u16, b'.' as u16, b'f' as u16, b'l' as u16, b'a' as u16,
    b'g' as u16, 0,
];

/// UTF-16 marker file written when Artan OS is installed onto internal storage (`\Boot\installed.flag`).
const INSTALLED_FLAG_PATH_UTF16: &[u16] = &[
    b'\\' as u16, b'B' as u16, b'o' as u16, b'o' as u16, b't' as u16, b'\\' as u16, b'i' as u16,
    b'n' as u16, b's' as u16, b't' as u16, b'a' as u16, b'l' as u16, b'l' as u16, b'e' as u16,
    b'd' as u16, b'.' as u16, b'f' as u16, b'l' as u16, b'a' as u16, b'g' as u16, 0,
];

/// UTF-16 path to optional bootloader configuration (`\Boot\boot.cfg`).
const BOOT_CFG_PATH_UTF16: &[u16] = &[
    b'\\' as u16, b'B' as u16, b'o' as u16, b'o' as u16, b't' as u16, b'\\' as u16, b'b' as u16,
    b'o' as u16, b'o' as u16, b't' as u16, b'.' as u16, b'c' as u16, b'f' as u16, b'g' as u16, 0,
];

/// Maximum Live ISO FAT image size cached into RAM (`96 MiB`).
const MAX_LIVE_DISK_BYTES: usize = 96 * 1024 * 1024;

/// UTF-16 banner printed to the UEFI console before leaving firmware services.
const UEFI_BANNER_UTF16: &[u16] = &[
    b'A' as u16, b'r' as u16, b't' as u16, b'a' as u16, b'n' as u16, b' ' as u16, b'O' as u16,
    b'S' as u16, b' ' as u16, b'U' as u16, b'E' as u16, b'F' as u16, b'I' as u16, b' ' as u16,
    b'B' as u16, b'o' as u16, b'o' as u16, b't' as u16, b'l' as u16, b'o' as u16, b'a' as u16,
    b'd' as u16, b'e' as u16, b'r' as u16, b'\r' as u16, b'\n' as u16, 0,
];

/// Primary UEFI entry point invoked by system firmware (`BOOTX64.EFI`).
///
/// Never returns once the kernel is successfully launched.
#[no_mangle]
pub extern "efiapi" fn efi_main(
    image_handle: EfiHandle,
    system_table: *mut EfiSystemTable,
) -> EfiStatus {
    serial::BootSerial::init();
    boot_log!("[BOOT] Artan OS UEFI Bootloader starting...");

    if system_table.is_null() {
        boot_log!("[BOOT] FATAL: EfiSystemTable is null");
        halt_loop();
    }

    let st = unsafe { &*system_table };
    if st.boot_services.is_null() {
        boot_log!("[BOOT] FATAL: EfiBootServices is null");
        halt_loop();
    }
    let bs = unsafe { &*st.boot_services };

    // Disable UEFI 5-minute watchdog reset timer.
    let _ = (bs.set_watchdog_timer)(0, 0, 0, core::ptr::null());

    // Print a short notice on the UEFI text console if present.
    if !st.con_out.is_null() {
        unsafe { print_uefi_banner(&mut *st.con_out) };
    }

    // 1. Configure GOP framebuffer and read display geometry.
    let (fb_phys, mut fb_info) = unsafe { init_framebuffer(bs) };
    boot_log!(
        "[BOOT] Framebuffer: {}x{} (stride {}, phys=0x{:x}, size=0x{:x})",
        fb_info.width,
        fb_info.height,
        fb_info.pixels_per_scanline,
        fb_phys,
        fb_info.size_bytes
    );

    // 2. Load `\Boot\kernel.elf`, detect Live ISO / Installed / USB flags, and parse `\Boot\boot.cfg`.
    let boot_vol = match unsafe { load_kernel_and_probe_boot_vol(image_handle, bs) } {
        Ok(res) => res,
        Err(msg) => {
            boot_log!("[BOOT] FATAL loading kernel file: {}", msg);
            halt_loop();
        }
    };
    let kernel_bytes = boot_vol.kernel_bytes;
    let has_live_flag = boot_vol.has_live_flag;
    let has_installed_flag = boot_vol.has_installed_flag;
    let is_usb_boot = unsafe { boot_menu::is_usb_or_removable_boot(boot_vol.device_handle, bs) };
    let f10_pressed = unsafe { boot_menu::poll_early_f10(st) };
    boot_log!(
        "[BOOT] Read kernel.elf ({} bytes, live_flag={}, installed={}, usb={})",
        kernel_bytes.len(),
        has_live_flag,
        has_installed_flag,
        is_usb_boot
    );

    let mut bflags: u32 = 0;
    if has_live_flag {
        bflags |= boot_flags::LIVE_ISO;
    }
    if is_usb_boot {
        bflags |= boot_flags::USB_MEDIA;
    }
    if has_installed_flag {
        bflags |= boot_flags::INSTALLED_MARKER;
    }

    // 2a. Multi-OS Discovery & UEFI Operating System Selector:
    //     Shown strictly AFTER Artan OS is installed (never on Live ISO or USB install media)
    //     when at least one other OS is present on any ESP (or `boot_menu=always` / `F10`).
    let mut other_os_count: u32 = 0;
    let is_installed_boot = has_installed_flag && !has_live_flag && !is_usb_boot;
    if is_installed_boot {
        let mut os_list = unsafe { boot_menu::discover_other_oses(bs, boot_vol.device_handle) };
        unsafe { boot_menu::load_os_entries_cfg(bs, boot_vol.device_handle, &mut os_list) };
        other_os_count = os_list.other_os_count();
        boot_log!(
            "[BOOT] Discovered {} external OS(es) across UEFI partitions (menu_mode={:?}).",
            other_os_count,
            boot_vol.cfg.menu_mode
        );
        let should_show_selector = match boot_vol.cfg.menu_mode {
            boot_menu::BootMenuMode::Auto => other_os_count > 0 || f10_pressed,
            boot_menu::BootMenuMode::Always => true,
            boot_menu::BootMenuMode::Never => f10_pressed,
        };
        if should_show_selector && fb_phys != 0 {
            bflags |= boot_flags::BOOT_MENU_SHOWN;
            let outcome = unsafe {
                boot_menu::run_os_selector(
                    image_handle,
                    st,
                    bs,
                    fb_phys,
                    fb_info,
                    &mut os_list,
                    boot_vol.cfg,
                )
            };
            other_os_count = os_list.other_os_count();
            match outcome {
                boot_menu::SelectorOutcome::BootArtanNormal => {}
                boot_menu::SelectorOutcome::BootArtanSafe => {
                    bflags |= boot_flags::FORCE_SAFE_MODE;
                }
                boot_menu::SelectorOutcome::BootArtanRecovery => {
                    bflags |= boot_flags::FORCE_RECOVERY;
                }
            }
        }
    }

    // 2b. When booting from a Live ISO / read-only optical drive, preload the entire
    //     El Torito FAT volume into `EFI_LOADER_DATA` RAM so the kernel has a fast
    //     writable root filesystem even without an initialized SATA hard disk!
    let (live_disk_phys, live_disk_len) =
        unsafe { try_load_live_disk(image_handle, bs, has_live_flag) };
    if live_disk_phys != 0 && live_disk_len > 0 {
        bflags |= boot_flags::LIVE_ISO;
        boot_log!(
            "[BOOT] Preloaded Live ISO FAT disk: {} KiB at phys=0x{:x}",
            live_disk_len / 1024,
            live_disk_phys
        );
    }

    // 3. Parse ELF64 headers and copy PT_LOAD segments into physical pages.
    let loaded_kernel = match unsafe { elf::load_elf64(kernel_bytes, bs) } {
        Ok(k) => k,
        Err(msg) => {
            boot_log!("[BOOT] FATAL parsing ELF64: {}", msg);
            halt_loop();
        }
    };
    boot_log!(
        "[BOOT] Loaded ELF64: entry=0x{:x}, segments={}",
        loaded_kernel.entry_point,
        loaded_kernel.segment_count
    );

    // 4. Locate ACPI RSDP physical address from the UEFI Configuration Table.
    let rsdp_addr = unsafe { find_acpi_rsdp(st) };
    boot_log!("[BOOT] ACPI RSDP: 0x{:x}", rsdp_addr);

    // 5. Probe current UEFI memory map to find highest physical address before page-table build.
    let max_phys_addr = unsafe { probe_max_physical_address(bs) };
    boot_log!("[BOOT] Max physical address observed: 0x{:x}", max_phys_addr);

    // 6. Allocate kernel stack, BootInfo, normalized memory regions, and raw memory map buffer.
    let stack_phys = unsafe { alloc_pages_zeroed(bs, paging::KERNEL_STACK_PAGES) };
    let boot_info_phys = unsafe { alloc_pages_zeroed(bs, 1) };
    let regions_pages =
        (MAX_MEMORY_REGIONS * core::mem::size_of::<MemoryRegion>() + 4095) / 4096;
    let regions_phys = unsafe { alloc_pages_zeroed(bs, regions_pages) };
    let mmap_buf_pages = 8; // 32 KiB buffer for UEFI GetMemoryMap
    let mmap_buf_phys = unsafe { alloc_pages_zeroed(bs, mmap_buf_pages) };

    // 7. Enable NXE if supported and construct the 4-level kernel page tables.
    let nx_enabled = unsafe { paging::enable_nx_if_supported() };
    boot_log!("[BOOT] Hardware NX enabled: {}", nx_enabled);

    let pml4_phys = match unsafe {
        paging::build_kernel_page_tables(
            &loaded_kernel,
            stack_phys,
            max_phys_addr,
            fb_phys,
            fb_info.size_bytes,
            nx_enabled,
            bs,
        )
    } {
        Ok(addr) => addr,
        Err(msg) => {
            boot_log!("[BOOT] FATAL building page tables: {}", msg);
            halt_loop();
        }
    };
    boot_log!("[BOOT] Built PML4 at phys=0x{:x}", pml4_phys);

    // 8. Capture final UEFI memory map and exit UEFI Boot Services (no allocations after this).
    boot_log!("[BOOT] Exiting UEFI Boot Services and jumping to kernel...");
    let region_count = unsafe {
        exit_boot_services_and_normalize_mmap(
            image_handle,
            bs,
            mmap_buf_phys as *mut u8,
            mmap_buf_pages * 4096,
            regions_phys as *mut MemoryRegion,
            MAX_MEMORY_REGIONS,
        )
    };

    // Convert physical pointers to HHDM virtual addresses for the kernel.
    if fb_phys != 0 {
        fb_info.base_address = HHDM_OFFSET + fb_phys;
    }

    let boot_info_ptr = boot_info_phys as *mut BootInfo;
    unsafe {
        *boot_info_ptr = BootInfo {
            magic: BOOT_INFO_MAGIC,
            version: BOOT_INFO_VERSION,
            framebuffer: fb_info,
            memory_map_addr: HHDM_OFFSET + regions_phys,
            memory_map_len: region_count,
            rsdp_addr,
            hhdm_offset: HHDM_OFFSET,
            live_disk_addr: if live_disk_phys != 0 && live_disk_len > 0 {
                HHDM_OFFSET + live_disk_phys
            } else {
                0
            },
            live_disk_len,
            boot_flags: bflags,
            other_os_count,
        };
    }

    let boot_info_virt = HHDM_OFFSET + boot_info_phys;

    // 9. Switch CR3, switch to higher-half kernel stack (16-byte aligned pre-call), and jump!
    unsafe {
        core::arch::asm!(
            "cli",
            "mov cr3, {pml4}",
            "mov rsp, {stack_top}",
            "xor rbp, rbp",
            "sub rsp, 8",
            "jmp {entry}",
            pml4 = in(reg) pml4_phys,
            stack_top = in(reg) paging::KERNEL_STACK_TOP,
            entry = in(reg) loaded_kernel.entry_point,
            in("rdi") boot_info_virt,
            options(noreturn)
        );
    }

    #[allow(unreachable_code)]
    EFI_SUCCESS
}

/// Prints a short UTF-16 status string on the UEFI console output device.
unsafe fn print_uefi_banner(con_out: &mut EfiSimpleTextOutputProtocol) {
    let _ = (con_out.clear_screen)(con_out);
    let _ = (con_out.output_string)(con_out, UEFI_BANNER_UTF16.as_ptr());
}

/// Allocates `pages` zeroed 4 KiB pages of `EfiLoaderData` via UEFI Boot Services.
unsafe fn alloc_pages_zeroed(bs: &EfiBootServices, pages: usize) -> u64 {
    let mut phys: u64 = 0;
    let status = (bs.allocate_pages)(ALLOCATE_ANY_PAGES, EFI_LOADER_DATA, pages, &mut phys);
    if is_error(status) {
        boot_log!("[BOOT] FATAL: AllocatePages({}) failed (0x{:x})", pages, status);
        halt_loop();
    }
    core::ptr::write_bytes(phys as *mut u8, 0, pages * 4096);
    phys
}

/// Locates GOP, selects a clean graphics mode, and returns `(phys_base, FramebufferInfo)`.
unsafe fn init_framebuffer(bs: &EfiBootServices) -> (u64, FramebufferInfo) {
    let mut gop_ptr: *mut c_void = core::ptr::null_mut();
    let status = (bs.locate_protocol)(
        &EFI_GRAPHICS_OUTPUT_PROTOCOL_GUID,
        core::ptr::null_mut(),
        &mut gop_ptr,
    );
    if is_error(status) || gop_ptr.is_null() {
        boot_log!("[BOOT] Warning: GOP unavailable, continuing headless");
        return (0, FramebufferInfo::empty());
    }

    let gop = &mut *(gop_ptr as *mut EfiGraphicsOutputProtocol);
    let mode = &*gop.mode;

    // Prefer 1280x720, then 1280x800, then 1024x768, with direct RGB/BGR pixel formats.
    let mut preferred_mode: Option<u32> = None;
    let mut fallback_1280: Option<u32> = None;
    let mut fallback_1024: Option<u32> = None;

    for m in 0..mode.max_mode {
        let mut info_size: usize = 0;
        let mut info_ptr: *const uefi::EfiGraphicsOutputModeInformation = core::ptr::null();
        let q_status = (gop.query_mode)(gop, m, &mut info_size, &mut info_ptr);
        if is_error(q_status) || info_ptr.is_null() {
            continue;
        }
        let info = &*info_ptr;
        if info.pixel_format > 1 {
            continue;
        }
        if info.horizontal_resolution == 1280 && info.vertical_resolution == 720 {
            preferred_mode = Some(m);
            break;
        }
        if info.horizontal_resolution == 1280 && info.vertical_resolution == 800 {
            fallback_1280 = Some(m);
        }
        if info.horizontal_resolution == 1024 && info.vertical_resolution == 768 {
            fallback_1024 = Some(m);
        }
    }

    let chosen = preferred_mode.or(fallback_1280).or(fallback_1024);
    if let Some(target_mode) = chosen {
        if target_mode != mode.mode {
            let _ = (gop.set_mode)(gop, target_mode);
        }
    }

    let active_mode = &*gop.mode;
    let active_info = &*active_mode.info;
    let pixel_format = match active_info.pixel_format {
        0 => PixelFormat::Rgb,
        1 => PixelFormat::Bgr,
        _ => PixelFormat::Unknown,
    };

    let fb_info = FramebufferInfo {
        base_address: active_mode.frame_buffer_base,
        size_bytes: active_mode.frame_buffer_size,
        width: active_info.horizontal_resolution,
        height: active_info.vertical_resolution,
        pixels_per_scanline: active_info.pixels_per_scan_line,
        pixel_format,
    };
    (active_mode.frame_buffer_base, fb_info)
}

struct BootVolumeProbe {
    kernel_bytes: &'static [u8],
    device_handle: EfiHandle,
    has_live_flag: bool,
    has_installed_flag: bool,
    cfg: boot_menu::BootConfig,
}

/// Opens and reads `\Boot\kernel.elf` from the boot ESP into UEFI-allocated memory,
/// and probes `\Boot\live.flag`, `\Boot\installed.flag`, and `\Boot\boot.cfg`.
unsafe fn load_kernel_and_probe_boot_vol(
    image_handle: EfiHandle,
    bs: &EfiBootServices,
) -> Result<BootVolumeProbe, &'static str> {
    let mut loaded_image_ptr: *mut c_void = core::ptr::null_mut();
    let status = (bs.handle_protocol)(
        image_handle,
        &EFI_LOADED_IMAGE_PROTOCOL_GUID,
        &mut loaded_image_ptr,
    );
    if is_error(status) || loaded_image_ptr.is_null() {
        return Err("HandleProtocol(LoadedImage) failed");
    }
    let loaded_image = &*(loaded_image_ptr as *const EfiLoadedImageProtocol);

    let mut fs_ptr: *mut c_void = core::ptr::null_mut();
    let status = (bs.handle_protocol)(
        loaded_image.device_handle,
        &EFI_SIMPLE_FILE_SYSTEM_PROTOCOL_GUID,
        &mut fs_ptr,
    );
    if is_error(status) || fs_ptr.is_null() {
        return Err("HandleProtocol(SimpleFileSystem) failed");
    }
    let fs = &mut *(fs_ptr as *mut EfiSimpleFileSystemProtocol);

    let mut root_dir: *mut EfiFileProtocol = core::ptr::null_mut();
    let status = (fs.open_volume)(fs, &mut root_dir);
    if is_error(status) || root_dir.is_null() {
        return Err("OpenVolume failed");
    }

    let mut kernel_file: *mut EfiFileProtocol = core::ptr::null_mut();
    let status = ((*root_dir).open)(
        root_dir,
        &mut kernel_file,
        KERNEL_PATH_UTF16.as_ptr(),
        EFI_FILE_MODE_READ,
        0,
    );
    if is_error(status) || kernel_file.is_null() {
        let _ = ((*root_dir).close)(root_dir);
        return Err("Failed to open \\Boot\\kernel.elf");
    }

    // Query file size via EFI_FILE_INFO.
    let mut info_buf = [0u8; 256];
    let mut info_size = info_buf.len();
    let status = ((*kernel_file).get_info)(
        kernel_file,
        &EFI_FILE_INFO_GUID,
        &mut info_size,
        info_buf.as_mut_ptr() as *mut c_void,
    );
    if is_error(status) {
        let _ = ((*kernel_file).close)(kernel_file);
        let _ = ((*root_dir).close)(root_dir);
        return Err("GetInfo on kernel.elf failed");
    }
    let file_info = &*(info_buf.as_ptr() as *const EfiFileInfoHeader);
    let file_size = file_info.file_size as usize;
    if file_size == 0 {
        let _ = ((*kernel_file).close)(kernel_file);
        let _ = ((*root_dir).close)(root_dir);
        return Err("kernel.elf is empty");
    }

    // Allocate pages to hold the entire ELF file in memory.
    let pages = (file_size + 4095) / 4096;
    let buf_phys = alloc_pages_zeroed(bs, pages);
    let buf_ptr = buf_phys as *mut u8;

    let mut total_read = 0usize;
    while total_read < file_size {
        let mut chunk = file_size - total_read;
        let status = ((*kernel_file).read)(
            kernel_file,
            &mut chunk,
            buf_ptr.add(total_read) as *mut c_void,
        );
        if is_error(status) || chunk == 0 {
            let _ = ((*kernel_file).close)(kernel_file);
            let _ = ((*root_dir).close)(root_dir);
            return Err("Read failed while reading kernel.elf");
        }
        total_read += chunk;
    }

    let _ = ((*kernel_file).close)(kernel_file);

    // Probe optional Live ISO marker (`\Boot\live.flag`).
    let mut flag_file: *mut EfiFileProtocol = core::ptr::null_mut();
    let flag_status = ((*root_dir).open)(
        root_dir,
        &mut flag_file,
        LIVE_FLAG_PATH_UTF16.as_ptr(),
        EFI_FILE_MODE_READ,
        0,
    );
    let has_live_flag = !is_error(flag_status) && !flag_file.is_null();
    if has_live_flag {
        let _ = ((*flag_file).close)(flag_file);
    }

    // Probe optional Installed OS marker (`\Boot\installed.flag`).
    let mut inst_file: *mut EfiFileProtocol = core::ptr::null_mut();
    let inst_status = ((*root_dir).open)(
        root_dir,
        &mut inst_file,
        INSTALLED_FLAG_PATH_UTF16.as_ptr(),
        EFI_FILE_MODE_READ,
        0,
    );
    let has_installed_flag = !is_error(inst_status) && !inst_file.is_null();
    if has_installed_flag {
        let _ = ((*inst_file).close)(inst_file);
    }

    // Read optional `\Boot\boot.cfg` (up to 1 KiB).
    let mut cfg = boot_menu::BootConfig::defaults();
    let mut cfg_file: *mut EfiFileProtocol = core::ptr::null_mut();
    let cfg_status = ((*root_dir).open)(
        root_dir,
        &mut cfg_file,
        BOOT_CFG_PATH_UTF16.as_ptr(),
        EFI_FILE_MODE_READ,
        0,
    );
    if !is_error(cfg_status) && !cfg_file.is_null() {
        let mut cfg_buf = [0u8; 1024];
        let mut cfg_sz = cfg_buf.len();
        let rst = ((*cfg_file).read)(cfg_file, &mut cfg_sz, cfg_buf.as_mut_ptr() as *mut c_void);
        if !is_error(rst) && cfg_sz > 0 {
            cfg = boot_menu::parse_boot_cfg(&cfg_buf[..cfg_sz]);
        }
        let _ = ((*cfg_file).close)(cfg_file);
    }

    let _ = ((*root_dir).close)(root_dir);

    Ok(BootVolumeProbe {
        kernel_bytes: core::slice::from_raw_parts(buf_ptr, file_size),
        device_handle: loaded_image.device_handle,
        has_live_flag,
        has_installed_flag,
        cfg,
    })
}

/// Allocates `pages` 4 KiB pages of `EfiLoaderData` via UEFI Boot Services without zeroing.
unsafe fn alloc_pages_raw(bs: &EfiBootServices, pages: usize) -> Option<u64> {
    let mut phys: u64 = 0;
    let status = (bs.allocate_pages)(ALLOCATE_ANY_PAGES, EFI_LOADER_DATA, pages, &mut phys);
    if is_error(status) {
        None
    } else {
        Some(phys)
    }
}

/// Reads the boot volume's raw FAT partition into `EFI_LOADER_DATA` physical RAM when
/// booting from a Live ISO (`has_live_flag` or read-only optical media).
unsafe fn try_load_live_disk(
    image_handle: EfiHandle,
    bs: &EfiBootServices,
    has_live_flag: bool,
) -> (u64, usize) {
    let mut loaded_image_ptr: *mut c_void = core::ptr::null_mut();
    let status = (bs.handle_protocol)(
        image_handle,
        &EFI_LOADED_IMAGE_PROTOCOL_GUID,
        &mut loaded_image_ptr,
    );
    if is_error(status) || loaded_image_ptr.is_null() {
        return (0, 0);
    }
    let loaded_image = &*(loaded_image_ptr as *const EfiLoadedImageProtocol);

    let mut blk_ptr: *mut c_void = core::ptr::null_mut();
    let status = (bs.handle_protocol)(
        loaded_image.device_handle,
        &EFI_BLOCK_IO_PROTOCOL_GUID,
        &mut blk_ptr,
    );
    if is_error(status) || blk_ptr.is_null() {
        return (0, 0);
    }

    let blk = &mut *(blk_ptr as *mut EfiBlockIoProtocol);
    if blk.media.is_null() {
        return (0, 0);
    }
    let media = &*blk.media;
    if media.media_present == 0 {
        return (0, 0);
    }

    // Only preload into RAM for Live ISO / read-only optical boot media (skip on regular writable SATA disks).
    if !has_live_flag && media.read_only == 0 {
        return (0, 0);
    }

    let block_size = media.block_size as usize;
    if block_size < 512 || block_size > 4096 || !block_size.is_power_of_two() {
        return (0, 0);
    }

    let total_blocks = media.last_block.saturating_add(1);
    let dev_bytes_u64 = total_blocks.saturating_mul(block_size as u64);
    if dev_bytes_u64 < 512 {
        return (0, 0);
    }

    // Probe block 0 via a 4 KiB-aligned page to read exact FAT BPB total size.
    let Some(probe_phys) = alloc_pages_raw(bs, 1) else {
        return (0, 0);
    };
    let probe_status = (blk.read_blocks)(
        blk,
        media.media_id,
        0,
        block_size,
        probe_phys as *mut c_void,
    );
    let mut target_bytes_u64 = dev_bytes_u64;
    if !is_error(probe_status) {
        let sec0 = core::slice::from_raw_parts(probe_phys as *const u8, 512);
        let jmp_ok = sec0[0] == 0xEB || sec0[0] == 0xE9;
        if jmp_ok && sec0[510] == 0x55 && sec0[511] == 0xAA {
            let tot16 = u16::from_le_bytes([sec0[19], sec0[20]]) as u64;
            let tot32 = u32::from_le_bytes([sec0[32], sec0[33], sec0[34], sec0[35]]) as u64;
            let fat_secs = if tot16 != 0 { tot16 } else { tot32 };
            if fat_secs >= 4096 {
                let fat_bytes = fat_secs.saturating_mul(512);
                if fat_bytes <= dev_bytes_u64 {
                    target_bytes_u64 = fat_bytes;
                }
            }
        }
    }
    let _ = (bs.free_pages)(probe_phys, 1);

    let bs_u64 = block_size as u64;
    let clamped_u64 = target_bytes_u64.min(MAX_LIVE_DISK_BYTES as u64);
    let aligned_u64 = ((clamped_u64 + bs_u64 - 1) / bs_u64) * bs_u64;
    let read_bytes = aligned_u64.min(dev_bytes_u64) as usize;
    if read_bytes < 512 {
        return (0, 0);
    }

    let pages = (read_bytes + 4095) / 4096;
    let Some(buf_phys) = alloc_pages_raw(bs, pages) else {
        boot_log!("[BOOT] Warning: Insufficient RAM to preload {} KiB Live ISO disk", read_bytes / 1024);
        return (0, 0);
    };

    let blocks_to_read = (read_bytes / block_size) as u64;
    let max_chunk_blocks = ((256 * 1024) / block_size).max(1) as u64;
    let mut lba = 0u64;
    let mut dst_off = 0usize;

    while lba < blocks_to_read {
        let chunk_blocks = (blocks_to_read - lba).min(max_chunk_blocks);
        let chunk_bytes = (chunk_blocks as usize) * block_size;
        let status = (blk.read_blocks)(
            blk,
            media.media_id,
            lba,
            chunk_bytes,
            (buf_phys as *mut u8).add(dst_off) as *mut c_void,
        );
        if is_error(status) {
            boot_log!("[BOOT] Warning: BlockIo ReadBlocks failed at LBA {} (0x{:x})", lba, status);
            let _ = (bs.free_pages)(buf_phys, pages);
            return (0, 0);
        }
        lba += chunk_blocks;
        dst_off += chunk_bytes;
    }

    (buf_phys, read_bytes)
}

/// Searches the UEFI Configuration Table for the ACPI 2.0 (or fallback 1.0) RSDP pointer.
unsafe fn find_acpi_rsdp(st: &EfiSystemTable) -> u64 {
    if st.configuration_table.is_null() || st.number_of_table_entries == 0 {
        return 0;
    }

    let entries = core::slice::from_raw_parts(st.configuration_table, st.number_of_table_entries);
    let mut acpi1_addr = 0u64;

    for entry in entries {
        if entry.vendor_guid == ACPI_20_TABLE_GUID {
            return entry.vendor_table as u64;
        }
        if entry.vendor_guid == ACPI_10_TABLE_GUID {
            acpi1_addr = entry.vendor_table as u64;
        }
    }

    acpi1_addr
}

/// Scans the current UEFI memory map to determine the highest physical RAM address.
///
/// Ignores high MMIO/PCI apertures so HHDM sizing stays proportional to actual RAM.
unsafe fn probe_max_physical_address(bs: &EfiBootServices) -> u64 {
    let mut temp_buf = [0u8; 16384];
    let mut mmap_size = temp_buf.len();
    let mut map_key = 0usize;
    let mut desc_size = 0usize;
    let mut desc_ver = 0u32;

    let status = (bs.get_memory_map)(
        &mut mmap_size,
        temp_buf.as_mut_ptr() as *mut EfiMemoryDescriptor,
        &mut map_key,
        &mut desc_size,
        &mut desc_ver,
    );
    if is_error(status) || desc_size == 0 {
        return 4 * 1024 * 1024 * 1024;
    }

    let mut max_addr = 0u64;
    let mut offset = 0usize;
    while offset + core::mem::size_of::<EfiMemoryDescriptor>() <= mmap_size {
        let desc = &*(temp_buf.as_ptr().add(offset) as *const EfiMemoryDescriptor);
        let is_mmio = desc.ty == EfiMemoryType::MemoryMappedIo as u32
            || desc.ty == EfiMemoryType::MemoryMappedIoPortSpace as u32
            || desc.ty == EfiMemoryType::ReservedMemoryType as u32;
        if !is_mmio {
            let end = desc.physical_start.saturating_add(desc.number_of_pages * 4096);
            if end > max_addr {
                max_addr = end;
            }
        }
        offset += desc_size;
    }
    max_addr
}

/// Classifies an `EfiMemoryType` value into our simplified `MemoryRegionKind`.
fn classify_efi_memory(efi_ty: u32) -> MemoryRegionKind {
    if efi_ty == EfiMemoryType::ConventionalMemory as u32
        || efi_ty == EfiMemoryType::BootServicesCode as u32
        || efi_ty == EfiMemoryType::BootServicesData as u32
    {
        MemoryRegionKind::Usable
    } else if efi_ty == EfiMemoryType::LoaderCode as u32
        || efi_ty == EfiMemoryType::LoaderData as u32
    {
        MemoryRegionKind::KernelAndModules
    } else if efi_ty == EfiMemoryType::AcpiReclaimMemory as u32 {
        MemoryRegionKind::AcpiReclaimable
    } else {
        MemoryRegionKind::Reserved
    }
}

/// Retrieves the final UEFI memory map, normalizes it into `out_regions`, and
/// calls `ExitBootServices` in a retry loop with zero intervening allocations.
unsafe fn exit_boot_services_and_normalize_mmap(
    image_handle: EfiHandle,
    bs: &EfiBootServices,
    mmap_buf: *mut u8,
    mmap_capacity: usize,
    out_regions: *mut MemoryRegion,
    max_regions: usize,
) -> usize {
    for _attempt in 0..8 {
        let mut mmap_size = mmap_capacity;
        let mut map_key = 0usize;
        let mut desc_size = 0usize;
        let mut desc_ver = 0u32;

        let status = (bs.get_memory_map)(
            &mut mmap_size,
            mmap_buf as *mut EfiMemoryDescriptor,
            &mut map_key,
            &mut desc_size,
            &mut desc_ver,
        );
        if is_error(status) || desc_size == 0 {
            continue;
        }

        // Normalize and coalesce adjacent descriptors of identical kind before exiting.
        let mut count = 0usize;
        let mut offset = 0usize;
        while offset + core::mem::size_of::<EfiMemoryDescriptor>() <= mmap_size {
            let desc = &*(mmap_buf.add(offset) as *const EfiMemoryDescriptor);
            let kind = classify_efi_memory(desc.ty);
            let start = desc.physical_start;
            let length = desc.number_of_pages * 4096;

            if length > 0 {
                if count > 0 {
                    let prev = &mut *out_regions.add(count - 1);
                    if prev.kind == kind && prev.start + prev.length == start {
                        prev.length += length;
                        offset += desc_size;
                        continue;
                    }
                }
                if count < max_regions {
                    *out_regions.add(count) = MemoryRegion {
                        start,
                        length,
                        kind,
                    };
                    count += 1;
                }
            }
            offset += desc_size;
        }

        let exit_status = (bs.exit_boot_services)(image_handle, map_key);
        if !is_error(exit_status) {
            return count;
        }
    }

    boot_log!("[BOOT] FATAL: ExitBootServices failed after retries");
    halt_loop();
}

/// Halts the CPU cleanly in an infinite low-power loop.
fn halt_loop() -> ! {
    loop {
        unsafe {
            core::arch::asm!("hlt", options(nomem, nostack, preserves_flags));
        }
    }
}

/// Panic handler required for `#![no_std]` UEFI binaries.
#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    boot_log!("[BOOT] PANIC: {}", info);
    halt_loop();
}
