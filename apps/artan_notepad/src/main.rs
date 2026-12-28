//! # Notepad (`notepad.artapp`) — Standard Artan MVC Application
//!
//! Multi-tab UTF-8 text & code editor built on Artan UI's MVC architecture
//! (`id`, `data`, `models`, `controllers`, `layouts`, `views`) with
//! `ViewTree::getById`, CSD tabs, unsaved-changes close guard, word wrap,
//! 64-level coalesced Undo/Redo, and Find & Replace.

#![no_std]
#![no_main]
#![allow(non_snake_case)]

extern crate alloc;

mod app;
mod controllers;
mod data;
mod id;
mod layouts;
mod models;
mod views;

libartan::entry_point!(app::run);
