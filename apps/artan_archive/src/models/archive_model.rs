//! # Archive Manager Domain Models, Settings & Constants (`src/models/archive_model.rs`)

use alloc::format;
use alloc::string::String;

use libartan::settings::AppSettings;

pub use crate::data::codec::{ArchiveError, CreateFormat, ParsedArchive};

// Native & fallback dialog tags
pub const TAG_OPEN: u32 = 1;
pub const TAG_EXTRACT_ALL: u32 = 2;
pub const TAG_EXTRACT_ONE: u32 = 3;
pub const TAG_PACK_SRC: u32 = 4;
pub const TAG_PACK_PASSWORD: u32 = 5;
pub const TAG_SAVE_ARCHIVE: u32 = 6;
pub const TAG_UNLOCK_PASSWORD: u32 = 7;

// Context & dropdown menu action IDs
pub const CTX_EX_ONE: u32 = 1;
pub const CTX_EX_ALL: u32 = 2;
pub const CTX_UNLOCK: u32 = 3;
pub const CTX_COPY_NAME: u32 = 4;
pub const CTX_OPEN: u32 = 5;

pub const CTX_NEW_ZIP: u32 = 10;
pub const CTX_NEW_ZIP_ENC: u32 = 11;
pub const CTX_NEW_TARGZ: u32 = 12;
pub const CTX_NEW_TAR: u32 = 13;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveSettingsCat {
    General,
    Compression,
    Shortcuts,
}

#[derive(Debug, Clone)]
pub struct ArchivePrefs {
    pub folder_browse: bool,
    pub auto_open_extracted: bool,
    pub show_preview: bool,
    pub row_height: i32,
    pub default_format: usize, // 0 = ZIP, 1 = TAR.GZ, 2 = TAR
    pub zip_compress: bool,
    pub zip_aes256: bool,
    pub preserve_paths: bool,
}

impl ArchivePrefs {
    pub fn defaults() -> Self {
        Self {
            folder_browse: true,
            auto_open_extracted: false,
            show_preview: true,
            row_height: 36,
            default_format: 0,
            zip_compress: true,
            zip_aes256: true,
            preserve_paths: true,
        }
    }

    pub fn load(store: &AppSettings) -> Self {
        let d = Self::defaults();
        Self {
            folder_browse: store.get_bool("folder_browse", d.folder_browse),
            auto_open_extracted: store.get_bool("auto_open_extracted", d.auto_open_extracted),
            show_preview: store.get_bool("show_preview", d.show_preview),
            row_height: store.get_i32("row_height", d.row_height).clamp(28, 52),
            default_format: (store.get_i32("default_format", d.default_format as i32).clamp(0, 2))
                as usize,
            zip_compress: store.get_bool("zip_compress", d.zip_compress),
            zip_aes256: store.get_bool("zip_aes256", d.zip_aes256),
            preserve_paths: store.get_bool("preserve_paths", d.preserve_paths),
        }
    }

    pub fn save(&self, store: &mut AppSettings) {
        store.set("folder_browse", if self.folder_browse { "true" } else { "false" });
        store.set(
            "auto_open_extracted",
            if self.auto_open_extracted { "true" } else { "false" },
        );
        store.set("show_preview", if self.show_preview { "true" } else { "false" });
        store.set("row_height", format!("{}", self.row_height.clamp(28, 52)));
        store.set("default_format", format!("{}", self.default_format.min(2)));
        store.set("zip_compress", if self.zip_compress { "true" } else { "false" });
        store.set("zip_aes256", if self.zip_aes256 { "true" } else { "false" });
        store.set("preserve_paths", if self.preserve_paths { "true" } else { "false" });
        let _ = store.save();
    }

    pub fn default_create_format(&self) -> CreateFormat {
        match self.default_format {
            1 => CreateFormat::TarGz,
            2 => CreateFormat::Tar,
            _ => CreateFormat::Zip,
        }
    }
}

/// Row displayed inside the Archive Manager `TableView` (either a virtual folder or a file entry).
#[derive(Debug, Clone)]
pub enum BrowserRow {
    Folder {
        name: String,
        full_prefix: String,
        item_count: usize,
        total_size: u64,
    },
    Entry(usize),
}
