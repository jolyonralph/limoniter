//! The orders the window sends the sound thread, and how each is packed into a place in the ring.

use super::instrument::Control;
use super::ring::Words;
use super::song::Tick;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Command {
    Play,
    Stop,
    Seek(Tick),
    /// Round and round from the first tick to the second.
    Loop(Tick, Tick),
    NoLoop,
    /// A live note. `stamp` is when the key was pressed on the speakers' own clock, if its delay is to be measured.
    NoteOn { part: u8, key: u8, velocity: u8, stamp: u64 },
    NoteOff { part: u8, key: u8 },
    Control { part: u8, control: Control },
    Level(u8, f32),
    Pan(u8, f32),
    Mute(u8, bool),
    MasterLevel(f32),
    /// Everything quiet, now.
    Panic,
    /// Counts the beats before playing from where the song is: on this part, with so many beats to a bar, beginning
    /// with this one of them (from 0). The rest is in samples: how long it all is, a beat, and the wait for the first.
    CountIn { part: u8, bar: u8, beat: u8, whole: u64, each: u32, first: u32 },
}

/// The first word: which order, then three small numbers.
fn head(order: u8, a: u8, b: u8, c: u8) -> u64 {
    u64::from(u32::from_le_bytes([order, a, b, c]))
}

impl Command {
    pub fn pack(self) -> Words {
        match self {
            Command::Play => [head(1, 0, 0, 0), 0, 0],
            Command::Stop => [head(2, 0, 0, 0), 0, 0],
            Command::Seek(tick) => [head(3, 0, 0, 0), tick.into(), 0],
            Command::Loop(from, to) => [head(4, 0, 0, 0), from.into(), to.into()],
            Command::NoLoop => [head(5, 0, 0, 0), 0, 0],
            Command::NoteOn { part, key, velocity, stamp } => [head(6, part, key, velocity), stamp, 0],
            Command::NoteOff { part, key } => [head(7, part, key, 0), 0, 0],
            Command::Control { part, control } => {
                let (kind, a, b) = match control {
                    Control::Controller(number, value) => (0, number, value),
                    Control::Bend(by) => {
                        let [low, high] = by.to_le_bytes();
                        (1, low, high)
                    }
                    Control::Pressure(value) => (2, value, 0),
                    Control::KeyPressure(key, value) => (3, key, value),
                    Control::Program(number) => (4, number, 0),
                    Control::Setting(which, value) => {
                        let [low, high] = which.to_le_bytes();
                        return [head(8, part, low, high), 5, value.to_bits().into()];
                    }
                };
                [head(8, part, a, b), kind, 0]
            }
            Command::Level(part, level) => [head(9, part, 0, 0), level.to_bits().into(), 0],
            Command::Pan(part, pan) => [head(10, part, 0, 0), pan.to_bits().into(), 0],
            Command::Mute(part, on) => [head(11, part, on.into(), 0), 0, 0],
            Command::MasterLevel(level) => [head(12, 0, 0, 0), level.to_bits().into(), 0],
            Command::Panic => [head(13, 0, 0, 0), 0, 0],
            Command::CountIn { part, bar, beat, whole, each, first } => [head(14, part, bar, beat), whole, u64::from(each) << 32 | u64::from(first)],
        }
    }

    pub fn unpack([first, second, third]: Words) -> Option<Command> {
        let [order, a, b, c] = (first as u32).to_le_bytes();
        let number = f32::from_bits(second as u32);
        Some(match order {
            1 => Command::Play,
            2 => Command::Stop,
            3 => Command::Seek(second as Tick),
            4 => Command::Loop(second as Tick, third as Tick),
            5 => Command::NoLoop,
            6 => Command::NoteOn { part: a, key: b, velocity: c, stamp: second },
            7 => Command::NoteOff { part: a, key: b },
            8 => {
                let control = match second {
                    0 => Control::Controller(b, c),
                    1 => Control::Bend(i16::from_le_bytes([b, c])),
                    2 => Control::Pressure(b),
                    3 => Control::KeyPressure(b, c),
                    4 => Control::Program(b),
                    5 => Control::Setting(u16::from_le_bytes([b, c]), f32::from_bits(third as u32)),
                    _ => return None,
                };
                Command::Control { part: a, control }
            }
            9 => Command::Level(a, number),
            10 => Command::Pan(a, number),
            11 => Command::Mute(a, b != 0),
            12 => Command::MasterLevel(number),
            13 => Command::Panic,
            14 => Command::CountIn { part: a, bar: b, beat: c, whole: second, each: (third >> 32) as u32, first: third as u32 },
            _ => return None,
        })
    }
}
