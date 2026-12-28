//! # 8254 Programmable Interval Timer (`kernel/src/drivers/timer.rs`)
//!
//! Configures PIT Channel 0 to generate periodic `IRQ0` interrupts at `100 Hz`
//! (`10 ms` per tick) and maintains a monotonic system tick counter.

use core::sync::atomic::{AtomicU64, Ordering};

use crate::io::outb;

/// PIT Channel 0 data port.
const PIT_CHANNEL0_DATA: u16 = 0x40;

/// PIT Mode/Command register port.
const PIT_COMMAND_PORT: u16 = 0x43;

/// Historical crystal oscillator frequency driving the 8254 PIT (`1.193182 MHz`).
const PIT_BASE_FREQUENCY_HZ: u32 = 1_193_182;

/// Configured Artan OS timer interrupt frequency in Hertz (`100 Hz` = 10 ms period).
pub const TIMER_HZ: u64 = 100;

/// Monotonically increasing tick counter incremented on every `IRQ0`.
static TICKS: AtomicU64 = AtomicU64::new(0);

/// Programs PIT Channel 0 into Mode 3 (square wave generator) at [`TIMER_HZ`].
pub fn init() {
    let divisor: u16 = (PIT_BASE_FREQUENCY_HZ / (TIMER_HZ as u32)) as u16;
    unsafe {
        // 0x36 = Channel 0 (00), Access lobyte/hibyte (11), Mode 3 square wave (011), Binary (0).
        outb(PIT_COMMAND_PORT, 0x36);
        outb(PIT_CHANNEL0_DATA, (divisor & 0xFF) as u8);
        outb(PIT_CHANNEL0_DATA, ((divisor >> 8) & 0xFF) as u8);
    }
}

/// Invoked by the `IRQ0` interrupt handler to advance the system tick counter
/// and drive the lock-free 50 FPS boot splash spinner while active.
#[inline]
pub fn on_tick() {
    TICKS.fetch_add(1, Ordering::Relaxed);
    crate::ui::boot_splash::on_timer_tick_irq();
}

/// Returns the total number of PIT ticks elapsed since [`init`].
#[inline]
pub fn ticks() -> u64 {
    TICKS.load(Ordering::Relaxed)
}

/// Returns monotonic kernel uptime in milliseconds (`100 Hz` PIT = `10 ms` per tick).
#[inline]
pub fn uptime_ms() -> u64 {
    ticks().saturating_mul(10)
}

/// Returns system uptime decomposed into `(whole_seconds, deciseconds_0_to_9)`.
#[inline]
pub fn uptime_parts() -> (u64, u64) {
    let total_ticks = ticks();
    let secs = total_ticks / TIMER_HZ;
    let tenths = (total_ticks % TIMER_HZ) / (TIMER_HZ / 10);
    (secs, tenths)
}
