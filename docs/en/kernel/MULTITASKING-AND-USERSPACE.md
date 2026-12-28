# Artan OS — Phase 4: Multitasking, Scheduler, Ring 3 & Syscalls

This document describes the preemptive task scheduler, `Ring 3` user-space isolation, hardware `syscall`/`sysretq` ABI, and user-mode fault containment implemented from scratch in **Phase 4**.

## 1. Preemptive Round-Robin Scheduler (`kernel/src/task/mod.rs`)

Artan OS schedules both Ring 0 kernel threads and Ring 3 user processes with a `40 ms` (`4` PIT ticks at `100 Hz`) Round-Robin quantum:

- **Unified `InterruptFrame` Context Switching:** Both hardware interrupts (`isr_common`) and system calls (`syscall_entry`) save CPU state using an identical `InterruptFrame` layout on each task's private `16 KiB` kernel stack, updating `TSS.RSP0` and `SYSCALL_KERNEL_RSP` on every switch.
- **Task States (`TaskState`):** `Running`, `Ready`, `Sleeping { wake_tick }`, and `Exited(i32)`.
- **Zombie Reclamation (`reap_zombies`):** Terminated tasks transition to `Exited`, and `PID 0` (`kernel-shell`) asynchronously frees their heap kernel stacks and unmaps/returns their Ring 3 physical frames to PMM with zero memory leaks.

## 2. Hardware `SYSCALL` / `SYSRETQ` Layer (`kernel/src/arch/syscall.rs`)

`arch::syscall::init` configures the architectural `x86_64` MSRs:
- `IA32_EFER.SCE` (`0xC0000080`): Enables `syscall` and `sysretq`.
- `IA32_STAR` (`0xC0000081`): Encodes Ring 0 (`CS=0x08`, `SS=0x10`) and Ring 3 (`SS=0x1B`, `CS=0x23`) segment selectors.
- `IA32_LSTAR` (`0xC0000082`): Points to the assembly `syscall_entry` trampoline.
- `IA32_FMASK` (`0xC0000084`): Clears `IF`, `DF`, and `TF` atomically upon Ring 0 entry.

### Syscall Table (ABI)

| Number (`rax`) | Name | Arguments | Behavior |
| :--- | :--- | :--- | :--- |
| `1` | `SYS_WRITE` | `rdi=ptr`, `rsi=len` | Validates `PAGE_USER` mapping and writes UTF-8 text to console & COM1. |
| `2` | `SYS_YIELD` | — | Voluntarily yields remaining CPU quantum to the next runnable task. |
| `3` | `SYS_SLEEP_MS` | `rdi=ms` | Blocks the calling task for `ms` milliseconds. |
| `4` | `SYS_GETPID` | — | Returns the calling task's `PID`. |
| `5` | `SYS_UPTIME_MS` | — | Returns monotonic system uptime in milliseconds. |
| `60` | `SYS_EXIT` | `rdi=status` | Terminates the calling task and switches to the next runnable task. |

## 3. `Ring 3` User Space & Fault Isolation (`kernel/src/task/user.rs`)

- **Isolated User Mappings:** Allocates lower-half virtual slots (`0x0000_0000_0040_0000+`) with `PAGE_PRESENT | PAGE_USER` (`R-X`) code pages and `16 KiB` `PAGE_PRESENT | PAGE_WRITABLE | PAGE_USER | PAGE_NO_EXECUTE` (`RW-`, `NX`) user stacks surrounded by unmapped guard pages.
- **Privilege Violation Containment (`CPL = 3`):** When a Ring 3 task attempts a privileged instruction (such as `cli`) or invalid memory access, the CPU switches stacks via `TSS.RSP0` and `idt.rs` detects `(frame.cs & 3) == 3`, terminating **only the offending Ring 3 process** while keeping the kernel and interactive shell completely intact (testable live via `ring3fault`).

## 4. Phase 25A — True Multi-Core AP Scheduling, Single-Instance Apps & Memory Telemetry
- **Per-CPU Runqueues & Chase-Lev Work Stealing (`kernel/src/task/mod.rs`):** Every online AP core executes Ring 3 and Ring 0 tasks in parallel from its own local runqueue (`per_cpu_rq`), pulls work from busy peers via work stealing (`cpu_steals`), and wakes idle APs via IPI (`Vector 254`).
- **Race-Free Stack Handoff (`TASK_STACK_BUSY`):** A static per-slot atomic guard prevents any other core from resuming or reaping a task until `isr_restore_from_rax` completes `mov rsp, rax` on the departing CPU.
- **Single-Instance App Focus & `OPEN_ARGS`:** Applications such as `artan.settings` and `artan.monitor` focus their existing window when re-launched and receive live deep-link arguments via `win_event::OPEN_ARGS` (e.g., Launcher *Properties* -> Settings `--app <id>`).
- **Per-Task Memory Telemetry (`SYS_LIST_TASKS`):** Exports 7 pipe-separated columns (`PID|RING|TICKS|STATE|NAME|KIND|MEM_KIB`), combining each process's `owned_frames`, guarded kernel stack, and live SHM allocations (`shm::bytes_for_pid`) to power per-process **CPU (%)** and **Memory (%)** tracking in System Monitor.
