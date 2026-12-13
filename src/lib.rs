//! DWIN DGUS II display protocol and client.
//!
//! The core (framing, CRC, variable access, flash upload) needs no allocator beyond
//! what the caller provides and compiles for embedded targets; enable `std` for the
//! serial transport, CLI and the declarative `adv` compiler.
//!
//! ```
//! use dwin::{Display, Transport};
//! # fn demo<T: Transport>(t: T) -> dwin::Result<()> {
//! let mut d = Display::new(t);
//! d.write_vp(0x1000, &[1234])?;
//! let words = d.read_vp(0x1000, 1)?;
//! assert_eq!(words[0], 1234);
//! # Ok(()) }
//! ```
#![cfg_attr(not(feature = "std"), no_std)]

extern crate alloc;

pub mod client;
pub mod encoding;
pub mod protocol;
pub mod values;

#[cfg(feature = "adv")]
pub mod adv;

/// The `ui.json` contract a host reads next to DWIN_SET.
#[cfg(feature = "adv")]
pub mod screens;

#[cfg(feature = "serial")]
pub mod serial_transport;

pub use client::{Display, Error, Event, Result};
pub use protocol::*;
pub use values as codec;

/// A byte pipe to the panel. Implement this for an MCU UART, a socket or a test double.
pub trait Transport {
    fn write(&mut self, data: &[u8]) -> Result<()>;
    /// Reads up to `buf.len()` bytes; returns 0 when nothing arrived before the timeout.
    fn read(&mut self, buf: &mut [u8]) -> Result<usize>;
    /// Drops any buffered input (best effort).
    fn reset_input(&mut self) {}
    /// Sleeps; the default is a no-op for targets without a clock.
    fn delay_ms(&mut self, _ms: u32) {}
}
