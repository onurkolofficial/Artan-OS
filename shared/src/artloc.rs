//! # Artan OS Localization Catalog Format (`*.artloc` v1)
//!
//! Pure `#![no_std]` zero-dependency parser & formatting engine for `.artloc`
//! localization catalogs shared identically across `artan-kernel` (`Ring 0`),
//! `libartan` (`Ring 3` SDK), and host packaging tools (`artapp-pack`).
//!
//! ## Single-Locale File Format (`.artloc` v1)
//! ```ini
//! # Artan OS System Localization Catalog (.artloc v1)
//! @format=artloc/1
//! @locale=tr-TR
//! @name=Türkçe
//! @english_name=Turkish
//! @fallback=en-US
//!
//! [common]
//! ok=Tamam
//! cancel=İptal
//!
//! [installer]
//! ready=Kuruluma hazır: {name} (v{version})
//! ```
//!
//! ## Multi-Locale Embedded Bundle Format (`.artapp` `section_kind::LOCALES`)
//! Multiple `.artloc` files may be bundled inside a single `.artapp` container
//! by prefixing each locale block with `@@locale=<code>`:
//! ```ini
//! @@locale=en-US
//! @format=artloc/1
//! @locale=en-US
//! @name=English
//! [calc]
//! title=Calculator
//!
//! @@locale=tr-TR
//! @format=artloc/1
//! @locale=tr-TR
//! @name=Türkçe
//! [calc]
//! title=Hesap Makinesi
//! ```

use core::fmt;

/// Canonical format header marker for `.artloc` v1 catalogs.
pub const ARTLOC_FORMAT: &str = "artloc/1";

/// Canonical file extension for Artan OS localization catalogs.
pub const ARTLOC_EXTENSION: &str = ".artloc";

/// Default system fallback locale code.
pub const DEFAULT_LOCALE: &str = "en-US";

/// System-wide VFS directory containing installed `.artloc` language packs.
pub const SYSTEM_LANGUAGES_DIR: &str = "/System/Languages";

/// Parsed metadata directives (`@...=`) from the header of a `.artloc` file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArtlocHeader<'a> {
    pub format: &'a str,
    pub locale: &'a str,
    pub name: &'a str,
    pub english_name: &'a str,
    pub fallback: &'a str,
}

impl<'a> Default for ArtlocHeader<'a> {
    fn default() -> Self {
        Self {
            format: ARTLOC_FORMAT,
            locale: "",
            name: "",
            english_name: "",
            fallback: DEFAULT_LOCALE,
        }
    }
}

/// Strips a leading UTF-8 BOM (`\u{FEFF}`) if present.
#[inline]
pub fn strip_bom(s: &str) -> &str {
    s.strip_prefix('\u{FEFF}').unwrap_or(s)
}

/// Compares two BCP-47 locale codes case-insensitively, treating `-` and `_` equivalently.
pub fn locale_eq(a: &str, b: &str) -> bool {
    let ab = a.trim().as_bytes();
    let bb = b.trim().as_bytes();
    if ab.len() != bb.len() {
        return false;
    }
    for i in 0..ab.len() {
        let ca = if ab[i] == b'_' { b'-' } else { ab[i].to_ascii_lowercase() };
        let cb = if bb[i] == b'_' { b'-' } else { bb[i].to_ascii_lowercase() };
        if ca != cb {
            return false;
        }
    }
    true
}

/// Extracts the primary language subtag of a locale code (e.g. `"tr-TR"` -> `"tr"`).
pub fn locale_primary(code: &str) -> &str {
    let t = code.trim();
    for (idx, b) in t.bytes().enumerate() {
        if b == b'-' || b == b'_' {
            return &t[..idx];
        }
    }
    t
}

/// Returns `true` when two locale codes share the same primary language subtag (e.g. `"tr"` and `"tr-TR"`).
pub fn locale_matches_base(a: &str, b: &str) -> bool {
    let pa = locale_primary(a);
    let pb = locale_primary(b);
    !pa.is_empty() && locale_eq(pa, pb)
}

/// Returns `true` if `path` ends with `.artloc` (case-insensitive).
pub fn is_artloc_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    let ext = ARTLOC_EXTENSION.as_bytes();
    if bytes.len() < ext.len() {
        return false;
    }
    let tail = &bytes[bytes.len() - ext.len()..];
    for i in 0..ext.len() {
        if tail[i].to_ascii_lowercase() != ext[i] {
            return false;
        }
    }
    true
}

/// Parses `@format`, `@locale`, `@name`, `@english_name`, and `@fallback` directives from `.artloc` text.
pub fn parse_header(src: &str) -> ArtlocHeader<'_> {
    let mut hdr = ArtlocHeader::default();
    for raw_line in strip_bom(src).lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with("@@") {
            continue;
        }
        if let Some(directive) = line.strip_prefix('@') {
            if let Some((k, v)) = directive.split_once('=') {
                let val = strip_quotes(v.trim());
                match k.trim() {
                    "format" => hdr.format = val,
                    "locale" => hdr.locale = val,
                    "name" => hdr.name = val,
                    "english_name" => hdr.english_name = val,
                    "fallback" => hdr.fallback = val,
                    _ => {}
                }
            }
        } else if line.starts_with('[') {
            // Section body starts; headers are expected above the first section.
            break;
        }
    }
    hdr
}

/// Removes optional matching double quotes around a trimmed `.artloc` value.
#[inline]
fn strip_quotes(val: &str) -> &str {
    if val.len() >= 2 && val.starts_with('"') && val.ends_with('"') {
        &val[1..val.len() - 1]
    } else {
        val
    }
}

/// Iterates every `(section, key, raw_value)` entry in a single-locale `.artloc` source.
///
/// - `[section]` updates the active dotted key namespace (`[]` resets to root).
/// - `@...` metadata lines and `#` / `;` comments are skipped.
/// - `raw_value` is unquoted if wrapped in `"..."`; callers may run [`unescape_into`] for `\n`/`\t`.
pub fn parse_entries<'a, F>(src: &'a str, mut on_entry: F)
where
    F: FnMut(&'a str, &'a str, &'a str),
{
    let mut section: &'a str = "";
    for raw_line in strip_bom(src).lines() {
        let line = raw_line.trim();
        if line.is_empty()
            || line.starts_with('#')
            || line.starts_with(';')
            || line.starts_with('@')
        {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') && line.len() >= 2 {
            section = line[1..line.len() - 1].trim();
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            let key = k.trim();
            if !key.is_empty() {
                on_entry(section, key, strip_quotes(v.trim()));
            }
        }
    }
}

/// Zero-allocation check whether `(section, key)` resolves to dotted `query` (`"section.key"` or `"key"`).
pub fn key_matches(section: &str, key: &str, query: &str) -> bool {
    if section.is_empty() {
        return key == query;
    }
    if query.len() != section.len() + 1 + key.len() {
        return false;
    }
    let qb = query.as_bytes();
    qb[section.len()] == b'.'
        && &query[..section.len()] == section
        && &query[section.len() + 1..] == key
}

/// Performs a direct zero-allocation lookup of dotted `query_key` inside `.artloc` source text.
/// Returns the last matching raw value if defined multiple times.
pub fn lookup_raw<'a>(src: &'a str, query_key: &str) -> Option<&'a str> {
    let mut found: Option<&'a str> = None;
    parse_entries(src, |section, key, val| {
        if key_matches(section, key, query_key) {
            found = Some(val);
        }
    });
    found
}

/// Extracts a specific locale block from either a multi-locale `@@locale=` bundle
/// (stored inside `.artapp` `section_kind::LOCALES`) or a single `.artloc` file.
///
/// Matching priority:
/// 1. Exact case-insensitive locale match (e.g. `tr-TR` == `tr-TR`).
/// 2. Primary language subtag match (e.g. `tr` matches `tr-TR`).
pub fn find_bundle_locale<'a>(bundle: &'a str, target_locale: &str) -> Option<&'a str> {
    let clean = strip_bom(bundle);
    let mut has_bundle_markers = false;
    let mut exact_slice: Option<&'a str> = None;
    let mut base_slice: Option<&'a str> = None;

    let mut cur_locale: Option<&'a str> = None;
    let mut cur_start: usize = 0;

    let bytes = clean.as_bytes();
    let mut pos = 0usize;
    while pos <= bytes.len() {
        let line_start = pos;
        let mut line_end = pos;
        while line_end < bytes.len() && bytes[line_end] != b'\n' {
            line_end += 1;
        }
        let line_str = clean[line_start..line_end].trim();

        if let Some(rest) = line_str.strip_prefix("@@locale=") {
            has_bundle_markers = true;
            if let Some(prev_loc) = cur_locale {
                let slice = &clean[cur_start..line_start];
                if locale_eq(prev_loc, target_locale) {
                    exact_slice = Some(slice);
                } else if base_slice.is_none() && locale_matches_base(prev_loc, target_locale) {
                    base_slice = Some(slice);
                }
            }
            cur_locale = Some(rest.trim());
            cur_start = if line_end < bytes.len() {
                line_end + 1
            } else {
                bytes.len()
            };
        }

        if line_end >= bytes.len() {
            break;
        }
        pos = line_end + 1;
    }

    if has_bundle_markers {
        if let Some(prev_loc) = cur_locale {
            let slice = &clean[cur_start..];
            if locale_eq(prev_loc, target_locale) {
                exact_slice = Some(slice);
            } else if base_slice.is_none() && locale_matches_base(prev_loc, target_locale) {
                base_slice = Some(slice);
            }
        }
        return exact_slice.or(base_slice);
    }

    // Single-locale `.artloc` file without `@@locale=` markers.
    let hdr = parse_header(clean);
    if hdr.locale.is_empty()
        || locale_eq(hdr.locale, target_locale)
        || locale_matches_base(hdr.locale, target_locale)
    {
        Some(clean)
    } else {
        None
    }
}

/// Unescapes standard `.artloc` escape sequences (`\n`, `\r`, `\t`, `\\`, `\"`) into `out`.
pub fn unescape_into<W: fmt::Write>(raw: &str, out: &mut W) -> fmt::Result {
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.write_char('\n')?,
                Some('r') => out.write_char('\r')?,
                Some('t') => out.write_char('\t')?,
                Some('\\') => out.write_char('\\')?,
                Some('"') => out.write_char('"')?,
                Some(other) => {
                    out.write_char('\\')?;
                    out.write_char(other)?;
                }
                None => out.write_char('\\')?,
            }
        } else {
            out.write_char(c)?;
        }
    }
    Ok(())
}

/// Substitutes `{key}` placeholders in `template` using `(key, value)` pairs from `args`.
///
/// Escaped braces `{{` and `}}` emit literal `{` and `}`. Unknown `{placeholders}` are preserved.
pub fn format_placeholders<W: fmt::Write>(
    template: &str,
    args: &[(&str, &str)],
    out: &mut W,
) -> fmt::Result {
    let bytes = template.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'{' {
            if i + 1 < bytes.len() && bytes[i + 1] == b'{' {
                out.write_char('{')?;
                i += 2;
                continue;
            }
            if let Some(rel_end) = template[i + 1..].find('}') {
                let name = &template[i + 1..i + 1 + rel_end];
                if let Some((_, val)) = args.iter().find(|(k, _)| *k == name) {
                    out.write_str(val)?;
                } else {
                    out.write_str(&template[i..=i + 1 + rel_end])?;
                }
                i += rel_end + 2;
                continue;
            }
        } else if bytes[i] == b'}' && i + 1 < bytes.len() && bytes[i + 1] == b'}' {
            out.write_char('}')?;
            i += 2;
            continue;
        }

        // Advance one UTF-8 character safely.
        let ch = template[i..].chars().next().unwrap_or('\0');
        out.write_char(ch)?;
        i += ch.len_utf8();
    }
    Ok(())
}
