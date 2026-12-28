use alloc::string::String;

pub const MAX_LINES: usize = 320;
pub const LINE_H: i32 = 18;
pub const CTX_COPY: u32 = 1;
pub const CTX_PASTE: u32 = 2;
pub const CTX_CLEAR: u32 = 3;
pub const CTX_MONITOR: u32 = 4;

pub struct TermLine {
    pub text: String,
    pub tone: u8,
}
