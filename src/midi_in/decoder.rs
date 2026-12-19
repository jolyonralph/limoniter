//! MIDI bytes made into messages. A message may come in pieces, leave out its first byte when it's the same as the
//! last one's (running status), have a clock tick in the middle of it, or be rubbish: this takes it all, and never
//! waits, allocates or fails.

use crate::i18n::{tf, tr};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Message {
    NoteOn { channel: u8, key: u8, velocity: u8 },
    NoteOff { channel: u8, key: u8 },
    KeyPressure { channel: u8, key: u8, value: u8 },
    Controller { channel: u8, number: u8, value: u8 },
    Program { channel: u8, number: u8 },
    Pressure { channel: u8, value: u8 },
    /// -8192 to 8191.
    Bend { channel: u8, by: i16 },
    /// A system exclusive message has ended, of this many bytes between its first and last.
    Exclusive { bytes: u32 },
    /// Clock ticks, "I'm still here" and the rest of the one-byte messages that may come at any moment.
    Realtime(u8),
    /// Song position and choice, time code and tuning: their first byte.
    Common(u8),
}

impl Message {
    /// Whether a person did something: a keyboard sends its clock and "I'm still here" all by itself.
    pub fn by_hand(self) -> bool {
        !matches!(self, Message::Realtime(_) | Message::Common(_))
    }

    /// In words, with channels counted from 1 as the keyboards' own books do.
    pub fn words(self) -> String {
        match self {
            Message::NoteOn { channel, key, velocity } => tf!("Key or pad: {} ({}), channel {}, velocity {}", name(key), key, channel + 1, velocity),
            Message::NoteOff { channel, key } => tf!("Let go: {} ({}), channel {}", name(key), key, channel + 1),
            Message::KeyPressure { channel, key, value } => tf!("Pressure on {} ({}): channel {}, value {}", name(key), key, channel + 1, value),
            Message::Controller { channel, number: 64, value } => {
                if value >= 64 {
                    tf!("Pedal down: controller 64, channel {}, value {}", channel + 1, value)
                } else {
                    tf!("Pedal up: controller 64, channel {}, value {}", channel + 1, value)
                }
            }
            Message::Controller { channel, number: 1, value } => tf!("Modulation: controller 1, channel {}, value {}", channel + 1, value),
            Message::Controller { channel, number, value } => tf!("Knob: controller {}, channel {}, value {}", number, channel + 1, value),
            Message::Program { channel, number } => tf!("Sound chosen: program {}, channel {}", u16::from(number) + 1, channel + 1),
            Message::Pressure { channel, value } => tf!("Pressure: channel {}, value {}", channel + 1, value),
            Message::Bend { channel, by } => tf!("Bend: channel {}, value {}", channel + 1, by),
            Message::Exclusive { bytes } => tf!("System exclusive: {} bytes", bytes),
            Message::Realtime(byte) => match byte {
                0xF8 => tr("Clock").to_string(),
                0xFA => tr("Start").to_string(),
                0xFB => tr("Continue").to_string(),
                0xFC => tr("Stop").to_string(),
                _ => tf!("System message {}", byte),
            },
            Message::Common(byte) => tf!("System message {}", byte),
        }
    }

    pub fn pack(self) -> u64 {
        let of = |kind: u8, a: u8, b: u8, c: u8| u64::from(u32::from_le_bytes([kind, a, b, c]));
        match self {
            Message::NoteOn { channel, key, velocity } => of(1, channel, key, velocity),
            Message::NoteOff { channel, key } => of(2, channel, key, 0),
            Message::KeyPressure { channel, key, value } => of(3, channel, key, value),
            Message::Controller { channel, number, value } => of(4, channel, number, value),
            Message::Program { channel, number } => of(5, channel, number, 0),
            Message::Pressure { channel, value } => of(6, channel, value, 0),
            Message::Bend { channel, by } => {
                let [low, high] = by.to_le_bytes();
                of(7, channel, low, high)
            }
            Message::Exclusive { bytes } => of(8, 0, 0, 0) | u64::from(bytes) << 32,
            Message::Realtime(byte) => of(9, byte, 0, 0),
            Message::Common(byte) => of(10, byte, 0, 0),
        }
    }

    pub fn unpack(word: u64) -> Option<Message> {
        let [kind, channel, a, b] = (word as u32).to_le_bytes();
        Some(match kind {
            1 => Message::NoteOn { channel, key: a, velocity: b },
            2 => Message::NoteOff { channel, key: a },
            3 => Message::KeyPressure { channel, key: a, value: b },
            4 => Message::Controller { channel, number: a, value: b },
            5 => Message::Program { channel, number: a },
            6 => Message::Pressure { channel, value: a },
            7 => Message::Bend { channel, by: i16::from_le_bytes([a, b]) },
            8 => Message::Exclusive { bytes: (word >> 32) as u32 },
            9 => Message::Realtime(channel),
            10 => Message::Common(channel),
            _ => return None,
        })
    }
}

fn name(key: u8) -> String {
    crate::sound_pitch::midi_name(key.into())
}

#[derive(Default)]
pub struct Decoder {
    /// The message being read: its first byte, or 0 for none, and what has come of the rest.
    status: u8,
    data: [u8; 2],
    got: usize,
    /// How long a system exclusive message has got to, if one's on its way.
    exclusive: Option<u32>,
}

/// How many bytes follow a message's first.
fn length(status: u8) -> usize {
    match status {
        0xC0..=0xDF | 0xF1 | 0xF3 => 1,
        0x80..=0xEF | 0xF2 => 2,
        _ => 0,
    }
}

impl Decoder {
    /// Reads more bytes, and tells `each` every message they finish.
    pub fn read(&mut self, bytes: &[u8], mut each: impl FnMut(Message)) {
        for &byte in bytes {
            if byte == 0xF6 && self.exclusive.is_none() {
                // The one message of its kind with nothing after it.
                (self.status, self.got) = (0, 0);
                each(Message::Common(byte));
            } else if let Some(message) = self.next(byte) {
                each(message);
            }
        }
    }

    fn next(&mut self, byte: u8) -> Option<Message> {
        match byte {
            // These may come in the middle of anything, and change nothing about it. F9 and FD mean nothing.
            0xF9 | 0xFD => None,
            0xF8..=0xFF => Some(Message::Realtime(byte)),
            0x80..=0xF7 => {
                (self.status, self.got) = (if matches!(byte, 0xF0 | 0xF4..=0xF7) { 0 } else { byte }, 0);
                // Any of these ends a system exclusive message, if not always as it should.
                let ended = self.exclusive.take().map(|bytes| Message::Exclusive { bytes });
                if byte == 0xF0 {
                    self.exclusive = Some(0);
                }
                ended
            }
            _ => {
                if let Some(length) = &mut self.exclusive {
                    *length = length.saturating_add(1);
                    return None;
                }
                // With no first byte there's no telling what it's part of.
                if self.status == 0 {
                    return None;
                }
                self.data[self.got] = byte;
                self.got += 1;
                if self.got < length(self.status) {
                    return None;
                }
                self.got = 0;
                let (status, [a, b]) = (self.status, self.data);
                let channel = status & 0x0F;
                Some(match status >> 4 {
                    0x9 if b > 0 => Message::NoteOn { channel, key: a, velocity: b },
                    // Velocity 0 is how most keyboards say a key's let go.
                    0x8 | 0x9 => Message::NoteOff { channel, key: a },
                    0xA => Message::KeyPressure { channel, key: a, value: b },
                    0xB => Message::Controller { channel, number: a, value: b },
                    0xC => Message::Program { channel, number: a },
                    0xD => Message::Pressure { channel, value: a },
                    0xE => Message::Bend { channel, by: (i16::from(b) << 7 | i16::from(a)) - 8192 },
                    _ => {
                        // Only notes, controllers and their like can be carried on without their first byte.
                        self.status = 0;
                        Message::Common(status)
                    }
                })
            }
        }
    }
}
