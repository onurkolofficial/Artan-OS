pub const BAR_W: i32 = 620;
pub const BAR_H: i32 = 54;
pub const FPS_CHOICES: [u32; 4] = [5, 8, 10, 12];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CaptureMode {
    Photo,
    Video,
    Voice,
}
