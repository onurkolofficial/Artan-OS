//! # Camera (`camera.artapp`) — Standard Artan MVC Application
//!
//! SYS_CAMERA_OP + camera_uvc.artdrv live preview, Photo PNG & Video AVI capture.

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
