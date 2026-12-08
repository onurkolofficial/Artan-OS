# Artan OS — Phase 5C: PS/2 Mouse Driver & Artan UI Desktop

This document describes the **8042 PS/2 auxiliary mouse driver (`IRQ12`)**, **double-buffered Artan UI compositor (`Compositor`)**, and **Artan UI Window Manager & Desktop Environment** implemented from scratch in **Phase 5C**.

## 1. 8042 PS/2 Mouse Driver (`kernel/src/drivers/mouse.rs`)

- **Interrupt Routing:** Unmasks `IRQ2` (Slave cascade) on Master 8259A PIC and `IRQ12` (`vector 44`) on Slave 8259A PIC.
- **8042 `AUXB` Multiplexing:** Both `on_irq1` and `on_irq12` inspect status `bit 5` (`AUXB`) on port `0x64` so simultaneous keyboard typing and mouse motion never cross-contaminate packets.
- **3-Byte Packet Framing:** Enforces `byte0` alignment (`bit 3 == 1`) and overflow filtering, inverts PS/2 `+Y` into top-down screen coordinates, and clamps cursor coordinates to screen dimensions.

## 2. Double-Buffered Artan UI Compositor (`kernel/src/ui/compositor.rs`)

- **Offscreen Backbuffer:** Allocates a `1280x720` (`~3.5 MiB`) pixel buffer plus a pre-rendered Artan UI slate gradient/grid wallpaper buffer on the dynamically expanding kernel heap, blitting completed frames to GOP VRAM with zero flicker.
- **Alpha Blending:** Supports translucent fills (`fill_rect_alpha`) for soft window drop shadows, glass specular borders, and the top panel bar.
- **Typography & Cursor:** Renders `8x16` crisp UI/terminal glyphs and a `12x18` outlined arrow mouse sprite.

## 3. Artan UI Window Manager & Built-In Apps (`kernel/src/ui/desktop.rs`)

- **Dynamic VFS Theme:** Parses `#RRGGBB` palette entries directly from `/System/ui/Themes/artan-ui.cfg`.
- **Window Management:** Supports Z-order click-to-focus, title-bar mouse dragging, `[x]` close/minimize buttons, Top Bar switcher pills (`Terminal`, `Dosyalar`, `Sistem`), and `Tab` focus cycling.
- **Three Built-In Windows:**
  1. **Artan Terminal:** Interactive colored shell terminal running built-ins and Ring 3 ELF64 apps.
  2. **Dosya Yoneticisi (File Manager — `filemanager`):** Point-and-click browser over Artan OS's `/` tree supporting directory navigation (`< Ust`), file inspection, and one-click execution of `.elf` binaries.
  3. **Sistem Izleyici (System Monitor):** Live graphical RAM & Kernel Heap usage bars, `CtxSw`/`Sys`/`FarePkt` counters, and real-time task table.
