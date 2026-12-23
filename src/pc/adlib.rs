//! The AdLib Music Synthesizer Card (1987): one YM3812 (OPL2) at ports 388h and 389h, with its own 3.58 MHz clock.
//! Reading 388h gives the chip's status, which is how programs find the card: they start timer 1, wait 80
//! microseconds and look for its flag (see `opl::tests::timer_detection`). The card doesn't wire the chip's IRQ.

use super::card::{Card, Slot};
use super::opl::{Opl, Revision};
use super::sound_out::SoundOut;
use std::any::Any;
use std::ops::RangeInclusive;

/// How loud the chip is in the mix: an OPL2's full scale is about as loud as the speaker's.
const GAIN: f64 = 1.0;

pub struct AdLib {
    pub opl: Opl,
    out: SoundOut,
    /// Crystal ticks so far.
    now: u64,
    slot: Slot,
}

impl AdLib {
    pub fn new(rate: u32) -> AdLib {
        AdLib { opl: Opl::new(Revision::Opl2), out: SoundOut::new(rate), now: 0, slot: Slot::default() }
    }

    pub const PORTS: RangeInclusive<u16> = 0x388..=0x389;

    /// Brings the chip up to a crystal tick.
    pub fn run_to_tick(&mut self, at: u64) {
        if at <= self.now {
            return;
        }
        let ticks = at - self.now;
        self.now = at;
        let out = &mut self.out;
        let mut last = 0;
        self.opl.run(ticks, |t, left, right| {
            out.advance(t - last);
            last = t;
            out.set(f64::from(left) * GAIN, f64::from(right) * GAIN);
        });
        out.advance(ticks - last);
    }

    pub fn read(&mut self, port: u16, at: u64) -> u8 {
        self.run_to_tick(at);
        self.opl.read(port & 1)
    }

    pub fn write(&mut self, port: u16, value: u8, at: u64) {
        self.run_to_tick(at);
        self.opl.write(port & 1, value);
    }

    pub fn take(&mut self) -> Vec<[f32; 2]> {
        self.out.take()
    }
}

impl Card for AdLib {
    fn name(&self) -> String {
        "AdLib".to_string()
    }

    fn plug(&mut self, slot: Slot) {
        if slot.sample_rate != self.out.rate() {
            self.out = SoundOut::new(slot.sample_rate);
        }
        self.slot = slot;
    }

    fn ports(&self) -> Vec<RangeInclusive<u16>> {
        vec![AdLib::PORTS]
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
        self.opl.reset();
    }

    fn describe(&self) -> Vec<String> {
        let status = self.opl.read_status();
        vec![crate::i18n::tf!("AdLib at 388h: OPL2 status {status:02X}h")]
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

    /// The detection routine from AdLib's programming guide, through the ports, with time going on as a 4.77 MHz
    /// PC's would; then a note, heard at its pitch.
    #[test]
    fn detected_and_heard() {
        let mut card = AdLib::new(44_100);
        let mut at = 0u64;
        let reg = |card: &mut AdLib, at: &mut u64, r: u8, v: u8| {
            card.write(0x388, r, *at);
            *at += 12 * 6; // about six microseconds, as the guide asks
            card.write(0x389, v, *at);
            *at += 12 * 35;
        };
        reg(&mut card, &mut at, 4, 0x60);
        reg(&mut card, &mut at, 4, 0x80);
        let before = card.read(0x388, at);
        reg(&mut card, &mut at, 2, 0xFF);
        reg(&mut card, &mut at, 4, 0x21);
        at += (100e-6 * OSC_HZ) as u64;
        let after = card.read(0x388, at);
        reg(&mut card, &mut at, 4, 0x60);
        reg(&mut card, &mut at, 4, 0x80);
        assert_eq!((before & 0xE0, after & 0xE0), (0x00, 0xC0));
        // A plain sine (both operators' waveform 0, the carrier unmodulated) at F-number 0x244, block 4.
        for (r, v) in [(0x20, 0x01), (0x23, 0x01), (0x40, 0x3F), (0x43, 0x00), (0x63, 0xF0), (0x83, 0x00), (0x60, 0xF0), (0xC0, 0x01), (0xA0, 0x44), (0xB0, 0x32)] {
            reg(&mut card, &mut at, r, v);
        }
        card.take();
        card.run_to_tick(at + OSC_HZ as u64);
        let frames = card.take();
        assert!((44_000..=44_200).contains(&frames.len()), "{}", frames.len());
        let tail: Vec<f32> = frames[4410..].iter().map(|f| f[0]).collect();
        let crossings = tail.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count() as f64;
        let hz = crossings / (tail.len() as f64 / 44_100.0);
        // F-number 0x244 at block 4: 0x244 * 49716 / 2^(20-4) = 440.0 Hz.
        assert!((hz - 440.0).abs() < 3.0, "{hz}");
        let peak = tail.iter().fold(0f32, |a, v| a.max(v.abs()));
        assert!(peak > 0.05, "{peak}");
    }
}
