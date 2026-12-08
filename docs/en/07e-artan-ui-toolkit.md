# Phase 7E — Artan UI System Component Toolkit (`kernel/src/ui/kit/`)

Phase 7E introduces the native, zero-dependency, integer-only **Artan UI Component Toolkit (`kernel/src/ui/kit/`)**, giving all Artan OS desktop applications reusable, Light/Dark (`ArtanTheme`) frosted-glass widgets with unified focus, hover, keyboard navigation, and overlay handling.

## 1. Core Input & Layout Infrastructure

- **Client Pointer Capture & Hover (`WindowManager::client_capture`):** Left-button drag and release transitions (`left_held`, `left_released`) stay captured by the initiating client window so `Slider` thumbs and `ListView` scrollbars track smoothly even outside widget bounds. Idle mouse hover forwards to the focused window and only marks the scene dirty on widget hover transitions, preserving the `O(1)` fast cursor path.
- **Extended Keyboard Navigation (`kernel/src/drivers/keyboard.rs`):** Translates `0xE0` PS/2 navigation scancodes (`Up`, `Down`, `Left`, `Right`, `Home`, `End`, `Delete`) for rich keyboard interaction across text fields, sliders, dropdowns, and lists.
- **Focus & Popup Coordinator (`UiContext`):** Centralizes per-window `hovered`, `pressed`, `focused`, and `open_popup` states.
- **Unified Layout Component (`Layout` — `LayoutDirection::Vertical | Horizontal`):** Composable vertical (`Layout::vertical`) and horizontal (`Layout::horizontal`) flow cursors, spacers, and equal-split helpers (`Layout::split_equal`) eliminating brittle manual coordinate math.

## 2. Native Artan UI Widgets (`kernel/src/ui/kit/`)

| File | Widgets | Highlights |
| :--- | :--- | :--- |
| `kit/mod.rs` | `UiContext`, `WidgetEvent`, `TextTone`, `TextAlign` | Hover/focus/popup coordinator, standardized events, pixel-stroked checkmark (`✓`) & chevron (`v`/`^`). |
| `kit/layout.rs` | `Layout`, `LayoutDirection`, `Card`, `Label`, `Divider` | Vertical/horizontal flow layout (`Layout`), frosted or recessed `Card`, semantic aligned `Label`, and hairline `Divider`. |
| `kit/button.rs` | `Button` (`Primary`, `Secondary`, `Ghost`, `Danger`, `Toggle`) | Top specular highlight, hover tinting, press feedback, disabled styling, release-inside click. |
| `kit/textbox.rs` | `TextBox` | Blinking timer-locked caret, click-to-place cursor, horizontal scroll, placeholder, password (`*`) mode, inline clear (`x`) button. |
| `kit/checkbox.rs` | `CheckBox`, `ToggleSwitch` | Crisp vector checkmark box and pill-shaped sliding toggle switch. |
| `kit/selectbox.rs` | `SelectBox` | Two-phase z-layer protocol (`handle_overlay_mouse` / `render_overlay`) rendering a frosted-glass popup menu cleanly above sibling controls. |
| `kit/slider.rs` | `Slider` | Continuous drag capture, step snapping, right-aligned formatted unit badge (`px`, `%`), and arrow-key stepping. |
| `kit/progress.rs` | `ProgressBar` (`Accent`, `Success`, `Warning`, `Danger`) | Determinate percentage (`0..=100`) and smooth 50 FPS animated indeterminate pulse mode. |
| `kit/tabs.rs` | `TabBar` | Segmented frosted-glass tab strip with active accent pill and underline bar. |
| `kit/listview.rs` | `ListView`, `ListItem` | Scrollable rows with right-aligned badges, proportional draggable vertical scrollbar, hover/selection highlights, and keyboard navigation. |

## 3. Application Integrations

- **Wallpaper & Appearance (`SettingsApp` — `kernel/src/ui/apps/settings.rs`):** Refactored onto Artan UI widgets with 3 tabs (`Genel`, `Efektler`, `Duvar Kagidi`), featuring live `ToggleSwitch` / `Slider` controls for the Animation Engine and Effects Engine (`blur`, `alpha`, `shadow`, `corner radius`) plus a scrollable `ListView` wallpaper picker.
- **Artan UI Component Studio (`UiKitDemoApp` — `kernel/src/ui/apps/uikit_demo.rs`):** Launched from the Start Menu (`Artan UI Bilesenleri`) or `open uikit` shell command, showcasing every Phase 7E widget interactively across 3 tabs.
