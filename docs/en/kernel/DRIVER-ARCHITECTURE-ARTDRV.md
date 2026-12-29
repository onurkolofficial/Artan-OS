# Phase 21 — Modular `.artdrv` Driver Architecture, Kernel Driver Manager & Driver SDK

In this phase, Artan OS introduces a crash-isolated, CRC32 + RFC 8032 Ed25519 signed **`.artdrv`** modular driver architecture and official **`sdk/libartan-drv`** SDK supporting **Official System Drivers** (`/System/Drivers/*.artdrv`), **future first-party drivers**, and **3rd-Party Vendor Drivers** (`/Artan/Drivers/*.artdrv`).

## 1. Three-Tier Driver Architecture
1. **Core Boot Drivers (Ring 0):** Boot-critical interrupt/SMP (`APIC/HPET`), PCI bus, root storage (`AHCI`/`NVMe`/`ATA-IDE`), GOP display, and `xHCI`/`PS2` input drivers remain resident in `/Boot/kernel.elf`.
2. **Official System `.artdrv` Drivers (`/System/Drivers/*.artdrv`):** Tagged `ARTDRV_FLAG_SYSTEM`, executing in isolated Ring 3 address spaces hardened with ASLR, 4 KiB Hardware Stack Guard Pages, and strict `W^X`.
3. **3rd-Party Vendor `.artdrv` Drivers (`/Artan/Drivers/*.artdrv`):** Tagged `ARTDRV_FLAG_THIRD_PARTY` with strict manifest-scoped least-privilege hardware grants. A crashing driver cannot panic the kernel and all DMA/MMIO grants are automatically reclaimed.

## 2. `.artdrv` Single-File Binary Container & Ed25519 Trust
- **Container ABI (`shared/src/artdrv.rs`):** `ARTDRV\0\x01` magic header, ABI version `1`, IEEE 802.3 CRC32 payload integrity, and 8-byte aligned sections (`MANIFEST`, `ELF64`, `FIRMWARE`, `CONFIG`, `SIGNATURE`).
- **Cryptographic Trust (`kernel/src/crypto/pkg_sign.rs`):** Domain-separated (`ARTDRV-ED25519-V1\0`) RFC 8032 Ed25519 signing/verification supporting the official Artan root key and trusted 3rd-party vendor keys in `/Data/System/trusted_keys.cfg`. Tampered signatures are unconditionally rejected.

## 3. Kernel Driver Manager & Hardware Sandbox (`SYS_DRV_OP = 51`)
- **`kernel/src/drivers/artdrv.rs`:** Scans `/System/Drivers` and `/Artan/Drivers` during boot and auto-loads trusted `autoload=true` drivers matching present hardware (`init_and_autoload`).
- **Per-PID Least-Privilege Hardware Grants (`DriverGrant`):**
  - **PCI Matching & Header Protection (`pci_match`):** Only devices matching `VVVV:DDDD`, `VVVV:*`, or `class:CC:SS` rules are exposed to `CFG_READ`/`CFG_WRITE`/`ENABLE_BUSMASTER`. All `0xCF8`/`0xCFC` PCI config accesses are serialized under `PCI_CFG_LOCK` (`kernel/src/drivers/pci.rs`), and `op_pci_cfg_write` blocks Ring 3 writes to standard PCI header/BAR registers (`0x00..=0x3F`).
  - **BAR MMIO Mapping (`MAP_BAR`):** Only manifest-approved `mmio_bars` indices can be mapped UC/NX into the driver's address space (`current_task_map_phys_region`), using exact hardware BAR sizes probed via `probe_bar_size`.
  - **Contiguous `< 4 GiB` DMA Buffers (`DMA_ALLOC`/`DMA_FREE`):** Zeroed low-memory contiguous DMA allocations capped by `dma_max_kib`; on exit or crash (`on_pid_exit`), the kernel first clears PCI **Bus Master (bit 2)** on all granted devices to halt in-flight DMA before freeing DMA frames.
  - **I/O Port Whitelisting (`IO_READ`/`IO_WRITE`):** Any access outside manifest `io_ports` is denied with an `[ARTDRV-SEC]` audit log.
  - **Embedded Firmware (`GET_FIRMWARE`):** Verified `FIRMWARE` section payloads delivered directly to the owning driver.

## 4. Official Driver SDK (`sdk/libartan-drv`) & Official System / 3rd-Party `.artdrv` Drivers
- **`sdk/libartan-drv`:** High-level `ArtanDriver` lifecycle trait (`on_probe`, `on_start`, `on_poll`, `on_stop`), `DriverContext`, `MmioRegion`, RAII `DmaBuffer`, `driver_main!`, `list_drivers()`, and kernel Class Bridge APIs (`PUBLISH_STATE`, `POLL_WORK`, `COMPLETE_WORK`, `GET_PCI_IO_BAR`).
- **10 Hybrid-Model System Drivers + Platform Telemetry = 11 Official System Drivers (`/System/Drivers/`):**
  - `bluetooth.artdrv` (`artan.drv.bluetooth`): PCI Wireless HCI (`0D:11`) & virtual Bluetooth controller stack.
  - `battery.artdrv` (`artan.drv.battery`): ACPI Embedded Controller (`0x0062`/`0x0066`) power & battery telemetry bridged with the kernel's real **ACPI AML** (`DSDT`/`SSDT`/`ECDT`, `_BIF`/`_BST`/`_PSR`/`_TMP`/`_CRT`) evaluator.
  - `gpu.artdrv` (`artan.drv.gpu`): PCI class `0x03:*` display/GPU discovery & BAR0 VRAM inventory.
  - `display_modeset.artdrv` (`artan.drv.display_modeset`): Bochs VBE/BGA (`0x01CE`–`0x01D0`) & VMware SVGA II (`15AD:0405`, `pci_io_bars=0`) live resolution modesetting (UEFI GOP stays resident in Ring 0).
  - `audio_hda.artdrv` (`artan.drv.audio_hda`, `dma_max_kib=192`): Asynchronous 48 kHz 16-bit stereo Bus-Master DMA audio for Intel HDA (`04:03` with AFG DAC/ADC/Speaker/Headphone/Mic pin probing, `0xF0900` live jack sense polling, output routing, and Input Stream 0 16 kHz mic DMA capture) and AC'97 (`04:01`), bridged to the kernel's 8-channel per-app software PCM mixer (falls back to PC Speaker if stopped).
  - `camera_uvc.artdrv` (`artan.drv.camera_uvc`, `drv_class::CAMERA = 12`): UVC / virtual camera capture driver streaming live RGB frames over the `64 KiB` (`65_536`-byte) `COMPLETE_WORK` class bridge into `/System/Apps/camera.artapp` (PNG photo & AVI video) and driving the panel camera privacy indicator.
  - `net_e1000.artdrv`, `net_virtio.artdrv`, `net_rtl81xx.artdrv`: Ring 3 DMA Ethernet NIC drivers for Intel `e1000`, VirtIO-Net Split Virtqueues, and Realtek `RTL8139`/`RTL8169`/`RTL8168` bridged to the kernel TCP/IP/TLS 1.3 stack.
  - `usb_xhci.artdrv` (`artan.drv.usb_xhci`): USB 3.x xHCI Host Controller, live HID Report Descriptor parser (Keyboard with `KEY_QUEUE_LOCK` MPSC race protection alongside PS/2 `IRQ1` in `kernel/src/drivers/keyboard.rs`, Mouse, Seamless Absolute Tablet; PS/2 remains resident as fallback), **Phase 25B Bulk-Only Transport (BOT) + SCSI Mass Storage** (`INQUIRY`, `READ CAPACITY(10)`, `READ(10)`, `WRITE(10)`, `SYNCHRONIZE CACHE(10)`) with `/Volumes/<label>` hot-plug mounting & `eject`, plus USB Audio (UAC) / USB Video (UVC) class discovery.
  - `sys_telemetry.artdrv` (`artan.drv.sys_telemetry`): PCI Host Bridge (`class:06:00`), `< 4 GiB` DMA allocation, and embedded `assets/telemetry.fw` firmware verification.
- **System Service Protection & Service Manager:** The kernel (`kill_pid_checked` / `SYSCALL_ERR_PROTECTED`) blocks raw process termination of `.artdrv` driver services and emits a live security warning toast. **System Monitor (`monitor.artapp`)** displays `[SVC]` protection warnings in the Processes tab and provides a dedicated **Services** tab (`Start`, `Stop`, `Restart`) alongside the `service <list|start|stop|restart>` shell CLI.
- **3rd-Party Vendor Driver (`/Artan/Drivers/sample_vendor_gpu.artdrv`):** PCI GPU `BAR0` MMIO mapping & unauthorized port `0x03F8` sandbox denial self-check.
- **Removed Static `loaded.txt`:** Replaced the legacy static `/System/Drivers/loaded.txt` list with live discovery of `/System/Drivers/*.artdrv` and `drv list`.

## 5. Cross-Platform Tooling & Runtime CLI
- **Bit-Identical Packagers:** Zero-dependency `scripts/lib/artdrv_packer.py` and `scripts/dotnet/ArtDrvPacker.cs`, standalone `scripts/build-drv.{py,ps1,bat,sh}` (`--system`, `--third-party`, `--firmware`, `--key`, `--unsigned`), and automatic staging in `scripts/build.py` and `scripts/build.ps1`.
- **Shell CLI & UI Integration:** `drv list`, `drv info`, `drv verify`, `drv load [--allow-unsigned]`, `drv unload`, `drv install`, `drv scan`; live display in **Device Manager** (`devices.artapp`) and `.artdrv` recognition in **File Manager**.
- **Developer Guide:** [`docs/en/sdk/DRIVER-SDK-GUIDE.md`](../sdk/DRIVER-SDK-GUIDE.md).
