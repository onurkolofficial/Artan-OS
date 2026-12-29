//! # x86_64 Architecture Layer (`kernel/src/arch/mod.rs`)
//!
//! Coordinates CPU descriptor table initialization (GDT, TSS, IDT), exception
//! self-tests, and CPU interrupt flag management (`sti`, `hlt`).

pub mod gdt;
pub mod idt;
pub mod power;
pub mod syscall;

use core::sync::atomic::{AtomicBool, Ordering};

use crate::serial_println;

static HAS_SMEP: AtomicBool = AtomicBool::new(false);
static HAS_SMAP: AtomicBool = AtomicBool::new(false);
static HAS_FSGSBASE: AtomicBool = AtomicBool::new(false);
static FPU_SSE_READY: AtomicBool = AtomicBool::new(false);

/// Returns `true` if x87 FPU and SSE/FXSR instructions (`fxsave64`/`fxrstor64`) are enabled.
#[inline]
pub fn is_fpu_sse_ready() -> bool {
    FPU_SSE_READY.load(Ordering::Relaxed)
}

/// Enables hardware x87 FPU and SSE (`CR0.MP|NE`, clearing `CR0.EM|TS`; `CR4.OSFXSR|OSXMMEXCPT`)
/// and initializes clean architectural FPU/MXCSR defaults (`0x1F80`) on the current CPU core.
pub fn enable_fpu_sse(is_bsp: bool) {
    unsafe {
        let mut cr0: u64;
        core::arch::asm!("mov {}, cr0", out(reg) cr0, options(nomem, nostack, preserves_flags));
        cr0 &= !((1 << 2) | (1 << 3)); // Clear EM (emulation) and TS (task-switched)
        cr0 |= (1 << 1) | (1 << 5); // Set MP (monitor coprocessor) and NE (native x87 error)
        core::arch::asm!("mov cr0, {}", in(reg) cr0, options(nomem, nostack, preserves_flags));

        let mut cr4: u64;
        core::arch::asm!("mov {}, cr4", out(reg) cr4, options(nomem, nostack, preserves_flags));
        cr4 |= (1 << 9) | (1 << 10); // Set OSFXSR and OSXMMEXCPT
        core::arch::asm!("mov cr4, {}", in(reg) cr4, options(nomem, nostack, preserves_flags));

        let mxcsr: u32 = 0x1F80;
        core::arch::asm!(
            "fninit",
            "ldmxcsr [{}]",
            in(reg) &mxcsr,
            options(nostack, preserves_flags)
        );
    }
    if is_bsp {
        FPU_SSE_READY.store(true, Ordering::Release);
        serial_println!("[ARCH] FPU/SSE enabled (CR0.MP/NE, CR4.OSFXSR/OSXMMEXCPT, MXCSR=0x1F80).");
    }
}

/// Returns `true` if `CR4.SMEP` (Supervisor Mode Execution Prevention) is active.
#[inline]
pub fn has_smep() -> bool {
    HAS_SMEP.load(Ordering::Relaxed)
}

/// Returns `true` if `CR4.SMAP` (Supervisor Mode Access Prevention) is active.
#[inline]
pub fn has_smap() -> bool {
    HAS_SMAP.load(Ordering::Relaxed)
}

/// Returns `true` if `CR4.FSGSBASE` is enabled on the CPU.
#[inline]
pub fn has_fsgsbase() -> bool {
    HAS_FSGSBASE.load(Ordering::Relaxed)
}

/// Sets `RFLAGS.AC = 1` (`stac`) when hardware SMAP is active so validated user-memory copies succeed.
#[allow(dead_code)]
#[inline(always)]
pub fn stac() {
    if HAS_SMAP.load(Ordering::Relaxed) {
        unsafe {
            core::arch::asm!(".byte 0x0f, 0x01, 0xcb", options(nomem, nostack));
        }
    }
}

/// Clears `RFLAGS.AC = 0` (`clac`) when hardware SMAP is active, re-arming supervisor user-access protection.
#[inline(always)]
pub fn clac() {
    if HAS_SMAP.load(Ordering::Relaxed) {
        unsafe {
            core::arch::asm!(".byte 0x0f, 0x01, 0xca", options(nomem, nostack));
        }
    }
}

/// RAII guard enabling validated user-space memory access (`stac`) and restoring strict SMAP (`clac`) on drop.
pub struct UserAccessGuard {
    active: bool,
}

impl UserAccessGuard {
    #[inline(always)]
    pub fn new() -> Self {
        let active = HAS_SMAP.load(Ordering::Relaxed);
        if active {
            unsafe {
                core::arch::asm!(".byte 0x0f, 0x01, 0xcb", options(nomem, nostack));
            }
        }
        Self { active }
    }
}

impl Drop for UserAccessGuard {
    #[inline(always)]
    fn drop(&mut self) {
        if self.active {
            unsafe {
                core::arch::asm!(".byte 0x0f, 0x01, 0xca", options(nomem, nostack));
            }
        }
    }
}

#[inline]
fn cpuid_safe(leaf: u32, subleaf: u32) -> (u32, u32, u32, u32) {
    let eax: u32;
    let ebx: u32;
    let ecx: u32;
    let edx: u32;
    unsafe {
        core::arch::asm!(
            "push rbx",
            "cpuid",
            "mov {ebx_out:e}, ebx",
            "pop rbx",
            inout("eax") leaf => eax,
            ebx_out = out(reg) ebx,
            inout("ecx") subleaf => ecx,
            out("edx") edx,
            options(nomem, preserves_flags)
        );
    }
    (eax, ebx, ecx, edx)
}

/// Probes CPUID leaf 7 (`FSGSBASE`, `SMEP`, `SMAP`) and enables supported bits in `CR4` on the current core.
pub fn enable_cpu_security_features(is_bsp: bool) {
    let (max_leaf, _, _, _) = cpuid_safe(0, 0);
    if max_leaf < 7 {
        if is_bsp {
            serial_println!("[ARCH] CPU hardening: SMEP=false SMAP=false FSGSBASE=false (CPUID max_leaf={}).", max_leaf);
        }
        return;
    }
    let (_, ebx7, _, _) = cpuid_safe(7, 0);
    let fsgsbase = (ebx7 & (1 << 0)) != 0;
    let smep = (ebx7 & (1 << 7)) != 0;
    let smap = (ebx7 & (1 << 20)) != 0;

    let mut cr4: u64;
    unsafe {
        core::arch::asm!("mov {}, cr4", out(reg) cr4, options(nomem, nostack, preserves_flags));
    }
    if fsgsbase {
        cr4 |= 1 << 16;
    }
    if smep {
        cr4 |= 1 << 20;
    }
    if smap {
        cr4 |= 1 << 21;
    }
    unsafe {
        core::arch::asm!("mov cr4, {}", in(reg) cr4, options(nomem, nostack, preserves_flags));
    }
    if smap {
        // Ensure AC=0 immediately after enabling CR4.SMAP.
        unsafe {
            core::arch::asm!(".byte 0x0f, 0x01, 0xca", options(nomem, nostack));
        }
    }
    if is_bsp {
        HAS_FSGSBASE.store(fsgsbase, Ordering::Release);
        HAS_SMEP.store(smep, Ordering::Release);
        HAS_SMAP.store(smap, Ordering::Release);
        serial_println!(
            "[ARCH] CPU hardening: SMEP={} SMAP={} FSGSBASE={} (CR4=0x{:x}).",
            smep,
            smap,
            fsgsbase,
            cr4
        );
    }
}

/// Initializes GDT, TSS, per-CPU `CpuLocal`, CPU security hardening (`SMEP`/`SMAP`/`FSGSBASE`),
/// IDT, and SYSCALL/SYSRET MSRs on the bootstrap processor.
///
/// Leaves hardware interrupts disabled (`IF = 0`) so peripheral drivers can be
/// configured before calling [`enable_interrupts`].
pub fn init() -> u64 {
    gdt::init();
    serial_println!("[ARCH] GDT and 64-bit TSS loaded (Double Fault IST1 ready).");

    // Initialize BSP CpuLocal (`IA32_KERNEL_GS_BASE`) BEFORE IDT self-test (`isr_restore_from_rax`).
    syscall::init_cpu_local(0);
    enable_cpu_security_features(true);
    enable_fpu_sse(true);

    idt::init();
    serial_println!("[ARCH] 256-entry IDT loaded.");

    let bp_count = idt::verify_breakpoint_exception();
    serial_println!("[ARCH] Breakpoint self-test passed (count={}).", bp_count);

    syscall::init();
    serial_println!("[ARCH] SYSCALL/SYSRET MSRs configured (EFER.SCE, STAR, LSTAR, FMASK).");
    bp_count
}

/// Enables maskable hardware interrupts on the current CPU core (`sti`).
#[inline]
pub fn enable_interrupts() {
    unsafe {
        core::arch::asm!("sti", options(nomem, nostack, preserves_flags));
    }
}

/// Atomically enables interrupts and halts the CPU until the next interrupt arrives.
#[inline]
pub fn enable_interrupts_and_halt() {
    unsafe {
        core::arch::asm!("sti; hlt", options(nomem, nostack, preserves_flags));
    }
}

/// Temporarily enables interrupts (even when invoked from inside a Ring 0 syscall with `IF=0`),
/// halts until the next timer/IRQ tick so Ring 3 `.artdrv` hardware drivers can run DMA I/O,
/// and then restores the caller's previous `RFLAGS.IF` state.
#[inline]
pub fn yield_for_driver_io() {
    let rflags: u64;
    unsafe {
        core::arch::asm!(
            "pushfq; pop {}",
            out(reg) rflags,
            options(nomem, preserves_flags)
        );
    }
    let was_enabled = (rflags & (1 << 9)) != 0;
    unsafe {
        core::arch::asm!("sti; hlt", options(nomem, nostack, preserves_flags));
    }
    if !was_enabled {
        unsafe {
            core::arch::asm!("cli", options(nomem, nostack, preserves_flags));
        }
    }
}
