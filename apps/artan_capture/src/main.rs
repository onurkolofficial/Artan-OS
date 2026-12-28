//! # Screen Capture (`capture.artapp`) — Standard Artan MVC Application
//!
//! Floating top toolbar for Photo PNG, Screen Video AVI + Mic, and Voice WAV.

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
