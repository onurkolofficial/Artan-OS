//! # Filesystem, Storage & Mount Shell Commands (`kernel/src/shell/fs_cmds.rs`)

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

use crate::drivers::ahci;
use crate::framebuffer::RgbColor;
use crate::fs::{self, fat, VfsNodeKind};
use crate::serial_println;
use crate::ui;

use super::{current_dir, resolve_path, ShellSink, SinkWriter, SHELL_CWD};

pub(super) fn try_exec(
    cmd: &str,
    rest: &str,
    sink: &mut dyn ShellSink,
    blocking_fg: bool,
) -> Option<Option<u64>> {
    let _ = blocking_fg;
    let text_primary = RgbColor::new(230, 237, 243);
    let ok_green = RgbColor::new(63, 185, 80);
    let dir_cyan = RgbColor::new(88, 166, 255);
    let warn_amber = RgbColor::new(210, 153, 34);
    let _ = (text_primary, ok_green, dir_cyan, warn_amber);

    match cmd {
        "pwd" => {
            let cwd = current_dir();
            sink.set_color(dir_cyan);
            let _ = writeln!(SinkWriter(sink), "{}", cwd);
            serial_println!("[PWD] {}", cwd);
        }
        "cd" => {
            let target = if rest.is_empty() {
                String::from("/")
            } else {
                resolve_path(rest)
            };
            if fs::dir_exists(&target) {
                let rel = target.trim_matches('/');
                let mut cwd = SHELL_CWD.lock();
                cwd.clear();
                cwd.push_str(rel);
                drop(cwd);
                serial_println!("[CD] -> {}", current_dir());
            } else {
                sink.set_color(warn_amber);
                let _ = writeln!(SinkWriter(sink), "cd: directory not found '{}'", target);
            }
        }
        "ls" => {
            let target = if rest.is_empty() {
                current_dir()
            } else {
                resolve_path(rest)
            };
            match fs::list_dir(&target) {
                Ok(entries) => {
                    if entries.is_empty() {
                        sink.set_color(text_primary);
                        let _ = writeln!(SinkWriter(sink), "(empty directory)");
                    } else {
                        for entry in &entries {
                            match entry.kind {
                                VfsNodeKind::Directory => {
                                    sink.set_color(dir_cyan);
                                    let _ = writeln!(SinkWriter(sink), "  [DIR]  {}/", entry.name);
                                    serial_println!("[LS {}] DIR  {}/", target, entry.name);
                                }
                                VfsNodeKind::Symlink => {
                                    sink.set_color(ok_green);
                                    let _ = writeln!(
                                        SinkWriter(sink),
                                        "  [LINK] {:<20} ({} B)",
                                        entry.name, entry.size
                                    );
                                    serial_println!(
                                        "[LS {}] LINK {} ({} B)",
                                        target,
                                        entry.name,
                                        entry.size
                                    );
                                }
                                VfsNodeKind::File => {
                                    sink.set_color(text_primary);
                                    let _ = writeln!(
                                        SinkWriter(sink),
                                        "  [FILE] {:<20} ({} B)",
                                        entry.name, entry.size
                                    );
                                    serial_println!(
                                        "[LS {}] FILE {} ({} B)",
                                        target,
                                        entry.name,
                                        entry.size
                                    );
                                }
                            }
                        }
                    }
                }
                Err(err) => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "ls error: {}", err);
                }
            }
        }
        "cat" => {
            if rest.is_empty() {
                sink.set_color(warn_amber);
                let _ = writeln!(SinkWriter(sink), "Usage: cat <path>");
                return Some(None);
            }
            let target = resolve_path(rest);
            match fs::read_file(&target) {
                Ok(bytes) => {
                    if let Ok(text) = core::str::from_utf8(&bytes) {
                        sink.set_color(text_primary);
                        let preview = if text.len() > 512 { &text[..512] } else { text };
                        sink.write_text(preview);
                        if !preview.ends_with('\n') {
                            sink.write_text("\n");
                        }
                        serial_println!("[CAT {}] {}", target, preview.trim_end());
                    } else {
                        sink.set_color(ok_green);
                        let head_len = bytes.len().min(8);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Binary file ({} bytes), header={:02X?}",
                            bytes.len(),
                            &bytes[..head_len]
                        );
                    }
                }
                Err(err) => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "cat error: {}", err);
                }
            }
        }
        "write" => {
            let (raw_path, content) = match rest.find(' ') {
                Some(idx) => (&rest[..idx], &rest[idx + 1..]),
                None => ("", ""),
            };
            if raw_path.is_empty() {
                sink.set_color(warn_amber);
                let _ = writeln!(SinkWriter(sink), "Usage: write /Data/Temp/<file> <text>");
                return Some(None);
            }
            let target = resolve_path(raw_path);
            let mut payload = String::from(content);
            payload.push('\n');
            match fs::write_file(&target, payload.as_bytes()) {
                Ok(()) => {
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Wrote {} bytes to {}",
                        payload.len(),
                        target
                    );
                    serial_println!("[WRITE] {} ({} bytes)", target, payload.len());
                }
                Err(err) => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "write error: {}", err);
                }
            }
        }
        "mkdir" => {
            if rest.is_empty() {
                sink.set_color(warn_amber);
                let _ = writeln!(SinkWriter(sink), "Usage: mkdir <path>");
                return Some(None);
            }
            let target = resolve_path(rest);
            match fs::create_dir(&target) {
                Ok(()) => {
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Created directory {}", target);
                }
                Err(err) => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "mkdir error: {}", err);
                }
            }
        }
        "rm" => {
            if rest.is_empty() {
                sink.set_color(warn_amber);
                let _ = writeln!(SinkWriter(sink), "Usage: rm <path>");
                return Some(None);
            }
            let target = resolve_path(rest);
            match fs::remove(&target) {
                Ok(()) => {
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Removed {}", target);
                }
                Err(err) => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "rm error: {}", err);
                }
            }
        }
        "sync" => {
            ui::request_save_all_states();
            match fs::sync() {
                Ok(()) => {
                    let io = ahci::io_stats();
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Disk cache & app states synced (read={}s, written={}s, flushes={})",
                        io.sectors_read, io.sectors_written, io.flushes
                    );
                }
                Err(err) => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "sync error: {}", err);
                }
            }
        }
        "disk" => {
            sink.set_color(text_primary);
            let io = ahci::io_stats();
            let backend = ahci::active_backend_label();
            if let Some(d) = ahci::disk_info() {
                let _ = writeln!(
                    SinkWriter(sink),
                    "Root [{}] '{}' ({} MiB) | R:{}s W:{}s F:{}",
                    backend,
                    d.model,
                    (d.total_sectors * 512) / (1024 * 1024),
                    io.sectors_read,
                    io.sectors_written,
                    io.flushes
                );
            } else {
                let _ = writeln!(SinkWriter(sink), "Disk: No active root block device.");
            }
            if let Some(f) = fat::mount_info() {
                let free_mib =
                    ((f.free_clusters as u64) * (f.bytes_per_cluster as u64)) / (1024 * 1024);
                let tot_mib =
                    ((f.total_clusters as u64) * (f.bytes_per_cluster as u64)) / (1024 * 1024);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Root '/': {:?} '{}' LBA={} free={}/{} MiB (cluster={}B)",
                    f.fat_type,
                    f.volume_label,
                    f.partition_lba,
                    free_mib,
                    tot_mib,
                    f.bytes_per_cluster
                );
            }
        }
        "stat" => {
            if rest.is_empty() {
                sink.set_color(warn_amber);
                let _ = writeln!(SinkWriter(sink), "Usage: stat <path>");
                return Some(None);
            }
            let target = resolve_path(rest);
            match fs::stat(&target, false) {
                Ok(meta) => {
                    let mode_str = fs::format_mode_string(meta.kind, meta.mode);
                    let owner = crate::security::uid_to_name(meta.uid);
                    let stamp_str = match fs::modified_timestamp(&target) {
                        Some((yr, mo, da, hr, mi, sc)) => {
                            format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", yr, mo, da, hr, mi, sc)
                        }
                        None if meta.mtime_utc > 0 => format!("utc:{}", meta.mtime_utc),
                        None => String::from("-"),
                    };
                    sink.set_color(if meta.kind == VfsNodeKind::Directory {
                        dir_cyan
                    } else {
                        ok_green
                    });
                    let _ = writeln!(
                        SinkWriter(sink),
                        "{} | FS={} | {} ({:04o}) | {}:{} | Inode={} | {} B | MTime={}",
                        target,
                        meta.fs_kind.name(),
                        mode_str,
                        meta.mode,
                        owner,
                        meta.gid,
                        meta.inode,
                        meta.size,
                        stamp_str
                    );
                    if let Some(ref sym) = meta.symlink_target {
                        sink.set_color(text_primary);
                        let _ = writeln!(SinkWriter(sink), "  -> symlink target: {}", sym);
                    }
                    serial_println!(
                        "[STAT] {} fs={} mode={:04o} uid={} size={} ino={}",
                        target,
                        meta.fs_kind.name(),
                        meta.mode,
                        meta.uid,
                        meta.size,
                        meta.inode
                    );
                }
                Err(err) => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "stat error ({}): {}", target, err);
                }
            }
        }
        "mount" => {
            let parts: Vec<&str> = rest.split_whitespace().collect();
            if parts.first().map_or(false, |p| p.eq_ignore_ascii_case("raw")) {
                for m in fs::list_mounts() {
                    let _ = writeln!(
                        SinkWriter(sink),
                        "MOUNT|{}|{}|{}|{}|{}|{}|{}",
                        m.mount_point,
                        m.label,
                        m.fs_kind.name(),
                        if m.writable { "rw" } else { "ro" },
                        m.total_bytes,
                        m.free_bytes,
                        m.source
                    );
                }
            } else if parts.is_empty() || parts[0].eq_ignore_ascii_case("list") {
                sink.set_color(dir_cyan);
                let _ = writeln!(SinkWriter(sink), "Mounted Filesystems (AFS, FAT12/16/32, NTFS, ext4, RamFS):");
                for m in fs::list_mounts() {
                    sink.set_color(if m.writable { ok_green } else { warn_amber });
                    let _ = writeln!(
                        SinkWriter(sink),
                        "  {:<22} {:<6} [{}] {} ({})",
                        m.mount_point,
                        m.fs_kind.name(),
                        if m.writable { "R/W" } else { "R/O" },
                        m.source,
                        m.summary
                    );
                }
            } else if parts.len() >= 2 {
                let img = resolve_path(parts[0]);
                let mp = resolve_path(parts[1]);
                match fs::mount_image(&img, &mp) {
                    Ok(kind) => {
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Mounted {} ({}) at {}",
                            img,
                            kind.name(),
                            mp
                        );
                    }
                    Err(e) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "mount error: {}", e);
                    }
                }
            } else {
                sink.set_color(warn_amber);
                let _ = writeln!(SinkWriter(sink), "Usage: mount [list | <image_path> <mountpoint>]");
            }
        }
        "unmount" | "umount" => {
            if rest.is_empty() {
                sink.set_color(warn_amber);
                let _ = writeln!(SinkWriter(sink), "Usage: unmount <mountpoint>");
            } else {
                let mp = resolve_path(rest);
                match fs::unmount(&mp) {
                    Ok(()) => {
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "Unmounted {}", mp);
                    }
                    Err(e) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "unmount error: {}", e);
                    }
                }
            }
        }
        "mkfs" => {
            let parts: Vec<&str> = rest.split_whitespace().collect();
            if parts.len() < 2 || !parts[0].eq_ignore_ascii_case("afs") {
                sink.set_color(warn_amber);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Usage: mkfs afs <image_path> [size_kib=512] [label=ARTAN_AFS]"
                );
            } else {
                let img = resolve_path(parts[1]);
                let size_kib = parts.get(2).and_then(|s| s.parse::<usize>().ok()).unwrap_or(512);
                let label = parts.get(3).copied().unwrap_or("ARTAN_AFS");
                match fs::format_afs_image(&img, size_kib, label) {
                    Ok(summary) => {
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "Formatted {}: {}", img, summary);
                        serial_println!("[MKFS] AFS created '{}' ({})", img, summary);
                    }
                    Err(e) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "mkfs error: {}", e);
                    }
                }
            }
        }
        "chmod" => {
            let parts: Vec<&str> = rest.split_whitespace().collect();
            if parts.len() < 2 {
                sink.set_color(warn_amber);
                let _ = writeln!(SinkWriter(sink), "Usage: chmod <octal_mode> <path>");
            } else {
                let mode_res = u16::from_str_radix(parts[0].trim_start_matches("0o"), 8);
                let target = resolve_path(parts[1]);
                match mode_res {
                    Ok(mode) => match fs::chmod(&target, mode) {
                        Ok(()) => {
                            sink.set_color(ok_green);
                            let _ = writeln!(SinkWriter(sink), "chmod {:04o} -> {}", mode & 0o777, target);
                        }
                        Err(e) => {
                            sink.set_color(warn_amber);
                            let _ = writeln!(SinkWriter(sink), "chmod error: {}", e);
                        }
                    },
                    Err(_) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "chmod: invalid octal mode '{}'", parts[0]);
                    }
                }
            }
        }
        "chown" => {
            let parts: Vec<&str> = rest.split_whitespace().collect();
            if parts.len() < 2 {
                sink.set_color(warn_amber);
                let _ = writeln!(SinkWriter(sink), "Usage: chown <user|uid> <path>");
            } else if let Some((uid, gid)) = crate::security::lookup_uid_gid(parts[0]) {
                let target = resolve_path(parts[1]);
                match fs::chown(&target, uid, gid) {
                    Ok(()) => {
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "chown {}:{} -> {}", uid, gid, target);
                    }
                    Err(e) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "chown error: {}", e);
                    }
                }
            } else {
                sink.set_color(warn_amber);
                let _ = writeln!(SinkWriter(sink), "chown: unknown user '{}'", parts[0]);
            }
        }
        "ln" => {
            let parts: Vec<&str> = rest.split_whitespace().collect();
            let (target_arg, link_arg) = if parts.len() >= 3 && parts[0] == "-s" {
                (parts[1], parts[2])
            } else if parts.len() >= 2 {
                (parts[0], parts[1])
            } else {
                sink.set_color(warn_amber);
                let _ = writeln!(SinkWriter(sink), "Usage: ln -s <target> <link_path>");
                return Some(None);
            };
            let link_path = resolve_path(link_arg);
            match fs::create_symlink(&link_path, target_arg) {
                Ok(()) => {
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Symlink created: {} -> {}", link_path, target_arg);
                }
                Err(e) => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "ln error: {}", e);
                }
            }
        }
        "fsck" => {
            let parts: Vec<&str> = rest.split_whitespace().collect();
            if parts.len() >= 2 && parts[0].eq_ignore_ascii_case("afs") {
                let target = resolve_path(parts[1]);
                match fs::fsck_afs(&target) {
                    Ok(r) => {
                        sink.set_color(if r.ok { ok_green } else { warn_amber });
                        let _ = writeln!(
                            SinkWriter(sink),
                            "AFS fsck '{}': ok={} | SB={} BackupSB={} | WAL_replayed={} | inodes={} (corrupt={}) | used_blks={} free={}/{}",
                            target,
                            r.ok,
                            r.superblock_ok,
                            r.backup_superblock_ok,
                            r.journal_replayed,
                            r.inodes_checked,
                            r.corrupt_inodes,
                            r.used_blocks_verified,
                            r.free_blocks_actual,
                            r.free_blocks_reported
                        );
                        serial_println!(
                            "[FSCK-AFS] '{}' ok={} inodes={} free={}/{}",
                            target,
                            r.ok,
                            r.inodes_checked,
                            r.free_blocks_actual,
                            r.free_blocks_reported
                        );
                    }
                    Err(e) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "fsck afs error: {}", e);
                    }
                }
            } else {
                let repair = rest.trim().eq_ignore_ascii_case("repair")
                    || rest.trim().eq_ignore_ascii_case("--repair")
                    || rest.trim().eq_ignore_ascii_case("-y");
                for (tone, line) in crate::recovery::run_fsck(repair) {
                    sink.set_color(match tone {
                        crate::recovery::TONE_ACCENT => dir_cyan,
                        crate::recovery::TONE_OK => ok_green,
                        crate::recovery::TONE_WARN => warn_amber,
                        crate::recovery::TONE_ERR => RgbColor::new(248, 113, 113),
                        _ => text_primary,
                    });
                    let _ = writeln!(SinkWriter(sink), "{}", line);
                }
            }
        }
        "storage" => {
            for d in crate::drivers::storage::devices() {
                sink.set_color(ok_green);
                let _ = writeln!(
                    SinkWriter(sink),
                    "[{}] {} ({}) {} MiB | {} | {}",
                    d.kind,
                    d.name,
                    d.pci_addr,
                    d.capacity_mib,
                    d.partition_scheme,
                    d.detail
                );
            }
        }
        "eject" => {
            let target = rest.trim();
            if target.is_empty() {
                sink.set_color(warn_amber);
                let _ = writeln!(SinkWriter(sink), "Usage: eject <mountpoint | label | usb0>");
            } else {
                match fs::eject_usb_disk(target) {
                    Ok(msg) => {
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "{}", msg);
                    }
                    Err(err) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "eject failed: {}", err);
                    }
                }
            }
        }
        _ => return None,
    }
    Some(None)
}
