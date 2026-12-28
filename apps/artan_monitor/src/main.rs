//! # System Monitor (`monitor.artapp`) — Standard Artan MVC Application
//!
//! Client-Side Decorated task, hardware telemetry, service, and startup manager
//! built on Artan UI's MVC architecture (`id`, `data`, `models`, `controllers`,
//! `layouts`, `views`) with `ViewTree::getById` and `AppRouter<MonitorTab>`.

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
