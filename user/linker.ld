/*
 * Artan OS Ring 3 User-Space ELF64 Linker Script (x86_64)
 *
 * Links standalone user-space applications into lower-half canonical user
 * memory starting at 0x0000000000400000 with 4 KiB page-aligned segments.
 */

ENTRY(_start)

SECTIONS
{
    . = 0x0000000000400000;

    .text ALIGN(4K) :
    {
        *(.text._start)
        *(.text .text.*)
        . = ALIGN(4K);
    }

    .rodata ALIGN(4K) :
    {
        *(.rodata .rodata.*)
        *(.data.rel.ro .data.rel.ro.*)
        . = ALIGN(4K);
    }

    .data ALIGN(4K) :
    {
        *(.data .data.*)
        . = ALIGN(4K);
    }

    .bss ALIGN(4K) :
    {
        *(COMMON)
        *(.bss .bss.*)
        . = ALIGN(4K);
    }

    /DISCARD/ :
    {
        *(.eh_frame*)
        *(.note*)
        *(.comment*)
    }
}
