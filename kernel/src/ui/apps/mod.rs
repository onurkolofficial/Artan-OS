//! # Desktop Window Host Adapters (`kernel/src/ui/apps/mod.rs`)
//!
//! All Artan OS desktop applications execute as isolated Ring 3 `*.artapp`
//! user-space processes hosted inside the compositor via [`remote_window::RemoteWindowApp`].

pub mod remote_window;
