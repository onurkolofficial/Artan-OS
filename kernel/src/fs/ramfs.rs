//! # Writable In-Memory Overlay Filesystem — RamFS (`kernel/src/fs/ramfs.rs`)
//!
//! Provides the writable in-memory filesystem layer for Artan OS's unified
//! root VFS (`/`), pre-seeded with the native Artan OS directory hierarchy
//! (`/Boot`, `/Artan/*`, `/Data/*`, `/System/*`) and supporting case-insensitive
//! path resolution while preserving canonical directory casing.

use alloc::string::String;
use alloc::vec::Vec;

use crate::fs::{VfsDirEntry, VfsNodeKind};
use crate::sync::IrqSpinLock;

/// Maximum bytes stored in a single RamFS file (`1 MiB`).
const MAX_RAMFS_FILE_SIZE: usize = 1024 * 1024;

/// Canonical native Artan OS directories created at boot.
const CANONICAL_ARTAN_DIRS: &[&str] = &[
    "Boot",
    "Artan",
    "Artan/Users",
    "Artan/Apps",
    "Data",
    "Data/Apps",
    "Data/Logs",
    "Data/Logs/System",
    "Data/System",
    "Data/Temp",
    "System",
    "System/ui",
    "System/ui/Themes",
    "System/ui/Icons",
    "System/ui/Cursors",
    "System/ui/Images",
    "System/ui/Wallpapers",
    "System/Apps",
    "System/Drivers",
    "System/Fonts",
    "System/Languages",
    "System/Logs",
];

/// Single node inside `RamFs` identified by its relative path from `/`.
struct RamNode {
    path: String,
    kind: VfsNodeKind,
    data: Vec<u8>,
}

/// In-memory node table backing the writable VFS overlay.
struct RamFs {
    nodes: Vec<RamNode>,
}

impl RamFs {
    const fn new() -> Self {
        Self { nodes: Vec::new() }
    }

    /// Normalizes slashes and `.` segments while preserving caller casing.
    fn clean_slashes(rel_path: &str) -> String {
        let mut clean = String::new();
        for seg in rel_path.split('/').filter(|s| !s.is_empty() && *s != ".") {
            if !clean.is_empty() {
                clean.push('/');
            }
            clean.push_str(seg);
        }
        clean
    }

    /// Resolves `rel_path` against existing directory casing when ancestors already exist.
    fn canonicalize_path(&self, rel_path: &str) -> String {
        let raw = Self::clean_slashes(rel_path);
        if raw.is_empty() {
            return raw;
        }

        let mut built = String::new();
        for seg in raw.split('/') {
            let candidate = if built.is_empty() {
                String::from(seg)
            } else {
                alloc::format!("{}/{}", built, seg)
            };

            if let Some(existing) = self
                .nodes
                .iter()
                .find(|n| n.path.eq_ignore_ascii_case(&candidate))
            {
                built = existing.path.clone();
            } else {
                built = candidate;
            }
        }
        built
    }

    /// Ensures all ancestor directories of `norm_path` exist as `Directory` nodes.
    fn ensure_parent_dirs(&mut self, norm_path: &str) -> Result<(), &'static str> {
        let mut prefix = String::new();
        let mut parts = norm_path.split('/').peekable();
        while let Some(seg) = parts.next() {
            if parts.peek().is_none() {
                break;
            }
            if !prefix.is_empty() {
                prefix.push('/');
            }
            prefix.push_str(seg);

            if let Some(existing) = self
                .nodes
                .iter()
                .find(|n| n.path.eq_ignore_ascii_case(&prefix))
            {
                if existing.kind != VfsNodeKind::Directory {
                    return Err("Ancestor path component is a file, not a directory");
                }
                prefix = existing.path.clone();
            } else {
                self.nodes.push(RamNode {
                    path: prefix.clone(),
                    kind: VfsNodeKind::Directory,
                    data: Vec::new(),
                });
            }
        }
        Ok(())
    }

    fn create_dir(&mut self, rel_path: &str) -> Result<(), &'static str> {
        let norm = self.canonicalize_path(rel_path);
        if norm.is_empty() {
            return Ok(());
        }
        self.ensure_parent_dirs(&norm)?;
        if let Some(existing) = self
            .nodes
            .iter()
            .find(|n| n.path.eq_ignore_ascii_case(&norm))
        {
            return if existing.kind == VfsNodeKind::Directory {
                Ok(())
            } else {
                Err("File already exists at target directory path")
            };
        }
        self.nodes.push(RamNode {
            path: norm,
            kind: VfsNodeKind::Directory,
            data: Vec::new(),
        });
        Ok(())
    }

    fn write_file(&mut self, rel_path: &str, content: &[u8]) -> Result<(), &'static str> {
        if content.len() > MAX_RAMFS_FILE_SIZE {
            return Err("File exceeds 1 MiB RamFS limit");
        }
        let norm = self.canonicalize_path(rel_path);
        if norm.is_empty() {
            return Err("Invalid empty filename");
        }
        self.ensure_parent_dirs(&norm)?;
        // Re-canonicalize in case parent dirs adjusted casing.
        let norm = self.canonicalize_path(&norm);

        if let Some(existing) = self
            .nodes
            .iter_mut()
            .find(|n| n.path.eq_ignore_ascii_case(&norm))
        {
            if existing.kind == VfsNodeKind::Directory {
                return Err("Cannot overwrite a directory with a file");
            }
            existing.data.clear();
            existing.data.extend_from_slice(content);
            return Ok(());
        }

        let mut buf = Vec::with_capacity(content.len());
        buf.extend_from_slice(content);
        self.nodes.push(RamNode {
            path: norm,
            kind: VfsNodeKind::File,
            data: buf,
        });
        Ok(())
    }

    fn read_file(&self, rel_path: &str) -> Option<Vec<u8>> {
        let norm = Self::clean_slashes(rel_path);
        let node = self
            .nodes
            .iter()
            .find(|n| n.kind == VfsNodeKind::File && n.path.eq_ignore_ascii_case(&norm))?;
        Some(node.data.clone())
    }

    fn dir_exists(&self, rel_path: &str) -> bool {
        let norm = Self::clean_slashes(rel_path);
        if norm.is_empty() {
            return true;
        }
        self.nodes
            .iter()
            .any(|n| n.kind == VfsNodeKind::Directory && n.path.eq_ignore_ascii_case(&norm))
    }

    fn remove(&mut self, rel_path: &str) -> Result<(), &'static str> {
        let norm = self.canonicalize_path(rel_path);
        if norm.is_empty() {
            return Err("Cannot remove root '/'");
        }
        let child_prefix = alloc::format!("{}/", norm);
        if self.nodes.iter().any(|n| {
            n.path.len() > child_prefix.len()
                && n.path[..child_prefix.len()].eq_ignore_ascii_case(&child_prefix)
        }) {
            return Err("Directory is not empty");
        }
        let pos = self
            .nodes
            .iter()
            .position(|n| n.path.eq_ignore_ascii_case(&norm))
            .ok_or("File or directory not found in writable overlay")?;
        self.nodes.remove(pos);
        Ok(())
    }

    fn list_dir(&self, rel_path: &str) -> Option<Vec<VfsDirEntry>> {
        let norm = self.canonicalize_path(rel_path);
        if !norm.is_empty() && !self.dir_exists(&norm) {
            return None;
        }

        let prefix = if norm.is_empty() {
            String::new()
        } else {
            alloc::format!("{}/", norm)
        };

        let mut out = Vec::new();
        for node in &self.nodes {
            let rest = if prefix.is_empty() {
                node.path.as_str()
            } else if node.path.len() > prefix.len()
                && node.path[..prefix.len()].eq_ignore_ascii_case(&prefix)
            {
                &node.path[prefix.len()..]
            } else {
                continue;
            };

            if !rest.is_empty() && !rest.contains('/') {
                out.push(VfsDirEntry {
                    name: String::from(rest),
                    kind: node.kind,
                    size: node.data.len(),
                });
            }
        }
        Some(out)
    }
}

static RAMFS: IrqSpinLock<RamFs> = IrqSpinLock::new(RamFs::new());

/// Seeds the native Artan OS directory structure inside the writable overlay.
pub fn init() {
    let mut fs = RAMFS.lock();
    for &dir in CANONICAL_ARTAN_DIRS {
        let _ = fs.create_dir(dir);
    }
    let _ = fs.write_file(
        "Data/Temp/welcome.txt",
        b"Artan OS /Data/Temp writable workspace is active.\n",
    );
}

pub fn list_dir(rel_path: &str) -> Option<Vec<VfsDirEntry>> {
    RAMFS.lock().list_dir(rel_path)
}

pub fn read_file(rel_path: &str) -> Option<Vec<u8>> {
    RAMFS.lock().read_file(rel_path)
}

pub fn dir_exists(rel_path: &str) -> bool {
    RAMFS.lock().dir_exists(rel_path)
}

pub fn write_file(rel_path: &str, data: &[u8]) -> Result<(), &'static str> {
    RAMFS.lock().write_file(rel_path, data)
}

pub fn create_dir(rel_path: &str) -> Result<(), &'static str> {
    RAMFS.lock().create_dir(rel_path)
}

pub fn remove(rel_path: &str) -> Result<(), &'static str> {
    RAMFS.lock().remove(rel_path)
}

/// Removes a shadowed file entry from `RamFs` if one exists (ignoring missing entries).
pub fn remove_file_if_present(rel_path: &str) {
    let mut fs = RAMFS.lock();
    let norm = RamFs::clean_slashes(rel_path);
    if let Some(pos) = fs
        .nodes
        .iter()
        .position(|n| n.kind == VfsNodeKind::File && n.path.eq_ignore_ascii_case(&norm))
    {
        fs.nodes.remove(pos);
    }
}

/// Returns total bytes currently stored inside `/Data/Temp` in RamFS.
pub fn temp_used_bytes() -> u64 {
    let fs = RAMFS.lock();
    let mut total = 0u64;
    for n in &fs.nodes {
        if n.kind == VfsNodeKind::File
            && n.path.len() >= 9
            && n.path[..9].eq_ignore_ascii_case("Data/Temp")
        {
            total = total.saturating_add(n.data.len() as u64);
        }
    }
    total
}
