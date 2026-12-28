pub const TAG_BROWSE_PKG: u32 = 101;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum WizardStage {
    PickFile,
    Ready,
    Installed,
    Error,
}
