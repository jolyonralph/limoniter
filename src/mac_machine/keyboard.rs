//! The keyboard of the Macs before ADB, on its own two wires: it gives the clock, and the Mac asks and it answers a byte at a
//! time through the VIA's shift register. What's asked and answered, and the codes of the M0110A (the Plus's, with the
//! arrows and the number pad), are Inside Macintosh volume III's.
//!
//! Keys go by the Mac's own "virtual" codes, which are the same whichever keyboard it is.

use crate::via6522::Via;
use std::collections::VecDeque;

/// Half of each bit's time, and the pause before the keyboard begins on a byte, in the processor's clocks.
const HALF_BIT: u64 = super::CLOCK * 165 / 1_000_000;
const PAUSE: u64 = super::CLOCK * 300 / 1_000_000;
/// How long it waits for a key before it says there's none.
const PATIENCE: u64 = super::CLOCK / 4;
const NOTHING: u8 = 0x7B;

#[derive(Clone, Copy, PartialEq)]
enum Doing {
    Idle,
    /// Clocking the Mac's byte out of it: half bits still to do, and the byte so far.
    Hearing(u8, u8),
    /// An inquiry, waiting for a key until a time.
    Waiting(u64),
    /// Waiting for the Mac to listen, then clocking an answer into it.
    Answering(u8),
    Speaking(u8, u8),
}

pub struct Keyboard {
    doing: Doing,
    /// The next time it does something; none while it's waiting to be asked.
    pub next: Option<u64>,
    changes: VecDeque<(u8, bool)>,
    pub down: u128,
}

impl Default for Keyboard {
    fn default() -> Keyboard {
        Keyboard { doing: Doing::Idle, next: None, changes: VecDeque::new(), down: 0 }
    }
}

impl Keyboard {
    pub fn key(&mut self, key: u8, down: bool) {
        let bit = 1u128 << (key & 0x7F);
        if (self.down & bit != 0) != down {
            self.down ^= bit;
            self.changes.push_back((key & 0x7F, down));
        }
    }

    /// The Mac has put a byte in its shift register to send.
    pub fn asked(&mut self, now: u64) {
        self.doing = Doing::Hearing(16, 0);
        self.next = Some(now + PAUSE);
    }

    /// The next change as the keyboard says it: for a key of the number pad or an arrow, a first byte saying so.
    fn change(&mut self, rest: bool) -> u8 {
        let Some((key, down)) = self.changes.front().copied() else { return NOTHING };
        if key >= 0x40 && !rest {
            return 0x79;
        }
        self.changes.pop_front();
        (key & 0x3F) << 1 | 1 | if down { 0 } else { 0x80 }
    }

    pub fn act(&mut self, via: &mut Via, now: u64) {
        let mut next = now + HALF_BIT;
        match self.doing {
            Doing::Idle => {
                self.next = None;
                return;
            }
            Doing::Hearing(0, command) => {
                self.doing = match command {
                    0x10 if self.changes.is_empty() => Doing::Waiting(now + PATIENCE),
                    0x10 => Doing::Answering(self.change(false)),
                    0x14 => Doing::Answering(self.change(true)),
                    0x16 => Doing::Answering(0x0B),
                    0x36 => Doing::Answering(0x7D),
                    _ => Doing::Answering(NOTHING),
                };
                next = now + PAUSE;
            }
            Doing::Hearing(left, byte) => {
                via.external_clock(left & 1 != 0, true);
                let byte = if left & 1 != 0 { byte << 1 | u8::from(via.cb2()) } else { byte };
                self.doing = Doing::Hearing(left - 1, byte);
            }
            Doing::Waiting(until) => {
                if now >= until || !self.changes.is_empty() {
                    self.doing = Doing::Answering(self.change(false));
                }
                next = now + super::CLOCK / 1000;
            }
            Doing::Answering(byte) => {
                // Until the Mac has turned its shift register round to listen.
                if via.acr >> 2 & 7 == 3 {
                    self.doing = Doing::Speaking(16, byte);
                }
                next = now + PAUSE;
            }
            Doing::Speaking(0, _) => {
                self.doing = Doing::Idle;
                self.next = None;
                return;
            }
            Doing::Speaking(left, byte) => {
                via.external_clock(left & 1 != 0, byte >> ((left - 1) / 2) & 1 != 0);
                self.doing = Doing::Speaking(left - 1, byte);
            }
        }
        self.next = Some(next);
    }
}
