//! # Artan Appearance & Settings (`settings.artapp` — Artan UI CSD)
//!
//! Modern Settings home + category app built on the shared `artan-ui` kit:
//! - Home Page: hero control-center banner, centered search and grouped 2-column category cards
//! - Category pages: sidebar navigation + search, live status, settings rows and segmented controls
//! - Custom CSD top bar with back/forward/home navigation, page title, search and native window controls
//! - Live Display modesetting, hardware DMA audio, per-surface glass FX, power profiles, language/keyboard/fonts,
//!   session actions and kernel recovery, all backed by authoritative shell commands.

#![no_std]
#![no_main]
#![allow(non_snake_case)]

extern crate alloc;

mod app;
mod home;
mod model;
mod pages;
mod sidebar;

libartan::entry_point!(run);

fn run(_args: &str) -> i32 {
    app::run_settings()
}
