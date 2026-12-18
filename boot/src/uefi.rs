//! # Raw UEFI Bindings (`boot/src/uefi.rs`)
//!
//! Minimal, from-scratch UEFI 2.x ABI definitions for `x86_64` written without
//! external crates. Layout and field ordering strictly follow the UEFI
//! Specification so `artan-boot` can interact directly with system firmware.

#![allow(dead_code)]

use core::ffi::c_void;

/// Standard UEFI status return type (`EFI_STATUS`).
pub type EfiStatus = usize;

/// Opaque handle assigned by UEFI firmware (`EFI_HANDLE`).
pub type EfiHandle = *mut c_void;

/// Status code indicating a successful UEFI call (`EFI_SUCCESS`).
pub const EFI_SUCCESS: EfiStatus = 0;

/// High bit set on `EfiStatus` when a UEFI call fails (`EFI_ERROR_BIT`).
pub const EFI_ERROR_BIT: usize = 1usize << 63;

/// Status code returned when a caller-supplied buffer is too small (`EFI_BUFFER_TOO_SMALL`).
pub const EFI_BUFFER_TOO_SMALL: EfiStatus = EFI_ERROR_BIT | 5;

/// Open mode flag for reading an existing file (`EFI_FILE_MODE_READ`).
pub const EFI_FILE_MODE_READ: u64 = 0x0000_0000_0000_0001;

/// Allocation strategy requesting any available physical pages (`AllocateAnyPages`).
pub const ALLOCATE_ANY_PAGES: u32 = 0;

/// Memory type used for bootloader-allocated data preserved for the kernel (`EfiLoaderData`).
pub const EFI_LOADER_DATA: u32 = 2;

/// Returns `true` if the UEFI status code represents an error.
#[inline]
pub const fn is_error(status: EfiStatus) -> bool {
    (status & EFI_ERROR_BIT) != 0
}

/// 128-bit Globally Unique Identifier (`EFI_GUID`) used to locate UEFI protocols and tables.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EfiGuid {
    pub data1: u32,
    pub data2: u16,
    pub data3: u16,
    pub data4: [u8; 8],
}

/// GUID for `EFI_GRAPHICS_OUTPUT_PROTOCOL`.
pub const EFI_GRAPHICS_OUTPUT_PROTOCOL_GUID: EfiGuid = EfiGuid {
    data1: 0x9042_a9de,
    data2: 0x23dc,
    data3: 0x4a38,
    data4: [0x96, 0xfb, 0x7a, 0xde, 0xd0, 0x80, 0x51, 0x6a],
};

/// GUID for `EFI_LOADED_IMAGE_PROTOCOL`.
pub const EFI_LOADED_IMAGE_PROTOCOL_GUID: EfiGuid = EfiGuid {
    data1: 0x5b1b_31a1,
    data2: 0x9562,
    data3: 0x11d2,
    data4: [0x8e, 0x3f, 0x00, 0xa0, 0xc9, 0x69, 0x72, 0x3b],
};

/// GUID for `EFI_SIMPLE_FILE_SYSTEM_PROTOCOL`.
pub const EFI_SIMPLE_FILE_SYSTEM_PROTOCOL_GUID: EfiGuid = EfiGuid {
    data1: 0x964e_5b22,
    data2: 0x6459,
    data3: 0x11d2,
    data4: [0x8e, 0x39, 0x00, 0xa0, 0xc9, 0x69, 0x72, 0x3b],
};

/// GUID for `EFI_BLOCK_IO_PROTOCOL` (raw block read access to El Torito / ESP boot volumes).
pub const EFI_BLOCK_IO_PROTOCOL_GUID: EfiGuid = EfiGuid {
    data1: 0x964e_5b21,
    data2: 0x6459,
    data3: 0x11d2,
    data4: [0x8e, 0x39, 0x00, 0xa0, 0xc9, 0x69, 0x72, 0x3b],
};

/// GUID for `EFI_FILE_INFO` queried via `EfiFileProtocol::get_info`.
pub const EFI_FILE_INFO_GUID: EfiGuid = EfiGuid {
    data1: 0x0957_6e92,
    data2: 0x6d3f,
    data3: 0x11d2,
    data4: [0x8e, 0x39, 0x00, 0xa0, 0xc9, 0x69, 0x72, 0x3b],
};

/// GUID identifying the ACPI 2.0+ RSDP entry in `EFI_CONFIGURATION_TABLE`.
pub const ACPI_20_TABLE_GUID: EfiGuid = EfiGuid {
    data1: 0x8868_e871,
    data2: 0xe4f1,
    data3: 0x11d3,
    data4: [0xbc, 0x22, 0x00, 0x80, 0xc7, 0x3c, 0x88, 0x81],
};

/// GUID identifying the legacy ACPI 1.0 RSDP entry in `EFI_CONFIGURATION_TABLE`.
pub const ACPI_10_TABLE_GUID: EfiGuid = EfiGuid {
    data1: 0xeb9d_2d30,
    data2: 0x2d88,
    data3: 0x11d3,
    data4: [0x9a, 0x16, 0x00, 0x90, 0x27, 0x3f, 0xc1, 0x4d],
};

/// Standard header prepended to major UEFI tables (`EFI_TABLE_HEADER`).
#[repr(C)]
pub struct EfiTableHeader {
    pub signature: u64,
    pub revision: u32,
    pub header_size: u32,
    pub crc32: u32,
    pub reserved: u32,
}

/// Entry inside the UEFI Configuration Table array (`EFI_CONFIGURATION_TABLE`).
#[repr(C)]
pub struct EfiConfigurationTable {
    pub vendor_guid: EfiGuid,
    pub vendor_table: *const c_void,
}

/// Top-level UEFI System Table (`EFI_SYSTEM_TABLE`) passed into `efi_main`.
#[repr(C)]
pub struct EfiSystemTable {
    pub hdr: EfiTableHeader,
    pub firmware_vendor: *const u16,
    pub firmware_revision: u32,
    pub console_in_handle: EfiHandle,
    pub con_in: *mut c_void,
    pub console_out_handle: EfiHandle,
    pub con_out: *mut EfiSimpleTextOutputProtocol,
    pub standard_error_handle: EfiHandle,
    pub std_err: *mut EfiSimpleTextOutputProtocol,
    pub runtime_services: *mut c_void,
    pub boot_services: *mut EfiBootServices,
    pub number_of_table_entries: usize,
    pub configuration_table: *const EfiConfigurationTable,
}

/// UEFI Simple Text Output Protocol (`EFI_SIMPLE_TEXT_OUTPUT_PROTOCOL`) for console text.
#[repr(C)]
pub struct EfiSimpleTextOutputProtocol {
    pub reset: extern "efiapi" fn(*mut Self, bool) -> EfiStatus,
    pub output_string: extern "efiapi" fn(*mut Self, *const u16) -> EfiStatus,
    pub test_string: *const c_void,
    pub query_mode: *const c_void,
    pub set_mode: *const c_void,
    pub set_attribute: *const c_void,
    pub clear_screen: extern "efiapi" fn(*mut Self) -> EfiStatus,
    pub set_cursor_position: *const c_void,
    pub enable_cursor: *const c_void,
    pub mode: *const c_void,
}

/// UEFI Memory Type enumeration (`EFI_MEMORY_TYPE`).
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EfiMemoryType {
    ReservedMemoryType = 0,
    LoaderCode = 1,
    LoaderData = 2,
    BootServicesCode = 3,
    BootServicesData = 4,
    RuntimeServicesCode = 5,
    RuntimeServicesData = 6,
    ConventionalMemory = 7,
    UnusableMemory = 8,
    AcpiReclaimMemory = 9,
    AcpiMemoryNvs = 10,
    MemoryMappedIo = 11,
    MemoryMappedIoPortSpace = 12,
    PalCode = 13,
    PersistentMemory = 14,
}

/// Single descriptor entry returned by `EFI_BOOT_SERVICES.GetMemoryMap`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct EfiMemoryDescriptor {
    pub ty: u32,
    pub physical_start: u64,
    pub virtual_start: u64,
    pub number_of_pages: u64,
    pub attribute: u64,
}

/// UEFI Boot Services Table (`EFI_BOOT_SERVICES`).
///
/// Function pointer slots omitted from direct use are kept as opaque pointers
/// so every offset matches the UEFI Specification exactly.
#[repr(C)]
pub struct EfiBootServices {
    pub hdr: EfiTableHeader,
    // Task Priority Services
    pub raise_tpl: *const c_void,
    pub restore_tpl: *const c_void,
    // Memory Services
    pub allocate_pages:
        extern "efiapi" fn(allocate_type: u32, memory_type: u32, pages: usize, memory: *mut u64) -> EfiStatus,
    pub free_pages: extern "efiapi" fn(memory: u64, pages: usize) -> EfiStatus,
    pub get_memory_map: extern "efiapi" fn(
        memory_map_size: *mut usize,
        memory_map: *mut EfiMemoryDescriptor,
        map_key: *mut usize,
        descriptor_size: *mut usize,
        descriptor_version: *mut u32,
    ) -> EfiStatus,
    pub allocate_pool:
        extern "efiapi" fn(pool_type: u32, size: usize, buffer: *mut *mut c_void) -> EfiStatus,
    pub free_pool: extern "efiapi" fn(buffer: *mut c_void) -> EfiStatus,
    // Event & Timer Services
    pub create_event: *const c_void,
    pub set_timer: *const c_void,
    pub wait_for_event: *const c_void,
    pub signal_event: *const c_void,
    pub close_event: *const c_void,
    pub check_event: *const c_void,
    // Protocol Handler Services
    pub install_protocol_interface: *const c_void,
    pub reinstall_protocol_interface: *const c_void,
    pub uninstall_protocol_interface: *const c_void,
    pub handle_protocol: extern "efiapi" fn(
        handle: EfiHandle,
        protocol: *const EfiGuid,
        interface: *mut *mut c_void,
    ) -> EfiStatus,
    pub reserved: *const c_void,
    pub register_protocol_notify: *const c_void,
    pub locate_handle: *const c_void,
    pub locate_device_path: *const c_void,
    pub install_configuration_table: *const c_void,
    // Image Services
    pub load_image: *const c_void,
    pub start_image: *const c_void,
    pub exit: *const c_void,
    pub unload_image: *const c_void,
    pub exit_boot_services: extern "efiapi" fn(image_handle: EfiHandle, map_key: usize) -> EfiStatus,
    // Miscellaneous Services
    pub get_next_monotonic_count: *const c_void,
    pub stall: *const c_void,
    pub set_watchdog_timer: extern "efiapi" fn(
        timeout: usize,
        watchdog_code: u64,
        data_size: usize,
        watchdog_data: *const u16,
    ) -> EfiStatus,
    // DriverSupport Services
    pub connect_controller: *const c_void,
    pub disconnect_controller: *const c_void,
    // Open and Close Protocol Services
    pub open_protocol: *const c_void,
    pub close_protocol: *const c_void,
    pub open_protocol_information: *const c_void,
    // Library Services
    pub protocols_per_handle: *const c_void,
    pub locate_handle_buffer: *const c_void,
    pub locate_protocol: extern "efiapi" fn(
        protocol: *const EfiGuid,
        registration: *mut c_void,
        interface: *mut *mut c_void,
    ) -> EfiStatus,
    pub install_multiple_protocol_interfaces: *const c_void,
    pub uninstall_multiple_protocol_interfaces: *const c_void,
    // 32-bit CRC Services
    pub calculate_crc32: *const c_void,
    // Miscellaneous Services (cont.)
    pub copy_mem: *const c_void,
    pub set_mem: *const c_void,
    pub create_event_ex: *const c_void,
}

/// UEFI Graphics Output Protocol (`EFI_GRAPHICS_OUTPUT_PROTOCOL`).
#[repr(C)]
pub struct EfiGraphicsOutputProtocol {
    pub query_mode: extern "efiapi" fn(
        this: *mut Self,
        mode_number: u32,
        size_of_info: *mut usize,
        info: *mut *const EfiGraphicsOutputModeInformation,
    ) -> EfiStatus,
    pub set_mode: extern "efiapi" fn(this: *mut Self, mode_number: u32) -> EfiStatus,
    pub blt: *const c_void,
    pub mode: *const EfiGraphicsOutputProtocolMode,
}

/// Active mode metadata exposed by `EfiGraphicsOutputProtocol`.
#[repr(C)]
pub struct EfiGraphicsOutputProtocolMode {
    pub max_mode: u32,
    pub mode: u32,
    pub info: *const EfiGraphicsOutputModeInformation,
    pub size_of_info: usize,
    pub frame_buffer_base: u64,
    pub frame_buffer_size: usize,
}

/// Pixel geometry and channel ordering for a single GOP video mode.
#[repr(C)]
pub struct EfiGraphicsOutputModeInformation {
    pub version: u32,
    pub horizontal_resolution: u32,
    pub vertical_resolution: u32,
    pub pixel_format: u32,
    pub pixel_information: [u32; 4],
    pub pixels_per_scan_line: u32,
}

/// UEFI Loaded Image Protocol (`EFI_LOADED_IMAGE_PROTOCOL`) describing this bootloader image.
#[repr(C)]
pub struct EfiLoadedImageProtocol {
    pub revision: u32,
    pub parent_handle: EfiHandle,
    pub system_table: *mut EfiSystemTable,
    pub device_handle: EfiHandle,
    pub file_path: *mut c_void,
    pub reserved: *mut c_void,
    pub load_options_size: u32,
    pub load_options: *mut c_void,
    pub image_base: *mut c_void,
    pub image_size: u64,
    pub image_code_type: u32,
    pub image_data_type: u32,
    pub unload: *const c_void,
}

/// UEFI Simple File System Protocol (`EFI_SIMPLE_FILE_SYSTEM_PROTOCOL`).
#[repr(C)]
pub struct EfiSimpleFileSystemProtocol {
    pub revision: u64,
    pub open_volume:
        extern "efiapi" fn(this: *mut Self, root: *mut *mut EfiFileProtocol) -> EfiStatus,
}

/// UEFI File Protocol (`EFI_FILE_PROTOCOL`) for opening, inspecting, and reading files on the ESP.
#[repr(C)]
pub struct EfiFileProtocol {
    pub revision: u64,
    pub open: extern "efiapi" fn(
        this: *mut Self,
        new_handle: *mut *mut EfiFileProtocol,
        file_name: *const u16,
        open_mode: u64,
        attributes: u64,
    ) -> EfiStatus,
    pub close: extern "efiapi" fn(this: *mut Self) -> EfiStatus,
    pub delete: *const c_void,
    pub read: extern "efiapi" fn(
        this: *mut Self,
        buffer_size: *mut usize,
        buffer: *mut c_void,
    ) -> EfiStatus,
    pub write: *const c_void,
    pub get_position: *const c_void,
    pub set_position: extern "efiapi" fn(this: *mut Self, position: u64) -> EfiStatus,
    pub get_info: extern "efiapi" fn(
        this: *mut Self,
        information_type: *const EfiGuid,
        buffer_size: *mut usize,
        buffer: *mut c_void,
    ) -> EfiStatus,
}

/// File metadata header returned by `EfiFileProtocol::get_info` for `EFI_FILE_INFO_GUID`.
#[repr(C)]
pub struct EfiFileInfoHeader {
    pub size: u64,
    pub file_size: u64,
    pub physical_size: u64,
    pub create_time: [u8; 16],
    pub last_access_time: [u8; 16],
    pub modification_time: [u8; 16],
    pub attribute: u64,
}

/// Media geometry descriptor referenced by [`EfiBlockIoProtocol`].
#[repr(C)]
pub struct EfiBlockIoMedia {
    pub media_id: u32,
    pub removable_media: u8,
    pub media_present: u8,
    pub logical_partition: u8,
    pub read_only: u8,
    pub write_caching: u8,
    pub _pad0: [u8; 3],
    pub block_size: u32,
    pub io_align: u32,
    pub _pad1: u32,
    pub last_block: u64,
}

/// UEFI Block I/O Protocol (`EFI_BLOCK_IO_PROTOCOL`) for reading sectors from the boot volume.
#[repr(C)]
pub struct EfiBlockIoProtocol {
    pub revision: u64,
    pub media: *const EfiBlockIoMedia,
    pub reset: extern "efiapi" fn(this: *mut Self, extended_verification: bool) -> EfiStatus,
    pub read_blocks: extern "efiapi" fn(
        this: *mut Self,
        media_id: u32,
        lba: u64,
        buffer_size: usize,
        buffer: *mut c_void,
    ) -> EfiStatus,
    pub write_blocks: *const c_void,
    pub flush_blocks: *const c_void,
}
