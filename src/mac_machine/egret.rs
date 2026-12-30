//! The small processor of the Macs from the LC on, which Apple called Egret: it has the Apple Desktop Bus, the clock and the
//! parameter RAM, and talks to the Mac through the VIA's shift register, a packet at a time. Three of the VIA's lines say how
//! far a packet has got: the Mac's that it's in the middle of one, the Mac's that it has given or taken a byte, and Egret's
//! that it has something to say, which is low while it does.
//!
//! Cuda, which has Egret's place from 1993, has the same packets, and the lines the other way up. The Mac's line for a byte
//! changes with each, either way; there's one more byte as the Mac ends a packet it was
//! given; and Cuda's line goes low as the byte that says nothing ends.
//!
//! What's known of it is from NetBSD's driver for the Macintosh IIsi, whose Egret is the same (`adb_direct.c`, by John P.
//! Wittkoski), and from what the LC's ROM asks for.

use super::adb::Adb;
use super::clock::Clock;
use crate::via6522::Via;
use std::collections::VecDeque;

const HALF_BIT: u64 = super::CLOCK * 25 / 1_000_000;
const PAUSE: u64 = super::CLOCK * 150 / 1_000_000;
/// After a command, before its answer.
const THINKING: u64 = super::CLOCK / 1000;
/// How often it asks the keyboard and mouse.
const POLL: u64 = super::CLOCK * 11 / 1000;

/// What a packet's about: its first byte.
const FOR_ADB: u8 = 0;
const FOR_ITSELF: u8 = 1;
const TICK: u8 = 3;
/// In a packet's second byte: that the Mac didn't ask for it, and that no device answered.
const UNASKED: u8 = 0x40;
const NOBODY: u8 = 0x02;

/// Where the parameter RAM is in the small processor's own memory.
const KEPT_AT: u16 = 0x100;

#[derive(Clone, Copy, PartialEq)]
enum Doing {
    Idle,
    /// Half bits still to come from the Mac, and the byte so far.
    Hearing(u8, u8),
    Speaking(u8, u8),
    /// Waiting for the Mac to take the last byte it was given, or to give the next.
    Waiting,
    /// It's said all it had to, and waits for the Mac to let go.
    Said,
    /// Cuda's extra byte, and whether it's the end of a packet and not the Mac finding out whether Cuda's there.
    Extra(u8, bool),
}

pub struct Egret {
    /// It's the later one, Cuda.
    cuda: bool,
    doing: Doing,
    pub next: Option<u64>,
    /// Its line, which is low from when it begins to say something until its last byte.
    pub low: bool,
    /// The Mac's two lines.
    session: bool,
    taken: bool,
    heard: Vec<u8>,
    saying: VecDeque<u8>,
    /// Where in the parameter RAM the bytes that go on being given come from, for as long as the Mac takes them.
    streaming: Option<u16>,
    /// Packets waiting to be begun on.
    queue: VecDeque<(Vec<u8>, Option<u16>)>,
    asking: bool,
    /// Which devices are asked by themselves, a bit each, and the one to begin with next.
    devices: u16,
    ticks: bool,
    seconds: u32,
    /// It's been told to switch the Mac off, or to start it again.
    pub off: bool,
    pub restart: bool,
}

impl Default for Egret {
    fn default() -> Egret {
        Egret {
            cuda: false,
            doing: Doing::Idle,
            next: Some(POLL),
            low: false,
            session: false,
            taken: false,
            heard: Vec::new(),
            saying: VecDeque::new(),
            streaming: None,
            queue: VecDeque::new(),
            asking: false,
            devices: 0xFFFF,
            ticks: false,
            seconds: 0,
            off: false,
            restart: false,
        }
    }
}

impl Egret {
    pub fn cuda() -> Egret {
        Egret { cuda: true, ..Egret::default() }
    }

    /// Cuda's side of the lines. `listening` is the VIA's shift register taking bytes in, which it does unless the Mac's sending.
    fn cuda_lines(&mut self, before: bool, taken_before: bool, listening: bool, now: u64) {
        let (session, taken) = (self.session, self.taken);
        match (before, session) {
            (true, false) => {
                self.low = false;
                self.saying.clear();
                self.streaming = None;
                // After the Mac's own packet, the byte that begins the answer is the one that ends it.
                self.doing = if self.heard.is_empty() { Doing::Extra(16, true) } else { Doing::Idle };
                self.next = Some(now + if self.heard.is_empty() { PAUSE } else { THINKING });
                return;
            }
            (false, true) if listening && self.low => return self.say_next(now),
            (false, true) => {
                // The Mac's got in first, and what was about to be said waits.
                if !self.saying.is_empty() || self.streaming.is_some() {
                    self.queue.push_front((std::mem::take(&mut self.saying).into(), self.streaming.take()));
                }
                (self.low, self.doing) = (false, Doing::Hearing(16, 0));
                self.heard.clear();
            }
            (true, true) if taken != taken_before && self.doing == Doing::Waiting => {
                if self.low {
                    return self.say_next(now);
                }
                self.doing = Doing::Hearing(16, 0);
            }
            (false, false) if taken != taken_before => {
                self.low = taken;
                self.doing = Doing::Extra(16, false);
            }
            _ => return,
        }
        self.next = Some(now + PAUSE);
    }

    /// The Mac's two lines, as the VIA has them.
    pub fn lines(&mut self, b: u8, listening: bool, now: u64) {
        let b = if self.cuda { !b } else { b };
        let (session, taken) = (b & 0x20 != 0, b & 0x10 != 0);
        let (before, taken_before) = (self.session, self.taken);
        if self.cuda {
            (self.session, self.taken) = (session, taken);
            return self.cuda_lines(before, taken_before, listening, now);
        }
        (self.session, self.taken) = (session, taken);
        if self.low || !self.saying.is_empty() || self.streaming.is_some() {
            if before && !session {
                // The Mac has had all it wants.
                self.finish(now);
            } else if session && self.doing == Doing::Waiting && !taken && (taken_before || !before) {
                self.say_next(now);
            }
            return;
        }
        if session && taken && !taken_before && matches!(self.doing, Doing::Idle | Doing::Waiting) {
            self.doing = Doing::Hearing(16, 0);
            self.next = Some(now + PAUSE);
        } else if before && !session {
            // Whatever was half heard when the Mac let go is dropped.
            self.doing = Doing::Idle;
            self.next = Some(now + THINKING);
        } else if session && !before {
            self.heard.clear();
        }
    }

    fn finish(&mut self, now: u64) {
        self.low = false;
        self.saying.clear();
        self.streaming = None;
        self.doing = Doing::Idle;
        self.next = Some(now + PAUSE * 2);
    }

    /// The next byte of what it's saying, its line going up with the last.
    fn say_next(&mut self, now: u64) {
        let Some(byte) = self.saying.pop_front() else { return };
        self.doing = Doing::Speaking(16, byte);
        self.next = Some(now + PAUSE);
    }

    fn answer(&mut self, about: u8, flags: u8, command: u8, data: &[u8]) {
        let mut packet = vec![about, flags, command];
        packet.extend(data);
        self.queue.push_back((packet, None));
    }

    /// A whole packet has come from the Mac.
    fn run(&mut self, adb: &mut Adb, clock: &mut Clock) {
        let packet = std::mem::take(&mut self.heard);
        let [about, command, data @ ..] = packet.as_slice() else { return };
        let command = *command;
        let word = |data: &[u8]| u16::from(data.first().copied().unwrap_or(0)) << 8 | u16::from(data.get(1).copied().unwrap_or(0));
        match *about {
            FOR_ADB => {
                let out = adb.command(command, data);
                let silent = command >> 2 & 3 == 3 && out.is_empty();
                self.answer(FOR_ADB, if silent { NOBODY } else { 0 }, command, &out);
            }
            FOR_ITSELF => match command {
                0x01 => {
                    self.asking = data.first().is_some_and(|on| *on != 0);
                    self.answer(FOR_ITSELF, 0, command, &[]);
                }
                // Its own memory, and the parameter RAM by itself.
                0x02 => self.queue.push_back((vec![FOR_ITSELF, 0, command], Some(word(data)))),
                0x07 => self.queue.push_back((vec![FOR_ITSELF, 0, command], Some(KEPT_AT + (word(data) & 0xFF)))),
                0x08 | 0x0C if data.len() >= 2 => {
                    let at = if command == 0x08 { word(data) } else { KEPT_AT + (word(data) & 0xFF) };
                    for (n, byte) in data[2..].iter().enumerate() {
                        let at = at.wrapping_add(n as u16);
                        if at >> 8 == 1 {
                            clock.keep((at & 0xFF) as u8, *byte);
                        }
                    }
                    self.answer(FOR_ITSELF, 0, command, &[]);
                }
                0x03 => {
                    let seconds = clock.seconds.to_be_bytes();
                    self.answer(FOR_ITSELF, 0, command, &seconds);
                }
                0x09 => {
                    if let Some(four) = data.first_chunk::<4>() {
                        clock.seconds = u32::from_be_bytes(*four);
                    }
                    self.answer(FOR_ITSELF, 0, command, &[]);
                }
                0x0A => self.off = true,
                0x11 => self.restart = true,
                0x0F => self.answer(FOR_ITSELF, 0, command, &[0, 0]),
                0x19 => {
                    self.devices = word(data);
                    self.answer(FOR_ITSELF, 0, command, &[]);
                }
                0x1A => {
                    let devices = self.devices.to_be_bytes();
                    self.answer(FOR_ITSELF, 0, command, &devices);
                }
                0x1B => {
                    self.ticks = data.first().is_some_and(|on| *on != 0);
                    self.answer(FOR_ITSELF, 0, command, &[]);
                }
                _ => self.answer(FOR_ITSELF, 0, command, &[]),
            },
            _ => self.answer(2, 1, *about, &[command]),
        }
    }

    pub fn act(&mut self, via: &mut Via, adb: &mut Adb, clock: &mut Clock, now: u64) {
        let mut next = now + HALF_BIT;
        match self.doing {
            Doing::Idle => {
                next = now + POLL;
                if self.session {
                    self.next = Some(next);
                    return;
                }
                if !self.heard.is_empty() {
                    self.run(adb, clock);
                }
                if self.queue.is_empty() && self.ticks && self.seconds != clock.seconds {
                    self.seconds = clock.seconds;
                    self.queue.push_back((vec![TICK, 0, 0], None));
                }
                if self.queue.is_empty()
                    && self.asking
                    && let Some((command, data)) = adb.poll(self.devices)
                {
                    self.answer(FOR_ADB, UNASKED, command, &data);
                }
                // It can only begin while the Mac has the shift register listening.
                if via.acr >> 2 & 7 == 3
                    && let Some((packet, streaming)) = self.queue.pop_front()
                {
                    // A byte that says nothing goes first, for the Mac to notice.
                    self.saying = std::iter::once(0xAA).chain(packet).collect();
                    self.streaming = streaming;
                    self.low = !self.cuda;
                    self.say_next(now);
                    return;
                }
            }
            Doing::Extra(left, end) => {
                via.external_clock(left & 1 != 0, true);
                if left == 1 {
                    self.doing = if end || !self.taken { Doing::Idle } else { Doing::Waiting };
                    self.next = Some(now + THINKING);
                    return;
                }
                self.doing = Doing::Extra(left - 1, end);
            }
            Doing::Said => {
                self.doing = Doing::Idle;
                next = now + PAUSE;
            }
            Doing::Waiting => {
                self.next = None;
                return;
            }
            Doing::Hearing(left, byte) => {
                via.external_clock(left & 1 != 0, true);
                let byte = if left & 1 != 0 { byte << 1 | u8::from(via.cb2()) } else { byte };
                if left == 1 {
                    self.heard.push(byte);
                    self.doing = Doing::Waiting;
                    self.next = None;
                    return;
                }
                self.doing = Doing::Hearing(left - 1, byte);
            }
            Doing::Speaking(left, byte) => {
                if left == 1 {
                    if self.saying.is_empty() {
                        match &mut self.streaming {
                            Some(at) => {
                                let kept = if *at >> 8 == 1 { clock.kept[usize::from(*at & 0xFF)] } else { 0 };
                                self.saying.push_back(kept);
                                *at = at.wrapping_add(1);
                            }
                            None => self.low = false,
                        }
                    }
                    self.doing = Doing::Waiting;
                    self.next = None;
                    if self.cuda && !self.session {
                        self.low = true;
                    }
                    via.external_clock(true, byte & 1 != 0);
                    if !self.low && !self.cuda {
                        self.doing = Doing::Said;
                        self.next = (!self.session).then_some(now + PAUSE);
                    }
                    return;
                }
                via.external_clock(left & 1 != 0, byte >> ((left - 1) / 2) & 1 != 0);
                self.doing = Doing::Speaking(left - 1, byte);
            }
        }
        self.next = Some(next);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Mac's side of Cuda's lines, as the Color Classic's ROM has it.
    struct Side {
        cuda: Egret,
        via: Via,
        adb: Adb,
        clock: Clock,
        b: u8,
        now: u64,
    }

    impl Side {
        fn set(&mut self, b: u8) {
            self.b = b;
            self.cuda.lines(b, self.via.acr >> 2 & 7 == 3, self.now);
        }

        /// Waits for the shift register's interrupt and reads it.
        fn byte(&mut self) -> u8 {
            for _ in 0..1000 {
                if self.via.ifr & 4 != 0 {
                    return self.via.read(10);
                }
                self.now = self.cuda.next.expect("it's doing something").max(self.now);
                self.cuda.act(&mut self.via, &mut self.adb, &mut self.clock, self.now);
            }
            panic!("no byte came");
        }

        fn ask(&mut self, packet: &[u8]) -> Vec<u8> {
            self.via.write(11, 0x1C);
            self.via.write(10, packet[0]);
            self.set(0x10);
            for byte in &packet[1..] {
                self.byte();
                self.via.write(10, *byte);
                self.set(self.b ^ 0x10);
            }
            self.byte();
            self.via.write(11, 0x0C);
            self.set(0x30);
            self.byte();
            assert!(self.cuda.low, "the byte that says nothing comes with the line low");
            let mut answer = Vec::new();
            self.set(0x10);
            loop {
                answer.push(self.byte());
                if !self.cuda.low {
                    break;
                }
                self.set(self.b ^ 0x10);
            }
            self.set(0x30);
            self.byte();
            answer
        }
    }

    #[test]
    fn cuda_answers_a_packet_at_a_time() {
        let mut mac = Side { cuda: Egret::cuda(), via: Via::default(), adb: Adb::default(), clock: Clock::new([0; 256], 0x1234_5678, true), b: 0x30, now: 0 };
        // Its clock line rests high.
        mac.via.external_clock(true, true);
        mac.via.write(11, 0x0C);
        assert_eq!(mac.ask(&[1, 3]), [1, 0, 3, 0x12, 0x34, 0x56, 0x78]);
        // Parameter RAM is kept and read back; and a talk to the mouse, asking who it is.
        assert_eq!(mac.ask(&[1, 0x0C, 0, 0x8A, 0x05]), [1, 0, 0x0C]);
        assert_eq!(mac.clock.kept[0x8A], 5);
        assert_eq!(mac.ask(&[0, 0x3F]), [0, 0, 0x3F, 0x63, 1]);
        assert_eq!(mac.ask(&[0, 0x5F]), [0, 2, 0x5F]);
    }
}
