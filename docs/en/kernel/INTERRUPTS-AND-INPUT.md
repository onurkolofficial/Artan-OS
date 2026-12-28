# Artan OS — Phase 2: CPU Tables, Interrupts, and Input

This document describes the `x86_64` descriptor tables, exception/interrupt dispatch pipeline, and core hardware drivers implemented from scratch in **Phase 2**.

## 1. GDT & 64-Bit TSS (`kernel/src/arch/gdt.rs`)

Immediately during kernel initialization, Artan OS replaces the UEFI firmware GDT with its own **Global Descriptor Table (GDT)** and **Task State Segment (TSS)**:

| Selector | Slot | Purpose |
| :--- | :--- | :--- |
| `0x00` | 0 | Null descriptor |
| `0x08` | 1 | Kernel 64-bit Code Segment (`DPL = 0`) |
| `0x10` | 2 | Kernel Data Segment (`DPL = 0`) |
| `0x18` (`0x1B`) | 3 | User Data Segment (`DPL = 3`, ordered for future `sysret`) |
| `0x20` (`0x23`) | 4 | User 64-bit Code Segment (`DPL = 3`) |
| `0x28` | 5..6 | 16-byte 64-bit Available TSS System Descriptor |

- **Double Fault Isolation (`IST1`):** `TSS.interrupt_stack_table[0]` points to a dedicated 16 KiB aligned stack in `.bss` so a kernel stack overflow triggers a diagnosable `#DF` instead of a Triple Fault.

## 2. IDT & Assembly ISR Stubs (`kernel/src/arch/idt.rs`)

To remain on **stable Rust** without unstable interrupt calling conventions, entry stubs (`isr_stub_0..47` and `isr_stub_spurious`) are implemented via `global_asm!`:

- **Vectors `0..=31` (CPU Exceptions):** Vector `3` (`#BP` Breakpoint) increments an atomic counter and resumes cleanly, exercised during boot as a live IDT self-test. Fatal faults (`#PF` including `CR2`, `#GP`, `#DF`, etc.) emit a full register dump to COM1 and halt safely.
- **Vectors `32..=47` (Hardware IRQs):** Route remapped 8259A PIC `IRQ 0..15` signals to `drivers::on_hardware_irq`.

## 3. Peripheral Drivers (`kernel/src/drivers/`)

- **Dual 8259A PIC (`pic.rs`):** Remaps Master PIC to `32..39` and Slave PIC to `40..47` with spurious `IRQ7`/`IRQ15` filtering and `EOI` signaling. Unmasks `IRQ0` (Timer) and `IRQ1` (Keyboard).
- **8254 PIT Timer (`timer.rs`):** Programs Channel 0 in Mode 3 at `100 Hz` (`10 ms` tick) and tracks monotonic ticks and uptime.
- **8042 PS/2 & USB HID Keyboard (`keyboard.rs`):** Flushes firmware-leftover bytes, decodes Scancode Set 1 and USB HID boot keyboard reports across live-switchable **US QWERTY**, **Turkish Q**, and **Turkish F** layouts (`Alt+Shift`), tracks `Shift`/`Ctrl`/`Alt`/`AltGr`/`Super`/`CapsLock`, and pushes decoded Unicode characters into a lock-free ring buffer (`KEY_BUFFER`).

## 4. Modifier Propagation & Global Desktop Shortcuts

- **Lock-Free Modifier Mask (`keyboard::modifiers_mask()`):** Exposes a live bitmask (`MOD_SHIFT = 1`, `MOD_CTRL = 2`, `MOD_ALT = 4`, `MOD_SUPER = 8`) attached to Ring 0 → Ring 3 `WinEvent` packets (`WinEvent.c` on `KEY_CHAR`, `WinEvent.d` on `MOUSE_MOVE`/`MOUSE_DOWN`/`MOUSE_UP`) and mirrored by `libartan_ui::{modifiers_mask, shift_held, ctrl_held, alt_held}`. This enables `Shift+Arrow`/`Shift+Home`/`Shift+End`/`Shift+PageUp`/`Shift+PageDown`/`Shift+Click` selection across all Ring 3 `TextInput` and `TextBox` widgets.
- **Global Shortcuts (`kernel/src/ui/desktop.rs`):**
  - `Alt+Tab` / `Alt+Shift+Tab`: Task switcher (bare `Tab` is delivered directly to the focused app for Terminal completion and Notepad indentation).
  - `Super` tap: Toggles the Start Menu / Application Launcher.
  - `Super+L`: Locks the active session and zeroizes unlocked Home Vault keys.
  - `Super+D`: Toggles Show Desktop (minimizes visible windows / restores saved batch).
  - `Alt+F4`: Closes the currently focused window; `F11` toggles edge-to-edge fullscreen.
  - `Ctrl+L`, `PageUp`, `PageDown`, `PrintScreen` / `Shift+PrintScreen`, and hardware `Fn+` volume/brightness keys emit canonical `artan_ui::keys` codes.
