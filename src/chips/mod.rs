//! Sound chips emulated by Limoniter, for the tracker's chip targets, chip music played in a tab and the built-in
//! machines: each takes register writes as the machine's CPU makes them and renders the sound it makes. Every chip is
//! Limoniter's own code written from the chips' public documentation, except the AY-3-8912 and YM2149, which wrap the
//! `aym` crate (MIT, from rustzx) that the Vectrex already uses.
//!
//! (0.21: the shared start. chips-psg21 adds the AY/YM, SN76489 and TIA; chips-nesgb21 the NES's 2A03 and the Game
//! Boy's; later the POKEY, HuC6280 and SID. Each adds its own `pub mod` line below and keeps `SoundChip` as it is.)

// Until the tracker and the players use them (0.21).
#![allow(dead_code)]

pub mod gb_apu;
pub mod nes_apu;
#[cfg(test)]
pub mod nesgb_test;

/// A sound chip: written to as its machine writes to it, heard through `render`.
pub trait SoundChip: Send {
    /// The chip's name as shown ("AY-3-8912", "SN76489").
    fn name(&self) -> &'static str;
    /// Back to how it is at power-on.
    fn reset(&mut self);
    /// A write to one of its registers, numbered as the chip's documentation numbers them (for a chip written
    /// through one port, such as the SN76489, `register` is 0 and `value` the byte written).
    fn write(&mut self, register: u16, value: u8);
    /// Adds the chip's sound to `out` (interleaved stereo, left then right, as f32 in -1..1 at about -6 dB for one
    /// chip at full volume) for `out.len() / 2` frames at `rate` Hz, the chip's clock moving on by that time.
    fn render(&mut self, out: &mut [f32], rate: u32);
    /// Each voice's level now (0.0 to 1.0), for VU meters and scopes, in the chip's own voice order.
    fn levels(&self) -> Vec<f32>;
}

pub mod ay;
pub mod huc6280;
pub mod pokey;
pub mod psgblep;
pub mod sid;
pub mod sn76489;
pub mod tia;
