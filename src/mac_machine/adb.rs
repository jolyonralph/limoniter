//! The Apple Desktop Bus of the SE and the Classic: the small processor between it and the VIA, and the keyboard and mouse on it. The
//! Mac says with two lines whether it's beginning a command, at an even or an odd byte of it, or idle, and the bytes go
//! through the VIA's shift register at the small processor's own pace. Left idle, that asks the last device asked again by
//! itself, and begins an answer when there's one.
//!
//! The commands and the devices' registers are from Inside Macintosh volume V and the Guide to the Macintosh Family Hardware.

use crate::via6522::Via;
use std::collections::VecDeque;

const HALF_BIT: u64 = super::CLOCK * 50 / 1_000_000;
const PAUSE: u64 = super::CLOCK * 150 / 1_000_000;
/// How often it asks by itself.
const POLL: u64 = super::CLOCK * 11 / 1000;

/// What the two lines say.
const COMMAND: u8 = 0;
const IDLE: u8 = 3;

#[derive(Clone, Copy, PartialEq)]
enum Doing {
    Idle,
    /// Half bits still to come from the Mac, and the byte so far.
    Hearing(u8, u8),
    Speaking(u8, u8),
}

/// What's the same of any device: its address, and which of its ways of working it's in.
struct Device {
    home: u8,
    address: u8,
    handler: u8,
}

impl Device {
    fn new(home: u8) -> Device {
        Device { home, address: home, handler: 1 }
    }

    fn who(&self) -> Vec<u8> {
        vec![0x60 | self.address, self.handler]
    }

    /// Told another address, or another way of working.
    fn told(&mut self, data: &[u8]) {
        let [first, second, ..] = data else { return };
        match second {
            0x00 | 0xFE => self.address = first & 15,
            1 | 2 => self.handler = *second,
            _ => {}
        }
    }
}

pub struct Adb {
    state: u8,
    doing: Doing,
    pub next: Option<u64>,
    /// The line that tells the Mac there's no answer, or no more of it, or that another device wants asking. It's low when it does.
    pub low: bool,
    command: u8,
    /// The last thing asked for, which is asked for again while the Mac's idle.
    asking: u8,
    /// The bytes of the answer, or of what the Mac has sent, and how far through it is.
    bytes: Vec<u8>,
    at: usize,
    /// Another device had something when this one was asked.
    others: bool,
    keyboard: Device,
    mouse: Device,
    changes: VecDeque<u8>,
    pub down: u128,
    /// Steps the mouse has gone that haven't been told, its button, and how it was last told to be.
    pub moved: (i32, i32),
    pub button: bool,
    button_told: bool,
}

impl Default for Adb {
    fn default() -> Adb {
        Adb {
            state: IDLE,
            doing: Doing::Idle,
            next: None,
            low: false,
            command: 0,
            asking: 0x3C,
            bytes: Vec::new(),
            at: 0,
            others: false,
            keyboard: Device::new(2),
            mouse: Device::new(3),
            changes: VecDeque::new(),
            down: 0,
            moved: (0, 0),
            button: false,
            button_told: false,
        }
    }
}

impl Adb {
    /// A key by the code the older keyboards have for it; the arrows have others here.
    pub fn key(&mut self, key: u8, down: bool) {
        let bit = 1u128 << (key & 0x7F);
        if (self.down & bit != 0) == down {
            return;
        }
        self.down ^= bit;
        self.changes.push_back(Adb::code(key) | if down { 0 } else { 0x80 });
    }

    fn code(key: u8) -> u8 {
        match key {
            super::keys::LEFT => 0x3B,
            super::keys::RIGHT => 0x3C,
            super::keys::DOWN => 0x3D,
            super::keys::UP => 0x3E,
            key => key & 0x7F,
        }
    }

    fn mouse_waiting(&self) -> bool {
        self.moved != (0, 0) || self.button != self.button_told
    }

    /// Whether a device other than the one at an address has something to say.
    fn others(&self, address: u8) -> bool {
        (self.keyboard.address != address && !self.changes.is_empty()) || (self.mouse.address != address && self.mouse_waiting())
    }

    fn answer(&mut self, command: u8) -> Vec<u8> {
        let (address, register) = (command >> 4, command & 3);
        if address == self.keyboard.address {
            return match register {
                0 => match self.changes.pop_front() {
                    Some(first) => vec![first, self.changes.pop_front().unwrap_or(0xFF)],
                    None => Vec::new(),
                },
                2 => {
                    let held = [super::keys::COMMAND, super::keys::OPTION, super::keys::SHIFT, 0x36, 0x7F, super::keys::CAPS_LOCK, super::keys::BACKSPACE];
                    let down = held.iter().enumerate().fold(0u8, |bits, (n, key)| bits | u8::from(self.down >> key & 1 != 0) << n);
                    vec![!down, 0xFF]
                }
                3 => self.keyboard.who(),
                _ => Vec::new(),
            };
        }
        if address == self.mouse.address {
            return match register {
                0 if self.mouse_waiting() => {
                    let (right, down) = (self.moved.0.clamp(-63, 63), self.moved.1.clamp(-63, 63));
                    self.moved = (self.moved.0 - right, self.moved.1 - down);
                    self.button_told = self.button;
                    vec![u8::from(!self.button) << 7 | (down as u8 & 0x7F), 0x80 | (right as u8 & 0x7F)]
                }
                3 => self.mouse.who(),
                _ => Vec::new(),
            };
        }
        Vec::new()
    }

    /// The Mac has the two lines at something.
    pub fn lines(&mut self, state: u8, now: u64) {
        if state == self.state {
            return;
        }
        self.state = state;
        self.low = false;
        if state == IDLE {
            if self.command >> 2 & 3 == 2 && self.command & 3 == 3 {
                let address = self.command >> 4;
                for device in [&mut self.keyboard, &mut self.mouse] {
                    if device.address == address {
                        device.told(&self.bytes);
                        break;
                    }
                }
                self.command = 0;
            }
            self.unsaid();
            self.doing = Doing::Idle;
            self.next = Some(now + POLL);
            return;
        }
        if state == COMMAND {
            self.unsaid();
        }
        self.next = Some(now + PAUSE);
        self.doing = if state == COMMAND || self.command >> 2 & 3 == 2 {
            Doing::Hearing(16, 0)
        } else {
            let (at, byte) = (self.at, self.bytes.get(self.at).copied());
            self.at += 1;
            self.low = if at == 1 { self.others } else { byte.is_none() };
            Doing::Speaking(16, byte.unwrap_or(0xFF))
        };
    }

    /// Keys that were to be told, which the Mac has gone on to something else without hearing, are kept for the next time.
    fn unsaid(&mut self) {
        if self.at == 0 && self.command & 0x0F == 0x0C && self.command >> 4 == self.keyboard.address {
            for change in std::mem::take(&mut self.bytes).into_iter().rev().filter(|b| *b != 0xFF) {
                self.changes.push_front(change);
            }
        }
    }

    /// A whole command with its bytes, for the Macs whose small processor takes them so, and what's answered.
    pub fn command(&mut self, command: u8, data: &[u8]) -> Vec<u8> {
        let address = command >> 4;
        match command >> 2 & 3 {
            3 => return self.answer(command),
            2 if command & 3 == 3 => {
                if let Some(device) = [&mut self.keyboard, &mut self.mouse].into_iter().find(|d| d.address == address) {
                    device.told(data);
                }
            }
            0 => self.begin_again(command),
            _ => {}
        }
        Vec::new()
    }

    /// Something a device has to say without having been asked, if it's among the ones to be asked: the command it answers, and
    /// what it says.
    pub fn poll(&mut self, devices: u16) -> Option<(u8, Vec<u8>)> {
        let wanted = |device: &Device| devices >> device.address & 1 != 0;
        let address = if !self.changes.is_empty() && wanted(&self.keyboard) {
            self.keyboard.address
        } else if self.mouse_waiting() && wanted(&self.mouse) {
            self.mouse.address
        } else {
            return None;
        };
        let command = address << 4 | 0x0C;
        Some((command, self.answer(command)))
    }

    /// A reset of the bus, or a device told to forget what it has.
    fn begin_again(&mut self, command: u8) {
        if command & 0x0F == 0 {
            for device in [&mut self.keyboard, &mut self.mouse] {
                *device = Device::new(device.home);
            }
            // It finds the keys that are held afresh.
            self.changes = (0..128).filter(|key| self.down >> key & 1 != 0).map(Adb::code).collect();
        } else if command & 0x0F == 1 && command >> 4 == self.keyboard.address {
            self.changes.clear();
        }
    }

    fn ask(&mut self, command: u8) {
        self.others = self.others(command >> 4);
        self.bytes = self.answer(command);
        self.at = 0;
    }

    fn heard(&mut self, byte: u8) {
        if self.state != COMMAND {
            self.bytes.push(byte);
            return;
        }
        self.command = byte;
        self.bytes.clear();
        self.at = 0;
        self.others = false;
        match byte >> 2 & 3 {
            3 => {
                self.ask(byte);
                self.asking = byte;
            }
            0 => self.begin_again(byte),
            _ => {}
        }
    }

    pub fn act(&mut self, via: &mut Via, now: u64) {
        let mut next = now + HALF_BIT;
        match self.doing {
            Doing::Idle => {
                next = now + POLL;
                let ready = self.others(self.asking >> 4) || if self.asking >> 4 == self.mouse.address { self.mouse_waiting() } else { !self.changes.is_empty() };
                if self.state == IDLE && ready && via.acr >> 2 & 7 == 3 {
                    self.command = self.asking;
                    self.ask(self.asking);
                    self.doing = Doing::Speaking(16, self.asking);
                    next = now + PAUSE;
                }
            }
            Doing::Hearing(left, byte) => {
                via.external_clock(left & 1 != 0, true);
                let byte = if left & 1 != 0 { byte << 1 | u8::from(via.cb2()) } else { byte };
                if left == 1 {
                    // The Mac may be quick to go on to the next thing.
                    self.heard(byte);
                    self.next = None;
                    return;
                }
                self.doing = Doing::Hearing(left - 1, byte);
            }
            Doing::Speaking(0, _) => {
                // While it's idle, it waits for the Mac to ask for what it's begun on.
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
