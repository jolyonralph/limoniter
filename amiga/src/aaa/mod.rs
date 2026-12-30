//! The AAA chips, which Commodore specified in 1992 and never sold: Andrea (the bus, the beam, the copper and the
//! blitter), Linda (a line of picture held while the next is fetched), Monica (the display) and Mary (sound, disk,
//! serial ports and interrupts).
//!
//! Written from the facts in Commodore's "Advanced AMIGA Architecture", sixth draft of June 1992. There is no
//! machine and no program to compare with, so this follows that document and can't be proved. Where it's silent or
//! disagrees with itself the choice made is said beside it, with the word "chosen".
//!
//! How it differs from the ECS chips here:
//!
//! - One clock of the board is a bus cycle, given to whoever has the highest priority, and it isn't always as long:
//!   four BUSCLKs (70 ns each) for one access, seven for a burst of four longwords.
//! - The pixel clock runs apart from the bus. After each bus cycle the board gives Andrea and Monica the pixel
//!   clocks that went by in it. Monica takes many at once when nothing has been written to her in between, which
//!   comes to the same as one at a time.
//! - The picture is fetched a line ahead. What a program sees as line 100 is being shown while line 101 is fetched.
//!   Registers that shape the picture are taken up at pixel 10 of a line, so nothing but colours changes inside one.
//!
//! Left out for now: disk formats other than raw MFM, overlays with scrolling, genlock and frame grabbing, the pots
//! and sound sampling, blits of the old kind in 32-bit steps, external blitter chips, and the dual system.

pub mod andrea;
pub mod board;
pub mod cdrom;
pub mod cue;
pub mod dsp;
pub mod harddisk;
pub mod linda;
pub mod machine;
pub mod mary;
pub mod monica;
pub mod reg;

#[cfg(test)]
mod tests;
