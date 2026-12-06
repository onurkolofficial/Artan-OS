//! # Built-In Artan Vitre Desktop Applications (`kernel/src/ui/apps/mod.rs`)
//!
//! Houses the core graphical system utilities built atop [`crate::ui::lifecycle::DesktopApp`]:
//! - [`terminal::TerminalApp`] — Non-blocking colored interactive shell & Ring 3 ELF host.
//! - [`explorer::ExplorerApp`] — Persistent VFS file browser with live PNG/JPEG inspector.
//! - [`monitor::MonitorApp`]   — Real-time RAM, Kernel Heap, Vitre FX, and Task telemetry.
//! - [`settings::SettingsApp`] — Wallpaper, Light/Dark Theme, and Panel Layout personalization.

pub mod explorer;
pub mod monitor;
pub mod settings;
pub mod terminal;

use alloc::boxed::Box;

use crate::ui::lifecycle::{BuiltinAppKind, DesktopApp};

/// Instantiates a fresh boxed [`DesktopApp`] for the requested [`BuiltinAppKind`].
pub fn create_builtin_app(kind: BuiltinAppKind, instance_index: u32) -> Box<dyn DesktopApp> {
    match kind {
        BuiltinAppKind::Terminal => Box::new(terminal::TerminalApp::new(instance_index)),
        BuiltinAppKind::FileExplorer => Box::new(explorer::ExplorerApp::new(instance_index)),
        BuiltinAppKind::SystemMonitor => Box::new(monitor::MonitorApp::new(instance_index)),
        BuiltinAppKind::Appearance => Box::new(settings::SettingsApp::new(instance_index)),
    }
}
