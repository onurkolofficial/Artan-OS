//! # Artan OS Application Store (`store.artapp`) — Standard Artan MVC Application
//!
//! Full Artan UI Store with Discover catalog, Installed & Updates, Developers Directory,
//! public Developer Profile pages, App Detail pages, and in-app Developer Studio.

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
