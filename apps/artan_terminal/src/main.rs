//! # Terminal (`terminal.artapp`) — Standard Artan MVC Application
//!
//! Ring 3 graphical terminal with inline cursor editing, history & scrollback.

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
