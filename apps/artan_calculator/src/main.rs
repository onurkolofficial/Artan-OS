//! # Artan Calculator — Standalone Ring 3 Modular GUI Application
//!
//! First flagship standalone Ring 3 graphical application built with
//! `sdk/libartan` + `sdk/libartan-ui`, running in an isolated per-process
//! `CR3` address space and presenting pixels via Artan OS SHM Window Server IPC.

#![no_std]
#![no_main]

extern crate alloc;

mod app;
mod controllers;
mod core;
mod data;
mod layouts;
mod views;
mod window;

libartan::entry_point!(app::CalculatorApp::run);
