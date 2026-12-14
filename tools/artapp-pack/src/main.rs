//! # `artapp-pack` — Artan OS `.artapp` Package Builder & Inspector
//!
//! Zero-dependency host CLI packing an `app.manifest`, a compiled `x86_64`
//! Ring 3 ELF64 binary, an optional PNG icon, and optional assets/locales into
//! a CRC32-verified single-file `*.artapp` binary container.
//!
//! ## Usage
//! - `artapp-pack pack --manifest <path> --elf <path> [--icon <path>] [--locales <dir|file>] --out <out.artapp>`
//! - `artapp-pack pack --installer --manifest <path> --payload <inner.artapp> [--icon <path>] --out <setup.artapp>`
//! - `artapp-pack inspect <file.artapp>`

use std::env;
use std::fs;
use std::mem::size_of;
use std::process;

use artan_shared::artapp::{
    crc32, get_section_entry, section_kind, section_kind_name, verify_package, ArtAppHeader,
    ArtAppSection, ARTAPP_ARCH_X86_64, ARTAPP_FLAG_INSTALLER, ARTAPP_MAGIC, ARTAPP_VERSION,
};
use artan_shared::artloc::{is_artloc_path, parse_header};

fn as_bytes<T>(val: &T) -> &[u8] {
    unsafe { core::slice::from_raw_parts((val as *const T) as *const u8, size_of::<T>()) }
}

fn align8(n: usize) -> usize {
    (n + 7) & !7
}

fn build_locales_bundle(path: &str) -> Vec<u8> {
    let p = std::path::Path::new(path);
    if p.is_file() {
        return fs::read(p).unwrap_or_else(|e| {
            eprintln!("Failed to read locales file '{}': {}", path, e);
            process::exit(1);
        });
    }
    let mut files: Vec<std::path::PathBuf> = fs::read_dir(p)
        .unwrap_or_else(|e| {
            eprintln!("Failed to read locales directory '{}': {}", path, e);
            process::exit(1);
        })
        .filter_map(|e| e.ok().map(|ent| ent.path()))
        .filter(|fp| fp.is_file() && fp.to_str().map(is_artloc_path).unwrap_or(false))
        .collect();
    files.sort();
    let mut out = String::new();
    for f in files {
        let text = fs::read_to_string(&f).unwrap_or_else(|e| {
            eprintln!("Failed to read '{}': {}", f.display(), e);
            process::exit(1);
        });
        let hdr = parse_header(&text);
        let fallback_stem = f.file_stem().and_then(|s| s.to_str()).unwrap_or("en-US");
        let loc_code = if hdr.locale.is_empty() {
            fallback_stem
        } else {
            hdr.locale
        };
        out.push_str("@@locale=");
        out.push_str(loc_code);
        out.push('\n');
        out.push_str(&text.replace("\r\n", "\n"));
        if !out.ends_with('\n') {
            out.push('\n');
        }
    }
    out.into_bytes()
}

fn cmd_pack(args: &[String]) {
    let mut manifest_path: Option<String> = None;
    let mut elf_path: Option<String> = None;
    let mut payload_path: Option<String> = None;
    let mut icon_path: Option<String> = None;
    let mut locales_path: Option<String> = None;
    let mut out_path: Option<String> = None;
    let mut installer_mode = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--installer" => {
                installer_mode = true;
            }
            "--manifest" | "-m" => {
                i += 1;
                manifest_path = args.get(i).cloned();
            }
            "--elf" | "-e" => {
                i += 1;
                elf_path = args.get(i).cloned();
            }
            "--payload" | "-p" => {
                i += 1;
                payload_path = args.get(i).cloned();
            }
            "--icon" | "-i" => {
                i += 1;
                icon_path = args.get(i).cloned();
            }
            "--locales" | "-l" => {
                i += 1;
                locales_path = args.get(i).cloned();
            }
            "--out" | "-o" => {
                i += 1;
                out_path = args.get(i).cloned();
            }
            other => {
                eprintln!("Unknown option: {}", other);
                process::exit(1);
            }
        }
        i += 1;
    }

    let manifest_p = manifest_path.unwrap_or_else(|| {
        eprintln!("Missing --manifest <path>");
        process::exit(1);
    });
    let out_p = out_path.unwrap_or_else(|| {
        eprintln!("Missing --out <path>");
        process::exit(1);
    });

    let manifest_data = fs::read(&manifest_p).unwrap_or_else(|e| {
        eprintln!("Failed to read manifest '{}': {}", manifest_p, e);
        process::exit(1);
    });

    let mut sections_raw: Vec<(u16, Vec<u8>)> = vec![(section_kind::MANIFEST, manifest_data)];
    let hdr_flags = if installer_mode {
        let payload_p = payload_path.unwrap_or_else(|| {
            eprintln!("Installer mode requires --payload <inner.artapp>");
            process::exit(1);
        });
        let payload_data = fs::read(&payload_p).unwrap_or_else(|e| {
            eprintln!("Failed to read inner payload '{}': {}", payload_p, e);
            process::exit(1);
        });
        verify_package(&payload_data).unwrap_or_else(|e| {
            eprintln!("Inner payload '{}' is not a valid .artapp package: {}", payload_p, e);
            process::exit(1);
        });
        sections_raw.push((section_kind::INSTALL_PAYLOAD, payload_data));
        ARTAPP_FLAG_INSTALLER
    } else {
        let elf_p = elf_path.unwrap_or_else(|| {
            eprintln!("Missing --elf <path>");
            process::exit(1);
        });
        let elf_data = fs::read(&elf_p).unwrap_or_else(|e| {
            eprintln!("Failed to read ELF '{}': {}", elf_p, e);
            process::exit(1);
        });
        if elf_data.len() < 4 || &elf_data[0..4] != b"\x7fELF" {
            eprintln!("Input '{}' is not a valid ELF64 binary!", elf_p);
            process::exit(1);
        }
        sections_raw.push((section_kind::ELF64, elf_data));
        0
    };

    if let Some(ip) = icon_path {
        let icon_data = fs::read(&ip).unwrap_or_else(|e| {
            eprintln!("Failed to read icon '{}': {}", ip, e);
            process::exit(1);
        });
        sections_raw.push((section_kind::ICON_PNG, icon_data));
    }

    if let Some(lp) = locales_path {
        let loc_data = build_locales_bundle(&lp);
        if !loc_data.is_empty() {
            sections_raw.push((section_kind::LOCALES, loc_data));
        }
    }

    let hdr_sz = size_of::<ArtAppHeader>();
    let sec_sz = size_of::<ArtAppSection>();
    let dir_end = hdr_sz + sections_raw.len() * sec_sz;

    let mut cursor = align8(dir_end);
    let mut entries: Vec<ArtAppSection> = Vec::with_capacity(sections_raw.len());
    for (kind, data) in &sections_raw {
        entries.push(ArtAppSection {
            kind: *kind,
            flags: 0,
            reserved: 0,
            offset: cursor as u64,
            length: data.len() as u64,
            crc32: crc32(data),
            _pad: 0,
        });
        cursor = align8(cursor + data.len());
    }

    let total_size = cursor;
    let mut buf = vec![0u8; total_size];

    // Write section directory table
    for (idx, ent) in entries.iter().enumerate() {
        let off = hdr_sz + idx * sec_sz;
        buf[off..off + sec_sz].copy_from_slice(as_bytes(ent));
    }

    // Write section payloads
    for (ent, (_, data)) in entries.iter().zip(sections_raw.iter()) {
        let s = ent.offset as usize;
        buf[s..s + data.len()].copy_from_slice(data);
    }

    let payload_crc = crc32(&buf[hdr_sz..]);
    let hdr = ArtAppHeader {
        magic: ARTAPP_MAGIC,
        version: ARTAPP_VERSION,
        arch: ARTAPP_ARCH_X86_64,
        section_count: entries.len() as u32,
        total_size: total_size as u64,
        payload_crc32: payload_crc,
        flags: hdr_flags,
    };
    buf[0..hdr_sz].copy_from_slice(as_bytes(&hdr));

    // Self-verify the generated package before writing to disk!
    verify_package(&buf).unwrap_or_else(|e| {
        eprintln!("Internal pack verification failed: {}", e);
        process::exit(1);
    });

    if let Some(parent) = std::path::Path::new(&out_p).parent() {
        if !parent.as_os_str().is_empty() {
            let _ = fs::create_dir_all(parent);
        }
    }
    fs::write(&out_p, &buf).unwrap_or_else(|e| {
        eprintln!("Failed to write '{}': {}", out_p, e);
        process::exit(1);
    });

    println!(
        "[artapp-pack] Packed{} '{}' ({} B, {} sections, CRC32=0x{:08X})",
        if installer_mode { " INSTALLER" } else { "" },
        out_p,
        total_size,
        entries.len(),
        payload_crc
    );
}

fn cmd_inspect(path: &str) {
    let data = fs::read(path).unwrap_or_else(|e| {
        eprintln!("Failed to read '{}': {}", path, e);
        process::exit(1);
    });
    match verify_package(&data) {
        Ok(hdr) => {
            let mode = if (hdr.flags & ARTAPP_FLAG_INSTALLER) != 0 {
                "INSTALLER (Setup)"
            } else {
                "Application"
            };
            println!("Artan OS Package: {} [{}]", path, mode);
            println!(
                "  Version : {} | Arch: x86_64 | Size: {} B | CRC32: 0x{:08X} (VALID)",
                hdr.version, hdr.total_size, hdr.payload_crc32
            );
            println!("  Sections ({}):", hdr.section_count);
            for i in 0..(hdr.section_count as usize) {
                if let Some(sec) = get_section_entry(&data, i) {
                    println!(
                        "    [{}] {:<10} offset={} len={} B crc32=0x{:08X}",
                        i,
                        section_kind_name(sec.kind),
                        sec.offset,
                        sec.length,
                        sec.crc32
                    );
                }
            }
        }
        Err(e) => {
            eprintln!("Invalid .artapp package '{}': {}", path, e);
            process::exit(1);
        }
    }
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        eprintln!("Usage:");
        eprintln!("  artapp-pack pack --manifest <m> --elf <e> [--icon <i>] [--locales <dir|file>] --out <out.artapp>");
        eprintln!("  artapp-pack pack --installer --manifest <m> --payload <app.artapp> [--icon <i>] --out <setup.artapp>");
        eprintln!("  artapp-pack inspect <file.artapp>");
        process::exit(1);
    }

    match args[1].as_str() {
        "pack" => cmd_pack(&args[2..]),
        "inspect" => {
            let p = args.get(2).unwrap_or_else(|| {
                eprintln!("Missing file path for inspect");
                process::exit(1);
            });
            cmd_inspect(p);
        }
        other => {
            eprintln!("Unknown subcommand '{}'", other);
            process::exit(1);
        }
    }
}
