//! The Amiga's keyboard, which has a processor of its own: it sends each key's code a bit at a time to the first CIA,
//! and waits for the machine to say it has it before the next.

use std::collections::VecDeque;

/// In clocks of the CIAs: 60 microseconds a bit, and 143 milliseconds before a code nobody took is sent again.
const BIT: u32 = 43;
const PATIENCE: u32 = 101_000;
/// The keyboard tests itself for about this long before it speaks.
const WAKING: u32 = 300_000;

#[derive(Clone, Debug)]
#[derive(limoniter_kept::Kept)]
pub struct Keyboard {
    /// Codes to send: bit 7 set for a key let go.
    waiting: VecDeque<u8>,
    /// Bits of the first left to send, or none and the machine's answer looked for.
    bits: u8,
    clocks: u32,
    answering: bool,
}

impl Default for Keyboard {
    fn default() -> Keyboard {
        // It says that the keys held at power on follow, then that there are no more.
        Keyboard { waiting: VecDeque::from([0xFD, 0xFE]), bits: 8, clocks: WAKING, answering: false }
    }
}

impl Keyboard {
    pub fn key(&mut self, code: u8, pressed: bool) {
        // Its own memory has room for ten or so.
        if self.waiting.len() < 12 {
            if self.waiting.is_empty() {
                (self.bits, self.clocks) = (8, BIT);
            }
            self.waiting.push_back(code & 0x7F | u8::from(!pressed) << 7);
        }
    }

    /// A clock, with whether the CIA is pulling the data line, which is how the machine answers. A bit, as the
    /// line's level, as each is clocked over.
    pub fn clock(&mut self, pulled: bool) -> Option<bool> {
        let &code = self.waiting.front()?;
        if self.bits == 0 {
            if pulled {
                self.answering = true;
            } else if self.answering {
                self.answering = false;
                self.waiting.pop_front();
                (self.bits, self.clocks) = (8, BIT);
                return None;
            }
        }
        self.clocks -= 1;
        if self.clocks > 0 {
            return None;
        }
        if self.bits == 0 {
            (self.bits, self.clocks) = (8, BIT);
            return None;
        }
        self.bits -= 1;
        self.clocks = if self.bits == 0 { PATIENCE } else { BIT };
        // The key's own bits go first, then up or down, and a 1 is a low line.
        Some(code.rotate_left(1) >> self.bits & 1 == 0)
    }
}
