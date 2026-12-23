# Phase 17: Desktop Productivity Services, Video Engine & Artan Capture

This document details the Artan UI 1.5 desktop productivity services delivered in **Phases 17A–17E**: system clipboard & cross-app drag-and-drop, Notification Center & Toasts, Virtual Workspaces & Snap Layouts, Spotlight + multi-format video engine + floating **Artan Capture (`capture.artapp`)**, and `.artcut` bidirectional Desktop folder sync.

## 1. Phase 17A — System Clipboard & Cross-App Drag-and-Drop (DnD)
- **Kernel Clipboard (`kernel/src/ui/ipc.rs`, `SYS_CLIPBOARD_SET`/`GET`):** Unified 64 KiB UTF-8/file-path clipboard shared seamlessly between Ring 0 `TextBox` and Ring 3 `.artapp` apps (`Terminal`, `File Manager`, `Calculator`, `libartan::clipboard`) via `Ctrl+C`/`V`/`X` and the `clip` CLI command.
- **Cross-App Drag-and-Drop (`SYS_DND_BEGIN`, `SYS_DND_TAKE_DROP`):** Renders a floating frosted-glass drag badge next to the pointer and delivers dropped paths across windows (e.g., dragging a file from `File Manager` directly into `Artan Terminal`).

## 2. Phase 17B — Notification Center & Live Toast Banners
- **`kernel/src/ui/notifications.rs`:** Frosted-glass **Notification Center** drawer wired to the panel bell icon with live unread/Do Not Disturb (*DND*) indicators, source/timestamp metadata, per-item dismiss, and Clear All.
- **Live Toast Banners & SDK API:** Sliding corner Toast notifications with TTL progress bars; accessible to Ring 3 apps via `SYS_NOTIFY (44)`, `libartan::notify(...)`, and the `notify` shell command.

## 3. Phase 17C — Virtual Workspaces (`1–4`), Window Snapping & Snap Layouts Flyout
- **Virtual Workspaces (`panel.rs`, `desktop.rs`, `window.rs`):** Panel `( (1) 2 3 4 )` workspace capsule supporting clicks, scroll wheel, `Super/Alt+1..4`, `+Shift` window moves, occupied-workspace dots, and `ws` CLI commands.
- **Window Snapping (`SnapZone`) & Snap Layouts (`kernel/src/ui/snap_flyout.rs`):** Frosted edge/corner drag preview, `Super`/`Ctrl+Alt+Arrow` tiling shortcuts, Windows 11–style 2×2 **Maximize-Hover Snap Layouts Flyout** (`50/50`, `66/34`, `50/25/25`, 4-way grid), `PIN`-badged **Always on Top**, and titlebar right-click Window Actions (`snap` CLI).

## 4. Phase 17D — Spotlight, Native Video Engine & Artan Capture (`capture.artapp`)
- **Global Search (Spotlight):** Instant pure-integer expression evaluation in the Launcher search bar (`256*4` -> `= 1024`, Enter copies to clipboard + toast), quick system actions, and live user VFS file/video search.
- **Zero-Dependency PNG & JPEG Encoders (`kernel/src/image/{png_encode,jpeg_encode}.rs`):**
  - Pure-Rust RGB24 PNG encoder for screenshots.
  - Pure-integer ITU-T T.81 Baseline 4:2:0 JPEG encoder (8×8 DCT, standard Huffman tables) powering live screen recording.
- **Multi-Format Kernel Video Engine (`kernel/src/video/{mod,avi,y4m,containers}.rs`):**
  - Full RIFF `.avi` (`MJPG` muxer with `idx1` index + `MJPG`/`BI_RGB` demuxer), `.mjpeg`/`.mjpg`, `.y4m`, `.artvid`, plus `.mp4`/`.mov`/`.mkv`/`.webm` metadata probing.
  - Exposed to Ring 3 via `SYS_CAPTURE_CTL (45)`, `SYS_VIDEO_OP (46)`, and `Canvas::blit_argb32`.
- **Frameless Floating Artan Capture (`apps/artan_capture`, `/System/Apps/capture.artapp`):**
  - Uses `win_flags::{BORDERLESS, ALWAYS_ON_TOP, TOP_CENTER, NO_RESIZE, SKIP_TASKBAR}` to float cleanly as a `560×54` top-center capture toolbar triggered by `PrintScreen` / `Shift+PrintScreen` or `capture`.
  - Supports `[Camera | Video]` mode toggle, `Full Screen / Select Region`, PNG capture (`/Artan/Users/<user>/Pictures/screenshot_*.png`), RIFF `.avi` MJPEG screen recording (`/Artan/Users/<user>/Videos/recording_*.avi`), live `● REC MM:SS | frames | Stop` pill, and completion Toast notifications.
  - Dedicated video playback is decoupled into standalone **`video.artapp`** (planned in Phase 19B / 19D).

## 5. Phase 17E — `.artcut` Shortcut Format & Live Desktop Folder Sync
- **`shared/src/artcut.rs` & `kernel/src/ui/surface.rs`:** Zero-alloc `.artcut` shortcut format; real files, folders, and `.artcut` shortcuts inside `/Artan/Users/<user>/Desktop/` render directly on the desktop surface.
- **O(1) Bidirectional Sync (`fs::desktop_dir_generation()`):** Changes made in File Manager or Terminal appear immediately on the desktop; supports Desktop right-click `New Folder` / `Take Screenshot` and direct `[CUT]` / `[VID]` file opening in File Manager.
