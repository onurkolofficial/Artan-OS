//! # Built-In Artan UI Desktop Applications (`kernel/src/ui/apps/mod.rs`)
//!
//! Houses the core graphical system utilities built atop [`crate::ui::lifecycle::DesktopApp`]:
//! - [`terminal::TerminalApp`]       — Non-blocking colored interactive shell & Ring 3 ELF host.
//! - [`filemanager::FileManagerApp`] — Persistent VFS file manager with live PNG/JPEG inspector.
//! - [`monitor::MonitorApp`]         — Real-time RAM, Kernel Heap, Artan UI FX, and Task telemetry.
//! - [`settings::SettingsApp`]       — Wallpaper, Light/Dark Theme, Effects, and Panel Layout.
//! - [`uikit_demo::UiKitDemoApp`]    — Interactive Phase 7E Artan UI Component Toolkit studio.

pub mod filemanager;
pub mod monitor;
pub mod settings;
pub mod terminal;
pub mod uikit_demo;

use alloc::boxed::Box;

use crate::ui::lifecycle::{BuiltinAppKind, DesktopApp};

/// Instantiates a fresh boxed [`DesktopApp`] for the requested [`BuiltinAppKind`].
pub fn create_builtin_app(kind: BuiltinAppKind, instance_index: u32) -> Box<dyn DesktopApp> {
    match kind {
        BuiltinAppKind::Terminal => Box::new(terminal::TerminalApp::new(instance_index)),
        BuiltinAppKind::FileManager => Box::new(filemanager::FileManagerApp::new(instance_index)),
        BuiltinAppKind::SystemMonitor => Box::new(monitor::MonitorApp::new(instance_index)),
        BuiltinAppKind::Appearance => Box::new(settings::SettingsApp::new(instance_index)),
        BuiltinAppKind::UiKitDemo => Box::new(uikit_demo::UiKitDemoApp::new(instance_index)),
    }
}
