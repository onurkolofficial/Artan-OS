# Phases 7F–10: Icons, Dock Modes, Desktop Shortcuts, Dialogs & Security

This document summarizes the visual identity, desktop interaction, and security subsystems implemented across **Phases 7F, 8, 8A, 8B, 9, and 10**.

## 1. Phases 7F & 8 — Theme-Aware Icon Pack & Application Icons
- **`kernel/src/ui/icons.rs`:** 31 theme-adaptive system icons (`IconId`) plus `AppIcon` supporting both pack icons (`AppIcon::Pack`) and cached smooth-scaled VFS PNG/JPEG assets (`AppIcon::Image`).
- **Unified Placement:** Every window renders its `18x18` `AppIcon` on the **far left of the title bar**; the same icon is shared across the Start Menu, `Alt+Tab` switcher, Dockbar pills, and Dockbar hover previews.

## 2. Phase 8A — Selectable Dockbar Modes
- Persistent `DockDisplayMode::{IconAndTitle, IconOnly}` toggled from `SettingsApp` or `panel dock <icon|title>` and stored in `/Data/System/desktop.cfg`.

## 3. Phase 8B — Desktop Shortcuts, Marquee Selection & Context Menus
- **`kernel/src/ui/surface.rs`:** Draggable `86x90`-grid shortcuts persisted in `/Data/Artan/desktop_icons.cfg`, live rubber-band **Marquee selection rectangle**, double-click/`Enter` launch, and `Delete` removal.
- **`kernel/src/ui/context_menu.rs`:** Frosted-glass right-click desktop menu for quick launches, theme/floating toggles, shortcut reset, session lock, and the About dialog.

## 4. Phase 9 — Artan UI Modal Dialogs
- **`kernel/src/ui/dialog.rs`:** Reusable `Layer 5` modal dialogs (`MessageBox`, `ConfirmDialog`, `InputDialog`, and VFS `FileDialog` Open/Save As) built with Artan UI Kit widgets, testable via `dialog <info|confirm|input|open|save>`.

## 5. Phase 10 — User Accounts, Privileges & Lock Screen
- **`kernel/src/security.rs`:** Salted iterative password hashing persisted in `/Data/System/users.cfg` with default `artan` (`artan`, **Admin**) and `misafir` (empty password, **Standard**) accounts and `/Artan/Users/<user>` home directories.
- **System Write Protection:** Standard users cannot modify `/Data/System` or `/System/ui/Themes` without elevation (`sudo on` or an Admin session).
- **`kernel/src/ui/lock_screen.rs`:** `Layer 6` frosted-glass Lock / Switch-User overlay reachable via `lock`, the Start Menu `Kilitle` button, or the desktop right-click menu.
