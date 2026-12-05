//! # Artan Vitre Graphical User Interface Subsystem (`kernel/src/ui/mod.rs`)
//!
//! Drives the main interrupt-driven (`sti; hlt`) event loop of the Artan Vitre
//! Desktop Environment, coordinating PS/2 mouse packets, PS/2 keyboard input,
//! asynchronous Ring 3 / background task output, zombie reclamation, and
//! tear-free double-buffered composition onto the UEFI GOP framebuffer.

pub mod compositor;
pub mod desktop;

use artan_shared::FramebufferInfo;

use crate::arch;
use crate::drivers::{keyboard, mouse, timer};
use crate::serial_println;
use crate::task;
use crate::ui::compositor::Compositor;
use crate::ui::desktop::VitreDesktop;

/// Launches the Artan Vitre graphical desktop environment and enters the main UI loop.
pub fn run_desktop(fb_info: FramebufferInfo) -> ! {
    mouse::set_bounds(fb_info.width, fb_info.height);

    let mut comp = Compositor::new(fb_info);
    let mut desktop = VitreDesktop::new(comp.width(), comp.height());

    // Render initial desktop frame immediately prior to enabling interrupts.
    let initial_mouse = mouse::state();
    desktop.render(&mut comp, initial_mouse, timer::ticks());
    comp.present_all();

    arch::enable_interrupts();
    serial_println!(
        "[UI] Artan Vitre Desktop active ({}x{}, double-buffered, PS/2 mouse ready).",
        fb_info.width,
        fb_info.height
    );

    let mut last_periodic_tick = 0u64;

    loop {
        task::reap_zombies();
        let mut dirty = false;

        // 1. Drain asynchronous output from Ring 3 ELF64 apps and Ring 0 workers.
        if let Some(msg) = task::take_console_output() {
            desktop.push_async_output(&msg);
            dirty = true;
        }

        // 2. Process all queued PS/2 keyboard events.
        while let Some(ch) = keyboard::pop_char() {
            desktop.handle_key(ch);
            dirty = true;
        }

        // 3. Process all queued PS/2 mouse motion, dragging, and button events in exact order.
        while let Some(mstate) = mouse::pop_event() {
            desktop.handle_mouse(mstate, comp.width(), comp.height());
            dirty = true;
        }

        // 4. Refresh live gauges & blinking cursor every 10 ticks (100 ms).
        let now_ticks = timer::ticks();
        if now_ticks.saturating_sub(last_periodic_tick) >= 10 {
            last_periodic_tick = now_ticks;
            dirty = true;
        }

        if dirty {
            desktop.render(&mut comp, mouse::state(), now_ticks);
            comp.present_all();
        }

        arch::enable_interrupts_and_halt();
    }
}
