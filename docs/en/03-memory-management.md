# Artan OS — Phase 3: Memory Management (PMM, VMM & Kernel Heap)

This document describes the physical frame allocator (**PMM**), 4-level virtual memory manager (**VMM**), interrupt-safe spinlock (`IrqSpinLock`), and coalescing free-list kernel heap allocator implemented from scratch in **Phase 3**.

## 1. Interrupt-Safe Synchronization (`kernel/src/sync.rs`)

`IrqSpinLock<T>` saves `RFLAGS` and masks local CPU interrupts (`cli`) prior to spinning on an `AtomicBool`, restoring the previous `RFLAGS.IF` flag when the guard drops. This guarantees:
- Safe usage during early boot before `sti` without prematurely enabling interrupts.
- Deadlock freedom against interrupt handlers on the local core.

## 2. Physical Memory Manager — PMM (`kernel/src/memory/pmm.rs`)

- **Granularity:** `4 KiB` physical frames (`FRAME_SIZE = 4096`).
- **Dynamic Bitmap Placement:** Carves the bitmap directly out of the first sufficiently large `Usable` RAM region above `1 MiB` (`0x100000`) and accesses it through the Higher-Half Direct Map (`HHDM`).
- **Safe-by-Default Initialization:** Every bit starts at `1` (*used/reserved*); only whole `Usable` 4 KiB frames `>= 1 MiB` are cleared to `0` (*free*), and the bitmap's own backing frames are re-marked `1`.
- **Validation:** `free_frame` enforces 4 KiB alignment, range checks, and double-free detection.

## 3. Virtual Memory Manager — VMM (`kernel/src/memory/vmm.rs`)

- Walks and mutates the active `CR3` hierarchy (`PML4 -> PDPT -> PD -> PT`) via `HHDM` pointers without recursive page-table slots.
- **Lower-Half Unmapping:** `vmm::init` clears `PML4[0..256]` (removing the bootloader's temporary identity map) and flushes the TLB. Null-pointer dereferences now immediately trigger `#PF`, and the entire lower canonical half (`0x0000_0000_0000_0000..0x0000_7FFF_FFFF_FFFF`) is reserved cleanly for **Phase 4 Ring 3 user space**.
- Exposes `map_page`, `unmap_page` (with single-page `invlpg`), and `translate` (supporting 4 KiB, 2 MiB, and 1 GiB mappings).

## 4. Coalescing Kernel Heap & `alloc` (`kernel/src/memory/heap.rs`)

- **Virtual Region:** Starts at `0xFFFFFFFFA0000000` with `1 MiB` (`256` pages) mapped at boot and grows on demand up to `32 MiB` via PMM + VMM.
- **16-Byte Quantum & Bidirectional Coalescing:** Uses an address-sorted intrusive free list where every block start and size is a multiple of `16` bytes, preventing unusable alignment slivers. `dealloc` merges adjacent left and right free blocks immediately.
- **Diagnostic Shell (`kernel/src/shell.rs`):** Interactive `help`, `mem`, `heaptest`, `uptime`, and `clear` commands inspect live memory and verify zero-leak `Vec`/`String`/`Box` lifecycles.
