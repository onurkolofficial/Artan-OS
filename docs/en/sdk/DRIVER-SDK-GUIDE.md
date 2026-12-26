# Artan OS Modular Driver SDK & `.artdrv` Developer Guide

Artan OS supports **three driver tiers** under one unified architecture:

| Tier | Location | Isolation | Use Case |
| --- | --- | --- | --- |
| **Core Boot Drivers** | Built into `/Boot/kernel.elf` (Ring 0) | Kernel | Boot-critical interrupts (APIC/HPET), PCI bus, root storage (AHCI/NVMe/ATA), GOP display, xHCI/PS2 input |
| **Official System `.artdrv` Drivers** | `/System/Drivers/*.artdrv` | Isolated Ring 3 | Modular first-party drivers, platform telemetry, future hardware classes, hot-reloadable system drivers |
| **3rd-Party Vendor `.artdrv` Drivers** | `/Artan/Drivers/*.artdrv` | Isolated Ring 3 | Independent hardware vendor (IHV) and community drivers |

Every `.artdrv` driver runs in its own Ring 3 address space hardened with **ASLR**, **4 KiB Hardware Stack Guard Pages**, and strict **`W^X`**, so a driver bug or crash never panics the Artan OS kernel and all DMA/MMIO grants are reclaimed automatically.

---

## 1. Binary Container Format (`.artdrv`)

Defined in [`shared/src/artdrv.rs`](../../../shared/src/artdrv.rs):

- **Header (32 bytes):**
  - `magic`: `b"ARTDRV\0\x01"` (8 bytes)
  - `format_version`: `1` (`u16`)
  - `abi_version`: `1` (`u16`, must be `<= ARTDRV_ABI_VERSION`)
  - `section_count`: `u32`
  - `total_size`: `u64`
  - `payload_crc32`: IEEE 802.3 CRC32 over bytes `[32..total_size]`
  - `flags`: `ARTDRV_FLAG_SYSTEM (1<<0)`, `ARTDRV_FLAG_SIGNED (1<<1)`, `ARTDRV_FLAG_AUTOLOAD (1<<2)`, `ARTDRV_FLAG_THIRD_PARTY (1<<3)`
- **Section Directory (32 bytes × `section_count`):**
  - `1` (`MANIFEST`): UTF-8 `key=value` driver manifest & hardware grant requests
  - `2` (`ELF64`): Static `x86_64-unknown-none` Ring 3 ELF64 driver binary
  - `3` (`FIRMWARE`): Optional embedded device firmware binary (retrieved via `DriverContext::load_firmware()`)
  - `4` (`CONFIG`): Optional default configuration file
  - `7` (`SIGNATURE`): 96-byte `[Ed25519_PubKey(32) || Ed25519_Sig(64)]` over `SHA-256("ARTDRV-ED25519-V1\0" || non-signature sections)`

---

## 2. Manifest Schema (`driver.manifest`)

```ini
id=vendor.gpu.sample_probe
name=Vendor GPU Telemetry Driver (3rd-Party)
version=1.0.0.2701
vendor=Sample Graphics Vendor
class=display
bus=pci
pci_match=1234:1111,1AF4:1050,15AD:0405,80EE:BEEF
mmio_bars=0
io_ports=
dma_max_kib=16
autoload=true
api_version=1
min_os_version=1.0.0.2701
description=Reference 3rd-party .artdrv PCI display driver with BAR0 MMIO grant
```

### Supported `class=` Values (`drv_class` `0..=12`)
`generic`, `storage`, `network`, `display`, `audio`, `input`, `usb`, `bluetooth`, `power`, `sensor`, `virtual`, `camera` (`drv_class::CAMERA = 12`).

### Supported `pci_match=` Rules (comma-separated)
- Exact Vendor:Device: `1234:1111`, `8086:100E`
- Vendor wildcard: `1AF4:*`
- PCI Class & Subclass: `class:06:00` (Host Bridge), `class:03:*` (Any Display Controller)

### Hardware Grant Boundaries
The kernel enforces every hardware syscall (`SYS_DRV_OP = 51`) strictly against the manifest:
- **PCI access:** Only BDFs matching `pci_match` are visible or accessible via `pci_cfg_read` / `pci_cfg_write` / `pci_enable_busmaster`.
- **MMIO BAR mapping:** Only BAR indices declared in `mmio_bars` (e.g. `0,2`) can be mapped (UC/NX, max 256 KiB per call).
- **Contiguous DMA buffers:** Allocated physically `< 4 GiB`, zeroed, mapped UC/NX, capped by `dma_max_kib` (max 1024 KiB).
- **I/O Port ranges:** Only ports explicitly whitelisted in `io_ports` (e.g. `0x02F8-0x02FF,0x0378`) are permitted. Unauthorized access is denied with an `[ARTDRV-SEC]` audit log.
- **Class Bridge (`PUBLISH_STATE`, `POLL_WORK`, `COMPLETE_WORK`):** Enables Ring 3 drivers to push live telemetry/state and process kernel-dispatched work items with up to **`64 KiB` (`65_536` bytes)** per `COMPLETE_WORK` payload (used by `audio_hda.artdrv` for HDA jack sense + Input Stream 0 microphone capture and `camera_uvc.artdrv` for live video frame streaming).

---

## 3. Writing a Driver with `sdk/libartan-drv`

Create a standalone `#![no_std]` crate (see [`drivers/artan_drv_telemetry`](../../../drivers/artan_drv_telemetry) and [`drivers/artan_drv_vgpu_probe`](../../../drivers/artan_drv_vgpu_probe)):

```rust
#![no_std]
#![no_main]

extern crate alloc;
use alloc::format;
use libartan_drv::{
    drv_class, ArtanDriver, DmaBuffer, DriverContext, DrvPciDevice, MmioRegion, PollAction,
};

struct MyPciDriver {
    dev: Option<DrvPciDevice>,
    bar0: Option<MmioRegion>,
    dma: Option<DmaBuffer>,
}

impl ArtanDriver for MyPciDriver {
    const CLASS_ID: u32 = drv_class::DISPLAY;

    fn on_probe(&mut self, ctx: &mut DriverContext) -> Result<(), &'static str> {
        let devs = ctx.pci_devices();
        let d = devs.first().copied().ok_or("No matching PCI device")?;
        self.dev = Some(d);
        Ok(())
    }

    fn on_start(&mut self, ctx: &mut DriverContext) -> Result<(), &'static str> {
        let d = self.dev.ok_or("Missing device")?;
        let bus_addr = format!("{:02x}:{:02x}.{}", d.bus, d.device, d.function);
        ctx.register_device("My Vendor Hardware", Self::CLASS_ID, &bus_addr)?;
        self.bar0 = Some(ctx.map_pci_bar(d, 0, 4096)?);
        self.dma = Some(ctx.alloc_dma(4096)?);
        ctx.set_status("Online", 1);
        Ok(())
    }

    fn on_poll(&mut self, _ctx: &mut DriverContext) -> PollAction {
        PollAction::SleepMs(1000)
    }
}

libartan_drv::driver_main!(MyPciDriver { dev: None, bar0: None, dma: None });
```

---

## 4. Building, Signing & Installing `.artdrv` Packages

Use the zero-dependency cross-platform driver packager:

```bash
# Python 3 (Windows / Linux / macOS)
python3 scripts/build-drv.py drivers/artan_drv_vgpu_probe --release --third-party

# Custom 3rd-party Vendor Ed25519 Signing Key (64 hex chars = 32-byte seed)
python3 scripts/build-drv.py path/to/my_driver --release --third-party --key <64-hex-seed>

# Windows PowerShell (zero-Python via scripts/dotnet/ArtDrvPacker.cs)
.\scripts\build-drv.ps1 drivers\artan_drv_vgpu_probe -Release -ThirdParty

# Windows CMD / POSIX sh
scripts\build-drv.bat drivers\artan_drv_vgpu_probe --release --third-party
./scripts/build-drv.sh drivers/artan_drv_vgpu_probe --release --third-party
```

### Runtime Management in Artan OS Shell (`drv`)

```text
drv list                                  # List built-in Ring 0 + discovered/running .artdrv drivers
drv info artan.drv.sys_telemetry          # Inspect header, CRC32, Ed25519 trust, grants & matched PCI
drv verify /Artan/Drivers/my_drv.artdrv   # Verify CRC32 + Ed25519 signature
drv install /Artan/Users/artan/my.artdrv  # Install 3rd-party driver into /Artan/Drivers/ (Admin)
drv load vendor.gpu.sample_probe          # Dynamically load a driver (add --allow-unsigned for dev)
drv unload vendor.gpu.sample_probe        # Unload driver and reclaim all MMIO/DMA grants
drv scan                                  # Rescan /System/Drivers and /Artan/Drivers
```

To permanently trust a 3rd-party hardware vendor's public key on Artan OS:
```text
crypto trust <vendor_name> <64-hex-ed25519-pubkey>
```
