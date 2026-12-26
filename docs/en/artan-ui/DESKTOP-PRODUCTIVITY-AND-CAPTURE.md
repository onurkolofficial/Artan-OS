# Desktop Productivity Services, Video/Camera Engine & Artan Capture

This document details Artan UI's desktop productivity services: system clipboard (`FILE_CUT`) & cross-app drag-and-drop, Notification Center & Layer 5 `Fn+` OSD, Virtual Workspaces & CSD-compatible Snap Layouts, Spotlight + multi-format video/camera engines + 3-mode floating **Artan Capture (`capture.artapp`)**, standalone **`video.artapp`** & **`camera.artapp`**, and `.artcut` bidirectional Desktop sync with `F2` inline rename.

## 1. System Clipboard & Cross-App Drag-and-Drop (DnD)
- **Kernel Clipboard (`kernel/src/ui/ipc.rs`, `SYS_CLIPBOARD_SET`/`GET`):** Unified 64 KiB UTF-8 / file-path / **`FILE_CUT`** clipboard shared across Ring 0 and all Ring 3 `.artapp` apps (`Terminal`, `File Manager`, `Desktop`, `Notepad`, `libartan::clipboard`) via `Ctrl+C`, `Ctrl+X`, `Ctrl+V`, and the `clip` CLI command.
- **Cross-App & Folder-Drop Drag-and-Drop (`SYS_DND_BEGIN`, `SYS_DND_TAKE_DROP`, `HIT_TEST_WINDOW`):** Renders a floating frosted-glass drag badge next to the cursor and supports bidirectional drag between **File Manager <-> Desktop**, dropping files directly into folders, dragging apps from the **Launcher -> Desktop** to create `.artcut` shortcuts, and dropping file paths into **Terminal** or **Notepad**.

## 2. Notification Center, Live Toasts & Layer 5 OSD
- **`kernel/src/ui/notifications.rs`:** Frosted-glass **Notification Center** drawer wired to the panel bell icon with live unread/Do Not Disturb (*DND*) indicators, source/timestamp metadata, per-item dismiss, and Clear All.
- **Live Toast Banners & SDK API:** Sliding corner Toast notifications with TTL progress bars (`SYS_NOTIFY (44)`, `libartan::notify(...)`, `notify` CLI).
- **Hardware Hotkey OSD (`artan-ui/src/kit/osd.rs`):** Pressing `Fn+` / media volume or brightness keys displays a Layer 5 frosted-glass **Volume / Mute / Brightness** OSD pill.

## 3. Virtual Workspaces (`1–4`), Window Snapping & Snap Layouts Flyout
- **Virtual Workspaces (`shell.artapp`, `desktop.rs`, `window.rs`):** Panel `( (1) 2 3 4 )` workspace capsule supporting clicks, scroll wheel, `Super/Alt+1..4`, `+Shift` window moves, occupied-workspace dots, and `ws` CLI commands.
- **Window Snapping (`SnapZone`) & Snap Layouts (`artan-ui/src/kit/snapflyout.rs`):** Frosted edge/corner drag preview, `Super`/`Ctrl+Alt+Arrow` tiling shortcuts, 2×2 **Maximize-Hover Snap Layouts Flyout** (`50/50`, `66/34`, `50/25/25`, 4-way grid) working on both standard and **CSD (`HIDE_TITLEBAR`)** windows, `PIN`-badged **Always on Top**, and titlebar right-click Window Actions (`snap` CLI).

## 4. Spotlight, Video/Camera Engines & 3-Mode Artan Capture (`capture.artapp`)
- **Global Search (Spotlight):** Instant pure-integer expression evaluation in the Launcher search bar (`256*4` -> `= 1024`, Enter copies to clipboard + toast), quick system actions, and live user VFS file/media search.
- **Zero-Dependency PNG & JPEG Encoders (`kernel/src/image/{png_encode,jpeg_encode}.rs`):**
  - Pure-Rust RGB24 PNG encoder for screenshots and camera stills.
  - Pure-integer ITU-T T.81 Baseline 4:2:0 JPEG encoder (8×8 DCT, standard Huffman tables) powering live screen and camera recording.
- **Multi-Format Kernel Video Engine (`kernel/src/video/{mod,avi,y4m,containers}.rs`):**
  - Full RIFF `.avi` (`MJPG` muxer with `idx1` index + `MJPG`/`BI_RGB` demuxer), `.mjpeg`/`.mjpg`, `.y4m`, `.artvid`, plus `.mp4`/`.mov`/`.mkv`/`.webm` metadata probing.
  - Exposed to Ring 3 via `SYS_CAPTURE_CTL (45)`, `SYS_VIDEO_OP (46)`, `SYS_AUDIO_OP (47)` (mic `.wav` recording), `SYS_CAMERA_OP (56)`, and `Canvas::blit_argb32`.
- **Frameless Floating Artan Capture (`apps/artan_capture`, `/System/Apps/capture.artapp`):**
  - Uses `win_flags::{BORDERLESS, ALWAYS_ON_TOP, TOP_CENTER, NO_RESIZE, SKIP_TASKBAR}` to float as a **`620×54`** top-center toolbar triggered by `PrintScreen` / `Shift+PrintScreen` or `capture`.
  - **3 Capture Modes:** `[Photo PNG | Screen Video AVI | Voice Mic WAV]`.
  - **Photo & Screen Video:** Full-screen or region selection, PNG capture (`/Artan/Users/<user>/Pictures/screenshot_*.png`), RIFF `.avi` MJPEG screen recording (`/Artan/Users/<user>/Videos/recording_*.avi`), and an optional **Video Mic** toggle for simultaneous microphone capture.
  - **Voice Mic Recording:** Captures 16 kHz mono PCM via Intel HDA Input Stream 0 DMA (`audio_hda.artdrv`), saving to `/Artan/Users/<user>/Music/voice_*.wav` with a live `● REC MM:SS | Stop` pill and completion Toast notification.
- **Standalone Video Player (`video.artapp`) & Camera App (`camera.artapp`):**
  - `/System/Apps/video.artapp`: `.avi`, `.mjpeg`, `.y4m`, `.artvid` playback, timeline scrubber, and frame-stepping.
  - `/System/Apps/camera.artapp`: Live preview via `camera_uvc.artdrv`, PNG photo capture, AVI video recording, and a live camera privacy indicator in the top panel status capsule.

## 5. `.artcut` Shortcut Format, `F2` Inline Rename & Live Desktop Sync
- **`shared/src/artcut.rs` & `apps/artan_desktop`:** Zero-alloc `.artcut` shortcut format; real files, folders, and `.artcut` shortcuts inside `/Artan/Users/<user>/Desktop/` render directly on the desktop surface.
- **O(1) Bidirectional Sync & `F2` Inline Rename:** Changes made in File Manager or Terminal appear immediately via `fs::desktop_dir_generation()`. Both Desktop and File Manager support **`F2`** inline rename directly on the item label (`SYS_FS_OP::RENAME`) without modal popups.
