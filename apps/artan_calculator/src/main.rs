//! # Calculator (`calculator.artapp`) — Standard Artan MVC Application
//!
//! Pure `#![no_std]` + `alloc` Ring 3 desktop calculator built on Artan UI's
//! MVC architecture (`id`, `data`, `models`, `controllers`, `layouts`, `views`)
//! with `ViewTree::getById` element addressing.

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
