//! # Global Descriptor Table & Task State Segment (`kernel/src/arch/gdt.rs`)
//!
//! Replaces the firmware-provided UEFI GDT with Artan OS's own 64-bit GDT and
//! loads a 64-bit Task State Segment (TSS).
//!
//! ## Segment Layout
//! - `0x00`: Null descriptor
//! - `0x08`: Kernel 64-bit Code Segment (`DPL = 0`)
//! - `0x10`: Kernel 64-bit Data Segment (`DPL = 0`)
//! - `0x18`: User 64-bit Data Segment (`DPL = 3`, ordered for future `sysret`)
//! - `0x20`: User 64-bit Code Segment (`DPL = 3`, ordered for future `sysret`)
//! - `0x28`: 64-bit Available TSS (`16` bytes occupying slots 5 and 6)

use core::mem::size_of;

/// Selector offset for the Ring 0 64-bit kernel code segment.
pub const KERNEL_CODE_SELECTOR: u16 = 0x08;

/// Selector offset for the Ring 0 64-bit kernel data segment.
pub const KERNEL_DATA_SELECTOR: u16 = 0x10;

/// Selector offset for the Ring 3 user data segment (`0x18 | RPL 3`).
pub const USER_DATA_SELECTOR: u16 = 0x18 | 3;

/// Selector offset for the Ring 3 64-bit user code segment (`0x20 | RPL 3`).
pub const USER_CODE_SELECTOR: u16 = 0x20 | 3;

/// Selector offset for the 64-bit Task State Segment.
pub const TSS_SELECTOR: u16 = 0x28;

/// IST index (`1..=7`) reserved in the TSS for the Double Fault (`#DF`) stack.
pub const DOUBLE_FAULT_IST_INDEX: u8 = 1;

/// Maximum supported logical CPU cores (BSP + up to 15 APs).
pub const MAX_CPUS: usize = 16;

/// Size in bytes of the dedicated Double Fault IST stack for BSP (16 KiB).
const DOUBLE_FAULT_STACK_SIZE: usize = 16 * 1024;

/// Size in bytes of each AP's dedicated Double Fault IST stack (8 KiB).
const AP_DF_STACK_SIZE: usize = 8 * 1024;

/// 16-byte-aligned static stack buffer used exclusively for BSP `#DF` exceptions.
#[repr(C, align(16))]
struct AlignedStack([u8; DOUBLE_FAULT_STACK_SIZE]);

#[repr(C, align(16))]
#[derive(Clone, Copy)]
struct ApAlignedStack([u8; AP_DF_STACK_SIZE]);

/// Dedicated Double Fault stack in `.bss` so kernel stack overflows do not triple-fault.
static mut DOUBLE_FAULT_STACK: AlignedStack = AlignedStack([0; DOUBLE_FAULT_STACK_SIZE]);

/// Dedicated per-AP Double Fault stacks in `.bss`.
static mut AP_DF_STACKS: [ApAlignedStack; MAX_CPUS] = [ApAlignedStack([0; AP_DF_STACK_SIZE]); MAX_CPUS];

/// Architectural 64-bit Task State Segment (`104` bytes).
#[repr(C, packed)]
pub struct TaskStateSegment {
    reserved_1: u32,
    /// Stack pointers (`RSP0..RSP2`) loaded on privilege transitions from Ring 3 -> Ring 0.
    pub privilege_stack_table: [u64; 3],
    reserved_2: u64,
    /// Interrupt Stack Table (`IST1..IST7`) pointers for critical fault isolation.
    pub interrupt_stack_table: [u64; 7],
    reserved_3: u64,
    reserved_4: u16,
    /// Offset from TSS base to I/O permission bitmap (`sizeof(TSS)` disables port bitmap).
    pub iomap_base: u16,
}

impl TaskStateSegment {
    /// Creates an empty 64-bit TSS with no active I/O permission bitmap.
    pub const fn new() -> Self {
        Self {
            reserved_1: 0,
            privilege_stack_table: [0; 3],
            reserved_2: 0,
            interrupt_stack_table: [0; 7],
            reserved_3: 0,
            reserved_4: 0,
            iomap_base: size_of::<Self>() as u16,
        }
    }
}

/// Aligned wrapper holding the 7 raw 64-bit GDT slots (5 standard + 2 for 16-byte TSS).
#[repr(C, align(16))]
struct GdtTable {
    entries: [u64; 7],
}

/// Packed `GDTR` / `IDTR` pseudo-descriptor passed to `lgdt` and `lidt`.
#[repr(C, packed)]
pub struct DescriptorTablePointer {
    /// Byte size of the descriptor table minus 1.
    pub limit: u16,
    /// Virtual base address of the descriptor table.
    pub base: u64,
}

/// Global 64-bit Task State Segment instance for the bootstrap processor (BSP).
static mut TSS: TaskStateSegment = TaskStateSegment::new();

/// Global Descriptor Table instance for the bootstrap processor (BSP).
static mut GDT: GdtTable = GdtTable { entries: [0; 7] };

/// Per-AP 64-bit Task State Segments (indexed by `cpu_index` `1..MAX_CPUS`).
static mut AP_TSS: [TaskStateSegment; MAX_CPUS] = [const { TaskStateSegment::new() }; MAX_CPUS];

/// Per-AP Global Descriptor Tables (indexed by `cpu_index` `1..MAX_CPUS`).
static mut AP_GDT: [GdtTable; MAX_CPUS] = [const { GdtTable { entries: [0; 7] } }; MAX_CPUS];

/// Initializes the BSP TSS and GDT, reloads `CS`/`DS`/`ES`/`SS`, and loads `TR`.
pub fn init() {
    unsafe {
        // Point IST1 to the top of our dedicated 16 KiB Double Fault stack.
        let df_stack_base = (&raw const DOUBLE_FAULT_STACK.0) as *const u8 as u64;
        let df_stack_top = df_stack_base + (DOUBLE_FAULT_STACK_SIZE as u64);
        TSS.interrupt_stack_table[(DOUBLE_FAULT_IST_INDEX - 1) as usize] = df_stack_top;

        // Encode the 16-byte 64-bit Available TSS system segment descriptor.
        let tss_base = (&raw const TSS) as u64;
        let tss_limit = (size_of::<TaskStateSegment>() - 1) as u64;

        let tss_low: u64 = (tss_limit & 0xFFFF)
            | ((tss_base & 0xFFFF) << 16)
            | (((tss_base >> 16) & 0xFF) << 32)
            | (0x89u64 << 40) // Present=1, DPL=0, Type=0x9 (64-bit Available TSS)
            | (((tss_limit >> 16) & 0x0F) << 48)
            | (((tss_base >> 24) & 0xFF) << 56);
        let tss_high: u64 = (tss_base >> 32) & 0xFFFF_FFFF;

        GDT.entries = [
            0x0000_0000_0000_0000, // 0x00: Null
            0x00AF_9A00_0000_FFFF, // 0x08: Kernel Code (64-bit, DPL 0)
            0x00CF_9200_0000_FFFF, // 0x10: Kernel Data (DPL 0)
            0x00CF_F200_0000_FFFF, // 0x18: User Data   (DPL 3)
            0x00AF_FA00_0000_FFFF, // 0x20: User Code   (64-bit, DPL 3)
            tss_low,               // 0x28: TSS low 64 bits
            tss_high,              // 0x30: TSS high 64 bits
        ];

        let gdtr = DescriptorTablePointer {
            limit: (size_of::<GdtTable>() - 1) as u16,
            base: (&raw const GDT.entries) as u64,
        };

        // Load GDTR, reload data segments, perform 64-bit far return (`0x48 0xCB` = retfq)
        // to switch CS to KERNEL_CODE_SELECTOR, and load Task Register with TSS_SELECTOR.
        core::arch::asm!(
            "lgdt [{gdtr}]",
            "mov ax, {data_sel}",
            "mov ds, ax",
            "mov es, ax",
            "mov ss, ax",
            "xor eax, eax",
            "mov fs, ax",
            "mov gs, ax",
            "push {code_sel}",
            "lea rax, [rip + 2f]",
            "push rax",
            ".byte 0x48, 0xcb",
            "2:",
            "mov ax, {tss_sel}",
            "ltr ax",
            gdtr = in(reg) &gdtr,
            data_sel = const KERNEL_DATA_SELECTOR,
            code_sel = const KERNEL_CODE_SELECTOR as u64,
            tss_sel = const TSS_SELECTOR,
            out("rax") _,
            options(preserves_flags)
        );
    }
}

/// Updates `TSS.RSP0` for logical CPU `cpu_index` (`0` = BSP, `1..MAX_CPUS` = APs).
#[inline]
pub fn set_tss_rsp0_for_cpu(cpu_index: usize, rsp0: u64) {
    unsafe {
        if cpu_index == 0 {
            TSS.privilege_stack_table[0] = rsp0;
        } else if cpu_index < MAX_CPUS {
            AP_TSS[cpu_index].privilege_stack_table[0] = rsp0;
        }
    }
}

/// Updates `TSS.RSP0` on the currently executing CPU core.
#[inline]
#[allow(dead_code)]
pub fn set_tss_rsp0(rsp0: u64) {
    set_tss_rsp0_for_cpu(crate::drivers::apic::current_cpu_index(), rsp0);
}

/// Initializes a dedicated per-CPU GDT, 64-bit TSS, and `#DF` IST1 stack on Application Processor `cpu_index`.
pub fn init_ap(cpu_index: usize) {
    if cpu_index == 0 || cpu_index >= MAX_CPUS {
        return;
    }
    unsafe {
        let df_base = (&raw const AP_DF_STACKS[cpu_index].0) as *const u8 as u64;
        let df_top = df_base + (AP_DF_STACK_SIZE as u64);
        AP_TSS[cpu_index].interrupt_stack_table[(DOUBLE_FAULT_IST_INDEX - 1) as usize] = df_top;

        let tss_base = (&raw const AP_TSS[cpu_index]) as u64;
        let tss_limit = (size_of::<TaskStateSegment>() - 1) as u64;
        let tss_low: u64 = (tss_limit & 0xFFFF)
            | ((tss_base & 0xFFFF) << 16)
            | (((tss_base >> 16) & 0xFF) << 32)
            | (0x89u64 << 40)
            | (((tss_limit >> 16) & 0x0F) << 48)
            | (((tss_base >> 24) & 0xFF) << 56);
        let tss_high: u64 = (tss_base >> 32) & 0xFFFF_FFFF;

        AP_GDT[cpu_index].entries = [
            0x0000_0000_0000_0000,
            0x00AF_9A00_0000_FFFF,
            0x00CF_9200_0000_FFFF,
            0x00CF_F200_0000_FFFF,
            0x00AF_FA00_0000_FFFF,
            tss_low,
            tss_high,
        ];

        let gdtr = DescriptorTablePointer {
            limit: (size_of::<GdtTable>() - 1) as u16,
            base: (&raw const AP_GDT[cpu_index].entries) as u64,
        };

        core::arch::asm!(
            "lgdt [{gdtr}]",
            "mov ax, {data_sel}",
            "mov ds, ax",
            "mov es, ax",
            "mov ss, ax",
            "xor eax, eax",
            "mov fs, ax",
            "mov gs, ax",
            "push {code_sel}",
            "lea rax, [rip + 2f]",
            "push rax",
            ".byte 0x48, 0xcb",
            "2:",
            "mov ax, {tss_sel}",
            "ltr ax",
            gdtr = in(reg) &gdtr,
            data_sel = const KERNEL_DATA_SELECTOR,
            code_sel = const KERNEL_CODE_SELECTOR as u64,
            tss_sel = const TSS_SELECTOR,
            out("rax") _,
            options(preserves_flags)
        );
    }
}
