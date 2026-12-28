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
   - The Artan **Crash Feedback Dialog** presents the cause, faulting address/message, log path, and one-click **Restart** or **Close**.

Verify crash isolation live anytime with:
```text
crashtest pf       # Hardware #PF Page Fault at 0xDEADBEE0
crashtest div0     # Hardware #DE Divide Error
crashtest panic    # Rust panic! reported via SYS_REPORT_CRASH
crashes            # List saved crash* reports in /Data/Logs/System
```

---

## 2. Standard Artan MVC Application Directory Layout

Reference implementations: [`apps/artan_calculator/`](../../../apps/artan_calculator/), [`apps/artan_notepad/`](../../../apps/artan_notepad/), and [`docs/en/sdk/MVC-ARCHITECTURE.md`](../sdk/MVC-ARCHITECTURE.md)

```text
apps/artan_<name>/
├── .cargo/config.toml        # Links with ../../sdk/libartan/linker.ld
├── Cargo.toml                # Pure #![no_std], depends only on libartan & libartan-ui
├── app.manifest              # .artapp package metadata
├── assets/
│   └── icon.png              # 48x48 RGBA PNG icon embedded into .artapp
├── locales/
│   ├── en-US.artloc          # English .artloc catalog
│   └── tr-TR.artloc          # Turkish .artloc catalog
└── src/
    ├── main.rs               # Minimal root: module wiring + libartan::entry_point!(app::run)
    ├── app.rs                # Window state, libartan_ui::AppHandler lifecycle & run()
    ├── id.rs                 # Compile-time UI IDs (artan_ids! -> getById(id::...) / getById("..."))
    ├── data/                 # Persistent app storage under /Data/Apps/{app.id}/ & service adapters
    ├── models/               # Pure domain state, value types, and AppRoute enums
    ├── layouts/              # Responsive integer geometry + ViewTree registration
    ├── controllers/          # Event handling, shortcuts, commands & state mutations
    └── views/                # Modular UI views rendered on Canvas via ViewTree::rectOf
```

Scaffold a new project in this layout anytime with `python scripts/new-app.py <name> --layout csd|tabs|sidebar|split|cli`.

---

## 3. Window Server SHM Pipeline

```text
Ring 3 App (.artapp)                   Kernel Window Server (PID 0)
────────────────────                   ────────────────────────────
SYS_SHM_CREATE(w*h*4)  ──────────────► Allocates 4 KiB frames in SHM_TABLE
SYS_SHM_MAP(shm_id)    ──────────────► Maps into app's private CR3
SYS_WIN_CREATE(&desc)  ──────────────► Spawns RemoteWindowApp (Artan chrome)
Canvas draws ARGB32
SYS_WIN_PRESENT(...)   ──────────────► Copies via HHDM & alpha-blends over frosted glass
SYS_WIN_POLL_EVENT()   ◄────────────── Delivers Mouse, Key, Resize, Theme & Close events
```

Leaving pixels `Color::TRANSPARENT` (`alpha == 0`) lets Artan's live frosted-glass window blur shine directly behind Ring 3 application widgets.
