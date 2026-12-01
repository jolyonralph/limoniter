//! Enhanced playback: a module as a listener would want it today rather than as the hardware gave it. The mixer
//! reads samples with a smoother curve (see `Player::mix`), and this works on the mixed sound:
//!
//! - **Stereo brought in.** An Amiga module's four channels are panned hard left and right, two each side, which is
//!   tiring on headphones. The sides are moved towards the middle, keeping some width.
//! - **Treble softened** for 8-bit modules, whose samples carry hiss and edge, with a gentle one-pole filter.
//! - **A small room** around it: a quiet reverb, so dry samples don't sit in a vacuum.
//!
//! Nothing here changes the notes, their timing or their levels against each other. Each part can be turned on
//! or off by itself (`Options`); the Audioscape and the module player share one choice (`chosen`).

use super::Format;
use std::sync::atomic::{AtomicU8, Ordering};

/// Which enhancements are on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    /// Samples read with a curve rather than a straight line.
    pub smooth: bool,
    /// Hard left and right brought towards the middle.
    pub narrow: bool,
    /// 8-bit modules' treble softened.
    pub soften: bool,
    /// A small room around the sound.
    pub room: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options::ALL
    }
}

impl Options {
    pub const ALL: Options = Options { smooth: true, narrow: true, soften: true, room: true };
    pub const NONE: Options = Options { smooth: false, narrow: false, soften: false, room: false };

    pub fn any(self) -> bool {
        self != Options::NONE
    }

    fn bits(self) -> u8 {
        u8::from(self.smooth) | u8::from(self.narrow) << 1 | u8::from(self.soften) << 2 | u8::from(self.room) << 3
    }

    fn from_bits(b: u8) -> Options {
        Options { smooth: b & 1 != 0, narrow: b & 2 != 0, soften: b & 4 != 0, room: b & 8 != 0 }
    }

    pub fn to_settings(self) -> String {
        format!("module_smooth={}\nmodule_narrow={}\nmodule_soften={}\nmodule_room={}\n", self.smooth, self.narrow, self.soften, self.room)
    }

    /// Takes in one line of the settings if it's one of these; false if it isn't.
    pub fn read(&mut self, name: &str, value: &str) -> bool {
        let field = match name {
            "module_smooth" => &mut self.smooth,
            "module_narrow" => &mut self.narrow,
            "module_soften" => &mut self.soften,
            "module_room" => &mut self.room,
            _ => return false,
        };
        *field = value.parse().unwrap_or(*field);
        true
    }
}

/// The enhancements chosen in the settings, for the players on the sound threads to read as they mix.
static CHOSEN: AtomicU8 = AtomicU8::new(15);

pub fn chosen() -> Options {
    Options::from_bits(CHOSEN.load(Ordering::Relaxed))
}

pub fn choose(options: Options) {
    CHOSEN.store(options.bits(), Ordering::Relaxed);
}

/// How far apart the sides stay, from 0 (mono) to 1 (as written): for four-channel Amiga modules, and for the rest.
const AMIGA_WIDTH: f32 = 0.4;
const OTHER_WIDTH: f32 = 0.75;
/// Where the softening filter starts to roll off, in Hz.
const SOFTEN_AT: f32 = 11_000.0;
/// How much of the room is heard.
const ROOM_WET: f32 = 0.11;

/// Freeverb's comb and all-pass lengths at 44.1 kHz, and the right side's spread.
const COMBS: [usize; 4] = [1116, 1188, 1277, 1356];
const ALLPASSES: [usize; 2] = [556, 441];
const SPREAD: usize = 23;

struct Comb {
    line: Vec<f32>,
    at: usize,
    store: f32,
}

impl Comb {
    fn new(length: usize) -> Comb {
        Comb { line: vec![0.0; length.max(1)], at: 0, store: 0.0 }
    }

    fn run(&mut self, input: f32, feedback: f32, damp: f32) -> f32 {
        let out = self.line[self.at];
        self.store = out * (1.0 - damp) + self.store * damp;
        self.line[self.at] = input + self.store * feedback;
        self.at = (self.at + 1) % self.line.len();
        out
    }
}

struct AllPass {
    line: Vec<f32>,
    at: usize,
}

impl AllPass {
    fn new(length: usize) -> AllPass {
        AllPass { line: vec![0.0; length.max(1)], at: 0 }
    }

    fn run(&mut self, input: f32) -> f32 {
        let held = self.line[self.at];
        let out = held - input;
        self.line[self.at] = input + held * 0.5;
        self.at = (self.at + 1) % self.line.len();
        out
    }
}

/// One side of the room.
struct Side {
    combs: Vec<Comb>,
    allpasses: Vec<AllPass>,
}

impl Side {
    fn new(rate: f64, spread: usize) -> Side {
        let scale = |n: usize| ((n + spread) as f64 * rate / 44_100.0).round() as usize;
        Side { combs: COMBS.iter().map(|&n| Comb::new(scale(n))).collect(), allpasses: ALLPASSES.iter().map(|&n| AllPass::new(scale(n))).collect() }
    }

    fn run(&mut self, input: f32) -> f32 {
        let mut out = self.combs.iter_mut().map(|c| c.run(input, 0.72, 0.35)).sum::<f32>();
        for a in &mut self.allpasses {
            out = a.run(out);
        }
        out
    }
}

pub struct Enhance {
    pub options: Options,
    width: f32,
    /// The softening filter's share of the new sample, if this song is softened, and each side's last output.
    soften: Option<f32>,
    held: [f32; 2],
    room: [Side; 2],
}

impl Enhance {
    pub fn for_song(format: Format, channels: usize, rate: f64, options: Options) -> Enhance {
        let amiga = format == Format::Mod && channels == 4;
        // A one-pole low-pass: y += a (x - y), with a from the corner frequency.
        let soften = (options.soften && format == Format::Mod).then(|| 1.0 - (-std::f32::consts::TAU * SOFTEN_AT / rate as f32).exp());
        let width = if !options.narrow {
            1.0
        } else if amiga {
            AMIGA_WIDTH
        } else {
            OTHER_WIDTH
        };
        Enhance { options, width, soften, held: [0.0; 2], room: [Side::new(rate, 0), Side::new(rate, SPREAD)] }
    }

    /// Works on mixed sound, left and right one after the other.
    pub fn process(&mut self, out: &mut [f32]) {
        for frame in out.as_chunks_mut::<2>().0 {
            let (mut left, mut right) = (frame[0], frame[1]);
            if let Some(a) = self.soften {
                self.held[0] += a * (left - self.held[0]);
                self.held[1] += a * (right - self.held[1]);
                (left, right) = (self.held[0], self.held[1]);
            }
            let mid = (left + right) * 0.5;
            let side = (left - right) * 0.5 * self.width;
            (left, right) = (mid + side, mid - side);
            if !self.options.room {
                (frame[0], frame[1]) = (left, right);
                continue;
            }
            // The room is fed from the middle, quietly, so it widens the sound without moving it.
            let feed = mid * 0.015;
            let (room_left, room_right) = (self.room[0].run(feed), self.room[1].run(feed));
            frame[0] = left * (1.0 - ROOM_WET * 0.5) + room_left * ROOM_WET * 4.0;
            frame[1] = right * (1.0 - ROOM_WET * 0.5) + room_right * ROOM_WET * 4.0;
        }
    }
}

/// A point between samples, read with a Catmull-Rom curve through the two either side: smoother than a straight
/// line, so high notes from small samples ring less.
pub fn cubic(before: f32, a: f32, b: f32, after: f32, along: f32) -> f32 {
    let t = along;
    let t2 = t * t;
    let t3 = t2 * t;
    0.5 * ((2.0 * a) + (b - before) * t + (2.0 * before - 5.0 * a + 4.0 * b - after) * t2 + (3.0 * a - before - 3.0 * b + after) * t3)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_curve_goes_through_the_samples_and_a_straight_line_stays_straight() {
        assert!((cubic(0.0, 1.0, 2.0, 3.0, 0.0) - 1.0).abs() < 1e-6);
        assert!((cubic(0.0, 1.0, 2.0, 3.0, 1.0) - 2.0).abs() < 1e-6);
        assert!((cubic(0.0, 1.0, 2.0, 3.0, 0.5) - 1.5).abs() < 1e-6);
    }

    #[test]
    fn hard_panned_amiga_channels_are_brought_in_and_the_middle_kept() {
        let mut e = Enhance::for_song(Format::Mod, 4, 44_100.0, Options::ALL);
        e.room = [Side::new(44_100.0, 0), Side::new(44_100.0, SPREAD)];
        // A steady sound hard left, long enough for the softening filter to settle.
        let mut out = vec![0.0f32; 2 * 4000];
        for frame in out.chunks_mut(2) {
            frame[0] = 0.5;
        }
        e.process(&mut out);
        let (left, right) = (out[out.len() - 2], out[out.len() - 1]);
        assert!(right > 0.1, "some of the left channel is heard on the right: {right}");
        assert!(left > right, "but it is still on the left: {left} {right}");
        // Mid stays where it was.
        let mut e = Enhance::for_song(Format::Xm, 8, 44_100.0, Options::ALL);
        let mut out = vec![0.3f32; 2 * 10];
        e.process(&mut out);
        assert!((out[0] - out[1]).abs() < 1e-6, "a sound in the middle stays there");
    }

    #[test]
    fn each_part_can_be_turned_off_and_the_choice_is_kept() {
        // With only the narrowing on, a sound on the left is moved in and nothing else is done to it.
        let only = Options { narrow: true, ..Options::NONE };
        let mut e = Enhance::for_song(Format::Mod, 4, 44_100.0, only);
        let mut out = vec![0.5f32, 0.0];
        e.process(&mut out);
        assert!((out[0] - 0.35).abs() < 1e-6 && (out[1] - 0.15).abs() < 1e-6, "{out:?}");
        // With nothing on, nothing changes.
        let mut e = Enhance::for_song(Format::Mod, 4, 44_100.0, Options::NONE);
        let mut out = vec![0.5f32, -0.25];
        e.process(&mut out);
        assert_eq!(out, [0.5, -0.25]);
        let mut read = Options::ALL;
        let written = Options { smooth: true, narrow: false, soften: true, room: false }.to_settings();
        for line in written.lines() {
            let (name, value) = line.split_once('=').unwrap();
            assert!(read.read(name, value));
        }
        assert_eq!(read, Options { smooth: true, narrow: false, soften: true, room: false });
        assert_eq!(Options::from_bits(read.bits()), read);
    }
}
