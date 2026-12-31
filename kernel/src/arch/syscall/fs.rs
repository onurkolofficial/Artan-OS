//! # Filesystem & Console Write Syscalls (`kernel/src/arch/syscall/fs.rs`)
//!
//! Handles `SYS_WRITE`, `SYS_READ_FILE`, `SYS_WRITE_FILE`, `SYS_LIST_DIR`,
//! `SYS_MKDIR`, `SYS_REMOVE`, `SYS_SYNC`, and `SYS_FS_OP` with strictly scoped
//! SMAP (`user_mem`) so all VFS/AFS/FAT/AHCI/NVMe I/O runs with `AC = 0`.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use core::mem::size_of;
use core::sync::atomic::Ordering;

use artan_shared::{fs_op, FsOpDesc};

use crate::arch::idt::InterruptFrame;
use crate::fs::VfsNodeKind;
use crate::memory::vmm;
use crate::serial_println;

use super::user_mem;
use super::{
    is_sensitive_auth_path, require_cap, require_read_path, require_write_path,
    PreemptibleSyscallGuard, CAP_DENIALS, MAX_SYS_WRITE_LEN, SYSCALL_ERR, SYS_FS_OP, SYS_LIST_DIR,
    SYS_MKDIR, SYS_READ_FILE, SYS_REMOVE, SYS_SYNC, SYS_WRITE, SYS_WRITE_FILE,
};

pub(super) fn handle(f: &mut InterruptFrame) -> bool {
    let arg0 = f.rdi;
    let arg1 = f.rsi;
    let arg2 = f.rdx;
    let arg3 = f.r10;

    match f.rax {
        SYS_WRITE => {
            let Some(text) = user_mem::copy_from_user_string(arg0, arg1 as usize, MAX_SYS_WRITE_LEN)
            else {
                f.rax = SYSCALL_ERR;
                return true;
            };
            let pid = crate::task::current_pid();
            serial_println!("[SYSCALL write pid={}] {}", pid, text.trim_end_matches('\n'));
            crate::task::enqueue_console_output(&text);
            f.rax = text.len() as u64;
        }
        SYS_READ_FILE => {
            let _irq = PreemptibleSyscallGuard::enter();
            let out_cap = (arg3 as usize).min(32 * 1024 * 1024);
            let Some(path_str) = user_mem::copy_from_user_string(arg0, arg1 as usize, 256) else {
                f.rax = SYSCALL_ERR;
                return true;
            };
            if !vmm::is_user_range_accessible(arg2, out_cap, true) {
                f.rax = SYSCALL_ERR;
                return true;
            }
            if is_sensitive_auth_path(&path_str) && !crate::security::can_write_system() {
                CAP_DENIALS.fetch_add(1, Ordering::Relaxed);
                f.rax = SYSCALL_ERR;
                return true;
            }
            if !require_read_path(&path_str, "SYS_READ_FILE") {
                f.rax = SYSCALL_ERR;
                return true;
            }
            match crate::fs::read_file(&path_str) {
                Ok(data) => {
                    f.rax = user_mem::copy_to_user_bytes(arg2, out_cap, &data)
                        .map(|n| n as u64)
                        .unwrap_or(SYSCALL_ERR);
                }
                Err(_) => f.rax = SYSCALL_ERR,
            }
        }
        SYS_WRITE_FILE => {
            let _irq = PreemptibleSyscallGuard::enter();
            let Some(path_str) = user_mem::copy_from_user_string(arg0, arg1 as usize, 256) else {
                f.rax = SYSCALL_ERR;
                return true;
            };
            if !require_write_path(&path_str, "SYS_WRITE_FILE") {
                f.rax = SYSCALL_ERR;
                return true;
            }
            let Some(data_bytes) =
                user_mem::copy_from_user_bytes(arg2, arg3 as usize, 32 * 1024 * 1024)
            else {
                f.rax = SYSCALL_ERR;
                return true;
            };
            match crate::fs::write_file(&path_str, &data_bytes) {
                Ok(()) => f.rax = data_bytes.len() as u64,
                Err(_) => f.rax = SYSCALL_ERR,
            }
        }
        SYS_LIST_DIR => {
            let _irq = PreemptibleSyscallGuard::enter();
            let out_cap = (arg3 as usize).min(16 * 1024);
            let Some(path_str) = user_mem::copy_from_user_string(arg0, arg1 as usize, 256) else {
                f.rax = SYSCALL_ERR;
                return true;
            };
            if !vmm::is_user_range_accessible(arg2, out_cap, true) {
                f.rax = SYSCALL_ERR;
                return true;
            }
            if !require_read_path(&path_str, "SYS_LIST_DIR") {
                f.rax = SYSCALL_ERR;
                return true;
            }
            match crate::fs::list_dir(&path_str) {
                Ok(entries) => {
                    let mut listing = String::new();
                    for ent in &entries {
                        match ent.kind {
                            VfsNodeKind::Directory => {
                                listing.push_str(&format!("  [DIR]  {}/\n", ent.name));
                            }
                            VfsNodeKind::Symlink => {
                                listing.push_str(&format!(
                                    "  [LINK] {:<20} ({} B)\n",
                                    ent.name, ent.size
                                ));
                            }
                            VfsNodeKind::File => {
                                listing.push_str(&format!(
                                    "  [FILE] {:<20} ({} B)\n",
                                    ent.name, ent.size
                                ));
                            }
                        }
                    }
                    f.rax = user_mem::copy_to_user_bytes(arg2, out_cap, listing.as_bytes())
                        .map(|n| n as u64)
                        .unwrap_or(SYSCALL_ERR);
                }
                Err(_) => f.rax = SYSCALL_ERR,
            }
        }
        SYS_MKDIR => {
            let _irq = PreemptibleSyscallGuard::enter();
            let Some(path_str) = user_mem::copy_from_user_string(arg0, arg1 as usize, 256) else {
                f.rax = SYSCALL_ERR;
                return true;
            };
            if !require_write_path(&path_str, "SYS_MKDIR") {
                f.rax = SYSCALL_ERR;
            } else {
                f.rax = if crate::fs::create_dir(&path_str).is_ok() {
                    0
                } else {
                    SYSCALL_ERR
                };
            }
        }
        SYS_REMOVE => {
            let _irq = PreemptibleSyscallGuard::enter();
            let Some(path_str) = user_mem::copy_from_user_string(arg0, arg1 as usize, 256) else {
                f.rax = SYSCALL_ERR;
                return true;
            };
            if !require_write_path(&path_str, "SYS_REMOVE") {
                f.rax = SYSCALL_ERR;
            } else {
                f.rax = if crate::fs::remove(&path_str).is_ok() {
                    0
                } else {
                    SYSCALL_ERR
                };
            }
        }
        SYS_SYNC => {
            let _irq = PreemptibleSyscallGuard::enter();
            f.rax = if crate::fs::sync().is_ok() {
                0
            } else {
                SYSCALL_ERR
            };
        }
        SYS_FS_OP => {
            let _irq = PreemptibleSyscallGuard::enter();
            if !vmm::is_user_range_accessible(arg1, size_of::<FsOpDesc>(), true) {
                f.rax = SYSCALL_ERR;
                return true;
            }
            let Some(mut desc) = user_mem::read_user_struct::<FsOpDesc>(arg1) else {
                f.rax = SYSCALL_ERR;
                return true;
            };

            // Async file operation job control / status / submit may have `path_len == 0`
            match arg0 {
                fs_op::JOB_STATUS => {
                    desc.node_kind = crate::fs::fileops::active_count();
                    desc.total_size = crate::fs::fileops::completed_gen();
                    f.rax = if user_mem::write_user_struct(arg1, &desc) {
                        0
                    } else {
                        SYSCALL_ERR
                    };
                    return true;
                }
                fs_op::JOB_CTL => {
                    let (_, caller_app_id, _) = crate::task::current_task_security();
                    let trusted_shell = caller_app_id == "artan.shell"
                        || caller_app_id == "artan.filemanager"
                        || caller_app_id == "artan.desktop";
                    if !trusted_shell
                        && !require_cap(
                            crate::security::AppCapabilities::STORAGE_WRITE,
                            "SYS_FS_OP::JOB_CTL",
                        )
                    {
                        f.rax = SYSCALL_ERR;
                        return true;
                    }
                    f.rax = if crate::fs::fileops::control_job(desc.offset, desc.flags) {
                        0
                    } else {
                        SYSCALL_ERR
                    };
                    return true;
                }
                fs_op::JOB_SUBMIT => {
                    let Some(kind) = crate::fs::fileops::FileOpKind::from_u32(desc.flags) else {
                        f.rax = SYSCALL_ERR;
                        return true;
                    };
                    let blen = (desc.buf_len as usize).min(16384);
                    if blen == 0 {
                        f.rax = SYSCALL_ERR;
                        return true;
                    }
                    let Some(src_str) = user_mem::copy_from_user_string(desc.buf_ptr, blen, 16384)
                    else {
                        f.rax = SYSCALL_ERR;
                        return true;
                    };
                    let sources: alloc::vec::Vec<String> = src_str
                        .lines()
                        .map(|l| l.trim())
                        .filter(|l| !l.is_empty())
                        .map(String::from)
                        .collect();
                    if sources.is_empty() {
                        f.rax = SYSCALL_ERR;
                        return true;
                    }

                    let dlen = (desc.path_len as usize).min(256);
                    let dest_dir = if dlen > 0 {
                        let Some(ds) = user_mem::copy_from_user_string(desc.path_ptr, dlen, 256)
                        else {
                            f.rax = SYSCALL_ERR;
                            return true;
                        };
                        ds
                    } else {
                        String::new()
                    };

                    if matches!(
                        kind,
                        crate::fs::fileops::FileOpKind::Copy
                            | crate::fs::fileops::FileOpKind::Move
                            | crate::fs::fileops::FileOpKind::Trash
                    ) {
                        if dest_dir.is_empty()
                            || !require_write_path(&dest_dir, "SYS_FS_OP::JOB_SUBMIT")
                        {
                            f.rax = SYSCALL_ERR;
                            return true;
                        }
                    }
                    if matches!(kind, crate::fs::fileops::FileOpKind::Copy) {
                        for s in &sources {
                            if (is_sensitive_auth_path(s) && !crate::security::can_write_system())
                                || !require_read_path(s, "SYS_FS_OP::JOB_SUBMIT")
                            {
                                f.rax = SYSCALL_ERR;
                                return true;
                            }
                        }
                    }
                    if matches!(
                        kind,
                        crate::fs::fileops::FileOpKind::Move
                            | crate::fs::fileops::FileOpKind::Delete
                            | crate::fs::fileops::FileOpKind::Trash
                    ) {
                        for s in &sources {
                            if !require_write_path(s, "SYS_FS_OP::JOB_SUBMIT") {
                                f.rax = SYSCALL_ERR;
                                return true;
                            }
                        }
                    }

                    match crate::fs::fileops::submit_job(kind, sources, dest_dir) {
                        Ok(job_id) => {
                            desc.offset = job_id;
                            if user_mem::write_user_struct(arg1, &desc) {
                                f.rax = job_id;
                            } else {
                                f.rax = SYSCALL_ERR;
                            }
                        }
                        Err(_) => f.rax = SYSCALL_ERR,
                    }
                    return true;
                }
                fs_op::JOB_BEGIN_EXT => {
                    if !require_cap(
                        crate::security::AppCapabilities::STORAGE_WRITE,
                        "SYS_FS_OP::JOB_BEGIN_EXT",
                    ) {
                        f.rax = SYSCALL_ERR;
                        return true;
                    }
                    let Some(kind) = crate::fs::fileops::FileOpKind::from_u32(desc.flags) else {
                        f.rax = SYSCALL_ERR;
                        return true;
                    };
                    let cur_name = if desc.buf_ptr != 0 && desc.buf_len > 0 {
                        user_mem::copy_from_user_string(
                            desc.buf_ptr,
                            (desc.buf_len as usize).min(256),
                            256,
                        )
                        .unwrap_or_default()
                    } else {
                        String::new()
                    };
                    let dest_label = if desc.path_ptr != 0 && desc.path_len > 0 {
                        user_mem::copy_from_user_string(
                            desc.path_ptr,
                            (desc.path_len as usize).min(128),
                            128,
                        )
                        .unwrap_or_default()
                    } else {
                        String::new()
                    };
                    let total_items = ((desc.path2_len >> 32) as u32).max(desc.node_kind).max(1);
                    let pid = crate::task::current_pid();
                    match crate::fs::fileops::begin_external_job(
                        pid,
                        kind,
                        cur_name,
                        dest_label,
                        total_items,
                        desc.total_size,
                    ) {
                        Ok(job_id) => {
                            desc.offset = job_id;
                            if user_mem::write_user_struct(arg1, &desc) {
                                f.rax = job_id;
                            } else {
                                f.rax = SYSCALL_ERR;
                            }
                        }
                        Err(_) => f.rax = SYSCALL_ERR,
                    }
                    return true;
                }
                fs_op::JOB_UPDATE_EXT => {
                    let cur_name = if desc.buf_ptr != 0 && desc.buf_len > 0 {
                        user_mem::copy_from_user_string(
                            desc.buf_ptr,
                            (desc.buf_len as usize).min(256),
                            256,
                        )
                    } else {
                        None
                    };
                    let done_items = (desc.path2_len & 0xFFFF_FFFF) as u32;
                    let total_items = (desc.path2_len >> 32) as u32;
                    let done_bytes = desc.path2_ptr;
                    let total_bytes = desc.total_size;
                    let pid = crate::task::current_pid();
                    if let Some(live_state) = crate::fs::fileops::update_external_job(
                        pid,
                        desc.offset,
                        desc.flags,
                        cur_name,
                        done_items,
                        total_items,
                        done_bytes,
                        total_bytes,
                    ) {
                        desc.node_kind = live_state;
                        f.rax = if user_mem::write_user_struct(arg1, &desc) {
                            0
                        } else {
                            SYSCALL_ERR
                        };
                    } else {
                        f.rax = SYSCALL_ERR;
                    }
                    return true;
                }
                _ => {}
            }

            let p1_len = (desc.path_len as usize).min(256);
            if p1_len == 0 {
                f.rax = SYSCALL_ERR;
                return true;
            }
            let Some(path1) = user_mem::copy_from_user_string(desc.path_ptr, p1_len, 256) else {
                f.rax = SYSCALL_ERR;
                return true;
            };

            match arg0 {
                fs_op::STAT => {
                    if !require_read_path(&path1, "SYS_FS_OP::STAT") {
                        f.rax = SYSCALL_ERR;
                        return true;
                    }
                    match crate::fs::stat(&path1, false) {
                        Ok(meta) => {
                            desc.total_size = meta.size;
                            desc.node_kind = match meta.kind {
                                VfsNodeKind::File => 1,
                                VfsNodeKind::Directory => 2,
                                VfsNodeKind::Symlink => 3,
                            };
                            desc.mode = meta.mode as u32;
                            desc.offset = match crate::fs::modified_timestamp(&path1) {
                                Some((yr, mo, da, hr, mi, _sc)) => {
                                    ((yr as u64) << 32)
                                        | ((mo as u64) << 24)
                                        | ((da as u64) << 16)
                                        | ((hr as u64) << 8)
                                        | (mi as u64)
                                }
                                None => 0,
                            };
                            f.rax = if user_mem::write_user_struct(arg1, &desc) {
                                0
                            } else {
                                SYSCALL_ERR
                            };
                        }
                        Err(_) => f.rax = SYSCALL_ERR,
                    }
                }
                fs_op::RENAME => {
                    let p2_len = (desc.path2_len as usize).min(256);
                    if p2_len == 0 {
                        f.rax = SYSCALL_ERR;
                        return true;
                    }
                    let Some(path2) = user_mem::copy_from_user_string(desc.path2_ptr, p2_len, 256)
                    else {
                        f.rax = SYSCALL_ERR;
                        return true;
                    };
                    if !require_write_path(&path1, "SYS_FS_OP::RENAME")
                        || !require_write_path(&path2, "SYS_FS_OP::RENAME")
                    {
                        f.rax = SYSCALL_ERR;
                    } else if crate::fs::rename(&path1, &path2).is_ok() {
                        f.rax = 0;
                    } else {
                        f.rax = SYSCALL_ERR;
                    }
                }
                fs_op::READ_RANGE => {
                    if is_sensitive_auth_path(&path1) && !crate::security::can_write_system() {
                        CAP_DENIALS.fetch_add(1, Ordering::Relaxed);
                        f.rax = SYSCALL_ERR;
                        return true;
                    }
                    if !require_read_path(&path1, "SYS_FS_OP::READ_RANGE") {
                        f.rax = SYSCALL_ERR;
                        return true;
                    }
                    let cap = (desc.buf_len as usize).min(4 * 1024 * 1024);
                    if cap > 0 && !vmm::is_user_range_accessible(desc.buf_ptr, cap, true) {
                        f.rax = SYSCALL_ERR;
                        return true;
                    }
                    let mut tmp = vec![0u8; cap];
                    match crate::fs::read_file_range(&path1, desc.offset as usize, &mut tmp) {
                        Ok((n, total)) => {
                            if n > 0
                                && user_mem::copy_to_user_bytes(desc.buf_ptr, cap, &tmp[..n])
                                    .is_none()
                            {
                                f.rax = SYSCALL_ERR;
                                return true;
                            }
                            desc.buf_len = n as u64;
                            desc.total_size = total as u64;
                            f.rax = if user_mem::write_user_struct(arg1, &desc) {
                                n as u64
                            } else {
                                SYSCALL_ERR
                            };
                        }
                        Err(_) => f.rax = SYSCALL_ERR,
                    }
                }
                fs_op::WRITE_CHUNK => {
                    if !require_write_path(&path1, "SYS_FS_OP::WRITE_CHUNK") {
                        f.rax = SYSCALL_ERR;
                        return true;
                    }
                    let len = (desc.buf_len as usize).min(4 * 1024 * 1024);
                    let Some(in_bytes) =
                        user_mem::copy_from_user_bytes(desc.buf_ptr, len, 4 * 1024 * 1024)
                    else {
                        f.rax = SYSCALL_ERR;
                        return true;
                    };
                    let trunc = (desc.flags & 1) != 0;
                    match crate::fs::write_file_chunk(
                        &path1,
                        desc.offset as usize,
                        &in_bytes,
                        desc.total_size as usize,
                        trunc,
                    ) {
                        Ok(()) => f.rax = in_bytes.len() as u64,
                        Err(_) => f.rax = SYSCALL_ERR,
                    }
                }
                _ => f.rax = SYSCALL_ERR,
            }
        }
        _ => return false,
    }
    true
}
