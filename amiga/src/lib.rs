//! The Amiga's custom chips, for Limoniter and, one day, for an FPGA: first the ECS machine, then AA's, and the AAA
//! chips that Commodore specified in 1992 and never sold.
//!
//! Each chip is a block of clocked logic, as it would be in Verilog, and is written to be rewritten in it:
//!
//! - It's a `Chip`: what it holds (registers), what its pins show (`out`, worked out from what it holds and nothing
//!   else), and `clock`, which takes the pins of the clock just ending and moves it to its next state.
//! - It sees the others only through pins. Denise isn't told where the beam is: it counts for itself from the
//!   strobes Agnus puts on the register address bus, as the real one does.
//! - Nothing in it allocates, waits, or looks at the machine outside.
//! - Its pins can be recorded a clock at a time (`trace`), so another version of it can be played the same inputs and
//!   its outputs compared.
//!
//! One clock here is a colour clock (CCK, 280 ns): one use of the chip bus, two clocks of a 7 MHz 68000, two low
//! resolution pixels and eight super-high ones. The pixels are worked out inside Denise from its own counter, apart
//! from the bus, since AAA's pixel clock isn't tied to its bus.
//!
//! Written from the Amiga Hardware Reference Manual and Commodore's ECS notes. No code from another emulator or FPGA
//! core has been used. What the books leave open is marked "to be measured".

pub mod aa;
pub mod aaa;
pub mod accelerator;
pub mod agnus;
pub mod board;
pub mod chip;
pub mod cia;
pub mod debug;
pub mod denise;
pub mod filter;
pub mod machine;
pub mod paula;
pub mod reg;
pub mod rtc;
pub mod state;
pub mod trace;

#[cfg(test)]
mod tests;
