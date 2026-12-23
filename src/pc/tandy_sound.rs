//! The PCjr's and the Tandy 1000's sound: a TI SN76496 (three square voices and noise, the SN76489's family, played
//! by `chips::sn76489`) at port C0h, clocked at 3.58 MHz (the crystal over four). On the PCjr it goes through the
//! sound multiplexer, which the 8255's port B (61h) bits 5 and 6 switch between the 8253's counter 2 (the speaker's
//! tone), the cassette's input, the I/O channel's audio and the SN76496; the PCjr's own little beeper hears counter 2
//! whatever the multiplexer says, unless bit 4 turns it off. The Tandy 1000 has no multiplexer: its chip is always
//! heard, beside the speaker. From IBM's PCjr Technical Reference and Tandy's 1000 Technical Reference.
//!
//! The noise is the TI chip's 15-bit shift register (the SN76489's), which the SN76496 is documented to share.

use super::card::{Card, Slot};
use crate::chips::SoundChip;
use std::any::Any;
use std::ops::RangeInclusive;
use crate::chips::sn76489::{Sn76489, Variant};

/// The chip's clock, Hz.
pub const CLOCK: u32 = 3_579_545;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    Pcjr,
    Tandy1000,
}

/// What the PCjr's multiplexer sends to the TV or monitor (port B bits 6 and 5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Timer,
    Cassette,
    IoChannel,
    Chip,
}

pub struct TandySound {
    pub model: Model,
    chip: Sn76489,
    port_b: u8,
    rate: u32,
    // Time: crystal ticks, and the host's frames made.
    now: u64,
    per_frame: f64,
    phase: f64,
    buffer: Vec<f32>,
    frames: Vec<[f32; 2]>,
    slot: Slot,
}

impl TandySound {
    pub fn new(model: Model, rate: u32) -> TandySound {
        let rate = rate.max(1);
        TandySound {
            model,
            chip: Sn76489::new(CLOCK, Variant::Bbc),
            port_b: 0,
            rate,
            now: 0,
            per_frame: super::opl::OSC_HZ / f64::from(rate),
            phase: 0.0,
            buffer: Vec::new(),
            frames: Vec::new(),
            slot: Slot::default(),
        }
    }

    fn set_rate(&mut self, rate: u32) {
        self.rate = rate.max(1);
        self.per_frame = super::opl::OSC_HZ / f64::from(self.rate);
    }

    /// The chip's ports: C0h (and its mirrors to C7h, which the PCjr and Tandy decode alike).
    pub const PORTS: RangeInclusive<u16> = 0xC0..=0xC7;

    /// What the multiplexer sends out. The Tandy's chip is always on.
    pub fn source(&self) -> Source {
        if self.model == Model::Tandy1000 {
            return Source::Chip;
        }
        match (self.port_b >> 5) & 3 {
            0 => Source::Timer,
            1 => Source::Cassette,
            2 => Source::IoChannel,
            _ => Source::Chip,
        }
    }

    /// Whether the speaker's sound (counter 2 and port B bit 1) is to be heard: through the multiplexer, or the
    /// PCjr's beeper while bit 4 leaves it on; always on the Tandy.
    pub fn speaker_heard(&self) -> bool {
        self.model == Model::Tandy1000 || self.source() == Source::Timer || self.port_b & 0x10 == 0
    }

    /// The machine tells it each write to the 8255's port B (61h).
    pub fn port_b(&mut self, value: u8, at: u64) {
        self.run_to_tick(at);
        self.port_b = value;
    }

    /// Brings the chip up to a crystal tick.
    pub fn run_to_tick(&mut self, at: u64) {
        if at <= self.now {
            return;
        }
        self.phase += (at - self.now) as f64;
        self.now = at;
        let n = (self.phase / self.per_frame) as usize;
        if n == 0 {
            return;
        }
        self.phase -= n as f64 * self.per_frame;
        self.buffer.clear();
        self.buffer.resize(n * 2, 0.0);
        self.chip.render(&mut self.buffer, self.rate);
        let on = self.source() == Source::Chip;
        self.frames.extend(self.buffer.as_chunks::<2>().0.iter().map(|f| if on { *f } else { [0.0; 2] }));
    }

    pub fn read(&mut self, _port: u16, at: u64) -> u8 {
        self.run_to_tick(at);
        0xFF
    }

    pub fn write(&mut self, _port: u16, value: u8, at: u64) {
        self.run_to_tick(at);
        self.chip.write(0, value);
    }

    pub fn take(&mut self) -> Vec<[f32; 2]> {
        std::mem::take(&mut self.frames)
    }
}

impl Card for TandySound {
    fn name(&self) -> String {
        match self.model {
            Model::Pcjr => "PCjr sound".to_string(),
            Model::Tandy1000 => "Tandy 1000 sound".to_string(),
        }
    }

    fn plug(&mut self, slot: Slot) {
        if slot.sample_rate != self.rate {
            self.set_rate(slot.sample_rate);
        }
        self.slot = slot;
    }

    fn ports(&self) -> Vec<RangeInclusive<u16>> {
        vec![TandySound::PORTS]
    }

    fn io_read(&mut self, port: u16, clock: u64) -> (u8, u32) {
        (self.read(port, self.slot.dot(clock)), 0)
    }

    fn io_write(&mut self, port: u16, value: u8, clock: u64) -> u32 {
        self.write(port, value, self.slot.dot(clock));
        0
    }

    fn run_to(&mut self, clock: u64) {
        self.run_to_tick(self.slot.dot(clock));
    }

    fn take_sound(&mut self) -> Vec<[f32; 2]> {
        self.take()
    }

    fn reset(&mut self) {
        self.chip.reset();
        self.port_b = 0;
    }

    fn describe(&self) -> Vec<String> {
        use crate::i18n::tr;
        let heard = match self.source() {
            Source::Timer => tr("the timer"),
            Source::Cassette => tr("the cassette"),
            Source::IoChannel => tr("the I/O channel"),
            Source::Chip => tr("the chip"),
        };
        vec![crate::i18n::tf!("SN76496 at C0h, heard: {heard}")]
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pc::opl::OSC_HZ;

    fn tone(card: &mut TandySound, at: u64) {
        // Voice 0 at divider 254: 3,579,545 / (32 * 254) = 440.4 Hz, loudest.
        card.write(0xC0, 0x80 | 0x0E, at);
        card.write(0xC0, 0x0F, at);
        card.write(0xC0, 0x90, at);
    }

    fn pitch(frames: &[[f32; 2]]) -> (f64, f32) {
        let tail: Vec<f32> = frames[4410..].iter().map(|f| f[0]).collect();
        let crossings = tail.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count() as f64;
        (crossings / (tail.len() as f64 / 44_100.0), tail.iter().fold(0f32, |a, v| a.max(v.abs())))
    }

    /// The Tandy's chip plays at once, at its pitch.
    #[test]
    fn tandy_tone() {
        let mut card = TandySound::new(Model::Tandy1000, 44_100);
        tone(&mut card, 0);
        card.run_to_tick(OSC_HZ as u64);
        let frames = card.take();
        assert_eq!(frames.len(), 44_100);
        let (hz, peak) = pitch(&frames);
        assert!((hz - 440.4).abs() < 3.0, "{hz}");
        assert!(peak > 0.1);
        assert!(card.speaker_heard());
    }

    /// The PCjr's chip is heard only when the multiplexer chooses it; the speaker's tone otherwise, and the beeper
    /// unless bit 4 is set.
    #[test]
    fn pcjr_multiplexer() {
        let mut card = TandySound::new(Model::Pcjr, 44_100);
        tone(&mut card, 0);
        card.run_to_tick(OSC_HZ as u64 / 2);
        assert!(card.take().iter().all(|f| f[0] == 0.0));
        assert_eq!(card.source(), Source::Timer);
        assert!(card.speaker_heard());
        card.port_b(0x60 | 0x10, OSC_HZ as u64 / 2);
        assert_eq!(card.source(), Source::Chip);
        assert!(!card.speaker_heard());
        card.run_to_tick(OSC_HZ as u64 * 3 / 2);
        let (hz, peak) = pitch(&card.take());
        assert!((hz - 440.4).abs() < 3.0 && peak > 0.1, "{hz} {peak}");
        card.port_b(0x60, OSC_HZ as u64 * 3 / 2);
        assert!(card.speaker_heard());
    }
}
