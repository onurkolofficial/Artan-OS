# Phase 7C — Artan Start Menu, Persistent Wallpaper Manager & Light/Dark Themes

Phase 7C introduces the `Layer 4` frosted-glass **Artan Start Menu**, the interactive **Wallpaper & Appearance** (`SettingsApp`) personalization window, live system-wide **Light Theme (`Artan UI Light`) / Dark Theme (`Artan UI Dark`)** switching, and clean hardware **ACPI Shutdown / Reboot** controls.

## 1. Dual Theme Engine: Light & Dark Modes (`kernel/src/ui/theme.rs`)

- **`ThemeMode::Dark` (*Artan UI Dark*):** Smoked-glass panels and window frames, cobalt accent (`#1F6FEB`), and procedural night-aurora backdrop.
- **`ThemeMode::Light` (*Artan UI Light*):** Frosted milk-glass panels and window frames, sapphire accent (`#0969DA`), porcelain client canvases (`#FAFCFF`), high-contrast ink typography, and procedural daylight crystal-sky backdrop.
- **Instant Live Reflow:** Switching themes immediately updates all open windows, panels, the Start Menu, and historical `Artan Terminal` scrollback lines (`adapt_terminal_color`) without restarting apps.

## 2. Artan Start Menu (`kernel/src/ui/start_menu.rs`)

Anchored dynamically next to the `ARTAN OS` brand button across all three panel layouts (`TopOnly`, `BottomOnly`, `TopAndBottom`):

- **Brand Header:** Smooth-scaled `/System/ui/Images/logo.png` (`214x64` -> `107x32` RGBA) banner and a one-click **Light / Dark** theme toggle pill.
- **Application Launchers:**
  1. `Artan Terminal` (`>_`)
  2. `Dosya Yoneticisi` (`DY` — File Manager)
  3. `Sistem Izleyici` (`SI` — System Monitor)
  4. `Gorunum ve Duvar Kagidi` (`GD` — Appearance & Wallpaper Manager)
  5. `Artan Notlar` (`/Artan/Apps/note.elf` Ring 3 user application)
- **Hardware Power Controls (`kernel/src/arch/power.rs`):**
  - **`Yeniden Baslat` (Reboot):** Runs `onSaveState` across open windows, flushes VFS (`fs::sync`), and resets hardware via `8042` (`0x64 <- 0xFE`), PCI `0xCF9`, and IDT triple-fault fallback.
  - **`Sistemi Kapat` (Shutdown):** Saves app states, syncs disk, and powers off cleanly via ACPI `PM1a_CNT` (`0x0604`, `0xB004`, `0x4004`).

## 3. Wallpaper & Appearance Manager (`kernel/src/ui/apps/settings.rs`)

Built-in `DesktopApp` providing point-and-click desktop customization:
1. **System Theme:** `Koyu Tema (Artan Dark)` and `Aydinlik Tema (Light)` selector cards.
2. **Panel Layout:** `Sadece Ust`, `Sadece Alt`, and `Ust ve Alt` mode buttons.
3. **Wallpaper Picker:** Dynamically enumerates `/System/ui/Wallpapers/*` (`wallpaper_01..09.jpg`) alongside `Artan Varsayilan`, displaying a live decoded thumbnail and resolution summary on a frosted-glass preview card.

## 4. Persistent Appearance Configuration (`DesktopConfig`)

All personalization choices persist to `/Data/System/desktop.cfg` (preserved across image rebuilds) and mirror to `/System/ui/Themes/artan-ui.cfg`:

```ini
panel_mode=both
theme_mode=light
wallpaper=/System/ui/Wallpapers/wallpaper_03.jpg
```

On cold boot (`ArtanDesktop::new`), Artan OS restores the saved theme, panel mode, and wallpaper before presenting the initial desktop frame.

## 5. New Shell Commands (`kernel/src/shell.rs`)

- `theme [dark | light | toggle]`: Displays or live-switches the active system theme and persists it to disk.
- `open settings` (`open appearance` / `open gorunum`): Opens the **Wallpaper & Appearance** window.
- `start` (`menu`): Toggles the Artan Start Menu overlay.
- `shutdown` (`poweroff`) and `reboot`: Flushes persistent disk state and powers off or resets the machine.
