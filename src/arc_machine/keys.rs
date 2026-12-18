//! The Archimedes' keyboard and mouse: a little computer of their own at the far end of the IOC's serial link,
//! which says each key that goes down or up and each move of the mouse, a pair of bytes at a time, and waits to be
//! told it can go on. The bytes are the A300 series' technical reference manual's.

use std::collections::VecDeque;

const RESET: u8 = 0xFF;
const RESET_SEEN: u8 = 0xFE;
const RESET_DONE: u8 = 0xFD;
/// "Got that one, go on": between the two bytes of a pair.
const GO_ON: u8 = 0x3F;

/// The keys by their row and column in the keyboard's matrix, as `row * 16 + column`: RISC OS's own key numbers.
pub mod matrix {
    pub const ESCAPE: u8 = 0x00;
    pub const PRINT: u8 = 0x0D;
    pub const SCROLL_LOCK: u8 = 0x0E;
    pub const BREAK: u8 = 0x0F;
    pub const BACKSPACE: u8 = 0x1E;
    pub const INSERT: u8 = 0x1F;
    pub const HOME: u8 = 0x20;
    pub const PAGE_UP: u8 = 0x21;
    pub const TAB: u8 = 0x26;
    pub const DELETE: u8 = 0x34;
    pub const COPY: u8 = 0x35;
    pub const PAGE_DOWN: u8 = 0x36;
    pub const CTRL: u8 = 0x3B;
    pub const RETURN: u8 = 0x47;
    pub const SHIFT: u8 = 0x4C;
    pub const UP: u8 = 0x59;
    pub const CAPS: u8 = 0x5D;
    pub const ALT: u8 = 0x5E;
    pub const SPACE: u8 = 0x5F;
    pub const LEFT: u8 = 0x62;
    pub const DOWN: u8 = 0x63;
    pub const RIGHT: u8 = 0x64;
    /// The mouse's buttons are keys too.
    pub const SELECT: u8 = 0x70;
    pub const MENU: u8 = 0x71;
    pub const ADJUST: u8 = 0x72;
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    /// Nothing has answered its reset yet.
    Resetting,
    /// It can send the next pair, if it's been let.
    Ready,
    /// The first of a pair has gone; this is the other.
    Half(u8),
    /// The whole pair has gone, and it waits to be let send more.
    Waiting,
}

pub struct Keyboard {
    state: State,
    /// What it has been let send.
    keys_on: bool,
    mouse_on: bool,
    /// The keys held, by their numbers, and the changes not sent yet.
    held: [bool; 128],
    changes: VecDeque<(u8, bool)>,
    /// How far the mouse has moved and not said: right and up are more.
    moved: (i32, i32),
    /// Caps Lock's light, Num Lock's and Scroll Lock's.
    pub lights: u8,
}

impl Default for Keyboard {
    fn default() -> Keyboard {
        Keyboard { state: State::Resetting, keys_on: false, mouse_on: false, held: [false; 128], changes: VecDeque::new(), moved: (0, 0), lights: 0 }
    }
}

impl Keyboard {
    /// A key or a mouse button goes down or up.
    pub fn key(&mut self, key: u8, down: bool) {
        let key = usize::from(key & 0x7F);
        if self.held[key] != down {
            self.held[key] = down;
            if self.state != State::Resetting {
                self.changes.push_back((key as u8, down));
            }
        }
    }

    #[cfg(test)]
    pub fn held(&self, key: u8) -> bool {
        self.held[usize::from(key & 0x7F)]
    }

    pub fn move_mouse(&mut self, right: i32, up: i32) {
        self.moved = ((self.moved.0 + right).clamp(-4000, 4000), (self.moved.1 + up).clamp(-4000, 4000));
    }

    /// Whether the last move has all been sent.
    pub fn mouse_still(&self) -> bool {
        self.moved == (0, 0)
    }

    /// Whether a key's change is still to be sent, or the machine hasn't taken the last.
    pub fn busy(&self) -> bool {
        !self.changes.is_empty() || matches!(self.state, State::Half(_))
    }

    /// The byte it starts with when the power comes on.
    pub fn power_on() -> u8 {
        RESET
    }

    /// The next byte it has to say of its own accord, if it may.
    pub fn speak(&mut self) -> Option<u8> {
        if self.state != State::Ready {
            return None;
        }
        if self.keys_on
            && let Some((key, down)) = self.changes.pop_front()
        {
            let which = if down { 0xC0 } else { 0xD0 };
            self.state = State::Half(which | (key & 15));
            return Some(which | (key >> 4));
        }
        if self.mouse_on && self.moved != (0, 0) {
            return Some(self.mouse());
        }
        None
    }

    /// The first byte of the mouse's move, seven bits of each way at most.
    fn mouse(&mut self) -> u8 {
        let (x, y) = (self.moved.0.clamp(-64, 63), self.moved.1.clamp(-64, 63));
        self.moved = (self.moved.0 - x, self.moved.1 - y);
        self.state = State::Half((y & 0x7F) as u8);
        (x & 0x7F) as u8
    }

    /// A byte from the machine; the answer, if it needs one.
    pub fn hear(&mut self, byte: u8) -> Option<u8> {
        match byte {
            RESET => {
                *self = Keyboard { held: self.held, lights: self.lights, ..Keyboard::default() };
                Some(RESET)
            }
            RESET_SEEN => Some(RESET_SEEN),
            RESET_DONE => {
                // Anything already held is said as soon as it's let, which is how RISC OS sees a key held at
                // power-on.
                self.state = State::Waiting;
                self.changes = (0..128).filter(|k| self.held[usize::from(*k)]).map(|k| (k, true)).collect();
                Some(RESET_DONE)
            }
            GO_ON => {
                let State::Half(second) = self.state else { return None };
                self.state = State::Waiting;
                Some(second)
            }
            // The four acknowledgements, which say what may be sent next.
            0x30..=0x33 => {
                (self.keys_on, self.mouse_on) = (byte & 1 != 0, byte & 2 != 0);
                if self.state != State::Resetting {
                    self.state = State::Ready;
                }
                None
            }
            // Which keyboard it is: a British one with a mouse.
            0x20 => Some(0x81),
            0x22 => Some(self.mouse()),
            0x00..=0x07 => {
                self.lights = byte;
                None
            }
            // Four bits asked for back.
            0x40..=0x4F => Some(0xE0 | (byte & 15)),
            _ => None,
        }
    }
}

/// The matrix key a character is typed with, on the British keyboard, and whether Shift is held for it.
pub fn key_for(c: char) -> Option<(u8, bool)> {
    const ROWS: [(u8, &str, &str); 8] = [
        (0x10, "`1234567890-=", "~!@#$%^&*()_+"),
        (0x27, "qwertyuiop[]\\", "QWERTYUIOP{}|"),
        (0x3C, "asdfghjkl;'", "ASDFGHJKL:\""),
        (0x4E, "zxcvbnm,./", "ZXCVBNM<>?"),
        (0x1D, "\u{A3}", "\u{A4}"),
        (0x47, "\n", ""),
        (0x5F, " ", ""),
        (0x26, "\t", ""),
    ];
    let c = if c == '\r' { '\n' } else { c };
    for (first, plain, shifted) in ROWS {
        if let Some(at) = plain.chars().position(|p| p == c) {
            return Some((first + at as u8, false));
        }
        if let Some(at) = shifted.chars().position(|p| p == c) {
            return Some((first + at as u8, true));
        }
    }
    None
}
