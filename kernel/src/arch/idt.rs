//! # Interrupt Descriptor Table & Exception Dispatch (`kernel/src/arch/idt.rs`)
//!
//! Defines the 256-entry 64-bit Interrupt Descriptor Table (IDT), assembly
//! interrupt service routine (ISR) entry stubs, CPU exception diagnostics
//! (with Ring 3 user-space fault isolation), and preemptive IRQ context switching.

use core::arch::global_asm;
use core::mem::size_of;
use core::sync::atomic::{AtomicU64, Ordering};

use crate::arch::gdt::{DescriptorTablePointer, DOUBLE_FAULT_IST_INDEX, KERNEL_CODE_SELECTOR};
use crate::serial_println;

/// Gate type/attribute byte: Present (`1 << 7`), DPL 0, 64-bit Interrupt Gate (`0xE`).
/// Using an Interrupt Gate automatically clears `RFLAGS.IF` on entry.
const IDT_INTERRUPT_GATE: u8 = 0x8E;

/// Gate type/attribute byte: Present (`1 << 7`), DPL 3 (`3 << 5`), 64-bit Interrupt Gate (`0xE`).
/// Allows Ring 3 software breakpoints (`int3`) if needed while clearing `IF` on entry.
const IDT_USER_TRAP_GATE: u8 = 0xEE;

/// Software interrupt vector used by Ring 0 kernel threads to yield their time slice (`int 0x81`).
pub const KERNEL_YIELD_VECTOR: usize = 0x81;

/// Local APIC SMP Panic/Exception Halt IPI vector (`0xFB = 251`).
pub const APIC_IPI_HALT_VECTOR: usize = 251;

/// Local APIC SMP TLB Shootdown IPI vector (`0xFC = 252`).
pub const APIC_IPI_TLB_VECTOR: usize = 252;

/// Local APIC periodic timer vector used by Application Processors (`0xFD = 253`).
pub const APIC_AP_TIMER_VECTOR: usize = 253;

/// Local APIC Inter-Processor Interrupt (IPI) wakeup/work vector (`0xFE = 254`).
pub const APIC_IPI_WAKE_VECTOR: usize = 254;

/// Local APIC Spurious Interrupt Vector (`0xFF = 255`, must NOT send EOI).
pub const APIC_SPURIOUS_VECTOR: usize = 255;

/// Total number of architectural interrupt vectors on `x86_64`.
const IDT_ENTRIES: usize = 256;

/// Counts how many `#BP` (`int3`) exceptions have been caught and resumed.
static BREAKPOINT_COUNT: AtomicU64 = AtomicU64::new(0);

/// Saved CPU register state constructed on the stack by `isr_common` and `syscall_entry`.
///
/// Field layout matches the exact stack push order from lowest address (`r15`)
/// to highest address (`ss`).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct InterruptFrame {
    pub r15: u64,
    pub r14: u64,
    pub r13: u64,
    pub r12: u64,
    pub r11: u64,
    pub r10: u64,
    pub r9: u64,
    pub r8: u64,
    pub rbp: u64,
    pub rdi: u64,
    pub rsi: u64,
    pub rdx: u64,
    pub rcx: u64,
    pub rbx: u64,
    pub rax: u64,
    /// Interrupt or exception vector number (`0..=255`).
    pub vector: u64,
    /// Hardware error code (or `0` for vectors without a hardware error code).
    pub error_code: u64,
    /// Instruction pointer saved by the CPU prior to interrupt transfer.
    pub rip: u64,
    /// Code segment selector saved by the CPU.
    pub cs: u64,
    /// Processor flags saved by the CPU.
    pub rflags: u64,
    /// Stack pointer prior to the interrupt.
    pub rsp: u64,
    /// Stack segment selector prior to the interrupt.
    pub ss: u64,
}

/// Architectural 16-byte 64-bit IDT Gate Descriptor.
#[repr(C)]
#[derive(Copy, Clone)]
struct IdtEntry {
    offset_low: u16,
    selector: u16,
    ist: u8,
    type_attr: u8,
    offset_mid: u16,
    offset_high: u32,
    reserved: u32,
}

impl IdtEntry {
    /// Creates a non-present (zeroed) IDT descriptor.
    const fn missing() -> Self {
        Self {
            offset_low: 0,
            selector: 0,
            ist: 0,
            type_attr: 0,
            offset_mid: 0,
            offset_high: 0,
            reserved: 0,
        }
    }

    /// Populates this IDT descriptor with the virtual address of an ISR stub.
    fn set_handler(&mut self, handler_addr: u64, ist_index: u8, type_attr: u8) {
        self.offset_low = (handler_addr & 0xFFFF) as u16;
        self.selector = KERNEL_CODE_SELECTOR;
        self.ist = ist_index & 0x07;
        self.type_attr = type_attr;
        self.offset_mid = ((handler_addr >> 16) & 0xFFFF) as u16;
        self.offset_high = (handler_addr >> 32) as u32;
        self.reserved = 0;
    }
}

/// 16-byte-aligned 256-entry Interrupt Descriptor Table stored in `.bss`.
#[repr(C, align(16))]
struct IdtTable {
    entries: [IdtEntry; IDT_ENTRIES],
}

static mut IDT: IdtTable = IdtTable {
    entries: [IdtEntry::missing(); IDT_ENTRIES],
};

// Assembly ISR entry stubs for CPU exceptions (0..31), PIC hardware IRQs (32..47),
// cooperative kernel yield (`0x81`), fallback vector (`255`), and register-restore exit.
global_asm!(
    r#"
    .section .text

    .macro ISR_NOERR vec
    .global isr_stub_\vec
    isr_stub_\vec:
        push 0
        push \vec
        jmp isr_common
    .endm

    .macro ISR_ERR vec
    .global isr_stub_\vec
    isr_stub_\vec:
        push \vec
        jmp isr_common
    .endm

    // CPU Exceptions (0..31) — exact error-code presence per AMD64 Architecture Manual
    ISR_NOERR 0
    ISR_NOERR 1
    ISR_NOERR 2
    ISR_NOERR 3
    ISR_NOERR 4
    ISR_NOERR 5
    ISR_NOERR 6
    ISR_NOERR 7
    ISR_ERR   8
    ISR_NOERR 9
    ISR_ERR   10
    ISR_ERR   11
    ISR_ERR   12
    ISR_ERR   13
    ISR_ERR   14
    ISR_NOERR 15
    ISR_NOERR 16
    ISR_ERR   17
    ISR_NOERR 18
    ISR_NOERR 19
    ISR_NOERR 20
    ISR_ERR   21
    ISR_NOERR 22
    ISR_NOERR 23
    ISR_NOERR 24
    ISR_NOERR 25
    ISR_NOERR 26
    ISR_NOERR 27
    ISR_NOERR 28
    ISR_ERR   29
    ISR_ERR   30
    ISR_NOERR 31

    // Remapped 8259A PIC Hardware IRQs (32..47)
    ISR_NOERR 32
    ISR_NOERR 33
    ISR_NOERR 34
    ISR_NOERR 35
    ISR_NOERR 36
    ISR_NOERR 37
    ISR_NOERR 38
    ISR_NOERR 39
    ISR_NOERR 40
    ISR_NOERR 41
    ISR_NOERR 42
    ISR_NOERR 43
    ISR_NOERR 44
    ISR_NOERR 45
    ISR_NOERR 46
    ISR_NOERR 47

    // Cooperative kernel thread yield vector (0x81 = 129)
    .global isr_stub_yield
    isr_stub_yield:
        push 0
        push 129
        jmp isr_common

    // Local APIC SMP Panic/Exception Halt IPI vector (0xFB = 251, lock-free forever halt)
    .global isr_stub_ipi_halt
    isr_stub_ipi_halt:
        cli
    1:
        hlt
        jmp 1b

    // Local APIC SMP TLB Shootdown IPI vector (0xFC = 252)
    .global isr_stub_ipi_tlb
    isr_stub_ipi_tlb:
        push 0
        push 252
        jmp isr_common

    // Local APIC per-AP timer vector (0xFD = 253)
    .global isr_stub_ap_timer
    isr_stub_ap_timer:
        push 0
        push 253
        jmp isr_common

    // Local APIC SMP IPI wakeup/work vector (0xFE = 254)
    .global isr_stub_ipi_wake
    isr_stub_ipi_wake:
        push 0
        push 254
        jmp isr_common

    // Fallback & Local APIC spurious interrupt stub (0xFF = 255)
    .global isr_stub_spurious
    isr_stub_spurious:
        push 0
        push 255
        jmp isr_common

    // Common register-saving trampoline calling `interrupt_dispatch(frame) -> next_frame`
    isr_common:
        cld
        push rax
        push rbx
        push rcx
        push rdx
        push rsi
        push rdi
        push rbp
        push r8
        push r9
        push r10
        push r11
        push r12
        push r13
        push r14
        push r15

        mov rdi, rsp
        mov rbp, rsp
        and rsp, -16
        call interrupt_dispatch

    // Shared context-restore entry point: `rax` holds pointer to target `InterruptFrame`.
    // Immediately after switching to the new task's stack (`mov rsp, rax`), release the
    // outgoing task's per-slot stack-busy flag (if armed in per-CPU `CpuLocal::unlock_flag_ptr`)
    // so another SMP core can safely resume the outgoing task with zero stack race.
    .global isr_restore_from_rax
    isr_restore_from_rax:
        mov rsp, rax

        swapgs
        mov rcx, gs:[40]
        test rcx, rcx
        jz 2f
        mov qword ptr gs:[40], 0
        mov byte ptr [rcx], 0
    2:
        swapgs

        pop r15
        pop r14
        pop r13
        pop r12
        pop r11
        pop r10
        pop r9
        pop r8
        pop rbp
        pop rdi
        pop rsi
        pop rdx
        pop rcx
        pop rbx
        pop rax

        add rsp, 16
        iretq

    // Pointer table referencing stubs 0..47 so Rust can populate the IDT cleanly
    .section .rodata
    .balign 8
    .global ISR_STUB_TABLE
    ISR_STUB_TABLE:
        .quad isr_stub_0,  isr_stub_1,  isr_stub_2,  isr_stub_3
        .quad isr_stub_4,  isr_stub_5,  isr_stub_6,  isr_stub_7
        .quad isr_stub_8,  isr_stub_9,  isr_stub_10, isr_stub_11
        .quad isr_stub_12, isr_stub_13, isr_stub_14, isr_stub_15
        .quad isr_stub_16, isr_stub_17, isr_stub_18, isr_stub_19
        .quad isr_stub_20, isr_stub_21, isr_stub_22, isr_stub_23
        .quad isr_stub_24, isr_stub_25, isr_stub_26, isr_stub_27
        .quad isr_stub_28, isr_stub_29, isr_stub_30, isr_stub_31
        .quad isr_stub_32, isr_stub_33, isr_stub_34, isr_stub_35
        .quad isr_stub_36, isr_stub_37, isr_stub_38, isr_stub_39
        .quad isr_stub_40, isr_stub_41, isr_stub_42, isr_stub_43
        .quad isr_stub_44, isr_stub_45, isr_stub_46, isr_stub_47
"#
);

extern "C" {
    static ISR_STUB_TABLE: [u64; 48];
    fn isr_stub_yield();
    fn isr_stub_ipi_halt();
    fn isr_stub_ipi_tlb();
    fn isr_stub_ap_timer();
    fn isr_stub_ipi_wake();
    fn isr_stub_spurious();
}

/// Populates all 256 IDT descriptors and loads `IDTR` via `lidt`.
pub fn init() {
    unsafe {
        for vec in 0..48 {
            let ist = if vec == 8 { DOUBLE_FAULT_IST_INDEX } else { 0 };
            let attr = if vec == 3 {
                IDT_USER_TRAP_GATE
            } else {
                IDT_INTERRUPT_GATE
            };
            IDT.entries[vec].set_handler(ISR_STUB_TABLE[vec], ist, attr);
        }

        let fallback_addr = isr_stub_spurious as *const () as u64;
        for vec in 48..IDT_ENTRIES {
            IDT.entries[vec].set_handler(fallback_addr, 0, IDT_INTERRUPT_GATE);
        }

        // Register dedicated cooperative yield (`0x81`) and APIC/SMP vectors (`251`, `252`, `253`, `254`).
        IDT.entries[KERNEL_YIELD_VECTOR].set_handler(
            isr_stub_yield as *const () as u64,
            0,
            IDT_INTERRUPT_GATE,
        );
        IDT.entries[APIC_IPI_HALT_VECTOR].set_handler(
            isr_stub_ipi_halt as *const () as u64,
            0,
            IDT_INTERRUPT_GATE,
        );
        IDT.entries[APIC_IPI_TLB_VECTOR].set_handler(
            isr_stub_ipi_tlb as *const () as u64,
            0,
            IDT_INTERRUPT_GATE,
        );
        IDT.entries[APIC_AP_TIMER_VECTOR].set_handler(
            isr_stub_ap_timer as *const () as u64,
            0,
            IDT_INTERRUPT_GATE,
        );
        IDT.entries[APIC_IPI_WAKE_VECTOR].set_handler(
            isr_stub_ipi_wake as *const () as u64,
            0,
            IDT_INTERRUPT_GATE,
        );

        let idtr = DescriptorTablePointer {
            limit: (size_of::<IdtTable>() - 1) as u16,
            base: (&raw const IDT.entries) as u64,
        };

        core::arch::asm!("lidt [{idtr}]", idtr = in(reg) &idtr, options(preserves_flags));
    }
}

/// Loads the shared 256-entry kernel IDT on an Application Processor (AP).
pub fn load_on_ap() {
    unsafe {
        let idtr = DescriptorTablePointer {
            limit: (size_of::<IdtTable>() - 1) as u16,
            base: (&raw const IDT.entries) as u64,
        };
        core::arch::asm!("lidt [{idtr}]", idtr = in(reg) &idtr, options(preserves_flags));
    }
}

/// Triggers a deliberate `int3` (`#BP`) software breakpoint to verify IDT delivery and `iretq`.
pub fn verify_breakpoint_exception() -> u64 {
    unsafe {
        core::arch::asm!("int3", options(nomem, nostack, preserves_flags));
    }
    BREAKPOINT_COUNT.load(Ordering::Relaxed)
}

/// Returns a human-readable mnemonic and description for CPU exception vectors `0..=31`.
fn exception_name(vector: u64) -> &'static str {
    match vector {
        0 => "#DE Divide Error",
        1 => "#DB Debug",
        2 => "NMI Interrupt",
        3 => "#BP Breakpoint",
        4 => "#OF Overflow",
        5 => "#BR BOUND Range Exceeded",
        6 => "#UD Invalid Opcode",
        7 => "#NM Device Not Available",
        8 => "#DF Double Fault",
        10 => "#TS Invalid TSS",
        11 => "#NP Segment Not Present",
        12 => "#SS Stack-Segment Fault",
        13 => "#GP General Protection Fault",
        14 => "#PF Page Fault",
        16 => "#MF x87 FPU Floating-Point Error",
        17 => "#AC Alignment Check",
        18 => "#MC Machine Check",
        19 => "#XM SIMD Floating-Point Exception",
        20 => "#VE Virtualization Exception",
        21 => "#CP Control Protection Exception",
        29 => "#VC VMM Communication Exception",
        30 => "#SX Security Exception",
        _ => "Reserved CPU Exception",
    }
}

/// Reads the faulting virtual address from control register `CR2` on a Page Fault (`#PF`).
#[inline]
fn read_cr2() -> u64 {
    let cr2: u64;
    unsafe {
        core::arch::asm!("mov {}, cr2", out(reg) cr2, options(nomem, nostack, preserves_flags));
    }
    cr2
}

/// Central Rust interrupt and exception dispatcher called from `isr_common`.
///
/// Returns the pointer to the `InterruptFrame` that `isr_restore_from_rax` should
/// resume (allowing seamless preemptive or cooperative task context switching).
#[no_mangle]
pub extern "sysv64" fn interrupt_dispatch(frame: *mut InterruptFrame) -> *mut InterruptFrame {
    // Re-arm hardware SMAP (`AC = 0`) whenever an interrupt/exception enters Ring 0.
    crate::arch::clac();
    let f = unsafe { &mut *frame };

    match f.vector {
        // Recoverable software breakpoint (#BP): log and resume execution cleanly.
        3 => {
            let count = BREAKPOINT_COUNT.fetch_add(1, Ordering::Relaxed) + 1;
            serial_println!(
                "[IDT] Caught #BP Breakpoint #{} at RIP=0x{:016X} (resuming)",
                count,
                f.rip
            );
            frame
        }
        // Other architectural CPU exceptions (0..=31):
        // Isolate Ring 3 user faults; halt on Ring 0 kernel faults.
        0..=31 => {
            let cr2 = if f.vector == 14 { read_cr2() } else { 0 };
            if (f.cs & 3) == 3 {
                return crate::task::kill_faulting_user_task(frame, exception_name(f.vector), cr2);
            }

            let cr3: u64;
            unsafe {
                core::arch::asm!("mov {}, cr3", out(reg) cr3, options(nomem, nostack, preserves_flags));
            }
            crate::serial_panic_println!("\n================ KERNEL CPU EXCEPTION ================");
            crate::serial_panic_println!(
                "Exception  : {} (vector={}, err=0x{:x}, cpu=#{}, pid={})",
                exception_name(f.vector),
                f.vector,
                f.error_code,
                crate::drivers::apic::current_cpu_index(),
                crate::task::current_pid()
            );
            crate::serial_panic_println!(
                "RIP=0x{:016X}  CS =0x{:04X}  RFLAGS=0x{:016X}",
                f.rip,
                f.cs,
                f.rflags
            );
            crate::serial_panic_println!(
                "RSP=0x{:016X}  SS =0x{:04X}  RBP   =0x{:016X}",
                f.rsp,
                f.ss,
                f.rbp
            );
            crate::serial_panic_println!(
                "RAX=0x{:016X}  RBX=0x{:016X}  RCX=0x{:016X}  RDX=0x{:016X}",
                f.rax,
                f.rbx,
                f.rcx,
                f.rdx
            );
            crate::serial_panic_println!(
                "RSI=0x{:016X}  RDI=0x{:016X}  R8 =0x{:016X}  R9 =0x{:016X}",
                f.rsi,
                f.rdi,
                f.r8,
                f.r9
            );
            crate::serial_panic_println!(
                "R10=0x{:016X}  R11=0x{:016X}  R12=0x{:016X}  R13=0x{:016X}",
                f.r10,
                f.r11,
                f.r12,
                f.r13
            );
            crate::serial_panic_println!(
                "R14=0x{:016X}  R15=0x{:016X}  CR2=0x{:016X}  CR3=0x{:016X}",
                f.r14,
                f.r15,
                cr2,
                cr3
            );
            crate::serial_panic_println!("======================================================");

            crate::crash::show_kernel_exception_screen(exception_name(f.vector), f, cr2);
        }
        // Remapped 8259A PIC hardware interrupts (IRQ 0..15 -> vectors 32..47).
        32..=47 => {
            let irq = (f.vector - 32) as u8;
            crate::drivers::on_hardware_irq(irq);
            if irq == 0 {
                // Advance sleep timers and perform Round-Robin preemption when active.
                return crate::task::on_timer_tick(frame);
            }
            frame
        }
        // Cooperative Ring 0 task operations (`int 0x81`: yield, sleep, exit).
        129 => crate::task::on_kernel_int81(frame),
        // SMP TLB Shootdown IPI (`0xFC = 252`).
        252 => {
            crate::memory::vmm::handle_tlb_shootdown_ipi();
            crate::drivers::apic::send_eoi();
            frame
        }
        // Phase 16A / 25A: Per-AP Local APIC timer tick (`0xFD = 253`) with parallel AP scheduling.
        253 => {
            crate::drivers::apic::on_ap_timer_tick();
            crate::task::on_ap_timer_tick(frame)
        }
        // Phase 16A / 25A: SMP Inter-Processor Interrupt wakeup/work (`0xFE = 254`).
        254 => {
            crate::drivers::apic::on_ipi_wake();
            crate::task::on_ap_ipi_wake(frame)
        }
        // Local APIC Spurious Interrupt Vector (`0xFF = 255`): ignore silently without EOI.
        255 => frame,
        // Unexpected / unassigned vector.
        other => {
            serial_println!("[IDT] Unhandled interrupt vector {}", other);
            frame
        }
    }
}
