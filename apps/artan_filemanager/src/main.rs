//! # File Manager (`filemanager.artapp`) — Standard Artan MVC Application
//!
//! Multi-tab CSD file browser built on Artan UI's MVC architecture
//! (`id`, `data`, `models`, `controllers`, `layouts`, `views`) with
//! `ViewTree::getById`, Sortable TableView, Thumbnail GridView, Marquee select,
//! Inline Rename, Async File Ops, and Drag-and-Drop.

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
