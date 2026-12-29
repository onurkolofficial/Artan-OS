//! # Local APIC, I/O APIC, HPET & True Multi-Core SMP (`kernel/src/drivers/apic.rs`)
//!
//! Full Phase 16A bare-metal interrupt & multi-core processor subsystem:
//! - **HPET (High Precision Event Timer):** Maps ACPI `"HPET"` MMIO, enables the
//!   64-bit main counter, and exposes monotonic nanosecond timestamps (`hpet_ns()`)
//!   and microsecond delays (`hpet_delay_us()`).
//! - **Local APIC (BSP + APs) & I/O APIC:** Replaces legacy dual 8259A PIC + PIT
//!   IRQ0 with hardware Local APIC + I/O APIC routing (honoring ACPI MADT Interrupt
//!   Source Overrides for ISA `IRQ1` Keyboard and `IRQ12` Mouse) and a calibrated
//!   `100 Hz` Local APIC periodic timer on Vector `32`.
//! - **True SMP AP Bring-Up (`INIT-SIPI-SIPI`):** Wakes every ACPI MADT Application
//!   Processor via a real-mode -> protected-mode -> long-mode trampoline at `0x8000`,
//!   gives each core its own GDT, 64-bit TSS, `#DF` IST1 stack, 16 KiB kernel stack,
//!   and per-CPU Local APIC timer (`Vector 253`), plus IPI (`Vector 254`) parallel
//!   work dispatch verified at boot (`smp_self_test`).

use alloc::vec;
use alloc::vec::Vec;
use core::arch::{asm, global_asm};
use core::ptr;
use core::sync::atomic::{fence, AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use artan_shared::HHDM_OFFSET;

use crate::arch::{
    gdt::{self, MAX_CPUS},
    idt::{
        self, APIC_AP_TIMER_VECTOR, APIC_IPI_HALT_VECTOR, APIC_IPI_WAKE_VECTOR,
        APIC_SPURIOUS_VECTOR,
    },
};
use crate::drivers::{cpu, pic, timer};
use crate::io::{inb, outb};
use crate::memory::vmm::{self, PAGE_PRESENT, PAGE_WRITABLE};
use crate::serial_println;

// Local APIC MMIO Register Offsets
const LAPIC_ID: usize = 0x020;
const LAPIC_VER: usize = 0x030;
const LAPIC_TPR: usize = 0x080;
const LAPIC_EOI: usize = 0x0B0;
const LAPIC_LDR: usize = 0x0D0;
const LAPIC_DFR: usize = 0x0E0;
const LAPIC_SVR: usize = 0x0F0;
const LAPIC_ICR_LO: usize = 0x300;
const LAPIC_ICR_HI: usize = 0x310;
const LAPIC_LVT_TIMER: usize = 0x320;
const LAPIC_TIMER_ICR: usize = 0x380;
const LAPIC_TIMER_CCR: usize = 0x390;
const LAPIC_TIMER_DCR: usize = 0x3E0;

// Physical address of the 16->32->64-bit AP Trampoline (`0x8000` -> SIPI vector `0x08`).
const AP_TRAMPOLINE_PHYS: u64 = 0x8000;
const AP_TRAMPOLINE_VEC: u8 = (AP_TRAMPOLINE_PHYS >> 12) as u8;
const AP_MAILBOX_OFF: usize = 0x0F00; // 0x8F00 inside the 4 KiB page

/// Global state for active APIC / HPET / SMP subsystem.
static APIC_ACTIVE: AtomicBool = AtomicBool::new(false);
static HPET_ACTIVE: AtomicBool = AtomicBool::new(false);
static LAPIC_MMIO_VIRT: AtomicU64 = AtomicU64::new(0);
static IOAPIC_MMIO_VIRT: AtomicU64 = AtomicU64::new(0);
static HPET_MMIO_VIRT: AtomicU64 = AtomicU64::new(0);
static HPET_PERIOD_FS: AtomicU64 = AtomicU64::new(0);
static LAPIC_TICKS_PER_10MS: AtomicU32 = AtomicU32::new(0);
static BSP_APIC_ID: AtomicU32 = AtomicU32::new(0);
static ONLINE_CPUS: AtomicUsize = AtomicUsize::new(1);
static TOTAL_CPUS: AtomicUsize = AtomicUsize::new(1);

static CPU_APIC_IDS: [AtomicU32; MAX_CPUS] = [const { AtomicU32::new(0xFFFF) }; MAX_CPUS];
static CPU_ONLINE: [AtomicBool; MAX_CPUS] = [const { AtomicBool::new(false) }; MAX_CPUS];
static CPU_TIMER_TICKS: [AtomicU64; MAX_CPUS] = [const { AtomicU64::new(0) }; MAX_CPUS];
static CPU_IPI_JOBS: [AtomicU64; MAX_CPUS] = [const { AtomicU64::new(0) }; MAX_CPUS];

/// SMP parallel self-test atomic generation & acknowledgment counters.
static SMP_TEST_GEN: AtomicU64 = AtomicU64::new(0);
static SMP_TEST_DONE: AtomicUsize = AtomicUsize::new(0);
static SMP_TEST_PASSED: AtomicBool = AtomicBool::new(false);
static CPU_LAST_GEN: [AtomicU64; MAX_CPUS] = [const { AtomicU64::new(0) }; MAX_CPUS];

/// Public live SMP & APIC/HPET status snapshot for `cpuinfo`, `smp`, and Hardware Manager.
#[derive(Debug, Clone)]
pub struct SmpSnapshot {
    pub apic_active: bool,
    pub ioapic_active: bool,
    pub hpet_active: bool,
    pub hpet_freq_mhz: u64,
    pub lapic_timer_hz: u64,
    pub lapic_ticks_10ms: u32,
    pub bsp_apic_id: u8,
    pub total_cores: usize,
    pub online_cores: usize,
    pub smp_self_test_ok: bool,
    pub per_cpu: Vec<PerCpuStat>,
}

#[derive(Debug, Clone, Copy)]
pub struct PerCpuStat {
    pub cpu_index: usize,
    pub apic_id: u8,
    pub is_bsp: bool,
    pub online: bool,
    pub timer_ticks: u64,
    pub ipi_jobs: u64,
}

// 16-bit Real Mode -> 32-bit Protected Mode -> 64-bit Long Mode AP Trampoline.
// Copied at runtime to physical page `0x8000` (SIPI vector `0x08`).
global_asm!(
    r#"
    .section .rodata
    .balign 16
    .global ap_trampoline_start
    .global ap_trampoline_end
    ap_trampoline_start:
    .code16
        cli
        cld
        xor ax, ax
        mov ds, ax
        mov es, ax
        mov ss, ax
        // 16-bit `o32 lgdt [disp16]` (`66 0F 01 16 <off16>`)
        .byte 0x66, 0x0F, 0x01, 0x16
        .word 0x8000 + (ap_gdt_ptr - ap_trampoline_start)
        mov eax, cr0
        or eax, 1
        mov cr0, eax
        .byte 0xEA
        .word 0x8000 + (ap_tramp_pm32 - ap_trampoline_start)
        .word 0x0008

    .balign 8
    ap_tramp_pm32:
    .code32
        mov ax, 0x10
        mov ds, ax
        mov es, ax
        mov ss, ax
        mov eax, cr4
        or eax, 0x620
        mov cr4, eax
        mov eax, dword ptr [0x8F00]
        mov cr3, eax
        mov ecx, 0xC0000080
        rdmsr
        or eax, 0x100
        or eax, dword ptr [0x8F20]
        wrmsr
        mov eax, cr0
        and eax, 0xFFFFFFFB
        or eax, 0x80010002
        mov cr0, eax
        .byte 0xEA
        .long 0x8000 + (ap_tramp_lm64 - ap_trampoline_start)
        .word 0x0018

    .balign 8
    ap_tramp_lm64:
    .code64
        mov ax, 0x20
        mov ds, ax
        mov es, ax
        mov ss, ax
        xor eax, eax
        mov fs, ax
        mov gs, ax
        mov rsp, qword ptr [0x8F08]
        mov rdi, qword ptr [0x8F18]
        mov rax, qword ptr [0x8F10]
        call rax
    1:
        cli
        hlt
        jmp 1b

    .balign 8
    ap_gdt:
        .quad 0x0000000000000000
        .quad 0x00CF9A000000FFFF
        .quad 0x00CF92000000FFFF
        .quad 0x00AF9A000000FFFF
        .quad 0x00CF92000000FFFF
    ap_gdt_ptr:
        .word (5 * 8) - 1
        .long 0x8000 + (ap_gdt - ap_trampoline_start)
    ap_trampoline_end:
    .section .text
    .code64
"#
);

extern "C" {
    static ap_trampoline_start: u8;
    static ap_trampoline_end: u8;
}

#[inline]
unsafe fn rd_lapic(off: usize) -> u32 {
    let base = LAPIC_MMIO_VIRT.load(Ordering::Relaxed) as usize;
    if base == 0 {
        return 0;
    }
    ptr::read_volatile((base + off) as *const u32)
}

#[inline]
unsafe fn wr_lapic(off: usize, val: u32) {
    let base = LAPIC_MMIO_VIRT.load(Ordering::Relaxed) as usize;
    if base != 0 {
        ptr::write_volatile((base + off) as *mut u32, val);
    }
}

#[inline]
unsafe fn rd_ioapic(reg: u32) -> u32 {
    let base = IOAPIC_MMIO_VIRT.load(Ordering::Relaxed) as usize;
    if base == 0 {
        return 0;
    }
    ptr::write_volatile(base as *mut u32, reg);
    ptr::read_volatile((base + 0x10) as *const u32)
}

#[inline]
unsafe fn wr_ioapic(reg: u32, val: u32) {
    let base = IOAPIC_MMIO_VIRT.load(Ordering::Relaxed) as usize;
    if base != 0 {
        ptr::write_volatile(base as *mut u32, reg);
        ptr::write_volatile((base + 0x10) as *mut u32, val);
    }
}

#[inline]
unsafe fn rd_hpet64(off: usize) -> u64 {
    let base = HPET_MMIO_VIRT.load(Ordering::Relaxed) as usize;
    if base == 0 {
        return 0;
    }
    ptr::read_volatile((base + off) as *const u64)
}

#[inline]
unsafe fn wr_hpet64(off: usize, val: u64) {
    let base = HPET_MMIO_VIRT.load(Ordering::Relaxed) as usize;
    if base != 0 {
        ptr::write_volatile((base + off) as *mut u64, val);
    }
}

#[inline]
unsafe fn enable_lapic_msr() {
    let lo: u32;
    let hi: u32;
    asm!(
        "rdmsr",
        in("ecx") 0x1Bu32,
        out("eax") lo,
        out("edx") hi,
        options(nomem, nostack, preserves_flags)
    );
    // Bit 11 = APIC Global Enable (`AE`), keep xAPIC MMIO mode (`bit 10 = 0`).
    let new_lo = (lo | (1 << 11)) & !(1 << 10);
    asm!(
        "wrmsr",
        in("ecx") 0x1Bu32,
        in("eax") new_lo,
        in("edx") hi,
        options(nomem, nostack, preserves_flags)
    );
}

/// Initializes the hardware HPET 64-bit monotonic counter if reported by ACPI.
fn init_hpet(hpet_phys: u64) -> bool {
    if hpet_phys == 0 || vmm::ensure_mmio_mapped(hpet_phys, 4096).is_err() {
        return false;
    }
    let virt = HHDM_OFFSET + hpet_phys;
    HPET_MMIO_VIRT.store(virt, Ordering::Release);

    unsafe {
        let gcap = rd_hpet64(0x00);
        let period_fs = (gcap >> 32) & 0xFFFF_FFFF;
        // Valid HPET tick period is <= 100 ns (`100_000_000` fs) and non-zero.
        if period_fs == 0 || period_fs > 100_000_000 {
            return false;
        }
        // Halt counter, reset main counter to 0, then enable `ENABLE_CNF` (bit 0).
        let cfg = rd_hpet64(0x10);
        wr_hpet64(0x10, cfg & !1);
        wr_hpet64(0xF0, 0);
        wr_hpet64(0x10, (cfg & !2) | 1); // ENABLE_CNF = 1, LEG_RT_CNF = 0

        HPET_PERIOD_FS.store(period_fs, Ordering::Release);
        HPET_ACTIVE.store(true, Ordering::Release);
        let freq_mhz = 1_000_000_000u64 / period_fs.max(1);
        serial_println!(
            "[HPET] Active at 0x{:x} | period={} fs (~{} MHz) | 64-bit main counter running",
            hpet_phys,
            period_fs,
            freq_mhz
        );
    }
    true
}

/// Returns monotonic nanoseconds since HPET initialization (`0` if HPET unavailable).
#[inline]
pub fn hpet_ns() -> u64 {
    if !HPET_ACTIVE.load(Ordering::Relaxed) {
        return timer::ticks().saturating_mul(10_000_000);
    }
    let period_fs = HPET_PERIOD_FS.load(Ordering::Relaxed);
    let cnt = unsafe { rd_hpet64(0xF0) };
    ((cnt as u128).saturating_mul(period_fs as u128) / 1_000_000u128) as u64
}

/// Accurate busy-wait delay in microseconds using HPET (or silent PIT Ch2 fallback).
pub fn delay_us(us: u64) {
    if us == 0 {
        return;
    }
    if HPET_ACTIVE.load(Ordering::Relaxed) {
        let target_ns = hpet_ns().saturating_add(us.saturating_mul(1_000));
        while hpet_ns() < target_ns {
            core::hint::spin_loop();
        }
        return;
    }
    // Silent PIT Channel 2 one-shot delay in <= 10 ms slices (`1193` ticks/ms).
    let mut rem_us = us;
    while rem_us > 0 {
        let slice_us = rem_us.min(10_000);
        let ticks = ((slice_us * 1_193_182) / 1_000_000).clamp(1, 65_535) as u16;
        unsafe {
            let p61 = inb(0x61);
            // Enable Gate2 (bit 0 = 1), keep speaker data muted (bit 1 = 0).
            outb(0x61, (p61 & !0x02) | 0x01);
            outb(0x43, 0xB0); // Ch2, lobyte/hibyte, mode 0 (interrupt on terminal count)
            outb(0x42, (ticks & 0xFF) as u8);
            outb(0x42, (ticks >> 8) as u8);
            for _ in 0..5_000_000 {
                if (inb(0x61) & 0x20) != 0 {
                    break;
                }
                core::hint::spin_loop();
            }
            outb(0x61, p61 & !0x03);
        }
        rem_us -= slice_us;
    }
}

/// Returns `true` when Local APIC + I/O APIC are actively delivering interrupts.
#[inline]
pub fn is_active() -> bool {
    APIC_ACTIVE.load(Ordering::Relaxed)
}

/// Sends an End-of-Interrupt (`EOI`) to the current CPU's Local APIC.
#[inline]
pub fn send_eoi() {
    unsafe {
        wr_lapic(LAPIC_EOI, 0);
    }
}

/// Returns the hardware Local APIC ID of the executing CPU core.
#[allow(dead_code)]
#[inline]
pub fn current_lapic_id() -> u8 {
    if !APIC_ACTIVE.load(Ordering::Relaxed) {
        return 0;
    }
    unsafe { ((rd_lapic(LAPIC_ID) >> 24) & 0xFF) as u8 }
}

/// Returns the executing core's logical `cpu_index` (`0..MAX_CPUS`) in O(1) via per-CPU `CpuLocal` (`gs:[16]`).
#[inline]
pub fn current_cpu_index() -> usize {
    crate::arch::syscall::fast_cpu_index()
}

/// Returns the hardware Local APIC ID of logical CPU `cpu_index` if online.
#[inline]
pub fn apic_id_for_cpu(cpu_index: usize) -> Option<u8> {
    if cpu_index < MAX_CPUS && CPU_ONLINE[cpu_index].load(Ordering::Acquire) {
        let aid = CPU_APIC_IDS[cpu_index].load(Ordering::Acquire);
        if aid <= 255 {
            return Some(aid as u8);
        }
    }
    None
}

/// Returns the total count of currently online logical CPU cores (`1..=MAX_CPUS`).
#[inline]
pub fn online_cpu_count() -> usize {
    ONLINE_CPUS.load(Ordering::Acquire).clamp(1, MAX_CPUS)
}

/// Sends an Inter-Processor Interrupt (`vector`, fixed delivery mode) to `dest_apic_id`.
pub fn send_ipi(dest_apic_id: u8, vector: u8) {
    if !APIC_ACTIVE.load(Ordering::Relaxed) {
        return;
    }
    unsafe {
        wait_icr_idle();
        wr_lapic(LAPIC_ICR_HI, (dest_apic_id as u32) << 24);
        wr_lapic(LAPIC_ICR_LO, (vector as u32) | (1 << 14)); // Fixed, Assert
        wait_icr_idle();
    }
}

/// Lock-free, panic-safe broadcast IPI halting all other online CPU cores (`cli; hlt` loop)
/// via LAPIC ICR destination shorthand "All Excluding Self" (`0x000C_4000 | APIC_IPI_HALT_VECTOR`).
pub fn halt_other_cpus() {
    if !APIC_ACTIVE.load(Ordering::Relaxed) {
        return;
    }
    unsafe {
        wait_icr_idle();
        wr_lapic(LAPIC_ICR_HI, 0);
        wr_lapic(LAPIC_ICR_LO, 0x000C_4000 | (APIC_IPI_HALT_VECTOR as u32));
        wait_icr_idle();
    }
}

#[inline]
unsafe fn wait_icr_idle() {
    for _ in 0..200_000 {
        if (rd_lapic(LAPIC_ICR_LO) & (1 << 12)) == 0 {
            break;
        }
        core::hint::spin_loop();
    }
}

/// Routes a legacy ISA IRQ (`0..=15`) through the I/O APIC onto `vector`, honoring ACPI MADT ISOs.
unsafe fn ioapic_route_isa_irq(
    isa_irq: u8,
    vector: u8,
    dest_apic_id: u8,
    gsi_base: u32,
    max_redirs: u32,
    overrides: &[cpu::IsaIrqOverride],
) {
    let mut gsi = isa_irq as u32;
    let mut flags = 0u16;
    for ov in overrides {
        if ov.irq == isa_irq {
            gsi = ov.gsi;
            flags = ov.flags;
            break;
        }
    }
    if gsi < gsi_base {
        return;
    }
    let pin = gsi - gsi_base;
    if pin >= max_redirs {
        return;
    }

    let mut low: u32 = vector as u32; // Fixed delivery, Physical destination, Unmasked
    // Polarity bits [1:0]: 3 = Active Low
    if (flags & 0x03) == 0x03 {
        low |= 1 << 13;
    }
    // Trigger bits [3:2]: 3 = Level Triggered
    if ((flags >> 2) & 0x03) == 0x03 {
        low |= 1 << 15;
    }
    let high: u32 = (dest_apic_id as u32) << 24;

    let reg = 0x10 + pin * 2;
    wr_ioapic(reg + 1, high);
    wr_ioapic(reg, low);
}

/// Calibrates the Local APIC Timer tick rate over a 10 ms reference window (HPET or PIT Ch2).
unsafe fn calibrate_lapic_timer_10ms() -> u32 {
    wr_lapic(LAPIC_TIMER_DCR, 0x03); // Divide by 16
    wr_lapic(LAPIC_LVT_TIMER, 1 << 16); // Masked one-shot
    wr_lapic(LAPIC_TIMER_ICR, 0xFFFF_FFFF);

    delay_us(10_000); // Exact 10.000 ms

    let cur = rd_lapic(LAPIC_TIMER_CCR);
    wr_lapic(LAPIC_TIMER_ICR, 0);
    let elapsed = 0xFFFF_FFFFu32.saturating_sub(cur);
    if elapsed < 1_000 {
        // Safe fallback if virtualized timer returned near-zero under extreme host load.
        100_000
    } else {
        elapsed
    }
}

/// Per-AP Local APIC timer interrupt handler (`Vector 253`).
pub fn on_ap_timer_tick() {
    let idx = current_cpu_index();
    if idx < MAX_CPUS {
        CPU_TIMER_TICKS[idx].fetch_add(1, Ordering::Relaxed);
    }
    send_eoi();
}

/// SMP Inter-Processor Interrupt handler (`Vector 254`) executing queued parallel work tickets.
pub fn on_ipi_wake() {
    let idx = current_cpu_index();
    if idx < MAX_CPUS {
        let gen = SMP_TEST_GEN.load(Ordering::Acquire);
        if gen != 0 && CPU_LAST_GEN[idx].load(Ordering::Relaxed) != gen {
            CPU_LAST_GEN[idx].store(gen, Ordering::Relaxed);
            CPU_IPI_JOBS[idx].fetch_add(1, Ordering::Relaxed);
            SMP_TEST_DONE.fetch_add(1, Ordering::AcqRel);
        }
    }
    send_eoi();
}

/// Entry point invoked in 64-bit Long Mode by every Application Processor after `INIT-SIPI-SIPI`.
#[no_mangle]
extern "sysv64" fn ap_rust_entry(cpu_index_u64: u64) -> ! {
    let cpu_idx = (cpu_index_u64 as usize).min(MAX_CPUS - 1);

    // 1. Load dedicated per-CPU 64-bit GDT, TSS & `#DF` IST1 stack, per-CPU CpuLocal,
    //    CPU security hardening (`SMEP`/`SMAP`/`FSGSBASE`), FPU/SSE (`OSFXSR`), shared 256-entry IDT, and SYSCALL MSRs.
    gdt::init_ap(cpu_idx);
    crate::arch::syscall::init_ap(cpu_idx);
    crate::arch::enable_cpu_security_features(false);
    crate::arch::enable_fpu_sse(false);
    idt::load_on_ap();
    vmm::set_cpu_active_cr3(cpu_idx, vmm::kernel_pml4_phys());

    // 2. Enable this AP's Local APIC (`SVR = 0x1FF`, `TPR = 0`) and start its periodic AP timer (`Vector 253`).
    unsafe {
        enable_lapic_msr();
        wr_lapic(LAPIC_DFR, 0xFFFF_FFFF);
        let my_apic_id = ((rd_lapic(LAPIC_ID) >> 24) & 0xFF) as u32;
        wr_lapic(LAPIC_LDR, my_apic_id << 24);
        wr_lapic(LAPIC_TPR, 0);
        wr_lapic(LAPIC_SVR, 0x100 | (APIC_SPURIOUS_VECTOR as u32));

        let ticks_10ms = LAPIC_TICKS_PER_10MS.load(Ordering::Acquire).max(10_000);
        wr_lapic(LAPIC_TIMER_DCR, 0x03); // Divide by 16
        wr_lapic(LAPIC_LVT_TIMER, (APIC_AP_TIMER_VECTOR as u32) | (1 << 17)); // Periodic
        wr_lapic(LAPIC_TIMER_ICR, ticks_10ms);

        CPU_APIC_IDS[cpu_idx].store(my_apic_id, Ordering::Release);
    }

    CPU_ONLINE[cpu_idx].store(true, Ordering::Release);
    ONLINE_CPUS.fetch_add(1, Ordering::AcqRel);

    // Signal BSP mailbox (`0x8F28`) that this AP is safely executing in higher-half Rust.
    unsafe {
        let ready_ptr = (HHDM_OFFSET + AP_TRAMPOLINE_PHYS + (AP_MAILBOX_OFF as u64) + 0x28) as *mut u32;
        ptr::write_volatile(ready_ptr, 1);
    }
    fence(Ordering::SeqCst);

    // 3. Enter low-power interrupt-driven SMP worker loop (`sti; hlt`).
    loop {
        unsafe {
            asm!("sti", "hlt", options(nomem, nostack, preserves_flags));
        }
    }
}

/// Wakes all ACPI MADT Application Processors via `INIT-SIPI-SIPI` and verifies parallel IPI execution.
fn bring_up_aps(cpu_info: &cpu::CpuInfo, bsp_apic_id: u8) {
    let pml4_phys = vmm::kernel_pml4_phys();
    if pml4_phys == 0 || pml4_phys >= 0x1_0000_0000 {
        serial_println!(
            "[SMP] Skipping AP bring-up: kernel PML4 (0x{:x}) >= 4 GiB.",
            pml4_phys
        );
        return;
    }

    let mut ap_targets: Vec<u8> = Vec::new();
    for &id in &cpu_info.apic_ids {
        if id != bsp_apic_id && ap_targets.len() + 1 < MAX_CPUS {
            ap_targets.push(id);
        }
    }
    if ap_targets.is_empty() {
        SMP_TEST_PASSED.store(true, Ordering::Release);
        return;
    }

    // Temporarily identity-map physical page `0x8000` (executable, writable) for AP trampoline.
    if vmm::map_page(
        AP_TRAMPOLINE_PHYS,
        AP_TRAMPOLINE_PHYS,
        PAGE_PRESENT | PAGE_WRITABLE,
    )
    .is_err()
    {
        serial_println!("[SMP] Failed to identity-map AP trampoline page 0x8000.");
        return;
    }

    let tramp_start = (&raw const ap_trampoline_start) as usize;
    let tramp_end = (&raw const ap_trampoline_end) as usize;
    let tramp_len = tramp_end.saturating_sub(tramp_start);
    if tramp_len == 0 || tramp_len >= AP_MAILBOX_OFF {
        let _ = vmm::unmap_page(AP_TRAMPOLINE_PHYS);
        vmm::clear_low_identity();
        return;
    }

    let dst_base = (HHDM_OFFSET + AP_TRAMPOLINE_PHYS) as *mut u8;
    unsafe {
        ptr::write_bytes(dst_base, 0, 4096);
        ptr::copy_nonoverlapping(tramp_start as *const u8, dst_base, tramp_len);
    }

    let efer_nxe: u32 = if vmm::is_nx_enabled() { 1 << 11 } else { 0 };
    let mut next_cpu_idx = 1usize;

    for apic_id in ap_targets {
        // Allocate dedicated 16 KiB guarded kernel stack (4 KiB unmapped guard page + 4 stack pages).
        let (stack_top, guarded) = match vmm::alloc_guarded_kernel_stack(4) {
            Ok((_guard, top, frames)) => {
                core::mem::forget(frames); // AP idle stack lives for system lifetime
                (top & !0xFu64, true)
            }
            Err(_) => {
                let stack_vec = vec![0u8; 16 * 1024];
                let stack_ptr = stack_vec.as_ptr() as u64;
                core::mem::forget(stack_vec);
                ((stack_ptr + (16 * 1024) as u64) & !0xFu64, false)
            }
        };

        unsafe {
            let mb = (HHDM_OFFSET + AP_TRAMPOLINE_PHYS + (AP_MAILBOX_OFF as u64)) as *mut u8;
            ptr::write_volatile(mb.add(0x00) as *mut u32, pml4_phys as u32);
            ptr::write_volatile(mb.add(0x08) as *mut u64, stack_top);
            ptr::write_volatile(mb.add(0x10) as *mut u64, ap_rust_entry as *const () as u64);
            ptr::write_volatile(mb.add(0x18) as *mut u64, next_cpu_idx as u64);
            ptr::write_volatile(mb.add(0x20) as *mut u32, efer_nxe);
            ptr::write_volatile(mb.add(0x28) as *mut u32, 0);
            fence(Ordering::SeqCst);

            // 1. INIT IPI (Assert, level-triggered) -> 10 ms delay -> INIT Deassert
            wait_icr_idle();
            wr_lapic(LAPIC_ICR_HI, (apic_id as u32) << 24);
            wr_lapic(LAPIC_ICR_LO, 0x0000_C500);
            wait_icr_idle();
            delay_us(10_000);

            wr_lapic(LAPIC_ICR_HI, (apic_id as u32) << 24);
            wr_lapic(LAPIC_ICR_LO, 0x0000_8500);
            wait_icr_idle();
            delay_us(200);

            // 2. Startup IPI (SIPI #1 -> vector 0x08 = physical 0x8000)
            let mut booted = false;
            for attempt in 0..2 {
                wr_lapic(LAPIC_ICR_HI, (apic_id as u32) << 24);
                wr_lapic(LAPIC_ICR_LO, 0x0000_4600 | (AP_TRAMPOLINE_VEC as u32));
                wait_icr_idle();

                let wait_ms = if attempt == 0 { 10 } else { 40 };
                for _ in 0..(wait_ms * 10) {
                    if ptr::read_volatile(mb.add(0x28) as *const u32) != 0 {
                        booted = true;
                        break;
                    }
                    delay_us(100);
                }
                if booted {
                    break;
                }
            }

            if booted {
                serial_println!(
                    "[SMP] Core #{} (APIC ID={}) online (per-CPU GDT/TSS/LAPIC Timer, guarded={}).",
                    next_cpu_idx,
                    apic_id,
                    guarded
                );
                next_cpu_idx += 1;
            } else {
                serial_println!(
                    "[SMP] Warning: Core APIC ID={} did not respond to INIT-SIPI-SIPI.",
                    apic_id
                );
            }
        }
    }

    // Remove temporary `0x8000` identity mapping so lower-half stays 100% clean for Ring 3.
    let _ = vmm::unmap_page(AP_TRAMPOLINE_PHYS);
    vmm::clear_low_identity();

    // Run live SMP Parallel IPI self-test across all booted AP cores!
    let expected_aps = ONLINE_CPUS.load(Ordering::Acquire).saturating_sub(1);
    if expected_aps > 0 {
        SMP_TEST_DONE.store(0, Ordering::Release);
        SMP_TEST_GEN.fetch_add(1, Ordering::AcqRel);
        for i in 1..next_cpu_idx {
            if CPU_ONLINE[i].load(Ordering::Acquire) {
                let target_id = CPU_APIC_IDS[i].load(Ordering::Acquire) as u8;
                send_ipi(target_id, APIC_IPI_WAKE_VECTOR as u8);
            }
        }
        for _ in 0..200 {
            if SMP_TEST_DONE.load(Ordering::Acquire) >= expected_aps {
                break;
            }
            delay_us(200);
        }
        let acked = SMP_TEST_DONE.load(Ordering::Acquire);
        let ok = acked >= expected_aps;
        SMP_TEST_PASSED.store(ok, Ordering::Release);
        serial_println!(
            "[SMP] Parallel IPI self-test: {}/{} AP core(s) executed IPI job -> ok={}",
            acked,
            expected_aps,
            ok
        );
    } else {
        SMP_TEST_PASSED.store(true, Ordering::Release);
    }
}

/// Triggers an on-demand SMP IPI parallel ping across all online AP cores (callable from `smp` shell command).
pub fn dispatch_smp_ping() -> (usize, usize) {
    let online = ONLINE_CPUS.load(Ordering::Acquire);
    let expected_aps = online.saturating_sub(1);
    if expected_aps == 0 || !is_active() {
        return (0, 0);
    }
    SMP_TEST_DONE.store(0, Ordering::Release);
    SMP_TEST_GEN.fetch_add(1, Ordering::AcqRel);
    let total = TOTAL_CPUS.load(Ordering::Acquire).min(MAX_CPUS);
    for i in 1..total {
        if CPU_ONLINE[i].load(Ordering::Acquire) {
            let apic_id = CPU_APIC_IDS[i].load(Ordering::Acquire) as u8;
            send_ipi(apic_id, APIC_IPI_WAKE_VECTOR as u8);
        }
    }
    for _ in 0..150 {
        if SMP_TEST_DONE.load(Ordering::Acquire) >= expected_aps {
            break;
        }
        delay_us(200);
    }
    (SMP_TEST_DONE.load(Ordering::Acquire), expected_aps)
}

/// Initializes HPET, BSP Local APIC, I/O APIC ISA routing (`IRQ1`, `IRQ12`), calibrated
/// `100 Hz` LAPIC Timer (`Vector 32`), and wakes all SMP Application Processors (`INIT-SIPI-SIPI`).
pub fn init() {
    let cinfo = cpu::info();
    TOTAL_CPUS.store(cinfo.logical_cores.clamp(1, MAX_CPUS), Ordering::Release);

    if !cinfo.has_apic || cinfo.lapic_base_phys == 0 || cinfo.ioapic_base_phys == 0 {
        serial_println!("[APIC] Hardware APIC unavailable; retaining legacy 8259A PIC + PIT.");
        CPU_APIC_IDS[0].store(0, Ordering::Release);
        CPU_ONLINE[0].store(true, Ordering::Release);
        return;
    }

    // 1. Initialize HPET first if reported by ACPI (provides nanosecond clock & accurate LAPIC calibration).
    let _ = init_hpet(cinfo.hpet_base_phys);

    // 2. Map Local APIC & I/O APIC MMIO registers.
    if vmm::ensure_mmio_mapped(cinfo.lapic_base_phys, 4096).is_err()
        || vmm::ensure_mmio_mapped(cinfo.ioapic_base_phys, 4096).is_err()
    {
        serial_println!("[APIC] Failed to map LAPIC/IOAPIC MMIO; retaining legacy PIC.");
        return;
    }
    LAPIC_MMIO_VIRT.store(HHDM_OFFSET + cinfo.lapic_base_phys, Ordering::Release);
    IOAPIC_MMIO_VIRT.store(HHDM_OFFSET + cinfo.ioapic_base_phys, Ordering::Release);

    unsafe {
        // 3. Enable BSP Local APIC & read BSP APIC ID.
        enable_lapic_msr();
        wr_lapic(LAPIC_DFR, 0xFFFF_FFFF);
        let bsp_id = ((rd_lapic(LAPIC_ID) >> 24) & 0xFF) as u8;
        let ver = rd_lapic(LAPIC_VER) & 0xFF;
        wr_lapic(LAPIC_LDR, (bsp_id as u32) << 24);
        wr_lapic(LAPIC_TPR, 0);
        wr_lapic(LAPIC_SVR, 0x100 | (APIC_SPURIOUS_VECTOR as u32));

        BSP_APIC_ID.store(bsp_id as u32, Ordering::Release);
        CPU_APIC_IDS[0].store(bsp_id as u32, Ordering::Release);
        CPU_ONLINE[0].store(true, Ordering::Release);

        // 4. Disable legacy 8259A PIC completely and configure I/O APIC redirection table.
        pic::disable_for_apic();

        let ioapic_ver = rd_ioapic(0x01);
        let max_redirs = ((ioapic_ver >> 16) & 0xFF) + 1;
        for pin in 0..max_redirs {
            wr_ioapic(0x10 + pin * 2, 1 << 16); // Mask all pins initially
            wr_ioapic(0x10 + pin * 2 + 1, 0);
        }

        // Route PS/2 Keyboard (IRQ1 -> Vector 33) and PS/2 Mouse (IRQ12 -> Vector 44) to BSP.
        ioapic_route_isa_irq(
            1,
            33,
            bsp_id,
            cinfo.ioapic_gsi_base,
            max_redirs,
            &cinfo.isa_overrides,
        );
        ioapic_route_isa_irq(
            12,
            44,
            bsp_id,
            cinfo.ioapic_gsi_base,
            max_redirs,
            &cinfo.isa_overrides,
        );

        // 5. Calibrate & launch BSP periodic 100 Hz Local APIC Timer on Vector 32 (replaces PIT IRQ0).
        let ticks_10ms = calibrate_lapic_timer_10ms();
        LAPIC_TICKS_PER_10MS.store(ticks_10ms, Ordering::Release);
        wr_lapic(LAPIC_TIMER_DCR, 0x03); // Divide by 16
        wr_lapic(LAPIC_LVT_TIMER, 32 | (1 << 17)); // Vector 32, Periodic
        wr_lapic(LAPIC_TIMER_ICR, ticks_10ms);

        APIC_ACTIVE.store(true, Ordering::Release);
        serial_println!(
            "[APIC] BSP LAPIC v0x{:02x} (ID={}) + IOAPIC ({} pins) active | 100 Hz LAPIC Timer calibrated ({} ticks/10ms) | 8259A PIC masked",
            ver,
            bsp_id,
            max_redirs,
            ticks_10ms
        );

        // 6. Wake all secondary SMP Application Processors via INIT-SIPI-SIPI.
        bring_up_aps(&cinfo, bsp_id);
    }
}

/// Returns live SMP, Local APIC, I/O APIC, and HPET telemetry.
pub fn snapshot() -> SmpSnapshot {
    let total = TOTAL_CPUS.load(Ordering::Relaxed).min(MAX_CPUS);
    let online = ONLINE_CPUS.load(Ordering::Relaxed);
    let bsp_id = BSP_APIC_ID.load(Ordering::Relaxed) as u8;
    let hpet_on = HPET_ACTIVE.load(Ordering::Relaxed);
    let period_fs = HPET_PERIOD_FS.load(Ordering::Relaxed);
    let hpet_freq_mhz = if hpet_on && period_fs > 0 {
        1_000_000_000u64 / period_fs
    } else {
        0
    };

    let mut per_cpu = Vec::with_capacity(total);
    for i in 0..total {
        let aid = CPU_APIC_IDS[i].load(Ordering::Relaxed);
        let is_on = CPU_ONLINE[i].load(Ordering::Relaxed);
        let tticks = if i == 0 {
            timer::ticks()
        } else {
            CPU_TIMER_TICKS[i].load(Ordering::Relaxed)
        };
        per_cpu.push(PerCpuStat {
            cpu_index: i,
            apic_id: if aid <= 255 { aid as u8 } else { i as u8 },
            is_bsp: i == 0,
            online: is_on,
            timer_ticks: tticks,
            ipi_jobs: CPU_IPI_JOBS[i].load(Ordering::Relaxed),
        });
    }

    SmpSnapshot {
        apic_active: is_active(),
        ioapic_active: is_active() && IOAPIC_MMIO_VIRT.load(Ordering::Relaxed) != 0,
        hpet_active: hpet_on,
        hpet_freq_mhz,
        lapic_timer_hz: timer::TIMER_HZ,
        lapic_ticks_10ms: LAPIC_TICKS_PER_10MS.load(Ordering::Relaxed),
        bsp_apic_id: bsp_id,
        total_cores: total,
        online_cores: online,
        smp_self_test_ok: SMP_TEST_PASSED.load(Ordering::Relaxed),
        per_cpu,
    }
}
