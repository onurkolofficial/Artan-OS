//! # Processor (CPU), CPUID & ACPI MADT SMP Topology Driver (`kernel/src/drivers/cpu.rs`)
//!
//! Phase 13H CPU subsystem providing:
//! - Safe `x86_64` `CPUID` vendor, 48-byte brand string, and feature bit inspection
//!   (SSE, SSE2, SSE4.2, AVX, APIC, x2APIC, NX, RDRAND, Hypervisor),
//! - `IA32_APIC_BASE` MSR (`0x1B`) physical Local APIC base reporting,
//! - Live **ACPI RSDP -> RSDT/XSDT -> MADT (`"APIC"`)** parsing using `BootInfo::rsdp_addr`
//!   to enumerate every physical/virtual SMP CPU core and its Local APIC ID!

use alloc::string::String;
use alloc::vec::Vec;
use core::arch::asm;
use core::ptr;

use artan_shared::HHDM_OFFSET;

use crate::memory::vmm;
use crate::serial_println;
use crate::sync::IrqSpinLock;

/// ACPI MADT Interrupt Source Override (ISA IRQ -> Global System Interrupt).
#[derive(Debug, Clone, Copy)]
pub struct IsaIrqOverride {
    pub irq: u8,
    pub gsi: u32,
    pub flags: u16,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct CpuInfo {
    pub vendor: String,
    pub brand: String,
    pub logical_cores: usize,
    pub apic_ids: Vec<u8>,
    pub lapic_base_phys: u64,
    pub ioapic_base_phys: u64,
    pub ioapic_gsi_base: u32,
    pub isa_overrides: Vec<IsaIrqOverride>,
    pub hpet_base_phys: u64,
    pub fadt_phys: u64,
    pub dsdt_phys: u64,
    pub ssdt_addrs: Vec<u64>,
    pub ecdt_phys: u64,
    pub pm_profile: u8,
    pub has_sse2: bool,
    pub has_sse42: bool,
    pub has_avx: bool,
    pub has_apic: bool,
    pub has_x2apic: bool,
    pub has_rdrand: bool,
    pub has_hypervisor: bool,
    pub has_smep: bool,
    pub has_smap: bool,
    pub has_fsgsbase: bool,
}

static CPU_INFO: IrqSpinLock<Option<CpuInfo>> = IrqSpinLock::new(None);

/// Executes `CPUID` with `(leaf, subleaf)` while preserving LLVM-reserved `rbx`.
#[inline]
fn cpuid(leaf: u32, subleaf: u32) -> (u32, u32, u32, u32) {
    let eax: u32;
    let ebx: u32;
    let ecx: u32;
    let edx: u32;
    unsafe {
        asm!(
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

#[inline]
fn read_msr(msr: u32) -> u64 {
    let lo: u32;
    let hi: u32;
    unsafe {
        asm!(
            "rdmsr",
            in("ecx") msr,
            out("eax") lo,
            out("edx") hi,
            options(nomem, nostack, preserves_flags)
        );
    }
    ((hi as u64) << 32) | (lo as u64)
}

fn read_vendor() -> String {
    let (_, b, c, d) = cpuid(0, 0);
    let mut bytes = [0u8; 12];
    bytes[0..4].copy_from_slice(&b.to_le_bytes());
    bytes[4..8].copy_from_slice(&d.to_le_bytes());
    bytes[8..12].copy_from_slice(&c.to_le_bytes());
    String::from(core::str::from_utf8(&bytes).unwrap_or("UnknownCPU").trim())
}

fn read_brand() -> String {
    let (max_ext, _, _, _) = cpuid(0x8000_0000, 0);
    if max_ext < 0x8000_0004 {
        return String::from("x86_64 Processor");
    }
    let mut bytes = [0u8; 48];
    for (i, leaf) in [0x8000_0002u32, 0x8000_0003, 0x8000_0004].iter().enumerate() {
        let (a, b, c, d) = cpuid(*leaf, 0);
        let off = i * 16;
        bytes[off..off + 4].copy_from_slice(&a.to_le_bytes());
        bytes[off + 4..off + 8].copy_from_slice(&b.to_le_bytes());
        bytes[off + 8..off + 12].copy_from_slice(&c.to_le_bytes());
        bytes[off + 12..off + 16].copy_from_slice(&d.to_le_bytes());
    }
    let nul = bytes.iter().position(|&b| b == 0).unwrap_or(48);
    String::from(core::str::from_utf8(&bytes[..nul]).unwrap_or("x86_64 CPU").trim())
}

struct AcpiTablesInfo {
    apic_ids: Vec<u8>,
    lapic_base: Option<u64>,
    ioapic_base: Option<u64>,
    ioapic_gsi_base: u32,
    isa_overrides: Vec<IsaIrqOverride>,
    hpet_base: u64,
    fadt_phys: u64,
    dsdt_phys: u64,
    ssdt_addrs: Vec<u64>,
    ecdt_phys: u64,
    pm_profile: u8,
}

/// Parses ACPI `RSDP -> XSDT/RSDT -> MADT ("APIC"), HPET, FADT ("FACP" -> DSDT), SSDT & ECDT`.
fn discover_acpi_platform(rsdp_phys: u64) -> AcpiTablesInfo {
    let mut out = AcpiTablesInfo {
        apic_ids: Vec::new(),
        lapic_base: None,
        ioapic_base: None,
        ioapic_gsi_base: 0,
        isa_overrides: Vec::new(),
        hpet_base: 0,
        fadt_phys: 0,
        dsdt_phys: 0,
        ssdt_addrs: Vec::new(),
        ecdt_phys: 0,
        pm_profile: 0,
    };
    if rsdp_phys == 0 || vmm::ensure_mmio_mapped(rsdp_phys, 4096).is_err() {
        return out;
    }

    let rsdp = (HHDM_OFFSET + rsdp_phys) as *const u8;
    let sig = unsafe { core::slice::from_raw_parts(rsdp, 8) };
    if sig != b"RSD PTR " {
        return out;
    }

    let rev = unsafe { ptr::read_unaligned(rsdp.add(15)) };
    let (is_xsdt, sdt_phys) = if rev >= 2 {
        let xsdt = unsafe { ptr::read_unaligned(rsdp.add(24) as *const u64) };
        if xsdt != 0 {
            (true, xsdt)
        } else {
            (false, unsafe { ptr::read_unaligned(rsdp.add(16) as *const u32) as u64 })
        }
    } else {
        (false, unsafe { ptr::read_unaligned(rsdp.add(16) as *const u32) as u64 })
    };

    if sdt_phys == 0 || vmm::ensure_mmio_mapped(sdt_phys, 8192).is_err() {
        return out;
    }

    let sdt = (HHDM_OFFSET + sdt_phys) as *const u8;
    let sdt_len = unsafe { ptr::read_unaligned(sdt.add(4) as *const u32) as usize };
    if sdt_len < 36 || sdt_len > 65536 {
        return out;
    }
    let entry_size = if is_xsdt { 8usize } else { 4usize };
    let count = (sdt_len - 36) / entry_size;

    let mut madt_phys: u64 = 0;
    let mut hpet_tbl_phys: u64 = 0;
    for i in 0..count {
        let ptr_addr = if is_xsdt {
            unsafe { ptr::read_unaligned(sdt.add(36 + i * 8) as *const u64) }
        } else {
            unsafe { ptr::read_unaligned(sdt.add(36 + i * 4) as *const u32) as u64 }
        };
        if ptr_addr == 0 || vmm::ensure_mmio_mapped(ptr_addr, 4096).is_err() {
            continue;
        }
        let tbl = (HHDM_OFFSET + ptr_addr) as *const u8;
        let tsig = unsafe { core::slice::from_raw_parts(tbl, 4) };
        if tsig == b"APIC" {
            madt_phys = ptr_addr;
        } else if tsig == b"HPET" {
            hpet_tbl_phys = ptr_addr;
        } else if tsig == b"FACP" {
            out.fadt_phys = ptr_addr;
            let flen = unsafe { ptr::read_unaligned(tbl.add(4) as *const u32) as usize };
            if flen >= 46 {
                out.pm_profile = unsafe { ptr::read_unaligned(tbl.add(45)) };
            }
            if flen >= 148 {
                let x_dsdt = unsafe { ptr::read_unaligned(tbl.add(140) as *const u64) };
                if x_dsdt != 0 {
                    out.dsdt_phys = x_dsdt;
                }
            }
            if out.dsdt_phys == 0 && flen >= 44 {
                let dsdt32 = unsafe { ptr::read_unaligned(tbl.add(40) as *const u32) as u64 };
                if dsdt32 != 0 {
                    out.dsdt_phys = dsdt32;
                }
            }
        } else if tsig == b"SSDT" && out.ssdt_addrs.len() < 8 {
            out.ssdt_addrs.push(ptr_addr);
        } else if tsig == b"ECDT" {
            out.ecdt_phys = ptr_addr;
        }
    }

    // Parse ACPI HPET table (`Base Address` GAS at offset 40 -> 64-bit physical address at offset 44).
    if hpet_tbl_phys != 0 && vmm::ensure_mmio_mapped(hpet_tbl_phys, 4096).is_ok() {
        let hpet = (HHDM_OFFSET + hpet_tbl_phys) as *const u8;
        let hlen = unsafe { ptr::read_unaligned(hpet.add(4) as *const u32) as usize };
        if hlen >= 52 {
            let space_id = unsafe { ptr::read_unaligned(hpet.add(40)) };
            let base_addr = unsafe { ptr::read_unaligned(hpet.add(44) as *const u64) };
            if space_id == 0 && base_addr != 0 {
                out.hpet_base = base_addr;
            }
        }
    }

    if madt_phys == 0 || vmm::ensure_mmio_mapped(madt_phys, 8192).is_err() {
        return out;
    }

    let madt = (HHDM_OFFSET + madt_phys) as *const u8;
    let madt_len = unsafe { ptr::read_unaligned(madt.add(4) as *const u32) as usize };
    if madt_len < 44 || madt_len > 16384 {
        return out;
    }
    let lapic32 = unsafe { ptr::read_unaligned(madt.add(36) as *const u32) as u64 };
    out.lapic_base = Some(lapic32);

    let mut off = 44usize;
    while off + 2 <= madt_len {
        let entry_type = unsafe { ptr::read_unaligned(madt.add(off)) };
        let rec_len = unsafe { ptr::read_unaligned(madt.add(off + 1)) as usize };
        if rec_len < 2 || off + rec_len > madt_len {
            break;
        }
        match entry_type {
            // Entry Type 0: Processor Local APIC
            0 if rec_len >= 8 => {
                let apic_id = unsafe { ptr::read_unaligned(madt.add(off + 3)) };
                let flags = unsafe { ptr::read_unaligned(madt.add(off + 4) as *const u32) };
                if (flags & 0x03) != 0 {
                    out.apic_ids.push(apic_id);
                }
            }
            // Entry Type 1: I/O APIC
            1 if rec_len >= 12 => {
                if out.ioapic_base.is_none() {
                    let addr = unsafe { ptr::read_unaligned(madt.add(off + 4) as *const u32) as u64 };
                    let gsi_base = unsafe { ptr::read_unaligned(madt.add(off + 8) as *const u32) };
                    out.ioapic_base = Some(addr);
                    out.ioapic_gsi_base = gsi_base;
                }
            }
            // Entry Type 2: Interrupt Source Override (ISA IRQ -> GSI)
            2 if rec_len >= 10 => {
                let bus = unsafe { ptr::read_unaligned(madt.add(off + 2)) };
                let irq = unsafe { ptr::read_unaligned(madt.add(off + 3)) };
                let gsi = unsafe { ptr::read_unaligned(madt.add(off + 4) as *const u32) };
                let flags = unsafe { ptr::read_unaligned(madt.add(off + 8) as *const u16) };
                if bus == 0 {
                    out.isa_overrides.push(IsaIrqOverride { irq, gsi, flags });
                }
            }
            // Entry Type 5: Local APIC Address Override (64-bit)
            5 if rec_len >= 12 => {
                let addr64 = unsafe { ptr::read_unaligned(madt.add(off + 4) as *const u64) };
                if addr64 != 0 {
                    out.lapic_base = Some(addr64);
                }
            }
            _ => {}
        }
        off += rec_len;
    }

    out
}

/// Initializes CPU identification, feature flags, APIC MSR, and ACPI MADT/HPET platform discovery.
pub fn init(rsdp_addr: u64) {
    let vendor = read_vendor();
    let brand = read_brand();
    let (_, _, ecx1, edx1) = cpuid(1, 0);

    let has_sse2 = (edx1 & (1 << 26)) != 0;
    let has_apic = (edx1 & (1 << 9)) != 0;
    let has_sse42 = (ecx1 & (1 << 20)) != 0;
    let has_x2apic = (ecx1 & (1 << 21)) != 0;
    let has_avx = (ecx1 & (1 << 28)) != 0;
    let has_rdrand = (ecx1 & (1 << 30)) != 0;
    let has_hypervisor = (ecx1 & (1 << 31)) != 0;
    let (max_leaf, _, _, _) = cpuid(0, 0);
    let (has_fsgsbase, has_smep, has_smap) = if max_leaf >= 7 {
        let (_, ebx7, _, _) = cpuid(7, 0);
        (
            (ebx7 & (1 << 0)) != 0,
            (ebx7 & (1 << 7)) != 0,
            (ebx7 & (1 << 20)) != 0,
        )
    } else {
        (false, false, false)
    };

    let msr_lapic = if has_apic {
        read_msr(0x1B) & 0xFFFF_F000
    } else {
        0xFEE0_0000
    };

    let mut acpi = discover_acpi_platform(rsdp_addr);
    if acpi.apic_ids.is_empty() {
        acpi.apic_ids.push(0);
    }
    let lapic_base_phys = acpi.lapic_base.unwrap_or(msr_lapic);
    let ioapic_base_phys = acpi.ioapic_base.unwrap_or(0xFEC0_0000);
    let logical_cores = acpi.apic_ids.len();

    serial_println!(
        "[CPU] '{}' ({}) | cores={} (APIC IDs={:?}) | LAPIC=0x{:x} IOAPIC=0x{:x} HPET=0x{:x} | SSE2={} AVX={} x2APIC={}",
        brand,
        vendor,
        logical_cores,
        acpi.apic_ids,
        lapic_base_phys,
        ioapic_base_phys,
        acpi.hpet_base,
        has_sse2,
        has_avx,
        has_x2apic
    );

    *CPU_INFO.lock() = Some(CpuInfo {
        vendor,
        brand,
        logical_cores,
        apic_ids: acpi.apic_ids,
        lapic_base_phys,
        ioapic_base_phys,
        ioapic_gsi_base: acpi.ioapic_gsi_base,
        isa_overrides: acpi.isa_overrides,
        hpet_base_phys: acpi.hpet_base,
        fadt_phys: acpi.fadt_phys,
        dsdt_phys: acpi.dsdt_phys,
        ssdt_addrs: acpi.ssdt_addrs,
        ecdt_phys: acpi.ecdt_phys,
        pm_profile: acpi.pm_profile,
        has_sse2,
        has_sse42,
        has_avx,
        has_apic,
        has_x2apic,
        has_rdrand,
        has_hypervisor,
        has_smep,
        has_smap,
        has_fsgsbase,
    });
}

/// Returns the cached CPU topology & feature snapshot.
pub fn info() -> CpuInfo {
    CPU_INFO.lock().clone().unwrap_or(CpuInfo {
        vendor: String::from("Unknown"),
        brand: String::from("x86_64 Processor"),
        logical_cores: 1,
        apic_ids: alloc::vec![0],
        lapic_base_phys: 0xFEE0_0000,
        ioapic_base_phys: 0xFEC0_0000,
        ioapic_gsi_base: 0,
        isa_overrides: Vec::new(),
        hpet_base_phys: 0,
        fadt_phys: 0,
        dsdt_phys: 0,
        ssdt_addrs: Vec::new(),
        ecdt_phys: 0,
        pm_profile: 0,
        has_sse2: true,
        has_sse42: false,
        has_avx: false,
        has_apic: true,
        has_x2apic: false,
        has_rdrand: false,
        has_hypervisor: false,
        has_smep: false,
        has_smap: false,
        has_fsgsbase: false,
    })
}
