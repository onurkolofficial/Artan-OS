# Phase 16: True SMP, APIC/HPET, USB xHCI/HID, NVMe/ATA-IDE, Multi-Resolution & DMA Audio

This document covers the bare-metal hardware and hypervisor drivers delivered across **Phases 16A–16D**: true multi-core SMP with Local APIC/I/O APIC/HPET, USB 3.x xHCI/HID (`USB Tablet` & Keyboard), PCIe NVMe + Legacy ATA/IDE + full GPT/FAT32 storage, Dirty-Rect + runtime multi-resolution modesetting, and Intel HDA / AC'97 DMA PCM audio.

## 1. Phase 16A — True Multi-Core SMP, Local APIC, I/O APIC & HPET
- **ACPI MADT & HPET Discovery (`kernel/src/drivers/cpu.rs`):** Parses `RSDP -> XSDT/RSDT -> MADT ("APIC")` to collect all logical Local APIC IDs (Type 0), I/O APIC base (Type 1), ISA Interrupt Source Overrides (`ISO`, Type 2), 64-bit LAPIC overrides (Type 5), and the ACPI `"HPET"` table.
- **High Precision Event Timer (`kernel/src/drivers/apic.rs`):** Maps and enables the 64-bit HPET main counter (`~100 MHz`, `10 ns` resolution) for monotonic nanosecond timestamps (`hpet_ns()`) and microsecond delays (`delay_us()`, with silent PIT Ch2 fallback).
- **Local APIC & I/O APIC Transition (`apic.rs`, `pic.rs`, `idt.rs`):**
  - Masks the legacy dual 8259A PIC completely (`pic::disable_for_apic()`).
  - Routes ISA PS/2 Keyboard (`IRQ1 -> Vector 33`) and PS/2 Mouse (`IRQ12 -> Vector 44`) through the I/O APIC to the BSP Local APIC while honoring ACPI MADT polarity/trigger overrides.
  - Calibrates the BSP Local APIC Timer over a `10 ms` HPET reference window and starts periodic `100 Hz` ticks on `Vector 32`, replacing legacy 8254 PIT `IRQ0`.
- **True Multi-Core AP Bring-Up (`INIT-SIPI-SIPI` + `0x8000` Trampoline):**
  - Wakes every ACPI MADT Application Processor via a 16-bit Real -> 32-bit Protected -> 64-bit Long Mode trampoline copied to physical page `0x8000`.
  - Provisions each core with its own 64-bit GDT, 64-bit TSS, 8 KiB `#DF` IST1 stack (`gdt::init_ap`), 16 KiB kernel stack, per-CPU periodic Local APIC timer (`Vector 253`), and IPI wakeup handler (`Vector 254`).
  - Unmaps the temporary `0x8000` identity page (`vmm::clear_low_identity()`) and runs a boot-time parallel IPI self-test verifying every online AP executes work concurrently (`cpuinfo`, `smp`, `smp ping`).

## 2. Phase 16B — USB 3.x xHCI Host Controller & USB HID (`USB Tablet` + Keyboard/Mouse)
- **`kernel/src/drivers/usb_xhci.rs`:** Full xHCI 1.x controller driver: PCI `0C:03:30` BAR0 (`64 KiB`), BIOS-to-OS `USBLEGSUP` handoff, `HCRST` reset, `CSZ` 32/64B context detection, Scratchpad/DCBAA, 256-TRB Command/Event Rings + ERST, Root Hub port resets, `Enable Slot`, `Address Device`, EP0 control transfers (`GET_DESCRIPTOR`, `SET_CONFIGURATION`, `SET_PROTOCOL`, `SET_IDLE`), and Interrupt IN endpoints (`Configure Endpoint`).
- **Live HID Report Descriptor Parser:** Automatically detects Absolute (`0..32767`) vs Relative pointers, bit offsets/widths, buttons, Report IDs, and scroll wheels across QEMU `usb-tablet` (`0627:0001`), VirtualBox USB Tablet (`80EE:0021`), USB mice, and USB keyboards.
- **Seamless Input Routing (`mouse.rs`, `keyboard.rs`, `ui/mod.rs`, `recovery.rs`):** Uncaptured seamless absolute tracking (`mouse::inject_absolute`), USB HID keyboard translation through active TR-Q / TR-F / US layouts (`keyboard::inject_usb_hid_report`), `usb` CLI command, Device Manager inventory, and default QEMU `-device usb-tablet -device usb-kbd` in `scripts/build.ps1`.

## 3. Phase 16C — PCIe NVMe I/O, Legacy ATA/IDE PIO, Unified Block Backend & Full GPT / FAT32
- **PCIe NVMe 1.x Driver (`kernel/src/drivers/nvme.rs`):** PCI `01:08:02` BAR0 (`16 KiB`), Admin & I/O Submission/Completion Queues (`ASQ`/`ACQ`/`IOSQ`/`IOCQ`), Doorbell signaling, `Identify Controller (CNS=1)`, `Identify Namespace 1 (CNS=0)`, transparent 512 B & 4096 B native LBA handling, and hardware NVM `Read (0x02)` / `Write (0x01)` / `Flush (0x00)` DMA transfers.
- **Legacy ATA / PIIX4 IDE PIO Driver (`kernel/src/drivers/ata_ide.rs`, `io.rs`):** Primary (`0x1F0/0x3F6`) and Secondary (`0x170/0x376`) Master/Slave probing (skipping floating buses and ATAPI optical drives), 16-bit `inw`/`outw` PIO LBA28/LBA48 read/write/flush — compatible with VirtualBox default PIIX4 IDE disks.
- **Unified Root Block Backend (`ahci.rs`, `drivers/mod.rs`, `fs/mod.rs`, `storage.rs`):** Automatic priority root resolution (`AHCI SATA -> PCIe NVMe -> Legacy ATA/IDE -> Live ISO RAM-Disk`), automatic fallback across unformatted drives to secondary disks or Live ISO RAM-Disk, and live 128-entry GPT/MBR inspection across every physical disk (`storage`, `disk`).
- **Full 128-Entry GPT & `> 2 GiB` FAT32 Hardening (`kernel/src/fs/fat.rs`):** Full LBA 1 `"EFI PART"` 128-entry GPT scanner (prioritizing `ARTAN*`, Basic Data, and ESP partitions), 64-bit LBA arithmetic throughout, `O(1)` FAT32 `FSInfo` read & flush sync, and raised `32 MiB` single-file R/W limit.

## 4. Phase 16D — Dirty-Rect Compositor, Multi-Resolution Modesetting & Hardware DMA Audio
- **Dirty-Rect Partial Blitting & 64-Bit Diff (`compositor.rs`):** Zero-alloc 16-rect `DirtyRegion` coalescing, 64-bit (`u64`) two-pixel VRAM diff scanner, localized `O(1)` cursor & clock-bar repaints (`render_clock_bar_only`), and `perf [dirty on|off]` telemetry.
- **Runtime Multi-Resolution Display Modesetting (`display.rs`, `gpu.rs`, `compositor.rs`, `desktop.rs`):**
  - **Bochs VBE/BGA (`0x01CE`/`0x01CF`)** — QEMU Standard VGA (`1234:1111`) and VirtualBox VBoxVGA/VBoxSVGA (`80EE:BEEF`).
  - **VMware SVGA II (`15AD:0405`)** — VirtualBox VMSVGA and VMware.
  - Dynamic runtime switching (`1024×768`, `1280×720`, `1600×900`, `1920×1080`) with safe offscreen buffer reallocation (`Compositor::resize`), desktop re-layout (`ArtanDesktop::resize`), updated pointer bounds, `/Data/System/display.cfg` persistence, and `display mode <WxH>`.
- **Intel HDA & AC'97 Hardware DMA PCM Audio (`kernel/src/drivers/audio.rs`):**
  - **Intel HD Audio (`04:03`):** `GCTL.CRST` reset, `STATESTS` codec discovery, fast Immediate Command (`ICW/IRR/ICS`) + CORB/RIRB fallback for AFG/DAC/Pin setup, and 4-entry BDL (`16 KiB` ring) `48 kHz 16-bit Stereo` Bus-Master DMA playback.
  - **Intel AC'97 (`04:01`):** `NAMBAR` mixer unmute and `NABMBAR` 4-entry PCM Out BDL DMA streaming (VirtualBox default ICH AC'97 compatible).
  - **Multi-Format Kernel Audio Codec Engine (`kernel/src/audio/{mod,wav,flac,pcm_containers,mp3,ogg,containers}.rs`):**
    - **Playable Decoders (pure-integer 48 kHz Stereo linear-interpolation resampler -> HDA/AC'97 DMA):** `.wav` (8/16/24/32-bit PCM, IEEE Float32, G.711 A-Law / u-Law, IMA ADPCM + `LIST/INFO`), **`.flac`** (full lossless decoder: `CONSTANT`, `VERBATIM`, `FIXED 0..4`, `LPC 1..32`, Rice/Rice2, Mid/Side stereo + `VORBIS_COMMENT`), `.aiff`/`.aif` (big-endian PCM + 80-bit IEEE extended rate), `.au`/`.snd`, `.artau` (Artan native PCM16 / 4:1 IMA-ADPCM), and **Ogg-FLAC** (`.ogg`/`.oga`).
    - **Full Metadata & Tag Probers:** `.mp3`/`.mp2` (ID3v2.2/2.3/2.4 + ID3v1 + MPEG-1/2/2.5 + Xing/Info/VBRI VBR), `.ogg`/`.oga` (Ogg Vorbis + Vorbis Comments + granule duration), `.opus` (`OpusHead` + `OpusTags` + 48 kHz granule duration), `.m4a` (ISO BMFF `mvhd`/`stsd`), and `.aac` (ADTS).
    - **Syscall, SDK & Desktop Integration:** `SYS_AUDIO_OP (47)` (`audio_op::{PROBE, PLAY_FILE, PLAY_TONE}`), `libartan::{is_audio_extension, audio_probe, audio_play_file, audio_play_tone}`, `/Artan/Users/<user>/Music`, File Manager `[AUD]` badges + direct click playback/probing, Spotlight audio indexing, and `audio [0..100 | mute | chime | tone <hz> <ms> | info <file> | play <file> | formats]`.

## 5. Phase 25A & 25B — True Multi-Core AP Scheduling, USB BOT/SCSI Mass Storage & Real ACPI AML
- **True Multi-Core AP Task Scheduling (Phase 25A):** Builds on Phase 16A AP bring-up with per-CPU runqueues, Chase-Lev work stealing, idle-AP IPI wakeup, and `TASK_STACK_BUSY` safe stack handoff so Ring 3/0 tasks run concurrently across all online cores.
- **Hot-Plug USB Mass Storage (BOT/SCSI), Slot Reclamation & UAC/UVC Discovery (Phase 25B):** `usb_xhci.rs` and `usb_xhci.artdrv` implement xHCI Bulk-Only Transport + SCSI (`INQUIRY`, `READ CAPACITY(10)`, `READ(10)`, `WRITE(10)`, `SYNCHRONIZE CACHE(10)`), hot-plug `/Volumes/<label>` auto-mounting (`DiskKind::Usb(0..7)`), Safe Eject (`eject` CLI & File Manager sidebar), USB Audio (UAC) / USB Video (UVC) class discovery, and clean hot-unplug reclamation issuing xHCI **`Disable Slot` (TRB Type 10)**, clearing `DCBAA[slot_id]`, and releasing per-port device/input/EP0 DMA buffers (`ActiveSlotResources`).
- **Real ACPI AML Bytecode Parser (`kernel/src/drivers/acpi_aml.rs`):** Walks ACPI `DSDT`, `SSDT`, and `ECDT` tables to evaluate `_BIF`, `_BST`, `_PSR`, `_TMP`, and `_CRT` methods for live battery, AC adapter, and thermal zone telemetry (`acpi`, `thermal`, `power` commands).

## 6. GPS / GNSS & Location Services (`kernel/src/drivers/location.rs`)
- **Multi-Source Provider Architecture (`Auto`, `NMEA Serial`, `Simulated`):**
  - Polls standard **NMEA-0183** serial GNSS streams (`$GPGGA`/`$GNGGA` and `$GPRMC`/`$GNRMC`) on `COM2` (`0x2F8`) and `COM3` (`0x3E8`) using pure-integer fixed-point microdegree (`10^-6` deg) and decimeter altitude parsing — zero floating-point arithmetic.
  - Supports deterministic simulated city presets (`istanbul`, `ankara`, `izmir`, `london`, `tokyo`, `newyork`) and custom coordinates persisted in `/Data/System/location.cfg` for hypervisor/QEMU development.
- **Per-App Privacy & Syscall API (`SYS_LOCATION_OP = 57`):**
  - Exposes `location_op::{GET_FIX, STATUS, SET_CONFIG, SET_APP_PERM, LIST_APP_PERMS}` alongside `libartan::{location_get_fix, location_status}` and `location` shell subcommands.
  - Enforces per-app location access rules persisted in `/Data/System/location_perms.cfg`, records the most recent accessing application (`last_access_app`), redacts coordinates in `SYS_SYS_CONFIG` for unauthorized apps, and surfaces a live Location pin indicator in the Quick Settings capsule whenever Location Services are active.
