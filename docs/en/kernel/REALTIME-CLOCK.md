# Artan OS — Phase 7B: Real-Time Clock (MC146818 CMOS / RTC)

This document describes the **MC146818 CMOS Real-Time Clock driver (`rtc.rs`)**, proleptic Gregorian calendar arithmetic, `SYS_GET_DATETIME` system call, and persistent **FAT directory timestamps** implemented from scratch in **Phase 7B**.

## 1. MC146818 CMOS / RTC Driver (`kernel/src/drivers/rtc.rs`)

- **Lockless Double-Read Stabilization:** Polls `Status Register A` (`0x0A`) until `UIP` (`bit 7`) clears and repeats register reads (`0x00` seconds through `0x32` century) until two consecutive snapshots match identically, preventing rollover glitches.
- **BCD / Binary & 12h / 24h Decoding:** Inspects `Status Register B` (`0x0B`) to normalize BCD or binary fields and 12-hour `PM` (`0x80`) flags into canonical 24-hour UTC.
- **Zero-I/O Monotonic Wall-Clock Anchor:** Anchors the hardware UTC Unix epoch (`i64`) against `100 Hz` PIT ticks at boot so per-frame UI rendering and VFS writes compute exact wall-clock time in nanoseconds with zero `0x70/0x71` VM-exits.
- **Persistent Timezone (`/Data/System/clock.cfg`):** Defaults to `UTC+03:00` (`+180` mins); `tz` updates persist across reboots in `/Data/System/clock.cfg`.

## 2. Real FAT16 / FAT32 File Timestamps (`kernel/src/fs/fat.rs`)

- Encodes live `RtcDateTime` creation (`14..18`) and last-write (`22..26`) 16-bit FAT date/time words on every `write_file` and `create_dir` operation.
- Exposed via `fs::modified_timestamp`, the `stat <path>` shell command, and the **File Manager** inspector bar.

## 3. `SYS_GET_DATETIME` Syscall & Desktop Integration

- **`SYS_GET_DATETIME (12)`:** Exposes `artan_shared::RtcDateTime` to `Ring 3` ELF64 applications via `libartan::datetime()`.
- **Updated `Ring 3` Apps:** `note.elf` stamps persistent notes in `/Artan/Users/notes.txt` with real `[YYYY-MM-DD HH:MM:SS]` calendar timestamps, and `sysinfo.elf` reports live wall-clock date/time.
- **Artan UI Top Bar Clock Pill:** Displays a live frosted weekday, date, and clock pill (`Paz 06.12.2026  15:00:xx`) in the top-right corner.
