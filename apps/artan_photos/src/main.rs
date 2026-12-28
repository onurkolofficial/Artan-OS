//! # Photos (`photos.artapp`) — Standard Artan MVC Application
//!
//! 8-format image viewer with animation, zoom/pan, slideshow & Set as Wallpaper.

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
