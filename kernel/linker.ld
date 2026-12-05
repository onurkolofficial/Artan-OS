/*
 * Artan OS Kernel Linker Script (x86_64)
 *
 * Places the kernel in the upper 2 GiB of the 64-bit virtual address space
 * (higher-half kernel mapping starting at 0xFFFFFFFF80000000).
 *
 * Each section is aligned to a 4 KiB page boundary both at start and end so
 * distinct PT_LOAD segments never share the same 4 KiB page frame.
 */

ENTRY(kernel_main)

SECTIONS
{
    /* Higher-half kernel base virtual address (-2 GiB). */
    . = 0xFFFFFFFF80000000;

    /* Executable code section, 4 KiB page-aligned for RX permissions. */
    .text ALIGN(4K) :
    {
        *(.text .text.*)
        . = ALIGN(4K);
    }

    /* Read-only data and relro tables, 4 KiB page-aligned for R-- permissions. */
    .rodata ALIGN(4K) :
    {
        *(.rodata .rodata.*)
        *(.data.rel.ro .data.rel.ro.*)
        . = ALIGN(4K);
    }

    /* Initialized mutable data section, 4 KiB page-aligned for RW- permissions. */
    .data ALIGN(4K) :
    {
        *(.data .data.*)
        . = ALIGN(4K);
    }

    /* Uninitialized mutable data (zeroed by the bootloader before handoff). */
    .bss ALIGN(4K) :
    {
        *(COMMON)
        *(.bss .bss.*)
        . = ALIGN(4K);
    }

    /* Discard unwinding and extraneous metadata sections to keep the ELF clean. */
    /DISCARD/ :
    {
        *(.eh_frame*)
        *(.note*)
        *(.comment*)
    }
}
