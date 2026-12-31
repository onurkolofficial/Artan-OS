# Artan OS Standard MVC Application Architecture (`artan-ui` & `sdk/libartan-ui`)

Artan OS standardizes all Ring 3 GUI applications and hybrid shell layers around a clean, zero-dependency, pure-integer **MVC (Model–View–Controller + Layout + Data)** architecture powered by `artan-ui` (`id.rs`, `view_tree.rs`) and `sdk/libartan-ui` (`mvc.rs`).

Every first-party application in `apps/` follows this architecture, and `scripts/new-app.py` scaffolds new projects in the exact same structure—forming the foundation for **Phase 26B — Artan Software Studio (`studio.artapp`)**.

---

## 1. Standard Project Directory Structure

Static resources live at the project root (`assets/`, `locales/`, `app.manifest`), while all Rust code lives under `src/` in clear MVC modules:

```text
apps/artan_<name>/
├── .cargo/config.toml           # Links against ../../sdk/libartan/linker.ld (static ELF64)
├── Cargo.toml                   # Pure #![no_std] + alloc (only libartan & libartan-ui)
├── app.manifest                 # .artapp package metadata, icon, permissions
├── assets/
│   └── icon.png                 # 48×48 RGBA PNG embedded into the .artapp container
├── locales/
│   ├── en-US.artloc             # English strings (100% key parity with tr-TR)
│   └── tr-TR.artloc             # Turkish strings
└── src/
    ├── main.rs                  # Minimal root: module wiring + libartan::entry_point!(app::run)
    ├── app.rs                   # Window state struct, AppHandler lifecycle & run() entry
    ├── id.rs                    # Compile-time element IDs via artan_ids! { ... }
    ├── data/                    # Persistent stores, VFS I/O, IPC & driver/service adapters
    ├── models/                  # Pure domain state, value types, AppRoute enums
    ├── layouts/                 # Integer geometry + ViewTree element registration
    ├── controllers/             # Input handling, commands, keyboard shortcuts, state mutation
    └── views/                   # Pure Canvas rendering reading rects from ViewTree
```

> **Clean-Slate Rule:** Every module owns one responsibility—`views/` only draw from `ViewTree` rects and `models/`, `layouts/` compute integer geometry and register elements into `ViewTree`, `controllers/` mutate state and call `data/`, and `main.rs` contains zero business logic.

---

## 2. Unified Element ID Addressing (`getById`)

Artan UI provides deterministic, zero-allocation 32-bit FNV-1a element IDs (`artan-ui/src/id.rs`) implemented via the `IntoUiId` trait for both compile-time `WidgetId` constants and runtime `&str` / `&String` names.

Declare compile-time IDs in `src/id.rs` using `artan_ids!`:

```rust
use libartan_ui::{artan_ids, ui_id_indexed, WidgetId};

artan_ids! {
    CONTENT_CARD = "main.content_card",
    BTN_PRIMARY  = "main.btn_primary",
    BTN_RESET    = "main.btn_reset",
}

// Dynamic indexed elements (e.g. list rows, tabs, desktop grid cells):
pub fn row_id(index: usize) -> WidgetId {
    ui_id_indexed("list.row", index)
}
```

Because `ui_id("main.btn_primary")` evaluates to the exact same `u32` at compile time and runtime, **both styles are interchangeable on every `ViewTree` method**:

```rust
// Compile-time typed constant (autocomplete + typo checking)
let node_a = tree.getById(id::BTN_PRIMARY);
let rect_a = tree.rectOf(id::BTN_PRIMARY);

// Dynamic or string-based lookup (ideal for scripting & visual builders)
let node_b = tree.getById("main.btn_primary");
let rect_b = tree.rectOf("main.btn_primary");

assert_eq!(node_a.map(|n| n.id), node_b.map(|n| n.id));
```

---

## 3. `ViewTree` & `ElementNode` API Reference

`ViewTree` (`artan-ui/src/view_tree.rs`) bridges `layouts/`, `controllers/`, and `views/` by recording every element's rectangle, visibility, enabled state, keyboard focus participation, z-order, and tooltip key once per layout pass.

### Registering Elements (`layouts/`)
```rust
tree.beginLayout(); // Clears frame geometry while preserving focus, hidden & disabled state
shell.register(&mut tree);

tree.register(id::BTN_PRIMARY, Rect::new(14, 52, 136, 30))
    .focusable()
    .with_z(1)
    .with_tooltip("myapp.tooltip.primary")
    .with_tag(10);
```

### Querying, Mutating & Interacting (`controllers/` & `views/`)

| Method | Purpose |
| :--- | :--- |
| `beginLayout()` | Starts a new layout pass while preserving focus, `hidden_ids`, and `disabled_ids`. |
| `register(id, rect) -> &mut ElementNode` | Registers or updates an element's `Rect`; chain `.focusable()`, `.with_z(i16)`, `.with_tooltip(&'static str)`, `.with_tag(u32)`, `.set_visible(bool)`, `.set_enabled(bool)`. |
| `getById(id) -> Option<&ElementNode>` | Looks up a registered node by `id::VIEW_ID` or `"view_id"`. |
| `getByIdMut(id) -> Option<&mut ElementNode>` | Mutable lookup by `id::VIEW_ID` or `"view_id"`. |
| `rectOf(id) -> Rect` | Returns the node's `Rect` when registered and visible, or empty `Rect` otherwise. |
| `rawRectOf(id) -> Rect` | Returns the node's `Rect` regardless of visibility. |
| `setVisible(id, bool)` / `isVisible(id)` | Persistently hides or shows an element across layout passes (clears focus if hidden). |
| `setEnabled(id, bool)` / `isEnabled(id)` | Persistently enables or disables an element across layout passes (clears focus if disabled). |
| `focusById(id)` / `clearFocus()` / `focusedId()` / `isFocused(id)` | Explicit keyboard focus management. |
| `focusNext()` / `focusPrev()` | Automatic circular `Tab` / `Shift+Tab` traversal over visible, enabled, `.focusable()` elements. |
| `hitTest(x, y) -> Option<WidgetId>` | Top-most interactive element at `(x, y)` ordered by `z_order` then registration order. |
| `tooltipAt(x, y) -> Option<(WidgetId, Rect, &'static str)>` | Top-most visible tooltip anchor & `.artloc` key at `(x, y)` for `Tooltip::set_hover`. |
| `interact(&mut ui, id, ev) -> bool` | Runs `UiState::interact` only if the element is registered, visible, and enabled. |

---

## 4. Screen & Subpage Navigation (`AppRouter<R>`)

Multi-view applications (`Settings`, `Monitor`, `Devices`, `Clock`, `UIKit`, or `tabs`/`sidebar` templates) use `AppRouter<R: Copy + PartialEq>` for back/forward history:

```rust
use libartan_ui::AppRouter;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppRoute { Home, Details, Settings }

let mut router = AppRouter::new(AppRoute::Home);
router.push(AppRoute::Details);   // Truncates forward stack and navigates
assert!(router.can_back());
router.back();                    // Returns to AppRoute::Home
router.forward();                 // Returns to AppRoute::Details
router.replace(AppRoute::Settings); // Replaces current entry without growing history
router.reset(AppRoute::Home);     // Clears history back to a single root route
```

---

## 5. Reusable Ring 3 Layout Templates (`sdk/libartan-ui/src/mvc.rs`)

Instead of recalculating CSD chrome, toolbars, sidebars, split dividers, and status bars manually, compose your `layouts/` module using the 4 integer-only SDK layout skeletons. Each exposes standard slot IDs via `libartan_ui::slot_id` (`HEADER`, `TOOLBAR`, `AUX_BAR`, `SIDEBAR`, `BODY`, `LEFT_PANE`, `RIGHT_PANE`, `STATUSBAR`):

| Template | Structure | Best For |
| :--- | :--- | :--- |
| **`CsdToolbarLayout`** | CSD Header + optional Toolbar + Body + optional Status Bar | Utilities, viewers, editors (`Calculator`, `Archive`, `Photos`) |
| **`TabWorkspaceLayout`** | Chrome-style CSD Tab Bar + Toolbar + collapsible Aux Bar + Body + Status Bar | Tabbed editors & multi-document apps (`Notepad`, `Clock`) |
| **`SidebarDetailLayout`** | CSD Header + responsive collapsible Left Sidebar + Content Area + Status Bar | Settings, browsers, inspectors (`Settings`, `File Manager`, `Monitor`) |
| **`SplitWorkspaceLayout`** | CSD Header + optional Toolbar + draggable `SplitPane` (`LEFT_PANE` / `RIGHT_PANE`) + Status Bar | Master-detail, diff, dual-pane workspaces |

```rust
use libartan_ui::{slot_id, CsdToolbarLayout, ViewTree};

let shell = CsdToolbarLayout::compute(width, height, 48, 28, 14);
tree.beginLayout();
shell.register(&mut tree);
let body_rect = tree.rectOf(slot_id::BODY);
```

---

## 6. Scaffolding & Building New Applications (`scripts/new-app.py`)

Use `scripts/new-app.py` (or the `.bat` / `.ps1` / `.sh` wrappers) to generate a complete, warning-free, immediately buildable MVC project:

```bash
# Standard CSD + Toolbar MVC app (default) -> apps/artan_notes
python scripts/new-app.py notes --title "Quick Notes" --id "com.example.notes"

# Tabbed workspace with AppRouter
python scripts/new-app.py reader --layout tabs --title "Document Reader"

# Responsive Sidebar + Detail workspace
python scripts/new-app.py dashboard --layout sidebar --category System

# Draggable dual-pane SplitPane workspace
python scripts/new-app.py compare --layout split

# Ring 3 console / terminal CLI utility (libartan only)
python scripts/new-app.py hextool --layout cli

# Compile & pack into a CRC32-verified .artapp package (with optional installer)
python scripts/build-app.py apps/artan_notes --release --installer
```

Each generated GUI project automatically includes:
- Relative `Cargo.toml` and `.cargo/config.toml` paths (works inside `apps/` or any custom `--out-dir`),
- A generated 48×48 RGBA `assets/icon.png`,
- Matching `locales/en-US.artloc` and `locales/tr-TR.artloc` catalogs,
- Full `src/{main,app,id}.rs` + `src/{data,models,controllers,layouts,views}/` wiring with `ViewTree::getById`, `Tab`/`Shift+Tab` focus traversal, `Tooltip` hover support, `AppSettings` persistence, and `Color::TRANSPARENT` frosted-glass pass-through.

---

## 7. Reference Implementations & Roadmap Alignment

All first-party GUI applications and hybrid shell layers in `apps/` implement this standard:
- **Reference Pilots:** [`apps/artan_calculator/`](../../../apps/artan_calculator/), [`apps/artan_notepad/`](../../../apps/artan_notepad/)
- **Core System Apps:** [`apps/artan_filemanager/`](../../../apps/artan_filemanager/), [`apps/artan_monitor/`](../../../apps/artan_monitor/), [`apps/artan_settings/`](../../../apps/artan_settings/)
- **Productivity & Media Apps:** `artan_archive`, `artan_clock`, `artan_terminal`, `artan_devices`, `artan_installer`, `artan_guide`, `artan_media`, `artan_photos`, `artan_video`, `artan_capture`, `artan_camera`
- **Hybrid Desktop & Panel Shell:** [`apps/artan_desktop/`](../../../apps/artan_desktop/), [`apps/artan_shell/`](../../../apps/artan_shell/)

This unified structure directly enables **Phase 26B — Artan Software Studio (`studio.artapp`)**, allowing the future native IDE to generate, inspect, and visually bind GUI, CLI, driver (`.artdrv`), and daemon projects through a single predictable layout.

See also: [`APP-SDK-GUIDE.md`](APP-SDK-GUIDE.md) · [`APP-ARCHITECTURE.md`](../development/APP-ARCHITECTURE.md) · [`ARTAN-UI-TOOLKIT.md`](../artan-ui/ARTAN-UI-TOOLKIT.md)
