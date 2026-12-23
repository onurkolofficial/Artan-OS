# Artan OS Native Application Container Specification (`*.artapp` v1)

Artan OS packages every standalone Ring 3 application as a **single-file, CRC32-verified binary container** (`*.artapp`), inspired by `.exe` / `.deb` workflows while staying 100% self-contained for bare-metal `#![no_std]` systems.

---

## 1. Binary Container Layout (Little-Endian)

Defined identically in [`shared/src/artapp.rs`](../../../shared/src/artapp.rs), [`tools/artapp-pack`](../../../tools/artapp-pack/src/main.rs), and [`scripts/dotnet/ArtAppPacker.cs`](../../../scripts/dotnet/ArtAppPacker.cs):

```text
Offset 0x00   ArtAppHeader (32 bytes)
Offset 0x20   ArtAppSection[0 .. section_count - 1] (32 bytes each)
Aligned 8B    Section Payloads (Manifest, ELF64, IconPNG, Assets, Locales)
```

### `ArtAppHeader` (32 bytes)

| Field | Type | Offset | Description |
| :--- | :--- | :--- | :--- |
| `magic` | `[u8; 8]` | `0x00` | `"ARTAPP\0\x01"` |
| `version` | `u16` | `0x08` | Schema version (`1`) |
| `arch` | `u16` | `0x0A` | Target ISA (`1` = `x86_64`) |
| `section_count` | `u32` | `0x0C` | Number of section directory entries (`1..=32`) |
| `total_size` | `u64` | `0x10` | Exact expected package size in bytes |
| `payload_crc32` | `u32` | `0x18` | IEEE 802.3 CRC32 over bytes `[32 .. total_size]` |
| `flags` | `u32` | `0x1C` | Bit 0 (`ARTAPP_FLAG_INSTALLER = 1`): Self-extracting Setup Installer package |

### `ArtAppSection` (32 bytes)

| Field | Type | Offset | Description |
| :--- | :--- | :--- | :--- |
| `kind` | `u16` | `0x00` | `1=Manifest`, `2=ELF64`, `3=IconPNG`, `4=Assets`, `5=Locales`, `6=InstallPkg` |
| `flags` | `u16` | `0x02` | Reserved (`0`) |
| `reserved` | `u32` | `0x04` | Reserved (`0`) |
| `offset` | `u64` | `0x08` | Byte offset from start of file (8-byte aligned) |
| `length` | `u64` | `0x10` | Payload byte length |
| `crc32` | `u32` | `0x18` | IEEE 802.3 CRC32 of section payload |
| `_pad` | `u32` | `0x1C` | Padding (`0`) |

---

## 2. Manifest Format (`app.manifest`)

Stored as UTF-8 `key=value` text inside `SECTION_MANIFEST`:

```ini
id=artan.calculator
name=Calculator
name_key=calc.title
version=1.0.0
category=Utilities
author=Artan OS Team
description=Precision desktop calculator with persistent history
description_key=calc.description
entry=calculator
min_os_version=1.0
icon=assets/icon.png
permissions=storage.appdata
```

> `name_key` and `description_key` are optional `.artloc` keys resolved live by Desktop Shortcuts and the Start Menu from the package's embedded `Locales` section (or `/System/Languages/*.artloc`). Third-party packages without explicit `name_key` may also define `[app]\nname=...` and `[app]\ndescription=...` inside their `.artloc` bundle.

---

## 3. Packing & Inspecting Packages

### Windows (Zero-Dependency PowerShell SDK Script)
```powershell
.\scripts\build-app.ps1 apps\artan_calculator
.\scripts\build-app.ps1 apps\artan_calculator -Release
.\scripts\build-app.ps1 apps\artan_calculator -Release -Installer   # Generates calculator-setup.artapp
```

### Cross-Platform Rust CLI (`tools/artapp-pack`)
```bash
artapp-pack pack --manifest app.manifest --elf target/user/x86_64-unknown-none/release/calculator --icon assets/icon.png --locales locales --out calculator.artapp
artapp-pack pack --installer --manifest app.manifest --payload calculator.artapp --icon assets/icon.png --out calculator-setup.artapp
artapp-pack inspect calculator-setup.artapp
```

### Embedded `.artloc` Locales Section (`section_kind::LOCALES = 5`)
When an application directory contains a `locales/` folder with `*.artloc` files (e.g. `locales/en-US.artloc`, `locales/tr-TR.artloc`), `build-app.ps1`, `build.ps1`, and `artapp-pack --locales` automatically concatenate them with `@@locale=<code>` headers into `section_kind::LOCALES`. At runtime, `libartan::locale::LocaleCatalog::for_current_app(...)` extracts the active locale block via `SYS_GET_EXEC_PATH` and falls back cleanly to system `/System/Languages/*.artloc` keys.

### Inside Artan OS Terminal & GUI
```text
artapp list
artapp info calculator
artapp install /Artan/Users/calculator-setup.artapp
run /Artan/Users/calculator-setup.artapp   # Opens graphical Artan App Installer Wizard
run /Artan/Apps/calculator.artapp
```
