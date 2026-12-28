//! # Device Manager (`devices.artapp`) — Standard Artan MVC Application
//!
//! 5-tab CSD hardware & .artdrv driver service manager.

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
