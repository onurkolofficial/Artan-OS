//! # System Settings (`settings.artapp`) — Standard Artan MVC Application
//!
//! Modern Settings home + category app built on Artan UI's MVC architecture
//! (`id`, `data`, `models`, `controllers`, `layouts`, `views`) with
//! `ViewTree::getById`, `AppRouter<SettingsRoute>`, and domain-scoped hardware refresh.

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
