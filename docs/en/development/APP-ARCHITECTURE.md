# Artan OS Standalone Application Architecture

All Artan OS user and system applications run as **isolated Ring 3 (`CPL = 3`) processes** with private 4-level `CR3` page tables, dynamic `SYS_BRK` heaps, and Shared-Memory (`SHM`) Window Server compositing.

---

## 1. Two-Tier Crash Protection Model

1. **Tier 1 — Ring 0 Kernel Recovery Screen (`kernel/src/crash.rs`):**
   - Zero-allocation, lock-free direct GOP VRAM recovery screen shown on fatal kernel panics or Ring 0 CPU exceptions, with COM1 serial traces and raw PS/2 `[R] Reboot` / `[S] Power Off`.
2. **Tier 2 — Ring 3 Application Fault Isolation & Feedback:**
   - Any hardware fault (`#PF`, `#GP`, `#DE`, `#UD`, etc.) or Rust `panic!` (`SYS_REPORT_CRASH`) in a Ring 3 `.artapp` terminates **only** that process.
   - Its `CR3`, heap pages, SHM framebuffer, and desktop window are automatically reclaimed with zero leaks.
   - A structured crash report is persisted to `/Data/Logs/System/crash_pid<N>_<ticks>.log` and mirrored into `/Data/Logs/{app.id}/log.txt`.
   - The Artan 1.0 **Crash Feedback Dialog** presents the cause, faulting address/message, log path, and one-click **Restart** or **Close**.

Verify crash isolation live anytime with:
```text
crashtest pf       # Hardware #PF Page Fault at 0xDEADBEE0
crashtest div0     # Hardware #DE Divide Error
crashtest panic    # Rust panic! reported via SYS_REPORT_CRASH
crashes            # List saved crash* reports in /Data/Logs/System
```

---

## 2. Standard Modular Application Directory Layout

Reference implementation: [`apps/artan_calculator/`](../../../apps/artan_calculator/)

```text
apps/artan_<name>/
├── .cargo/config.toml        # Links with ../../sdk/libartan/linker.ld
├── Cargo.toml                # Pure #![no_std], depends only on libartan & libartan-ui
├── app.manifest              # .artapp package metadata
├── assets/
│   └── icon.png              # 48x48 RGBA PNG icon embedded into .artapp
├── locales/
│   ├── en.cfg
│   └── tr.cfg
└── src/
    ├── main.rs               # libartan::entry_point!(app::MyApp::run)
    ├── app.rs                # Bootstrap & AppSettings persistence
    ├── window.rs             # libartan_ui::AppHandler lifecycle & event routing
    ├── core/                 # Pure domain logic (UI-independent)
    ├── controllers/          # Mediates Views <-> Core <-> Data
    ├── views/                # Modular UI views rendered on Canvas
    ├── layouts/              # Responsive geometry for arbitrary window sizes
    └── data/                 # Persistent app storage under /Data/Apps/{app.id}/ (logs in /Data/Logs/{app.id}/log.txt)
```

---

## 3. Window Server SHM Pipeline

```text
Ring 3 App (.artapp)                   Kernel Window Server (PID 0)
────────────────────                   ────────────────────────────
SYS_SHM_CREATE(w*h*4)  ──────────────► Allocates 4 KiB frames in SHM_TABLE
SYS_SHM_MAP(shm_id)    ──────────────► Maps into app's private CR3
SYS_WIN_CREATE(&desc)  ──────────────► Spawns RemoteWindowApp (Artan 1.0 chrome)
Canvas draws ARGB32
SYS_WIN_PRESENT(...)   ──────────────► Copies via HHDM & alpha-blends over frosted glass
SYS_WIN_POLL_EVENT()   ◄────────────── Delivers Mouse, Key, Resize, Theme & Close events
```

Leaving pixels `Color::TRANSPARENT` (`alpha == 0`) lets Artan 1.0's live frosted-glass window blur shine directly behind Ring 3 application widgets.
