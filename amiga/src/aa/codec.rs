//! The Amiga 3000+'s sixteen-bit sound, on the signal processor's serial port: sigma-delta converters in one chip, whose
//! frames of 64 bits say what it's to do while it's in its control mode, and are sound the rest of the time. As the
//! *A3000+ System Specification* has it (4.3.2 and A.6.2), all but its inputs, which are silent, and its companded eight
//! bits.

use limoniter_dsp3210::Dsp;

/// The signal processor's port bits: which of four devices is on the serial port, and whether it's sending data.
const DEVICE: u8 = 0x18;
const THIS: u8 = 0x08;
const DATA: u8 = 0x20;
/// The rates it can take its samples at, from each of its two crystals.
const RATES: [[f64; 8]; 2] = [
    [8000.0, 16_000.0, 192_000.0 / 7.0, 32_000.0, 0.0, 0.0, 48_000.0, 9600.0],
    [5512.5, 11_025.0, 18_900.0, 22_050.0, 37_800.0, 44_100.0, 33_075.0, 6615.0],
];
/// The handshake of the control mode.
const HANDSHAKE: u32 = 4 << 24;

#[derive(limoniter_kept::Kept)]
pub struct Codec {
    /// The first half of what it's been told.
    control: u32,
    data: bool,
    /// Which half of a frame is next, the first of it, and when that is, in the signal processor's clocks.
    second: bool,
    first: u32,
    due: f64,
    /// What it's playing, left and right.
    pub sound: [i16; 2],
}

impl Default for Codec {
    fn default() -> Codec {
        Codec { control: 0, data: false, second: false, first: 0, due: 0.0, sound: [0; 2] }
    }
}

impl Codec {
    /// Its rate, if it's been given one.
    fn rate(&self) -> Option<f64> {
        let crystal = (self.control >> 12 & 3).checked_sub(1)?;
        let rate = RATES.get(crystal as usize)?[(self.control >> 19 & 7) as usize];
        (rate > 0.0).then_some(rate)
    }

    /// When the next word's to go, if there's to be one.
    pub fn next(&self, dsp: &Dsp) -> Option<f64> {
        let pins = dsp.bio_pins();
        let on = pins & DEVICE == THIS && if pins & DATA != 0 { self.rate().is_some() } else { dsp.serial_clock().is_some() };
        on.then_some(self.due)
    }

    /// A word each way, at one of the signal processor's clocks, of which there are so many in a second.
    pub fn exchange(&mut self, dsp: &mut Dsp, now: f64, hz: f64) {
        let data = dsp.bio_pins() & DATA != 0;
        if data != self.data {
            (self.data, self.second, self.sound) = (data, false, [0; 2]);
        }
        let word = dsp.sent();
        let each = match self.rate() {
            Some(rate) if data => hz / rate / 2.0,
            _ => f64::from(dsp.serial_clock().unwrap_or(1000)),
        };
        // It keeps its own time, unless it's been stopped.
        self.due = if now - self.due > 2.0 * each { now } else { self.due } + each;
        // In its control mode it says what it's been told, and its version, which is 0.
        dsp.received(if data || self.second { 0 } else { self.control });
        // The signal processor makes the frames there, and one begins with its first word.
        if word.is_none() && !data {
            self.second = false;
            return;
        }
        // High from the end of one frame until the first word of the next is taken.
        dsp.sync = data && self.second;
        let word = word.unwrap_or(0);
        let second = self.second;
        self.second = !second;
        if !second {
            self.first = word;
        } else if !data {
            self.control = self.first & (HANDSHAKE | 0x01FF_FFFF);
        } else {
            let stereo = self.control >> 18 & 1 != 0;
            let [left, right] = [self.first >> 16, if stereo { self.first } else { self.first >> 16 }].map(|half| f64::from(half as u16 as i16));
            // Heard from its line outputs, or its headphones', which have one volume.
            let on = word >> 30 != 0;
            let quieter = |sound: f64, by: u32| if by == 63 || !on { 0 } else { (sound * 10f64.powf(f64::from(by) * -0.075)) as i16 };
            self.sound = [quieter(left, word >> 24 & 63), quieter(right, word >> 16 & 63)];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_rate_is_what_its_told() {
        // From the second crystal, 5: the sixth.
        let told = |control| Codec { control, ..Codec::default() }.rate();
        assert_eq!(told(5 << 19 | 1 << 18 | 2 << 12), Some(44_100.0));
        assert_eq!((told(6 << 19 | 1 << 12), told(4 << 19 | 1 << 12), told(6 << 19)), (Some(48_000.0), None, None));
    }
}
