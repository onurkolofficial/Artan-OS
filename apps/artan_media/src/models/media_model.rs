use alloc::string::String;
use libartan::AudioMeta;

pub const TAG_OPEN: u32 = 1;
pub const CTX_PLAY: u32 = 1;
pub const CTX_COPY_PATH: u32 = 2;
pub const CTX_REMOVE: u32 = 3;
pub const CTX_RESCAN: u32 = 4;

pub struct TrackItem {
    pub path: String,
    pub name: String,
    pub meta: Option<AudioMeta>,
}
