# Artan UI Rich Kit, Custom Window Chrome (CSD), Native `.artapp` Ecosystem & MIME

## Overview

Artan OS's Ring 3 application ecosystem (**Artan SDK `libartan`** + **Artan UI `libartan-ui`**) is built on **Client-Side Decorations (CSD)**, **free-area window dragging**, **dynamic pointer cursors**, **8-format kernel image decoding**, **real audio mixer/microphone and camera subsystems**, a single cross-ring **34-module unified Artan UI framework** (`artan-ui/`) with **real 2-pass Ring 3 frosted-glass popup blur**, **18 GUI + 3 CLI = 21 built-in `.artapp` applications**, and **system-wide MIME file type associations**.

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
- **34-Module Shared Component Kit (`artan-ui/src/kit/`):** `breadcrumb`, `button`, `card`, `colorpicker`, `contextmenu` (`40px` outline icons, disabled items, frosted blur), `dialog`, `gridview`, `imageview`, `label`, `layout`, `listview` (`44px`), `modal`, `option_list`, `option_row`, `osd` (Layer 5 `Fn+` Volume/Brightness), `progressbar`, `scrollview`, `segmented` (Ring 3 `UiState` & Ring 0 `UiContext`), `selectbox` (frosted blur), `sidebar` (`Card` & `Docked` SVG-style outline icons), `slider`, `snapflyout`, `spinner`, `stackedbar`, `subpage`, `tabbar`, `tableview`, `textbox`, `textinput`, `textview`, `tile`, `toast`, `toggle`, `tooltip`. (See [ARTAN-UI-TOOLKIT.md](ARTAN-UI-TOOLKIT.md) for the full widget catalog.)
- **`CsdState`, `DragRegionState` & `TooltipState` (`sdk/libartan-ui/src/`):** Declarative single-bar or multi-tab CSD chrome, empty-space window dragging, **SnapFlyout** hover support on CSD maximize buttons, and delayed tooltips.

---

## Everyday & Media `.artapp` Applications

*(All user-facing apps use clean product names without the `"Artan "` prefix, except **`Artan UI Showcase`**.)*

| Application | Package Path | Highlights |
| :--- | :--- | :--- |
| **Notepad** | `/System/Apps/notepad.artapp` | Multi-tab CSD header, line numbers, 32-level Undo/Redo, Find/Replace, modern `740×480` Open/Save As modals, DnD, TR/EN `.artloc` |
| **Photos** | `/System/Apps/photos.artapp` | 8-format `SYS_IMAGE_OP` viewer (`PNG`/`JPEG`/animated `GIF`/`WebP`/`BMP`/`ICO`/`TGA`/`PNM`), zoom/pan, slideshow, one-click **Set as Wallpaper** |
| **Camera** | `/System/Apps/camera.artapp` | `SYS_CAMERA_OP` + `camera_uvc.artdrv` live preview, **Photo (`PNG`)** capture, **Video (`AVI`)** recording, resolution/brightness/mirror controls, live privacy indicator in the top panel capsule |
| **Screen Capture** | `/System/Apps/capture.artapp` | Floating `620×54` top toolbar with 3 modes (**Photo PNG**, **Screen Video AVI** + Mic toggle, **Voice Mic WAV**), full-screen or region selection (`PrintScreen`) |
| **Clock** | `/System/Apps/clock.artapp` | 4 CSD tabs: pure-integer analog watch dial + 6 World Clocks, millisecond Lap Stopwatch, Countdown Timer, and persistent Chime Alarms |
| **Video Player** | `/System/Apps/video.artapp` | `SYS_VIDEO_OP` player (`.avi`, `.mjpeg`, `.y4m`, `.artvid` playback + `.mp4`/`.mkv`/`.webm` metadata), timeline scrubber, frame-stepping, looping |
| **Media Player** | `/System/Apps/media.artapp` | `SYS_AUDIO_OP` + Intel HDA/AC'97 DMA player (`WAV`, `FLAC`, real fixed-point **`MP3` Layer III** & **`Ogg Vorbis I`**, `AIFF`, `AU`, `ARTAU` playback + 14 extensions), equalizer, ID3/Vorbis tags, `/Music` playlist |
| **Archive Manager** | `/System/Apps/archive.artapp` | Zero-dependency pure-Rust `ustar` **TAR** and **PKZIP** (`Stored` + full RFC 1951 **DEFLATE** inflater) browser, extractor, and creator |
| **Calculator** | `/System/Apps/calculator.artapp` | Bundled system calculator app with standard/scientific operations |
| **Artan UI Showcase** | `/System/Apps/uikit.artapp` | Interactive Ring 3 showcase of all Artan UI components, themes, and frosted-glass popups |

---

## Modernized Core System Applications (Artan UI)

- **System Settings (`settings.artapp`):** **Single-instance** window supporting live **`OPEN_ARGS`** deep-linking (`--app <app_id>`), built with `SidebarStyle::Card`, nested **`SubPage`** screens, unified boxed **`OptionList`** selectors, and **zero-lag instant UI sync** (`SYS_SYS_CONFIG` reflects all queued `PENDING_*` overrides immediately):
  - **Connections:** Dedicated **Wi-Fi** (saved networks `OptionList` + Advanced Wi-Fi & Hardware Info subpages), **Ethernet** (IPv6/NDP + TLS Certificates & Root CAs + Advanced/Hardware subpages), **VPN**, and **Bluetooth** ("Turn on Bluetooth" + Advanced/Hardware subpages).
  - **Display & Multi-Monitor:** Monitor-aware resolution discovery, `SelectBox` resolution picker, DPI display scaling (`100%–200%`), multi-monitor Mirror/Extend modes with draggable monitor arrangement, Night Light, and brightness.
  - **Sound & Mixer:** `OptionList` output selector (**Auto / Speakers / Headphones**), live jack-sense status, microphone volume/mute, and **8-channel per-app volume mixer** sliders.
  - **Storage:** Mounted drive `SelectBox`, asynchronous `Spinner` + proportional `StackedBar` category breakdown, and dedicated Storage Maintenance subpage.
  - **Appearance & Quick Settings:** Wallpaper gallery, dynamic accent `ColorPicker`, Artan Sans font scaling, Launcher Mode/Layout controls, and Quick Settings 1/2/3-column & full-height layout customization.
  - **Apps & Notifications:** Installed **Applications** list with live search and **AppDetail** subpage (*Open*, *Stop Process*, *Clear Data*, *Clear Cache*, *Uninstall* non-critical apps, per-app notification switch), plus a dedicated **Notifications** policy page (`/Data/System/notifications.cfg`).
  - **Users:** **User Accounts** management (`UserDetail` role/password/delete/switch) and **Administrator Settings** configuring system-wide **`AdminAuthMode`** (`Password` vs `Confirm Only`) and runtime permissions.
  - **About System:** Hardware Specifications subpage (keeping the sidebar visible by default), AI-assisted development notice, and country of development (**Türkiye**).
- **File Manager (`filemanager.artapp`):** Multi-tab `TabBar`, `SidebarStyle::Docked` places/drives sidebar with **SVG-style outline icons** and USB Safe Eject, clickable **`Breadcrumb`** (`>` separators; click empty space to edit path), sortable **`TableView`** and grid view, **Marquee drag-selection**, frosted-glass blurred right-click & top-right **`+` Options dropdown menus**, **`F2`** inline rename, `Ctrl+C`/`X`/`V` (`FILE_CUT`), cross-app and folder-drop **Drag-and-Drop (DnD)**, **Properties** menu item opening the Layer 5 Properties & POSIX Permissions dialog (including **Copy VFS/Folder Path**), and **MIME double-click launch**.
- **System Monitor (`monitor.artapp`):** **Single-instance** window starting on the **Applications** tab by default, featuring `SidebarStyle::Docked` **SVG-style outline icons**, sortable `TableView` with live per-process **CPU (%)** and **Memory (%)** columns (including SHM allocations) across **Applications** and **Processes**, **Services** management (`Start` / `Stop` / `Restart` with `[SVC]` protection warnings), **System** 2×2 real-time telemetry graphs, and **Startup** manager.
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
