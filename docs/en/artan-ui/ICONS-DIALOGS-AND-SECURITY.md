# Phases 7F–10: Icons, Dock Modes, Desktop Shortcuts, Dialogs & Security

This document summarizes the visual identity, desktop interaction, and security subsystems implemented across **Phases 7F, 8, 8A, 8B, 9, and 10**.

## 1. Phases 7F & 8 — Theme-Aware Icon Pack & Application Icons
- **`kernel/src/ui/icons.rs`:** 31 theme-adaptive system icons (`IconId`) plus `AppIcon` supporting both pack icons (`AppIcon::Pack`) and cached smooth-scaled VFS PNG/JPEG assets (`AppIcon::Image`).
- **Unified Placement:** Every window renders its `18x18` `AppIcon` on the **far left of the title bar**; the same icon is shared across the Start Menu, `Alt+Tab` switcher, Dockbar pills, and Dockbar hover previews.

## 2. Phase 8A — Selectable Dockbar Modes
- Persistent `DockDisplayMode::{IconAndTitle, IconOnly}` toggled from `SettingsApp` or `panel dock <icon|title>` and stored in `/Data/System/desktop.cfg`.

## 3. Phase 8B — Desktop Shortcuts, Marquee Selection & Context Menus
- **`kernel/src/ui/surface.rs`:** Draggable `86x90`-grid shortcuts persisted in `/Data/Artan/desktop_icons.cfg`, live rubber-band **Marquee selection rectangle**, double-click/`Enter` launch, and `Delete` removal.
- **`kernel/src/ui/context_menu.rs`:** Frosted-glass `38px` outline SVG right-click menus with cascading submenus, SDK context-menu extension actions (`libartan::ctx_menu`), upward-anchored menus (`open_above_anchor`, used by the Launcher Power menu), and **`disabled` item states** (`ContextMenuItem::with_disabled`, automatically disabling Desktop `Paste`/`Cut`/`Copy` when no copied/cut file paths exist in the clipboard).

## 4. Phase 9 — Artan UI Modal Dialogs (`Layer 5`)
- **`kernel/src/ui/dialog.rs`:** Reusable `Layer 5` frosted-glass modal dialogs built with unified `artan-ui` widgets (`Button`, `TextInput`, `Breadcrumb`, `SegmentedControl`, `ColorPicker`) and exposed to Ring 3 via `SYS_DIALOG (53)`:
  - **Message / Confirm / Input / Password / Color Picker:** System alerts, destructive confirmations, single-line text/password prompts, and the HSV system color picker (`dialog <info|confirm|input|open|save>`).
  - **Modern `740×480` File Open / Save As Dialog:** Left `Places` & `Storage` sidebar, Back / Up / New Folder toolbar, clickable editable **`Breadcrumb`**, and upward-expanding file-type filter selector.
  - **File / Folder / Shortcut Properties & POSIX Permissions Dialog (`dialog_kind::PROPERTIES = 7`):** Features a top **`General` | `Permissions`** `SegmentedControl` (`Tab` shortcut), shared identity card + live octal mode pill, **VFS / Folder Path** card with one-click **Copy Path** clipboard action (`"Copied"` confirmation), general metadata table, interactive 3×3 Owner/Group/Others × Read/Write/Execute POSIX matrix with quick presets (`Read-Only`, `Standard`, `Executable` / `Owner Only`), and a non-closing **`Apply` -> `OK`** workflow (`fs::chmod` + `fs::sync()` keeps the dialog open and turns `Apply` back into `OK`).

## 5. Phase 10 & 25A — User Accounts, `AdminAuthMode`, Runtime Permissions & Notification Policy
- **`kernel/src/security.rs`:** Salted iterative password hashing persisted in `/Data/System/users.cfg` with default `artan` (`artan`, **Admin**) and `guest` (empty password, **Standard**) accounts, `/Artan/Users/<user>` home directories, and full account management in **System Settings -> Users**.
- **Configurable `AdminAuthMode` (`Password` vs `Confirm Only`):** Applies uniformly to all Administrator elevation (UAC) and protected-action dialogs, configurable in **System Settings -> Users -> Administrator Settings** or via the `uac` CLI.
- **Interactive Runtime Permission Prompts (Phase 25A):** Capability-gated requests prompt the user in `Layer 5` and persist allow/deny decisions in `/Data/System/permissions.cfg` (`perm` CLI).
- **Per-App Notification Allow/Block Policy (`kernel/src/ui/notifications.rs`):** Enforced in `SYS_NOTIFY` and `notifications::push`, persisted in `/Data/System/notifications.cfg`, and managed per application under **System Settings -> Apps & Notifications**.
- **`kernel/src/ui/lock_screen.rs`:** `Layer 6` frosted-glass Lock / Switch-User overlay reachable via `lock` or the Launcher's blurred Power menu.
