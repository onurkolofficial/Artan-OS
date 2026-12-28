//! # Archive Manager (`archive.artapp`) — Standard Artan MVC Application
//!
//! Pure-Rust TAR/ZIP browser, extractor, and recursive creator.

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
