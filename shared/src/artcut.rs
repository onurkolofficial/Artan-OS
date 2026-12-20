//! # Artan OS Desktop Shortcut Format (`.artcut` v1 — `shared/src/artcut.rs`)
//!
//! Zero-allocation, pure `#![no_std]` (`core`-only) parser and serializer for
//! standardized `.artcut` desktop shortcut files synchronized with
//! `/Artan/Users/<user>/Desktop/`.
//!
//! ## File Format (`UTF-8` key-value text)
//! ```ini
//! [ArtanShortcut]
//! version=1
//! name=Terminal
//! name_key=shortcut.terminal
//! type=app
//! target=/System/Apps/terminal.artapp
//! icon=terminal
//! args=
//! col=0
//! row=0
//! ```

use core::fmt;

/// Canonical file extension for Artan OS desktop shortcuts.
pub const ARTCUT_EXT: &str = ".artcut";

/// Kind of target referenced by an `.artcut` shortcut file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArtCutKind {
    App,
    File,
    Folder,
}

impl ArtCutKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::App => "app",
            Self::File => "file",
            Self::Folder => "folder",
        }
    }

    pub fn from_str(s: &str) -> Self {
        let t = s.trim();
        if t.eq_ignore_ascii_case("folder") || t.eq_ignore_ascii_case("dir") {
            Self::Folder
        } else if t.eq_ignore_ascii_case("file") {
            Self::File
        } else {
            Self::App
        }
    }
}

/// Zero-allocation borrowed representation of a parsed `.artcut` file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArtCutRef<'a> {
    pub version: u8,
    pub name: &'a str,
    pub name_key: Option<&'a str>,
    pub kind: ArtCutKind,
    pub target: &'a str,
    pub icon: &'a str,
    pub args: &'a str,
    pub col: Option<usize>,
    pub row: Option<usize>,
}

impl<'a> ArtCutRef<'a> {
    /// Parses a UTF-8 `.artcut` file body without heap allocation. Returns `None` if `target` is empty.
    pub fn parse(text: &'a str) -> Option<Self> {
        let mut version = 1u8;
        let mut name: &'a str = "";
        let mut name_key: Option<&'a str> = None;
        let mut kind = ArtCutKind::App;
        let mut target: &'a str = "";
        let mut icon: &'a str = "";
        let mut args: &'a str = "";
        let mut col: Option<usize> = None;
        let mut row: Option<usize> = None;

        for raw_line in text.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with('[') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let key = k.trim();
            let val = v.trim();
            if key.eq_ignore_ascii_case("version") {
                if let Ok(n) = val.parse::<u8>() {
                    version = n;
                }
            } else if key.eq_ignore_ascii_case("name") {
                name = val;
            } else if key.eq_ignore_ascii_case("name_key") {
                if !val.is_empty() {
                    name_key = Some(val);
                }
            } else if key.eq_ignore_ascii_case("type") || key.eq_ignore_ascii_case("kind") {
                kind = ArtCutKind::from_str(val);
            } else if key.eq_ignore_ascii_case("target") || key.eq_ignore_ascii_case("exec") {
                target = val;
            } else if key.eq_ignore_ascii_case("icon") {
                icon = val;
            } else if key.eq_ignore_ascii_case("args") {
                args = val;
            } else if key.eq_ignore_ascii_case("col") || key.eq_ignore_ascii_case("grid_col") {
                col = val.parse::<usize>().ok();
            } else if key.eq_ignore_ascii_case("row") || key.eq_ignore_ascii_case("grid_row") {
                row = val.parse::<usize>().ok();
            }
        }

        if target.is_empty() {
            return None;
        }
        if name.is_empty() {
            let base = target.rsplit('/').next().unwrap_or(target);
            name = base.strip_suffix(".artapp").unwrap_or(base);
        }

        Some(Self {
            version,
            name,
            name_key,
            kind,
            target,
            icon,
            args,
            col,
            row,
        })
    }

    /// Writes canonical UTF-8 `.artcut` text into any `core::fmt::Write` sink (such as `alloc::string::String`).
    pub fn write_to(&self, out: &mut impl fmt::Write) -> fmt::Result {
        writeln!(out, "[ArtanShortcut]")?;
        writeln!(out, "version={}", self.version.max(1))?;
        writeln!(out, "name={}", self.name)?;
        if let Some(nk) = self.name_key {
            if !nk.is_empty() {
                writeln!(out, "name_key={}", nk)?;
            }
        }
        writeln!(out, "type={}", self.kind.as_str())?;
        writeln!(out, "target={}", self.target)?;
        if !self.icon.is_empty() {
            writeln!(out, "icon={}", self.icon)?;
        }
        if !self.args.is_empty() {
            writeln!(out, "args={}", self.args)?;
        }
        if let (Some(c), Some(r)) = (self.col, self.row) {
            writeln!(out, "col={}", c)?;
            writeln!(out, "row={}", r)?;
        }
        Ok(())
    }
}
