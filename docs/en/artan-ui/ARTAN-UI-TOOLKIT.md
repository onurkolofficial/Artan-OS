# Artan UI Unified Component Toolkit (`artan-ui/`)

Both Ring 0 kernel desktop overlays (Lock Screen, `Alt+Tab`, Snap Layouts Flyout, Layer 5 OSD, system dialogs, context menus) and every Ring 3 `.artapp` application in Artan OS share a single zero-dependency, `ThemeMode` (**Light / Dark**) aware, integer-only (`f32`/`f64`-free) component toolkit in **`artan-ui/`**.

---

## 1. Cross-Ring Architecture

- **Single Source of Truth (`artan-ui/`):** Color palettes (`color.rs`), easing animations (`animation.rs`), 98 semantic icons + vector outline renderer (`icons.rs`), interaction state (`state.rs`), abstract drawing surface (`painter.rs`), and **34 widget modules (`artan-ui/src/kit/`)** live in one `#![no_std]` + `alloc` crate.
- **Ring 0 Kernel Bridge (`kernel/src/ui/bridge.rs` — `KernelPainter`):** Renders kernel overlays straight onto the `Compositor` framebuffer; the legacy `kernel/src/ui/kit/` directory has been completely removed.
- **Ring 3 App Bridge (`sdk/libartan-ui` — `Canvas: UiPainter`):** Exposes all 34 widgets, `CsdState` custom window headers, `DragRegionState` free-area dragging, `TooltipState` hover tooltips, and **real 2-pass premultiplied separable integer backdrop blur (`Canvas::blur_rounded_rect`) + true Porter-Duff `SRC_OVER` alpha blending + 3-shell soft drop shadows** synced with `launcher_blur` / `launcher_alpha` for Ring 3 context menus and dropdowns.

---

## 2. Core Modules (`artan-ui/src/`)

| Module | Responsibility |
| :--- | :--- |
| `color.rs` | `ThemeMode` (Light/Dark), `Theme` (dynamic accent, frosted-glass surfaces, alpha tokens), `Color`, `Rect`. |
| `painter.rs` | Abstract `UiPainter` trait (rounded rectangles, frosted fills, lines, rings, alpha blending, Artan Sans TTF text rendering). |
| `animation.rs` | `Easing`, `ScalarTween`, `RectTween`, `HoverTransition` — 50 FPS timer-driven smooth transitions. |
| `icons.rs` | **98 semantic `IconId`s** (`/System/ui/Icons/*.png` icon pack + crisp integer procedural fallback) and theme-adaptive stroked SVG-style **`draw_outline_icon`** for context menus, panels, and headers (including `Vpn`, `Headphones`, `Speaker`, `Mic`, `MicOff`, `Camera`). |
| `state.rs` | `UiContext`, `UiState`, `MouseInput` — unified per-window `hovered`, `pressed`, `focused`, and popup overlay coordination. |

---

## 3. Unified Artan UI Component Kit (`artan-ui/src/kit/` — 34 Modules)

### Layout & Containers

| File | Widgets / Helpers | Highlights |
| :--- | :--- | :--- |
| `layout.rs` | `Layout`, `LayoutDirection` | Vertical/horizontal flow cursors, spacers, and equal-split helpers. |
| `card.rs` | `draw_card`, `draw_divider`, `Divider` | Frosted-glass or recessed surface cards and hairline dividers. |
| `sidebar.rs` | `Sidebar`, `SidebarStyle` (`Card` \| `Docked`), `draw_sidebar_*` | Dual-style navigation sidebar: floating card style (*System Settings*) and docked edge style (*System Monitor / File Manager*), both rendering theme-adaptive SVG-style outline icons (`draw_outline_icon`), with footer dividers and section headers. |
| `subpage.rs` | `SubPage`, `SubPageAction`, `draw_subpage_nav_row` | Nested settings sub-screen navigation with back header and configurable sidebar visibility (hide or keep visible). |
| `scrollview.rs` | `ScrollState` | Mouse-wheel scrolling, draggable proportional scrollbar, and clip tracking. |
| `tabbar.rs` | `TabBar`, `draw_tab_bar`, `interact_tab_bar` | `44px` frosted-glass tab strip with active highlight and add/close handling. |
| `breadcrumb.rs` | `Breadcrumb`, `BreadcrumbItem`, `BreadcrumbAction` | Clickable path segments separated by `>`; clicking empty space switches to editable text path mode. |

### Core Inputs & Selection Controls

| File | Widgets / Helpers | Highlights |
| :--- | :--- | :--- |
| `button.rs` | `Button`, `ButtonVariant` (`Primary`, `Secondary`, `Ghost`, `Danger`, `Toggle`) | Standardized `44px` (`BUTTON_HEIGHT`), compact, and large heights; specular highlight, hover, and disabled states. |
| `toggle.rs` | `ToggleSwitch`, `draw_toggle` | `44px` pill-shaped sliding toggle switch. |
| `segmented.rs` | `SegmentedControl`, `draw_segmented_control` | Multi-option segmented switcher supporting both Ring 3 `UiState` (`interact`/`draw`) and Ring 0 `UiContext` (`handle_mouse`/`render_animated`, used in Layer 5 dialogs such as Properties). |
| `selectbox.rs` | `SelectBox` | Two-phase z-layer frosted dropdown menu synced to `launcher_blur` / `launcher_alpha` and rendered cleanly above sibling controls. |
| `slider.rs` | `Slider`, `draw_slider` | Continuous pointer-captured drag, step snapping, unit badge, and arrow-key stepping. |
| `colorpicker.rs` | `ColorPicker`, `ARTAN_ACCENT_SWATCHES`, `hsv_to_rgb24` | HSV color plane, curated Artan accent swatches, and integer RGB conversion. |
| `textinput.rs` | `TextInput` | Single-line editor with blinking caret, double/triple-click selection, drag-select, password masking, and clipboard (`Ctrl+C`/`V`/`X`). |
| `textbox.rs` | `TextBox` | Multi-line code/text editor with line numbers, 32-level Undo/Redo (`Ctrl+Z`/`Y`), Find/Replace (`Ctrl+F`/`H`), and I-Beam cursor. |

### Text, Media & Status Indicators

| File | Widgets / Helpers | Highlights |
| :--- | :--- | :--- |
| `label.rs` | `Label`, `draw_label` | Semantic text tones and alignment controls. |
| `textview.rs` | `TextView`, `draw_text_view` | Multi-line read-only wrapped text presentation. |
| `imageview.rs` | `draw_image_view` | Aspect-preserving (`Fit` / `Fill`) image surface with zoom and pan support. |
| `progressbar.rs` | `draw_progress_bar` | Determinate (`0..=100`) and 50 FPS animated indeterminate progress bars. |
| `spinner.rs` | `draw_spinner` | Pure-integer animated circular progress spinner (used during asynchronous storage scanning). |
| `stackedbar.rs` | `StackedBarSegment`, `draw_stacked_bar` | Segmented proportional category breakdown bar (used in System Settings -> Storage). |
| `tile.rs` | `Tile`, `draw_tile` | Interactive status-labeled control tile used in Quick Settings and dashboards. |

### Lists, Tables & Settings Rows

| File | Widgets / Helpers | Highlights |
| :--- | :--- | :--- |
| `listview.rs` | `ListView`, `ListItem`, `ListAction` | `44px` default row height, right badges, scrollbar dragging, and keyboard navigation. |
| `gridview.rs` | `GridView`, `GridItem`, `GridAction` | Multi-column icon/thumbnail grid with selection highlights and scrolling. |
| `tableview.rs` | `TableView`, `TableColumn`, `TableColSpec`, `SortDirection` | Sortable multi-column table (`draw_sort_triangle`) with compact/standard rows (*File Manager* and *System Monitor*). |
| `option_row.rs` | `OptionRow`, `SectionHeader`, `draw_option_row` | Standardized System Settings row with icon, title, subtitle, and right-aligned control. |
| `option_list.rs` | `OptionListItem`, `draw_option_list`, `interact_option_list` | Unified boxed selectable list (saved Wi-Fi networks, language, keyboard layouts, audio output devices, etc.). |

### Overlays, Menus & System Feedback

| File | Widgets / Helpers | Highlights |
| :--- | :--- | :--- |
| `contextmenu.rs` | `ContextMenuState`, `ContextMenuRow`, `MenuEntry` | `40px` item height (`CONTEXT_MENU_ITEM_HEIGHT`), theme-adaptive outline SVG icons, disabled item states, cascading submenus, upward-anchored popups (`open_above_anchor`), and blurred frosted glass synced with `launcher_blur` / `launcher_alpha` across Ring 0 and Ring 3. |
| `dialog.rs` | `draw_dialog_scrim`, `draw_dialog_shell`, `DialogTone` | System-wide dimmed dialog scrim and frosted-glass shell. |
| `modal.rs` | `ModalDialog`, `ModalKind`, `ModalResult` | Confirmation, text input, error, warning, and administrator elevation dialogs. |
| `toast.rs` | `draw_toast_card`, `draw_notification_card`, `ToastTone` | Top-right notification cards and transient toast popups. |
| `tooltip.rs` | `Tooltip`, `TooltipPlacement`, `compute_tooltip_rect`, `draw_tooltip` | `TOOLTIP_DELAY_MS` delayed screen-clamped hover tooltips across windows, panels, launcher, and apps. |
| `snapflyout.rs` | `SnapZone`, `SnapTile`, `draw_snap_flyout`, `draw_snap_preview` | 4-layout / 11-zone Snap Layouts menu triggered by hovering over a window's maximize/restore button. |
| `osd.rs` | `OsdKind`, `draw_osd_pill`, `OSD_WIDTH`, `OSD_HEIGHT` | Layer 5 frosted-glass `Fn+` / media-key HUD showing live **Volume**, **Mute**, and **Brightness** levels. |

---

## 4. Input, Focus & Interaction Metrics

- **Client Pointer Capture & Hover (`WindowManager::client_capture`):** Left-button drag and release events remain captured by the initiating window even outside its bounds so `Slider`, `ScrollState`, and marquee selection track smoothly.
- **Standardized Touch/Desktop Rhythm:** Core controls (`Button`, `ToggleSwitch`, `TabBar`, `SegmentedControl`, `ListView` rows) follow a unified `44px` height, while context menu entries use a crisp `40px` height.
- **Interactive Showcase (`uikit.artapp`):** Launched from the App Launcher or `open uikit`, **Artan UI Showcase** demonstrates widgets, themes, and interactive states live inside a Ring 3 `.artapp`.
