# Phase 19 — Artan UI Rich Kit, Custom Window Chrome (CSD), Native `.artapp` Ecosystem & MIME

## Overview

Phase 19 expands Artan OS's Ring 3 application ecosystem (**Artan SDK `libartan`** + **Artan UI `libartan-ui`**) with **Client-Side Decorations (CSD)**, **free-area window dragging**, **dynamic pointer cursors**, an **8-format kernel image decoding syscall**, a single cross-ring **unified Artan UI framework** (`artan-ui/`), **6 new everyday `.artapp` applications**, **4 rebuilt core system apps**, and **system-wide MIME file type associations**. The legacy CLI utility `note.artapp` has been retired and replaced by the multi-tab graphical **Artan Notepad (`notepad.artapp`)**.

---

## Phase 19A — Kernel Window Management, Syscalls & Artan UI (`libartan-ui`)

### New Kernel Syscalls & Flags (`shared/src/lib.rs`)
- **`win_flags::HIDE_TITLEBAR (1 << 5)`:** Hides the system title bar so applications can draw Google Chrome–style custom headers and integrated tab bars while keeping Artan UI's rounded frosted window frame, 8-way edge/corner resizing, Dockbar pills, live hover previews, and `Alt+Tab` presence.
- **`SYS_WIN_CTL (48)` (`win_ctl::*`):**
  - `BEGIN_DRAG (0)`: Hands off seamlessly from any custom CSD header or designated empty `DragRegionState` into native `WindowManager` window movement (`DragOperation::Move`), including live edge/corner **Snap Preview** and pull-down unmaximize.
  - `MINIMIZE (1)`, `TOGGLE_MAXIMIZE (2)`, `CLOSE (3)`, `TOGGLE_ALWAYS_ON_TOP (5)`, `OPEN_WINDOW_MENU (6)`: Native window controls and titlebar right-click actions for CSD apps.
  - `SET_CURSOR (4)`: Dynamic per-window cursor hints (`cursor_kind::ARROW`, `IBEAM`, `HAND`, `RESIZE_*`), backed by new 16×18 `IBeam` and `Hand` cursor sprites in `kernel/src/ui/compositor.rs`.
- **`SYS_IMAGE_OP (49)` (`image_op::{PROBE, DECODE, DECODE_ANIM_FRAME}`):** Exposes Artan OS's 8-format `kernel/src/image/` decoder (`PNG`, `JPEG`, animated `GIF`, `WebP`, `BMP`, `ICO`, `TGA`, `PNM`) with a single-slot `AnimatedImage` cache for smooth GIF/WebP playback in Ring 3.
- **1080p SHM & Rounded CSD Clipping:** Raised `MAX_SHM_BYTES` to `12 MiB` and window/SHM caps to `1920×1080`; added `Compositor::blit_argb_buffer_rounded` so CSD clients clip cleanly inside rounded window frames.

### Unified Cross-Ring Artan UI Framework (`artan-ui/`)
- Legacy `kernel/src/ui/kit/` has been completely removed; Ring 0 kernel shell features (`Alt+Tab`, Dock preview, Start Menu, Lock Screen, Notifications, Dialogs, Context Menu, Snap Layouts Flyout) connect via the thin **`kernel/src/ui/bridge.rs` (`KernelPainter`)** adapter while all Ring 3 `.artapp` apps connect via **`sdk/libartan-ui` (`Canvas: UiPainter`)** to the exact same **`artan-ui`** crate.
- **Shared Core Modules (`artan-ui/src/`):** `color.rs` (`ThemeMode`, `Theme`, `Color`, `Rect`), `animation.rs` (`Easing`, `ScalarTween`, `RectTween`, `HoverTransition`), `icons.rs` (61 semantic `IconId`s + integer vector renderer), `state.rs` (`UiContext`, `UiState`, `MouseInput`).
- **Shared Component Kit (`artan-ui/src/kit/`):** `button.rs`, `card.rs`, `label.rs`, `layout.rs`, `toggle.rs` (`44px`), `progressbar.rs`, `tabbar.rs` (`44px`), `scrollview.rs`, `listview.rs` (`44px` rows), `tableview.rs`, `textinput.rs`, `textbox.rs`, `textview.rs`, `contextmenu.rs`, `dialog.rs`, `modal.rs`, `toast.rs`, `snapflyout.rs`, `imageview.rs`.
- **`CsdState` & `DragRegionState` (`sdk/libartan-ui/src/chrome.rs`):** Declarative single-bar or Chrome-style multi-tab CSD chrome with `+`, `x`, `— □ ×`, double-click maximize, right-click Window Actions menu, and empty-space window dragging.
- **`ScrollState`, `ListView`, `TableColumn`, `ContextMenuState`, `ModalDialog`, `TextInput` (double/triple-click, drag selection, password masking, clipboard), `TextBox`** (line numbers, 32-level Undo/Redo `Ctrl+Z`/`Ctrl+Y`, Find/Replace `Ctrl+F`/`Ctrl+H`, I-Beam cursor), and **`draw_image_view`**.

---

## Phase 19B — 6 New Everyday `.artapp` Applications

| Application | Package Path | Highlights |
| --- | --- | --- |
| **Artan Notepad** | `/System/Apps/notepad.artapp` | Chrome-style multi-tab CSD header, line numbers, 32-level Undo/Redo, Find/Replace, Open/Save As modals, DnD, TR/EN `.artloc` |
| **Artan Photos** | `/System/Apps/photos.artapp` | 8-format `SYS_IMAGE_OP` viewer (`PNG`/`JPEG`/animated `GIF`/`WebP`/`BMP`/`ICO`/`TGA`/`PNM`), zoom/pan, slideshow, one-click **Set as Wallpaper** |
| **Artan Clock** | `/System/Apps/clock.artapp` | 4 CSD tabs: pure-integer analog watch dial + 6 World Clocks, millisecond Lap Stopwatch, Countdown Timer, and persistent Chime Alarms (`audio_play_tone` + `notify`) |
| **Artan Video Player** | `/System/Apps/video.artapp` | `SYS_VIDEO_OP` player (`.avi`, `.mjpeg`, `.y4m`, `.artvid` playback + `.mp4`/`.mkv`/`.webm` metadata), timeline scrubber, frame-stepping, looping |
| **Artan Media Player** | `/System/Apps/media.artapp` | `SYS_AUDIO_OP` + Intel HDA/AC'97 DMA player (14 audio extensions), animated equalizer, ID3/Vorbis tags, live volume/mute, and `/Music` playlist |
| **Artan Archive Manager** | `/System/Apps/archive.artapp` | Zero-dependency pure-Rust `ustar` **TAR** and **PKZIP** (`Stored` + full RFC 1951 **DEFLATE** inflater) browser, extractor, and creator |

---

## Phase 19C — 4 Rebuilt Core System Applications (Artan UI CSD)

- **Settings (`settings.artapp`):** 4 CSD tabs (**Appearance**, **Effects FX**, new **Display & Audio** — live `1024×768`..`1920×1080` modesetting, Night Light, brightness, HDA/AC'97 volume/mute/chime — and **System**).
- **Terminal (`terminal.artapp`):** CSD header (active `cwd` badge + `Clear`/`Copy`), interactive `ScrollState`, `keys::UP`/`DOWN` command history, clipboard, DnD, and I-Beam cursor.
- **File Manager (`filemanager.artapp`):** `720×490` CSD window, Places sidebar, scrollable `TableView`, right-click `ContextMenuState`, `New Folder`/`Delete` `ModalDialog`, drag-and-drop, and direct **MIME double-click launch**.
- **Device Manager (`devices.artapp`):** 4 CSD tabs (`CPU & Power`, `Net & Audio`, `Display & GPU`, `Storage & PCI`), scrollable hardware inventory, and **Copy Report** to System Clipboard.

---

## Phase 19D — System-Wide File Type Associations (MIME)

Unified extension routing across Desktop (`DesktopAction::OpenVfsPath`), Spotlight search, **File Manager**, and the shell `open <path>` command:

- Text / Config / Code (`.txt`, `.cfg`, `.md`, `.log`, `.rs`, `.toml`, `.json`, `.artloc`, etc.) -> `/System/Apps/notepad.artapp`
- Images (`.png`, `.jpg`, `.jpeg`, `.gif`, `.webp`, `.bmp`, `.ico`, `.tga`, `.pnm`, etc.) -> `/System/Apps/photos.artapp`
- Videos (`.avi`, `.mjpeg`, `.mjpg`, `.y4m`, `.artvid`, `.mp4`, `.mov`, `.mkv`, `.webm`) -> `/System/Apps/video.artapp`
- Audio (`.wav`, `.flac`, `.mp3`, `.ogg`, `.opus`, `.aiff`, `.au`, `.m4a`, `.aac`, `.artau`) -> `/System/Apps/media.artapp`
- Archives (`.zip`, `.tar`) -> `/System/Apps/archive.artapp`
- Packages (`.artapp`) & Shortcuts (`.artcut`) -> Direct runner / `installer.artapp`
