# Artan UI Rich Kit, Custom Window Chrome (CSD), Native `.artapp` Ecosystem & MIME

## Overview

Artan OS's Ring 3 application ecosystem (**Artan SDK `libartan`** + **Artan UI `libartan-ui`**) is built on **Client-Side Decorations (CSD)**, **free-area window dragging**, **dynamic pointer cursors**, **8-format kernel image decoding**, **real audio mixer/microphone and camera subsystems**, a single cross-ring **32-module unified Artan UI framework** (`artan-ui/`), **18 GUI + 3 CLI = 21 built-in `.artapp` applications**, and **system-wide MIME file type associations**.

---

## Kernel Window Management, Syscalls & Artan UI (`libartan-ui`)

### Window, Media & Filesystem Syscalls (`shared/src/lib.rs`)
- **`win_flags::HIDE_TITLEBAR (1 << 5)`:** Hides the system title bar so applications draw custom headers and integrated tab bars while keeping Artan UI's rounded frosted window frame, 8-way edge/corner resizing, **CSD SnapFlyout** tiling, Dockbar pills, live hover previews, and `Alt+Tab` presence.
- **`SYS_WIN_CTL (48)` (`win_ctl::*`):**
  - `BEGIN_DRAG (0)`: Hands off seamlessly from any custom CSD header or designated empty `DragRegionState` into native `WindowManager` movement (`DragOperation::Move`), including live edge/corner **Snap Preview** and pull-down unmaximize.
  - `MINIMIZE (1)`, `TOGGLE_MAXIMIZE (2)`, `CLOSE (3)`, `TOGGLE_ALWAYS_ON_TOP (5)`, `OPEN_WINDOW_MENU (6)`: Native window controls and titlebar right-click actions for CSD apps.
  - `SET_CURSOR (4)`: Dynamic per-window cursor hints (`cursor_kind::ARROW`, `IBEAM`, `HAND`, `RESIZE_*`, `BUSY`).
- **`SYS_IMAGE_OP (49)` (`image_op::{PROBE, DECODE, DECODE_ANIM_FRAME}`):** Exposes Artan OS's 8-format `kernel/src/image/` decoder (`PNG`, `JPEG`, animated `GIF`, `WebP`, `BMP`, `ICO`, `TGA`, `PNM`) with a single-slot `AnimatedImage` cache for smooth Ring 3 playback.
- **`SYS_AUDIO_OP (47)` (Extended Multi-Channel Mixer & Microphone):** Audio playback (`WAV`, `FLAC`, pure-integer fixed-point **`MP3` Layer III**, **`Ogg Vorbis I`**, `AIFF`, `AU`, `ARTAU`), 8-channel per-app mixer (`GET_MIXER`, `SET_APP_VOL`), live output routing (`SET_OUTPUT` — Auto / Speakers / Headphones), microphone control, and 16 kHz mono `.wav` capture (`SET_MIC`, `MIC_START`, `MIC_STOP`, `MIC_SAVE_WAV`, `GET_ENDPOINTS`).
- **`SYS_FS_OP (55)` (`fs_op::{STAT, RENAME, READ_RANGE, WRITE_CHUNK}`):** Chunked large-file read/write, metadata stat, and atomic rename.
- **`SYS_CAMERA_OP (56)` (`camera_op::{STATUS, OPEN, CLOSE, GRAB_FRAME, CAPTURE_PHOTO, START_VIDEO, STOP_VIDEO, SET_CONFIG}`):** Camera streaming, photo (`PNG`) capture, and video (`AVI`) recording gated by `AppCapabilities::CAMERA (1 << 15)`.
- **1080p SHM & Rounded CSD Clipping:** `MAX_SHM_BYTES` is `12 MiB` with `1920×1080` surface caps; `Compositor::blit_argb_buffer_rounded` clips CSD clients cleanly inside rounded window corners.

### Unified Cross-Ring Artan UI Framework (`artan-ui/`)
- Legacy `kernel/src/ui/kit/` has been completely removed; Ring 0 kernel shell overlays connect via **`kernel/src/ui/bridge.rs` (`KernelPainter`)** while all Ring 3 `.artapp` apps connect via **`sdk/libartan-ui` (`Canvas: UiPainter`)** to the exact same **`artan-ui`** crate.
- **Shared Core Modules (`artan-ui/src/`):** `color.rs` (`ThemeMode`, `Theme`, `Color`, `Rect`), `animation.rs` (`Easing`, `ScalarTween`, `RectTween`, `HoverTransition`), `icons.rs` (**98 semantic `IconId`s** + theme-adaptive stroked SVG-style **`draw_outline_icon`**), `state.rs` (`UiContext`, `UiState`, `MouseInput`).
- **32-Module Shared Component Kit (`artan-ui/src/kit/`):** `breadcrumb`, `button`, `card`, `colorpicker`, `contextmenu` (`40px` outline icons), `dialog`, `gridview`, `imageview`, `label`, `layout`, `listview` (`44px`), `modal`, `option_list`, `option_row`, `osd` (Layer 5 `Fn+` Volume/Brightness), `progressbar`, `scrollview`, `segmented`, `selectbox`, `sidebar` (`Card` & `Dock`), `slider`, `snapflyout`, `subpage`, `tabbar`, `tableview`, `textbox`, `textinput`, `textview`, `tile`, `toast`, `toggle`, `tooltip`. (See [ARTAN-UI-TOOLKIT.md](ARTAN-UI-TOOLKIT.md) for the full widget catalog.)
- **`CsdState`, `DragRegionState` & `TooltipState` (`sdk/libartan-ui/src/`):** Declarative single-bar or multi-tab CSD chrome, empty-space window dragging, **SnapFlyout** hover support on CSD maximize buttons, and delayed tooltips.

---

## Everyday & Media `.artapp` Applications

| Application | Package Path | Highlights |
| :--- | :--- | :--- |
| **Artan Notepad** | `/System/Apps/notepad.artapp` | Multi-tab CSD header, line numbers, 32-level Undo/Redo, Find/Replace, Open/Save As modals, DnD, TR/EN `.artloc` |
| **Artan Photos** | `/System/Apps/photos.artapp` | 8-format `SYS_IMAGE_OP` viewer (`PNG`/`JPEG`/animated `GIF`/`WebP`/`BMP`/`ICO`/`TGA`/`PNM`), zoom/pan, slideshow, one-click **Set as Wallpaper** |
| **Artan Camera** | `/System/Apps/camera.artapp` | `SYS_CAMERA_OP` + `camera_uvc.artdrv` live preview, **Photo (`PNG`)** capture, **Video (`AVI`)** recording, resolution/brightness/mirror controls, live privacy indicator in the top panel capsule |
| **Artan Screen Capture** | `/System/Apps/capture.artapp` | Floating `620×54` top toolbar with 3 modes (**Photo PNG**, **Screen Video AVI** + Mic toggle, **Voice Mic WAV**), full-screen or region selection (`PrintScreen`) |
| **Artan Clock** | `/System/Apps/clock.artapp` | 4 CSD tabs: pure-integer analog watch dial + 6 World Clocks, millisecond Lap Stopwatch, Countdown Timer, and persistent Chime Alarms |
| **Artan Video Player** | `/System/Apps/video.artapp` | `SYS_VIDEO_OP` player (`.avi`, `.mjpeg`, `.y4m`, `.artvid` playback + `.mp4`/`.mkv`/`.webm` metadata), timeline scrubber, frame-stepping, looping |
| **Artan Media Player** | `/System/Apps/media.artapp` | `SYS_AUDIO_OP` + Intel HDA/AC'97 DMA player (`WAV`, `FLAC`, real fixed-point **`MP3` Layer III** & **`Ogg Vorbis I`**, `AIFF`, `AU`, `ARTAU` playback + 14 extensions), equalizer, ID3/Vorbis tags, `/Music` playlist |
| **Artan Archive Manager** | `/System/Apps/archive.artapp` | Zero-dependency pure-Rust `ustar` **TAR** and **PKZIP** (`Stored` + full RFC 1951 **DEFLATE** inflater) browser, extractor, and creator |
| **Calculator** | `/System/Apps/calculator.artapp` | Bundled system calculator app with standard/scientific operations |

---

## Modernized Core System Applications (Artan UI)

- **System Settings (`settings.artapp`):** Rebuilt with `SidebarStyle::Card`, nested **`SubPage`** screens, and unified boxed **`OptionList`** selectors:
  - **Connections:** Dedicated **Wi-Fi** (saved networks `OptionList` + Advanced Wi-Fi & Hardware Info subpages), **Ethernet** (clean main page + Advanced/Hardware subpages), **VPN**, and **Bluetooth** ("Turn on Bluetooth" + Advanced/Hardware subpages).
  - **Display & Multi-Monitor:** Monitor-aware resolution discovery, `SelectBox` resolution picker, multi-monitor Mirror/Extend modes with draggable monitor arrangement, Night Light, and brightness.
  - **Sound & Mixer:** `OptionList` output selector (**Auto / Speakers / Headphones**), live jack-sense status, microphone volume/mute, and **8-channel per-app volume mixer** sliders.
  - **Appearance & Quick Settings:** Wallpaper gallery, dynamic accent `ColorPicker`, Artan Sans font scaling, and Quick Settings 1/2/3-column & full-height layout customization.
  - **About System:** Hardware Specifications subpage (keeping the sidebar visible by default), AI-assisted development notice, and country of development (**Türkiye**).
- **File Manager (`filemanager.artapp`):** Multi-tab `TabBar`, `SidebarStyle::Dock` places/drives sidebar, clickable **`Breadcrumb`** (`>` separators; click empty space to edit path), sortable **`TableView`** and grid view, **Marquee drag-selection**, top-right **`+` dropdown menu**, **`F2`** inline rename, `Ctrl+C`/`X`/`V` (`FILE_CUT`), cross-app and folder-drop **Drag-and-Drop (DnD)**, `40px` outline SVG context menu, and **MIME double-click launch**.
- **System Monitor (`monitor.artapp`):** `SidebarStyle::Dock` navigation and sortable `TableView` across **Applications**, **Processes**, **Services** (Start / Stop / Restart controls for system drivers and shell services with protected-process warnings), and **Performance** views.
- **Terminal (`terminal.artapp`):** CSD header (active `cwd` badge + `Clear`/`Copy`), interactive `ScrollState`, command history, clipboard, DnD, and I-Beam cursor.
- **Device Manager (`devices.artapp`):** 4 CSD tabs (`CPU & Power`, `Net & Audio`, `Display & GPU`, `Storage & PCI`), `.artdrv` driver bindings, and **Copy Report** to System Clipboard.

---

## System-Wide File Type Associations (MIME)

Unified extension routing across Desktop (`DesktopAction::OpenVfsPath`), Spotlight search, **File Manager**, and the shell `open <path>` command:

- Text / Config / Code (`.txt`, `.cfg`, `.md`, `.log`, `.rs`, `.toml`, `.json`, `.artloc`, etc.) -> `/System/Apps/notepad.artapp`
- Images (`.png`, `.jpg`, `.jpeg`, `.gif`, `.webp`, `.bmp`, `.ico`, `.tga`, `.pnm`, etc.) -> `/System/Apps/photos.artapp`
- Videos (`.avi`, `.mjpeg`, `.mjpg`, `.y4m`, `.artvid`, `.mp4`, `.mov`, `.mkv`, `.webm`) -> `/System/Apps/video.artapp`
- Audio (`.wav`, `.flac`, `.mp3`, `.ogg`, `.opus`, `.aiff`, `.au`, `.m4a`, `.aac`, `.artau`) -> `/System/Apps/media.artapp`
- Archives (`.zip`, `.tar`) -> `/System/Apps/archive.artapp`
- Packages (`.artapp`) & Shortcuts (`.artcut`) -> Direct runner / `installer.artapp`
