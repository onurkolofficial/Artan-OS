//! # Artan UI Showcase (`uikit.artapp`) — Standard Artan MVC Application
//!
//! Interactive Ring 3 gallery of Artan UI Kit widgets, layouts & dialogs.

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
