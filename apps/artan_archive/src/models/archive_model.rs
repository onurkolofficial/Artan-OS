pub use crate::data::codec::ParsedArchive;

pub const TAG_OPEN: u32 = 1;
pub const TAG_EXTRACT_ALL: u32 = 2;
pub const TAG_EXTRACT_ONE: u32 = 3;
pub const TAG_PACK_ZIP: u32 = 4;
pub const TAG_PACK_TAR: u32 = 5;
pub const TAG_SAVE_ARCHIVE: u32 = 6;

pub const CTX_EX_ONE: u32 = 1;
pub const CTX_EX_ALL: u32 = 2;
pub const CTX_COPY_NAME: u32 = 3;
pub const CTX_OPEN: u32 = 4;
