//! # Video Player (`video.artapp`) — Standard Artan MVC Application
//!
//! SYS_VIDEO_OP player with scrubber, playlist drawer & fullscreen mode.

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
