"""Cross-platform Artan MVC application template generator library (`scripts/lib/new_app.py`).

Generates a standalone, immediately buildable `#![no_std]` + `alloc` Ring 3
Artan OS application following the standard Artan MVC architecture:
- Root resources: `assets/`, `locales/{en-US,tr-TR}.artloc`, `app.manifest`
- MVC Rust layout under `src/`:
  - `src/{main.rs, app.rs, id.rs}`
  - `src/{data/, models/, controllers/, layouts/, views/}`
- Supports both `tree.getById("view_id")` and `tree.getById(id::VIEW_ID)`,
  `AppRouter<AppRoute>`, `Tab`/`Shift+Tab` focus traversal, and 5 presets:
  `csd`, `tabs`, `sidebar`, `split`, and `cli`.

Zero external Python dependencies (Python 3.8+ standard library only).
"""

from __future__ import annotations

import argparse
import os
from pathlib import Path
import re
import struct
import sys
from typing import Dict, List, Optional, Sequence
import zlib

LIB_DIR = Path(__file__).resolve().parent
SCRIPT_DIR = LIB_DIR.parent
ROOT_DIR = SCRIPT_DIR.parent

PS_FLAG_ALIASES: Dict[str, str] = {
    "-layout": "--layout",
    "-id": "--id",
    "-title": "--title",
    "-category": "--category",
    "-author": "--author",
    "-outdir": "--out-dir",
    "-force": "--force",
    "-help": "--help",
    "-?": "--help",
}

VALID_LAYOUTS = ("csd", "tabs", "sidebar", "split", "cli")

_USE_COLOR = sys.stdout.isatty() and os.environ.get("NO_COLOR") is None


def _log(msg: str, color: str = "") -> None:
    if _USE_COLOR and color:
        codes = {"cyan": "\033[36m", "green": "\033[32m", "yellow": "\033[33m", "red": "\033[31m"}
        prefix = codes.get(color, "")
        if prefix:
            print(f"{prefix}{msg}\033[0m", flush=True)
            return
    print(msg, flush=True)


def _normalize_argv(argv: Sequence[str]) -> List[str]:
    out: List[str] = []
    for arg in argv:
        mapped = PS_FLAG_ALIASES.get(arg.lower())
        out.append(mapped if mapped is not None else arg)
    return out


def _sanitize_slug(raw: str) -> str:
    s = raw.strip().lower().replace("-", "_").replace(" ", "_")
    s = re.sub(r"[^a-z0-9_]", "", s)
    s = re.sub(r"_+", "_", s).strip("_")
    if s.startswith("artan_"):
        s = s[len("artan_"):]
    if not s or s[0].isdigit():
        raise ValueError(f"Invalid app name '{raw}': must contain letters and not start with a digit.")
    return s


def _default_title(slug: str) -> str:
    return " ".join(part.capitalize() for part in slug.split("_") if part)


def _rel_posix(target: Path, base: Path) -> str:
    return os.path.relpath(str(target), str(base)).replace("\\", "/")


def _write_text(path: Path, content: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(content, encoding="utf-8", newline="\n")


def _png_chunk(tag: bytes, payload: bytes) -> bytes:
    crc = zlib.crc32(tag + payload) & 0xFFFFFFFF
    return struct.pack(">I", len(payload)) + tag + payload + struct.pack(">I", crc)


def _generate_icon_png(path: Path) -> None:
    """Generates a crisp 48x48 rounded Artan-accent RGBA PNG using pure Python stdlib."""
    w = h = 48
    pad = 4
    rad = 10
    rows = bytearray()
    for y in range(h):
        rows.append(0)  # PNG filter type 0 (None)
        for x in range(w):
            in_x = pad <= x < w - pad
            in_y = pad <= y < h - pad
            inside = False
            if in_x and in_y:
                cx = min(max(x, pad + rad), w - pad - 1 - rad)
                cy = min(max(y, pad + rad), h - pad - 1 - rad)
                dx = x - cx
                dy = y - cy
                inside = (dx * dx + dy * dy) <= (rad * rad)
            if not inside:
                rows.extend((0, 0, 0, 0))
            else:
                # Subtle vertical Artan blue gradient + clean inner ring
                t = (y - pad) * 255 // (h - pad * 2)
                r = 38 + (t * 22) // 255
                g = 116 + (t * 26) // 255
                b = 242 - (t * 28) // 255
                # Draw subtle centered diamond glyph in pure white
                dc = abs(x - 24) + abs(y - 24)
                if 7 <= dc <= 10:
                    rows.extend((244, 248, 255, 255))
                else:
                    rows.extend((r, g, b, 255))

    ihdr = struct.pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0)
    idat = zlib.compress(bytes(rows), level=6)
    png = b"\x89PNG\r\n\x1a\n" + _png_chunk(b"IHDR", ihdr) + _png_chunk(b"IDAT", idat) + _png_chunk(b"IEND", b"")
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(png)


def _render_common_files(
    app_dir: Path,
    slug: str,
    app_id: str,
    title: str,
    category: str,
    author: str,
    layout: str,
    root_dir: Path,
) -> None:
    is_cli = layout == "cli"
    pkg_name = f"artan-{slug.replace('_', '-')}"
    libartan_rel = _rel_posix(root_dir / "sdk" / "libartan", app_dir)
    libartan_ui_rel = _rel_posix(root_dir / "sdk" / "libartan-ui", app_dir)
    linker_rel = _rel_posix(root_dir / "sdk" / "libartan" / "linker.ld", app_dir)

    _write_text(
        app_dir / ".cargo" / "config.toml",
        f"""[target.x86_64-unknown-none]
rustflags = [
    "-C", "link-arg=-T{linker_rel}",
    "-C", "relocation-model=static",
]
""",
    )

    ui_dep = "" if is_cli else f'libartan-ui = {{ path = "{libartan_ui_rel}" }}\n'
    kind_desc = "console utility" if is_cli else f"Artan MVC ({layout}) GUI application"
    _write_text(
        app_dir / "Cargo.toml",
        f"""[package]
name = "{pkg_name}"
version = "1.0.0"
edition = "2021"
authors = ["{author}"]
license = "MIT"
description = "Standalone Ring 3 {title} {kind_desc} for Artan OS."

[[bin]]
name = "{slug}"
path = "src/main.rs"

[dependencies]
libartan = {{ path = "{libartan_rel}" }}
{ui_dep}
[workspace]

[profile.dev]
panic = "abort"
opt-level = 2
strip = true

[profile.release]
panic = "abort"
opt-level = 2
lto = true
strip = true
""",
    )

    icon_line = "" if is_cli else "icon=assets/icon.png\n"
    _write_text(
        app_dir / "app.manifest",
        f"""# Artan OS Application Package Manifest (.artapp)
id={app_id}
name={title}
name_key={slug}.title
version=1.0.0.2701
category={category}
author={author}
description={title} application for Artan OS
description_key={slug}.description
entry={slug}
min_os_version=1.0.0.2701
{icon_line}permissions=storage.appdata
help_summary={title} application for Artan OS
help_usage={slug}
help_details=Standalone Ring 3 {title} {kind_desc} resolved automatically via $PATHS.
help_examples={slug}|open {slug}
""",
    )

    if not is_cli:
        _generate_icon_png(app_dir / "assets" / "icon.png")

    _write_text(
        app_dir / "locales" / "en-US.artloc",
        f"""# {title} Localization (English)
@format=artloc/1
@locale=en-US
@name=English
@fallback=en-US

[{slug}]
title={title}
description={title} application for Artan OS
tab.home=Home
tab.details=Details
action.increment=Increment
action.reset=Reset
tooltip.increment=Increase saved counter (+1)
tooltip.reset=Reset counter back to 0
status.ready=Ready
""",
    )

    _write_text(
        app_dir / "locales" / "tr-TR.artloc",
        f"""# {title} Yerelleştirmesi (Türkçe)
@format=artloc/1
@locale=tr-TR
@name=Türkçe
@fallback=en-US

[{slug}]
title={title}
description=Artan OS için {title} uygulaması
tab.home=Ana Sayfa
tab.details=Ayrıntılar
action.increment=Artır
action.reset=Sıfırla
tooltip.increment=Kayıtlı sayacı artır (+1)
tooltip.reset=Sayacı 0 değerine sıfırla
status.ready=Hazır
""",
    )


def _render_cli_sources(app_dir: Path, slug: str, app_id: str, title: str) -> None:
    _write_text(
        app_dir / "src" / "main.rs",
        f"""//! # {title} (`{slug}.artapp` — Ring 3 CLI Application)

#![no_std]
#![no_main]
#![allow(non_snake_case)]

extern crate alloc;

mod app;
mod controllers;
mod data;
mod models;

libartan::entry_point!(app::run);
""",
    )

    _write_text(app_dir / "src" / "data" / "mod.rs", "pub mod app_store;\n")
    _write_text(
        app_dir / "src" / "data" / "app_store.rs",
        """use alloc::format;

use libartan::settings::AppSettings;

use crate::models::app_model::APP_ID;

pub fn load_run_count() -> u32 {
    let settings = AppSettings::load(APP_ID);
    settings
        .get("runs")
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or(0)
}

pub fn save_run_count(runs: u32) {
    let mut settings = AppSettings::load(APP_ID);
    settings.set("runs", format!("{}", runs));
    let _ = settings.save();
}
""",
    )

    _write_text(app_dir / "src" / "models" / "mod.rs", "pub mod app_model;\n")
    _write_text(
        app_dir / "src" / "models" / "app_model.rs",
        f"""pub const APP_ID: &str = "{app_id}";
pub const LOCALE_NS: &str = "{slug}";

pub struct CliModel {{
    pub runs: u32,
}}

impl CliModel {{
    pub fn new(runs: u32) -> Self {{
        Self {{ runs }}
    }}
}}
""",
    )

    _write_text(app_dir / "src" / "controllers" / "mod.rs", "pub mod app_controller;\n")
    _write_text(
        app_dir / "src" / "controllers" / "app_controller.rs",
        f"""use libartan::locale::LocaleCatalog;
use libartan::println;

use crate::data::app_store;
use crate::models::app_model::{{CliModel, APP_ID, LOCALE_NS}};

pub fn execute(args: &str) -> i32 {{
    let loc = LocaleCatalog::for_current_app(APP_ID);
    let title = loc.tr(&alloc::format!("{{}}.title", LOCALE_NS), "{title}");
    let mut model = CliModel::new(app_store::load_run_count());

    let clean = args.trim();
    if clean == "--reset" {{
        app_store::save_run_count(0);
        println!("[{{}}] Counter reset to 0.", title);
        return 0;
    }}

    model.runs = model.runs.saturating_add(1);
    app_store::save_run_count(model.runs);
    if clean.is_empty() {{
        println!("[{{}}] Run #{{}} (pass --reset to clear)", title, model.runs);
    }} else {{
        println!("[{{}}] Run #{{}} — args: '{{}}'", title, model.runs, clean);
    }}
    0
}}
""",
    )

    _write_text(
        app_dir / "src" / "app.rs",
        """use crate::controllers::app_controller;

pub fn run(args: &str) -> i32 {
    app_controller::execute(args)
}
""",
    )


def _render_gui_sources(app_dir: Path, slug: str, app_id: str, title: str, layout: str) -> None:
    _write_text(
        app_dir / "src" / "main.rs",
        f"""//! # {title} (`{slug}.artapp` — Artan MVC `{layout}` Application)

#![no_std]
#![no_main]
#![allow(non_snake_case)]

extern crate alloc;

mod app;
mod controllers;
mod data;
mod id;
mod layouts;
mod models;
mod views;

libartan::entry_point!(app::run);
""",
    )

    # 1. id.rs
    extra_ids = ""
    if layout == "sidebar":
        extra_ids = """    NAV_HOME    = "nav.home",
    NAV_DETAILS = "nav.details",
"""
    _write_text(
        app_dir / "src" / "id.rs",
        f"""//! Compile-time UI element identifiers usable with both
//! `tree.getById(id::BTN_PRIMARY)` and `tree.getById("main.btn_primary")`.

use libartan_ui::artan_ids;

artan_ids! {{
    CONTENT_CARD = "main.content_card",
    BTN_PRIMARY  = "main.btn_primary",
    BTN_RESET    = "main.btn_reset",
{extra_ids}}}
""",
    )

    # 2. data/
    _write_text(app_dir / "src" / "data" / "mod.rs", "pub mod app_store;\n")
    _write_text(
        app_dir / "src" / "data" / "app_store.rs",
        """use alloc::format;

use libartan::settings::AppSettings;

use crate::models::app_model::APP_ID;

pub fn load_counter() -> u32 {
    let settings = AppSettings::load(APP_ID);
    settings
        .get("counter")
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or(0)
}

pub fn save_counter(counter: u32) {
    let mut settings = AppSettings::load(APP_ID);
    settings.set("counter", format!("{}", counter));
    let _ = settings.save();
}
""",
    )

    # 3. models/
    _write_text(app_dir / "src" / "models" / "mod.rs", "pub mod app_model;\n")
    route_block = ""
    if layout == "tabs":
        route_block = """
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppRoute {
    Home,
    Details,
}

impl AppRoute {
    pub fn from_index(idx: usize) -> Self {
        match idx {
            1 => Self::Details,
            _ => Self::Home,
        }
    }

    pub fn index(self) -> usize {
        match self {
            Self::Home => 0,
            Self::Details => 1,
        }
    }
}
"""
    elif layout == "sidebar":
        route_block = """
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppRoute {
    Home,
    Details,
}
"""
    _write_text(
        app_dir / "src" / "models" / "app_model.rs",
        f"""use alloc::string::String;

pub const APP_ID: &str = "{app_id}";
{route_block}
pub struct AppModel {{
    pub counter: u32,
    pub status: String,
}}

impl AppModel {{
    pub fn new(counter: u32, ready_text: String) -> Self {{
        Self {{
            counter,
            status: ready_text,
        }}
    }}
}}
""",
    )

    # 4. layouts/
    _write_text(app_dir / "src" / "layouts" / "mod.rs", "pub mod main_layout;\n")
    if layout == "csd":
        layout_rs = f"""use libartan_ui::{{
    CsdToolbarLayout, Rect, ViewTree, BUTTON_HEIGHT, BUTTON_HEIGHT_COMPACT,
}};

use crate::id;

pub struct MainLayout;

impl MainLayout {{
    pub fn build(tree: &mut ViewTree, width: i32, height: i32) {{
        let shell = CsdToolbarLayout::compute(width, height, 48, 28, 14);
        tree.beginLayout();
        shell.register(tree);

        let tb_y = shell.toolbar.y + (shell.toolbar.h - BUTTON_HEIGHT_COMPACT) / 2;
        tree.register(id::BTN_PRIMARY, Rect::new(14, tb_y, 136, BUTTON_HEIGHT_COMPACT))
            .focusable()
            .with_tooltip("{slug}.tooltip.increment");
        tree.register(id::BTN_RESET, Rect::new(158, tb_y, 112, BUTTON_HEIGHT_COMPACT))
            .focusable()
            .with_tooltip("{slug}.tooltip.reset");

        let card_h = (shell.body.h).max(BUTTON_HEIGHT + 48);
        tree.register(
            id::CONTENT_CARD,
            Rect::new(shell.body.x, shell.body.y, shell.body.w, card_h),
        );
    }}
}}
"""
    elif layout == "tabs":
        layout_rs = f"""use libartan_ui::{{
    Rect, TabWorkspaceLayout, ViewTree, BUTTON_HEIGHT_COMPACT,
}};

use crate::id;

pub struct MainLayout;

impl MainLayout {{
    pub fn build(tree: &mut ViewTree, width: i32, height: i32) {{
        let shell = TabWorkspaceLayout::compute(width, height, 48, 0, 28, 14);
        tree.beginLayout();
        shell.register(tree);

        let tb_y = shell.toolbar.y + (shell.toolbar.h - BUTTON_HEIGHT_COMPACT) / 2;
        tree.register(id::BTN_PRIMARY, Rect::new(14, tb_y, 136, BUTTON_HEIGHT_COMPACT))
            .focusable()
            .with_tooltip("{slug}.tooltip.increment");
        tree.register(id::BTN_RESET, Rect::new(158, tb_y, 112, BUTTON_HEIGHT_COMPACT))
            .focusable()
            .with_tooltip("{slug}.tooltip.reset");
        tree.register(id::CONTENT_CARD, shell.body);
    }}
}}
"""
    elif layout == "sidebar":
        layout_rs = f"""use libartan_ui::{{
    Rect, SidebarDetailLayout, ViewTree, BUTTON_HEIGHT, SIDEBAR_ITEM_HEIGHT,
}};

use crate::id;

pub struct MainLayout;

impl MainLayout {{
    pub fn build(tree: &mut ViewTree, width: i32, height: i32) {{
        let shell = SidebarDetailLayout::compute(width, height, 200, 480, false, 28, 14);
        tree.beginLayout();
        shell.register(tree);

        if shell.sidebar_visible {{
            let sx = shell.sidebar.x + 8;
            let sw = (shell.sidebar.w - 16).max(60);
            tree.register(id::NAV_HOME, Rect::new(sx, shell.sidebar.y + 10, sw, SIDEBAR_ITEM_HEIGHT))
                .focusable();
            tree.register(
                id::NAV_DETAILS,
                Rect::new(sx, shell.sidebar.y + 16 + SIDEBAR_ITEM_HEIGHT, sw, SIDEBAR_ITEM_HEIGHT),
            )
            .focusable();
        }}

        tree.register(id::CONTENT_CARD, shell.content);
        let bx = shell.content.x + 18;
        let by = shell.content.y + 84;
        tree.register(id::BTN_PRIMARY, Rect::new(bx, by, 144, BUTTON_HEIGHT))
            .focusable()
            .with_tooltip("{slug}.tooltip.increment");
        tree.register(id::BTN_RESET, Rect::new(bx + 154, by, 120, BUTTON_HEIGHT))
            .focusable()
            .with_tooltip("{slug}.tooltip.reset");
    }}
}}
"""
    else:  # split
        layout_rs = f"""use libartan_ui::{{
    Rect, SplitPane, SplitWorkspaceLayout, ViewTree, BUTTON_HEIGHT_COMPACT,
}};

use crate::id;

pub struct MainLayout;

impl MainLayout {{
    pub fn build(tree: &mut ViewTree, width: i32, height: i32, split: &SplitPane) {{
        let shell = SplitWorkspaceLayout::compute(width, height, 48, 28, 14, split);
        tree.beginLayout();
        shell.register(tree);

        let tb_y = shell.toolbar.y + (shell.toolbar.h - BUTTON_HEIGHT_COMPACT) / 2;
        tree.register(id::BTN_PRIMARY, Rect::new(14, tb_y, 136, BUTTON_HEIGHT_COMPACT))
            .focusable()
            .with_tooltip("{slug}.tooltip.increment");
        tree.register(id::BTN_RESET, Rect::new(158, tb_y, 112, BUTTON_HEIGHT_COMPACT))
            .focusable()
            .with_tooltip("{slug}.tooltip.reset");
        tree.register(id::CONTENT_CARD, shell.right_pane);
    }}
}}
"""
    _write_text(app_dir / "src" / "layouts" / "main_layout.rs", layout_rs)

    # 5. controllers/
    _write_text(app_dir / "src" / "controllers" / "mod.rs", "pub mod app_controller;\n")
    ctrl_extra_imports = ""
    csd_interact = """        if self.csd.interact_header(win, &mut self.ui, ev, &[]) {
            let _ = self.ui.finish(ev);
            return true;
        }"""
    extra_pointer_logic = ""
    if layout == "tabs":
        ctrl_extra_imports = "use libartan_ui::CsdAction;\nuse crate::models::app_model::AppRoute;\n"
        csd_interact = """        match self.csd.interact_tabs(win, &mut self.ui, ev, 2, false, false) {
            CsdAction::TabSelected(idx) => {
                self.router.push(AppRoute::from_index(idx));
                let _ = self.ui.finish(ev);
                return true;
            }
            _ => {}
        }"""
    elif layout == "sidebar":
        ctrl_extra_imports = "use crate::models::app_model::AppRoute;\n"
        extra_pointer_logic = """        if self.tree.interact(&mut self.ui, id::NAV_HOME, ev) {
            self.router.push(AppRoute::Home);
            dirty = true;
        }
        if self.tree.interact(&mut self.ui, id::NAV_DETAILS, ev) {
            self.router.push(AppRoute::Details);
            dirty = true;
        }
"""
    elif layout == "split":
        extra_pointer_logic = """        let split_area = self.tree.rectOf(libartan_ui::slot_id::BODY);
        if self.split.interact(win, split_area, ev) {
            self.rebuild_layout();
            dirty = true;
        }
"""

    _write_text(
        app_dir / "src" / "controllers" / "app_controller.rs",
        f"""use alloc::format;

use libartan::uptime_ms;
use libartan_ui::{{keys, shift_held, ArtanWindow, PointerEvent}};
{ctrl_extra_imports}
use crate::app::AppState;
use crate::data::app_store;
use crate::id;

impl AppState {{
    pub(crate) fn increment(&mut self) {{
        self.model.counter = self.model.counter.saturating_add(1);
        app_store::save_counter(self.model.counter);
        // Demonstrates both typed `id::BTN_PRIMARY` and string `"main.btn_primary"` lookup:
        let active = self.tree.getById(id::BTN_PRIMARY).is_some()
            && self.tree.getById("main.btn_primary").is_some();
        self.model.status = if active {{
            format!("Counter: {{}}", self.model.counter)
        }} else {{
            format!("{{}}", self.model.counter)
        }};
    }}

    pub(crate) fn reset_counter(&mut self) {{
        self.model.counter = 0;
        app_store::save_counter(0);
        self.model.status = self.loc.tr("{slug}.status.ready", "Ready");
    }}

    pub(crate) fn handle_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {{
        self.rebuild_layout();
        self.ui.begin(ev);

{csd_interact}

        let mut dirty = false;
{extra_pointer_logic}        if self.tree.interact(&mut self.ui, id::BTN_PRIMARY, ev) {{
            self.increment();
            dirty = true;
        }}
        if self.tree.interact(&mut self.ui, id::BTN_RESET, ev) {{
            self.reset_counter();
            dirty = true;
        }}

        if let PointerEvent::Move {{ x, y }} = ev {{
            if let Some((wid, anchor, tip_key)) = self.tree.tooltipAt(x, y) {{
                let tip = self.loc.tr(tip_key, tip_key);
                if self.tooltip.set_hover(wid, anchor, &tip, None, uptime_ms()) {{
                    dirty = true;
                }}
            }} else if self.tooltip.clear() {{
                dirty = true;
            }}
        }} else if matches!(ev, PointerEvent::Down {{ .. }}) && self.tooltip.clear() {{
            dirty = true;
        }}

        self.ui.finish(ev) || dirty
    }}

    pub(crate) fn handle_key(&mut self, ch: char) -> bool {{
        match ch {{
            keys::TAB => {{
                if shift_held() {{
                    self.tree.focusPrev();
                }} else {{
                    self.tree.focusNext();
                }}
                true
            }}
            '\\r' | '\\n' | ' ' => {{
                if self.tree.isFocused(id::BTN_RESET) {{
                    self.reset_counter();
                }} else {{
                    self.increment();
                }}
                true
            }}
            _ => false,
        }}
    }}
}}
""",
    )

    # 6. views/
    _write_text(app_dir / "src" / "views" / "mod.rs", "pub mod main_view;\n")
    if layout == "csd":
        view_rs = f"""use alloc::format;

use libartan_ui::{{
    draw_button, draw_card, draw_divider, slot_id, ButtonVariant, Canvas, Color, CsdState, Rect,
    Theme,
}};

use crate::app::AppState;
use crate::id;

impl AppState {{
    pub(crate) fn render_main(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {{
        self.rebuild_layout();
        canvas.clear(Color::TRANSPARENT);

        let title = self.loc.tr("{slug}.title", "{title}");
        let badge = format!("#{{}}", self.model.counter);
        CsdState::draw_header(canvas, theme, &self.ui, &title, &badge);

        let inc_lbl = self.loc.tr("{slug}.action.increment", "Increment");
        let rst_lbl = self.loc.tr("{slug}.action.reset", "Reset");
        let r_inc = self.tree.rectOf(id::BTN_PRIMARY);
        let r_rst = self.tree.rectOf("main.btn_reset");
        draw_button(canvas, theme, &self.ui, id::BTN_PRIMARY, r_inc, &inc_lbl, ButtonVariant::Primary, 1);
        draw_button(canvas, theme, &self.ui, id::BTN_RESET, r_rst, &rst_lbl, ButtonVariant::Standard, 1);

        let card = self.tree.rectOf(id::CONTENT_CARD);
        draw_card(canvas, theme, card, 12);
        canvas.draw_text_px(card.x + 18, card.y + 18, &title, theme.text_primary, 18, (card.w - 36).max(40));
        let desc = self.loc.tr("{slug}.description", "{title} application for Artan OS");
        canvas.draw_text_px(card.x + 18, card.y + 46, &desc, theme.text_muted, 13, (card.w - 36).max(40));
        let stat = format!("Counter value: {{}}", self.model.counter);
        canvas.draw_text_px(card.x + 18, card.y + 82, &stat, theme.accent, 16, (card.w - 36).max(40));

        let sb = self.tree.rectOf(slot_id::STATUSBAR);
        draw_divider(canvas, theme, 12, sb.y, (self.win_w - 24).max(16));
        canvas.draw_text_px(14, sb.y + 6, &self.model.status, theme.text_muted, 12, (self.win_w - 28).max(40));

        self.tooltip.draw(canvas, theme, Rect::new(0, 0, self.win_w, self.win_h));
    }}
}}
"""
    elif layout == "tabs":
        view_rs = f"""use alloc::format;

use libartan_ui::{{
    draw_button, draw_card, draw_divider, slot_id, ButtonVariant, Canvas, Color, CsdState, Rect,
    Theme,
}};

use crate::app::AppState;
use crate::id;
use crate::models::app_model::AppRoute;

impl AppState {{
    pub(crate) fn render_main(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {{
        self.rebuild_layout();
        canvas.clear(Color::TRANSPARENT);

        let t_home = self.loc.tr("{slug}.tab.home", "Home");
        let t_details = self.loc.tr("{slug}.tab.details", "Details");
        let tabs = [t_home.as_str(), t_details.as_str()];
        CsdState::draw_tabs(canvas, theme, &self.ui, &tabs, self.router.current().index(), false, false);

        let inc_lbl = self.loc.tr("{slug}.action.increment", "Increment");
        let rst_lbl = self.loc.tr("{slug}.action.reset", "Reset");
        draw_button(canvas, theme, &self.ui, id::BTN_PRIMARY, self.tree.rectOf(id::BTN_PRIMARY), &inc_lbl, ButtonVariant::Primary, 1);
        draw_button(canvas, theme, &self.ui, id::BTN_RESET, self.tree.rectOf("main.btn_reset"), &rst_lbl, ButtonVariant::Standard, 1);

        let card = self.tree.rectOf(id::CONTENT_CARD);
        draw_card(canvas, theme, card, 12);
        match self.router.current() {{
            AppRoute::Home => {{
                let title = self.loc.tr("{slug}.title", "{title}");
                canvas.draw_text_px(card.x + 18, card.y + 18, &title, theme.text_primary, 18, (card.w - 36).max(40));
                let stat = format!("Counter: {{}}", self.model.counter);
                canvas.draw_text_px(card.x + 18, card.y + 52, &stat, theme.accent, 16, (card.w - 36).max(40));
            }}
            AppRoute::Details => {{
                let desc = self.loc.tr("{slug}.description", "{title} application for Artan OS");
                canvas.draw_text_px(card.x + 18, card.y + 18, &t_details, theme.text_primary, 18, (card.w - 36).max(40));
                canvas.draw_text_px(card.x + 18, card.y + 50, &desc, theme.text_muted, 13, (card.w - 36).max(40));
            }}
        }}

        let sb = self.tree.rectOf(slot_id::STATUSBAR);
        draw_divider(canvas, theme, 12, sb.y, (self.win_w - 24).max(16));
        canvas.draw_text_px(14, sb.y + 6, &self.model.status, theme.text_muted, 12, (self.win_w - 28).max(40));

        self.tooltip.draw(canvas, theme, Rect::new(0, 0, self.win_w, self.win_h));
    }}
}}
"""
    elif layout == "sidebar":
        view_rs = f"""use alloc::format;

use libartan_ui::{{
    draw_button, draw_card, draw_divider, draw_sidebar_item, draw_sidebar_panel, slot_id,
    ButtonVariant, Canvas, Color, CsdState, IconId, Rect, Theme,
}};

use crate::app::AppState;
use crate::id;
use crate::models::app_model::AppRoute;

impl AppState {{
    pub(crate) fn render_main(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {{
        self.rebuild_layout();
        canvas.clear(Color::TRANSPARENT);

        let title = self.loc.tr("{slug}.title", "{title}");
        let badge = format!("#{{}}", self.model.counter);
        CsdState::draw_header(canvas, theme, &self.ui, &title, &badge);

        let sb_panel = self.tree.rectOf(slot_id::SIDEBAR);
        if sb_panel.w > 0 {{
            draw_sidebar_panel(canvas, theme, sb_panel);
            let t_home = self.loc.tr("{slug}.tab.home", "Home");
            let t_details = self.loc.tr("{slug}.tab.details", "Details");
            let cur = self.router.current();
            draw_sidebar_item(canvas, theme, &self.ui, id::NAV_HOME, self.tree.rectOf(id::NAV_HOME), &t_home, IconId::Home, cur == AppRoute::Home);
            draw_sidebar_item(canvas, theme, &self.ui, id::NAV_DETAILS, self.tree.rectOf(id::NAV_DETAILS), &t_details, IconId::Info, cur == AppRoute::Details);
        }}

        let card = self.tree.rectOf(id::CONTENT_CARD);
        draw_card(canvas, theme, card, 12);
        let heading = match self.router.current() {{
            AppRoute::Home => self.loc.tr("{slug}.tab.home", "Home"),
            AppRoute::Details => self.loc.tr("{slug}.tab.details", "Details"),
        }};
        canvas.draw_text_px(card.x + 18, card.y + 18, &heading, theme.text_primary, 18, (card.w - 36).max(40));
        let stat = format!("Counter: {{}}", self.model.counter);
        canvas.draw_text_px(card.x + 18, card.y + 48, &stat, theme.accent, 15, (card.w - 36).max(40));

        let inc_lbl = self.loc.tr("{slug}.action.increment", "Increment");
        let rst_lbl = self.loc.tr("{slug}.action.reset", "Reset");
        draw_button(canvas, theme, &self.ui, id::BTN_PRIMARY, self.tree.rectOf(id::BTN_PRIMARY), &inc_lbl, ButtonVariant::Primary, 1);
        draw_button(canvas, theme, &self.ui, id::BTN_RESET, self.tree.rectOf("main.btn_reset"), &rst_lbl, ButtonVariant::Standard, 1);

        let st = self.tree.rectOf(slot_id::STATUSBAR);
        draw_divider(canvas, theme, 12, st.y, (self.win_w - 24).max(16));
        canvas.draw_text_px(14, st.y + 6, &self.model.status, theme.text_muted, 12, (self.win_w - 28).max(40));

        self.tooltip.draw(canvas, theme, Rect::new(0, 0, self.win_w, self.win_h));
    }}
}}
"""
    else:  # split
        view_rs = f"""use alloc::format;

use libartan_ui::{{
    draw_button, draw_card, draw_divider, slot_id, ButtonVariant, Canvas, Color, CsdState, Rect,
    Theme,
}};

use crate::app::AppState;
use crate::id;

impl AppState {{
    pub(crate) fn render_main(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {{
        self.rebuild_layout();
        canvas.clear(Color::TRANSPARENT);

        let title = self.loc.tr("{slug}.title", "{title}");
        let badge = format!("#{{}}", self.model.counter);
        CsdState::draw_header(canvas, theme, &self.ui, &title, &badge);

        let inc_lbl = self.loc.tr("{slug}.action.increment", "Increment");
        let rst_lbl = self.loc.tr("{slug}.action.reset", "Reset");
        draw_button(canvas, theme, &self.ui, id::BTN_PRIMARY, self.tree.rectOf(id::BTN_PRIMARY), &inc_lbl, ButtonVariant::Primary, 1);
        draw_button(canvas, theme, &self.ui, id::BTN_RESET, self.tree.rectOf("main.btn_reset"), &rst_lbl, ButtonVariant::Standard, 1);

        let left = self.tree.rectOf(slot_id::LEFT_PANE);
        let right = self.tree.rectOf(id::CONTENT_CARD);
        let body = self.tree.rectOf(slot_id::BODY);
        draw_card(canvas, theme, left, 10);
        draw_card(canvas, theme, right, 10);
        self.split.draw(canvas, theme, body);

        let t_home = self.loc.tr("{slug}.tab.home", "Home");
        let t_details = self.loc.tr("{slug}.tab.details", "Details");
        canvas.draw_text_px(left.x + 14, left.y + 14, &t_home, theme.text_primary, 16, (left.w - 28).max(40));
        let stat = format!("Counter: {{}}", self.model.counter);
        canvas.draw_text_px(left.x + 14, left.y + 44, &stat, theme.accent, 14, (left.w - 28).max(40));

        canvas.draw_text_px(right.x + 14, right.y + 14, &t_details, theme.text_primary, 16, (right.w - 28).max(40));
        let desc = self.loc.tr("{slug}.description", "{title} application for Artan OS");
        canvas.draw_text_px(right.x + 14, right.y + 44, &desc, theme.text_muted, 13, (right.w - 28).max(40));

        let sb = self.tree.rectOf(slot_id::STATUSBAR);
        draw_divider(canvas, theme, 12, sb.y, (self.win_w - 24).max(16));
        canvas.draw_text_px(14, sb.y + 6, &self.model.status, theme.text_muted, 12, (self.win_w - 28).max(40));

        self.tooltip.draw(canvas, theme, Rect::new(0, 0, self.win_w, self.win_h));
    }}
}}
"""
    _write_text(app_dir / "src" / "views" / "main_view.rs", view_rs)

    # 7. app.rs
    extra_ui_imp = ""
    extra_model_imp = ""
    extra_field = ""
    extra_init = ""
    rebuild_call = "MainLayout::build(&mut self.tree, self.win_w, self.win_h);"
    if layout in ("tabs", "sidebar"):
        extra_ui_imp = "AppRouter, "
        extra_model_imp = ", AppRoute"
        extra_field = "    pub(crate) router: AppRouter<AppRoute>,\n"
        extra_init = "            router: AppRouter::new(AppRoute::Home),\n"
    elif layout == "split":
        extra_ui_imp = "SplitOrientation, SplitPane, "
        extra_field = "    pub(crate) split: SplitPane,\n"
        extra_init = "            split: SplitPane::new(SplitOrientation::Horizontal, 380).with_min_sizes(160, 220),\n"
        rebuild_call = "MainLayout::build(&mut self.tree, self.win_w, self.win_h, &self.split);"

    _write_text(
        app_dir / "src" / "app.rs",
        f"""use libartan::locale::LocaleCatalog;
use libartan_ui::{{
    {extra_ui_imp}AppHandler, ArtanApp, ArtanWindow, Canvas, CsdState, PointerEvent, Theme, Tooltip,
    UiState, ViewTree, WindowConfig,
}};

use crate::data::app_store;
use crate::layouts::main_layout::MainLayout;
use crate::models::app_model::{{AppModel, APP_ID{extra_model_imp}}};

pub(crate) struct AppState {{
    pub(crate) loc: LocaleCatalog,
    pub(crate) ui: UiState,
    pub(crate) csd: CsdState,
    pub(crate) tooltip: Tooltip,
    pub(crate) tree: ViewTree,
{extra_field}    pub(crate) model: AppModel,
    pub(crate) win_w: i32,
    pub(crate) win_h: i32,
}}

impl AppState {{
    fn new() -> Self {{
        let loc = LocaleCatalog::for_current_app(APP_ID);
        let ready = loc.tr("{slug}.status.ready", "Ready");
        let counter = app_store::load_counter();
        Self {{
            loc,
            ui: UiState::new(),
            csd: CsdState::new(),
            tooltip: Tooltip::new(),
            tree: ViewTree::new(),
{extra_init}            model: AppModel::new(counter, ready),
            win_w: 680,
            win_h: 460,
        }}
    }}

    pub(crate) fn rebuild_layout(&mut self) {{
        {rebuild_call}
    }}
}}

impl AppHandler for AppState {{
    fn onCreate(&mut self, win: &mut ArtanWindow) {{
        let title = self.loc.tr("{slug}.title", "{title}");
        win.setTitle(&title);
        self.rebuild_layout();
    }}

    fn onResize(&mut self, _win: &mut ArtanWindow, width: i32, height: i32) {{
        self.win_w = width.max(360);
        self.win_h = height.max(260);
        self.rebuild_layout();
    }}

    fn onLanguageChanged(&mut self, win: &mut ArtanWindow) {{
        self.loc = LocaleCatalog::for_current_app(APP_ID);
        let title = self.loc.tr("{slug}.title", "{title}");
        win.setTitle(&title);
    }}

    fn onTick(&mut self, _win: &mut ArtanWindow, now_ms: u64) -> bool {{
        self.tooltip.update(now_ms)
    }}

    fn onMouseMove(&mut self, win: &mut ArtanWindow, x: i32, y: i32, _left_held: bool) -> bool {{
        self.handle_pointer(win, PointerEvent::Move {{ x, y }})
    }}

    fn onMouseDown(&mut self, win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {{
        self.handle_pointer(win, PointerEvent::Down {{ x, y, button }})
    }}

    fn onMouseUp(&mut self, win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {{
        self.handle_pointer(win, PointerEvent::Up {{ x, y, button }})
    }}

    fn onKey(&mut self, _win: &mut ArtanWindow, ch: char) -> bool {{
        self.handle_key(ch)
    }}

    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {{
        self.render_main(canvas, theme);
    }}

    fn onSaveState(&mut self) {{
        app_store::save_counter(self.model.counter);
    }}
}}

pub fn run(_args: &str) -> i32 {{
    let loc = LocaleCatalog::for_current_app(APP_ID);
    let title = loc.tr("{slug}.title", "{title}");
    ArtanApp::run_csd(
        WindowConfig {{
            app_id: APP_ID,
            title: &title,
            width: 680,
            height: 460,
            min_width: 420,
            min_height: 300,
        }},
        AppState::new(),
    )
}}
""",
    )


def scaffold_app(
    name: str,
    layout: str = "csd",
    app_id: str = "",
    title: str = "",
    category: str = "Utilities",
    author: str = "Artan Developer",
    out_dir: str = "apps",
    force: bool = False,
    root_dir: Optional[Path] = None,
) -> Path:
    """Scaffolds a standalone Artan OS MVC application and returns the created directory."""
    if layout not in VALID_LAYOUTS:
        raise ValueError(f"Unsupported layout '{layout}': expected one of {', '.join(VALID_LAYOUTS)}")

    base_root = Path(root_dir).resolve() if root_dir is not None else ROOT_DIR
    slug = _sanitize_slug(name)
    resolved_id = app_id.strip() if app_id.strip() else f"com.example.{slug}"
    resolved_title = title.strip() if title.strip() else _default_title(slug)

    out_base = Path(out_dir)
    if not out_base.is_absolute():
        out_base = base_root / out_base
    app_dir = (out_base / f"artan_{slug}").resolve()

    if app_dir.exists() and not force:
        raise RuntimeError(f"Target directory already exists: {app_dir} (pass --force to overwrite)")

    _render_common_files(app_dir, slug, resolved_id, resolved_title, category, author, layout, base_root)
    if layout == "cli":
        _render_cli_sources(app_dir, slug, resolved_id, resolved_title)
    else:
        _render_gui_sources(app_dir, slug, resolved_id, resolved_title, layout)

    return app_dir


def parse_args(argv: Optional[Sequence[str]] = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        prog="new-app.py",
        description="Scaffold a new standalone Artan OS MVC application ready for scripts/build-app.py.",
    )
    parser.add_argument("name", help="Short app name (e.g. 'notes' -> apps/artan_notes).")
    parser.add_argument(
        "--layout",
        choices=VALID_LAYOUTS,
        default="csd",
        help="MVC layout preset: csd (default), tabs, sidebar, split, or cli.",
    )
    parser.add_argument("--id", dest="app_id", default="", help="Reverse-DNS app id (default: com.example.<slug>).")
    parser.add_argument("--title", default="", help="Human-readable display title.")
    parser.add_argument("--category", default="Utilities", help="App category in app.manifest (default: Utilities).")
    parser.add_argument("--author", default="Artan Developer", help="Author name in Cargo.toml & app.manifest.")
    parser.add_argument("--out-dir", default="apps", help="Parent directory for the generated project (default: apps).")
    parser.add_argument("--force", action="store_true", help="Overwrite target directory if it already exists.")
    return parser.parse_args(_normalize_argv(sys.argv[1:] if argv is None else argv))


def main(argv: Optional[Sequence[str]] = None) -> int:
    try:
        args = parse_args(argv)
        slug = _sanitize_slug(args.name)
        app_id = args.app_id.strip() if args.app_id.strip() else f"com.example.{slug}"
        title = args.title.strip() if args.title.strip() else _default_title(slug)

        out_base = Path(args.out_dir)
        if not out_base.is_absolute():
            out_base = ROOT_DIR / out_base
        target_preview = (out_base / f"artan_{slug}").resolve()
        _log(f"[Artan SDK] Scaffolding '{title}' ({app_id}, layout={args.layout}) -> {target_preview}", "cyan")

        app_dir = scaffold_app(
            name=args.name,
            layout=args.layout,
            app_id=app_id,
            title=title,
            category=args.category,
            author=args.author,
            out_dir=args.out_dir,
            force=args.force,
            root_dir=ROOT_DIR,
        )

        rel_hint = _rel_posix(app_dir, ROOT_DIR) if str(app_dir).startswith(str(ROOT_DIR)) else str(app_dir)
        _log(f"[Artan SDK] Created Artan MVC app at {app_dir}", "green")
        _log(f"Next step: python scripts/build-app.py {rel_hint} --release", "yellow")
        return 0
    except Exception as exc:
        _log(f"[Artan SDK] ERROR: {exc}", "red")
        return 1


if __name__ == "__main__":
    sys.exit(main())
