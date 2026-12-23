//! Roland's MPU-401 MIDI interface (and the many cards that copied it) in UART mode, at 330h (data) and 331h (status
//! and commands): what games send to a General MIDI synth. Here the synth is Limoniter's own sound engine, playing the
//! SoundFont chosen for MIDI files, or Limoniter's own instruments when there's none, as the piano roll does.
//! Written for Limoniter from Roland's MPU-401 technical reference (the status bits, the reset and UART commands and
//! their acknowledge) and the MIDI 1.0 specification (running status, system messages); no emulator's code.
//!
//! Only UART mode is played: the "intelligent" mode's commands are acknowledged and otherwise ignored, so a program
//! that only resets the card and switches to UART mode works, and one that needs the MPU's own sequencer doesn't.
//! As on the real card, the reset command leaves UART mode without an acknowledge.

use super::card::{Card, Slot};
use crate::engine::instrument::Control;
use crate::engine::player::Engine;
use crate::engine::remote::{self, Remote};
use std::any::Any;
use std::collections::VecDeque;
use std::ops::RangeInclusive;

/// The acknowledge byte.
const ACK: u8 = 0xFE;

/// A MIDI message, as the parser makes them from the bytes.
#[derive(Clone, Debug, PartialEq)]
pub enum Message {
    NoteOn { channel: u8, key: u8, velocity: u8 },
    NoteOff { channel: u8, key: u8 },
    Control { channel: u8, control: Control },
    /// A whole system-exclusive message, F0 to F7.
    SysEx(Vec<u8>),
}

/// Turns MIDI bytes into messages: running status, real-time bytes anywhere, system-exclusive collected.
#[derive(Clone, Debug, Default)]
pub struct Parser {
    status: Option<u8>,
    data: Vec<u8>,
    sysex: Option<Vec<u8>>,
}

/// Data bytes after a status byte.
fn data_length(status: u8) -> usize {
    match status & 0xF0 {
        0xC0 | 0xD0 => 1,
        0x80 | 0x90 | 0xA0 | 0xB0 | 0xE0 => 2,
        _ => match status {
            0xF1 | 0xF3 => 1,
            0xF2 => 2,
            _ => 0,
        },
    }
}

impl Parser {
    /// One byte in; a message out when it completes one.
    pub fn byte(&mut self, byte: u8) -> Option<Message> {
        if byte >= 0xF8 {
            // Real-time: clock, start, stop, active sensing, reset. Nothing to play.
            return None;
        }
        if let Some(sysex) = &mut self.sysex {
            if byte == 0xF7 {
                sysex.push(byte);
                return self.sysex.take().map(Message::SysEx);
            }
            if byte < 0x80 {
                sysex.push(byte);
                return None;
            }
            // Any other status ends it unfinished.
            self.sysex = None;
        }
        if byte >= 0x80 {
            self.data.clear();
            if byte == 0xF0 {
                self.sysex = Some(vec![byte]);
                self.status = None;
            } else if byte >= 0xF0 {
                // System common messages cancel running status; their data is skipped.
                self.status = (data_length(byte) > 0).then_some(byte);
            } else {
                self.status = Some(byte);
            }
            return None;
        }
        let status = self.status?;
        self.data.push(byte);
        if self.data.len() < data_length(status) {
            return None;
        }
        let data = std::mem::take(&mut self.data);
        if status >= 0xF0 {
            self.status = None;
            return None;
        }
        let channel = status & 0x0F;
        let control = |control| Some(Message::Control { channel, control });
        match status & 0xF0 {
            0x80 => Some(Message::NoteOff { channel, key: data[0] }),
            0x90 if data[1] == 0 => Some(Message::NoteOff { channel, key: data[0] }),
            0x90 => Some(Message::NoteOn { channel, key: data[0], velocity: data[1] }),
            0xA0 => control(Control::KeyPressure(data[0], data[1])),
            0xB0 => control(Control::Controller(data[0], data[1])),
            0xC0 => control(Control::Program(data[0])),
            0xD0 => control(Control::Pressure(data[0])),
            _ => control(Control::Bend(((i16::from(data[1]) << 7) | i16::from(data[0])) - 8192)),
        }
    }
}

/// Limoniter's sound engine as a General MIDI synth: a part for each of the sixteen channels, channel 10 the drums.
pub struct Synth {
    engine: Engine,
    remote: Remote,
    rate: u32,
    /// The SoundFont being read, to be swapped in when it's ready.
    reading: Option<crate::midi_song::Reading>,
    left: Vec<f32>,
    right: Vec<f32>,
}

impl Synth {
    /// With the SoundFont chosen for MIDI files if there is one (read on a thread of its own; Limoniter's own
    /// instruments play until it's ready), or Limoniter's own.
    pub fn new(rate: u32, font: Option<&std::path::Path>) -> Synth {
        let (engine, remote) = remote::engine(Synth::parts(None), rate);
        let reading = font.map(crate::midi_song::load_apart);
        Synth { engine, remote, rate, reading, left: Vec::new(), right: Vec::new() }
    }

    /// The SoundFont chosen in Settings for MIDI files, if any (never in tests, which leave the person's settings
    /// alone).
    pub fn chosen_font() -> Option<std::path::PathBuf> {
        if cfg!(test) { None } else { crate::midi_song::chosen().soundfont }
    }

    fn parts(font: Option<&std::sync::Arc<crate::soundfont::player::Bank>>) -> Vec<crate::engine::instrument::Part> {
        (0..16).map(|channel| crate::midi_play::sounds::as_asked(font, channel == 9)).collect()
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// Plays a message from now.
    pub fn play(&mut self, message: &Message) {
        match *message {
            Message::NoteOn { channel, key, velocity } => _ = self.remote.note_on(channel, key, velocity),
            Message::NoteOff { channel, key } => _ = self.remote.note_off(channel, key),
            Message::Control { channel, control } => _ = self.remote.control(channel, control),
            Message::SysEx(ref bytes) => {
                // General MIDI on, GS reset and XG reset all mean: back to the start.
                let gm_on = bytes.as_slice() == [0xF0, 0x7E, 0x7F, 0x09, 0x01, 0xF7];
                let gs_reset = bytes.len() >= 9 && bytes[1] == 0x41 && bytes[5..8] == [0x40, 0x00, 0x7F];
                let xg_reset = bytes.len() >= 8 && bytes[1] == 0x43 && bytes[4..7] == [0x00, 0x00, 0x7E];
                if gm_on || gs_reset || xg_reset {
                    self.all_off();
                }
            }
        }
    }

    /// Every note off and every controller back as it was.
    pub fn all_off(&mut self) {
        for channel in 0..16 {
            _ = self.remote.control(channel, Control::Controller(123, 0));
            _ = self.remote.control(channel, Control::Controller(121, 0));
        }
        _ = self.remote.panic();
    }

    /// Makes the next frames.
    pub fn render(&mut self, frames: usize, into: &mut Vec<[f32; 2]>) {
        if let Some(reading) = &self.reading
            && let Some(read) = reading.get()
        {
            if let Ok(bank) = read {
                self.remote.set_parts(Synth::parts(Some(bank)));
            }
            self.reading = None;
        }
        if frames == 0 {
            return;
        }
        self.left.clear();
        self.left.resize(frames, 0.0);
        self.right.clear();
        self.right.resize(frames, 0.0);
        self.engine.render(&mut self.left, &mut self.right);
        into.extend(self.left.iter().zip(&self.right).map(|(l, r)| [*l, *r]));
        self.remote.tidy();
    }
}

pub struct Mpu401 {
    /// The data port; the status and command port is the next.
    pub base: u16,
    /// The IRQ it raises when it has a byte for the program (2 on most cards).
    pub irq_line: u8,
    uart: bool,
    to_read: VecDeque<u8>,
    last_read: u8,
    parser: Parser,
    synth: Option<Synth>,
    /// Messages played, kept when `record` is set (for tests and the debugger).
    pub record: bool,
    pub played: Vec<Message>,
    // Time: crystal ticks, and the host's frames made so far.
    now: u64,
    per_frame: f64,
    phase: f64,
    frames: Vec<[f32; 2]>,
    rate: u32,
    slot: Slot,
}

impl Mpu401 {
    /// A card with no synth behind it (messages are only parsed), at 330h.
    pub fn new(rate: u32) -> Mpu401 {
        Mpu401 {
            base: 0x330,
            irq_line: 2,
            uart: false,
            to_read: VecDeque::new(),
            last_read: 0xFF,
            parser: Parser::default(),
            synth: None,
            record: false,
            played: Vec::new(),
            now: 0,
            per_frame: super::opl::OSC_HZ / f64::from(rate.max(1)),
            phase: 0.0,
            frames: Vec::new(),
            rate: rate.max(1),
            slot: Slot::default(),
        }
    }

    /// The same, playing through a synth.
    pub fn with_synth(synth: Synth) -> Mpu401 {
        let mut card = Mpu401::new(synth.rate());
        card.synth = Some(synth);
        card
    }

    pub fn port_range(&self) -> RangeInclusive<u16> {
        self.base..=self.base + 1
    }

    pub fn uart(&self) -> bool {
        self.uart
    }

    /// The IRQ is up while there's a byte for the program to read.
    pub fn irq_up(&self) -> bool {
        !self.to_read.is_empty()
    }

    /// Brings the synth's sound up to a crystal tick.
    pub fn run_to_tick(&mut self, at: u64) {
        if at <= self.now {
            return;
        }
        self.phase += (at - self.now) as f64;
        self.now = at;
        let n = (self.phase / self.per_frame) as usize;
        self.phase -= n as f64 * self.per_frame;
        match &mut self.synth {
            Some(synth) => synth.render(n, &mut self.frames),
            None => self.frames.resize(self.frames.len() + n, [0.0; 2]),
        }
    }

    pub fn take(&mut self) -> Vec<[f32; 2]> {
        std::mem::take(&mut self.frames)
    }

    pub fn read(&mut self, port: u16, at: u64) -> u8 {
        self.run_to_tick(at);
        if port == self.base {
            if let Some(byte) = self.to_read.pop_front() {
                self.last_read = byte;
            }
            self.last_read
        } else {
            // Bit 6 low: ready for a byte. Bit 7 low: a byte to read.
            0x3F | if self.to_read.is_empty() { 0x80 } else { 0 }
        }
    }

    pub fn write(&mut self, port: u16, value: u8, at: u64) {
        self.run_to_tick(at);
        if port == self.base {
            if self.uart {
                self.midi_byte(value);
            }
            return;
        }
        match value {
            0xFF => {
                if self.uart {
                    self.uart = false;
                } else {
                    self.to_read.clear();
                    self.to_read.push_back(ACK);
                }
                self.parser = Parser::default();
                if let Some(synth) = &mut self.synth {
                    synth.all_off();
                }
            }
            0x3F if !self.uart => {
                self.uart = true;
                self.to_read.push_back(ACK);
            }
            // The intelligent mode's version and revision requests answer as a 1.5 card would.
            0xAC if !self.uart => self.to_read.extend([ACK, 0x15]),
            0xAD if !self.uart => self.to_read.extend([ACK, 0x01]),
            _ if !self.uart => self.to_read.push_back(ACK),
            _ => {}
        }
    }

    /// A byte sent to MIDI out (also what the Sound Blaster's own MIDI port is given).
    pub fn midi_byte(&mut self, byte: u8) {
        if let Some(message) = self.parser.byte(byte) {
            if let Some(synth) = &mut self.synth {
                synth.play(&message);
            }
            if self.record {
                self.played.push(message);
            }
        }
    }

    pub fn reset_card(&mut self) {
        self.uart = false;
        self.to_read.clear();
        self.parser = Parser::default();
        if let Some(synth) = &mut self.synth {
            synth.all_off();
        }
    }
}

impl Card for Mpu401 {
    fn name(&self) -> String {
        "MPU-401".to_string()
    }

    /// The synth is made here, at the machine's rate, with the SoundFont chosen for MIDI files.
    fn plug(&mut self, slot: Slot) {
        if self.synth.is_none() || slot.sample_rate != self.rate {
            let font = Synth::chosen_font();
            self.synth = Some(Synth::new(slot.sample_rate, font.as_deref()));
            self.rate = slot.sample_rate.max(1);
            self.per_frame = super::opl::OSC_HZ / f64::from(self.rate);
        }
        self.slot = slot;
    }

    fn ports(&self) -> Vec<RangeInclusive<u16>> {
        vec![self.port_range()]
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

    fn irq(&self) -> u8 {
        if self.irq_up() { 1 << (self.irq_line & 7) } else { 0 }
    }

    fn take_sound(&mut self) -> Vec<[f32; 2]> {
        self.take()
    }

    fn reset(&mut self) {
        self.reset_card();
    }

    fn describe(&self) -> Vec<String> {
        let (base, irq) = (self.base, self.irq_line);
        let mode = if self.uart { crate::i18n::tr("UART mode") } else { crate::i18n::tr("intelligent mode (not played)") };
        vec![crate::i18n::tf!("MPU-401 at {base:X}h, IRQ {irq}, {mode}")]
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

    fn parse(bytes: &[u8]) -> Vec<Message> {
        let mut parser = Parser::default();
        bytes.iter().filter_map(|b| parser.byte(*b)).collect()
    }

    /// Notes, running status, a note-on at velocity 0 as a note-off, controllers, programs and the bend.
    #[test]
    fn bytes_to_messages() {
        let got = parse(&[0x90, 60, 100, 64, 90, 60, 0, 0x80, 64, 0, 0xB1, 7, 100, 10, 0, 0xC9, 5, 0xE0, 0x00, 0x40, 0x00, 0x60, 0xD2, 33, 0xA3, 60, 70]);
        assert_eq!(
            got,
            vec![
                Message::NoteOn { channel: 0, key: 60, velocity: 100 },
                Message::NoteOn { channel: 0, key: 64, velocity: 90 },
                Message::NoteOff { channel: 0, key: 60 },
                Message::NoteOff { channel: 0, key: 64 },
                Message::Control { channel: 1, control: Control::Controller(7, 100) },
                Message::Control { channel: 1, control: Control::Controller(10, 0) },
                Message::Control { channel: 9, control: Control::Program(5) },
                Message::Control { channel: 0, control: Control::Bend(0) },
                Message::Control { channel: 0, control: Control::Bend(0x3000 - 8192) },
                Message::Control { channel: 2, control: Control::Pressure(33) },
                Message::Control { channel: 3, control: Control::KeyPressure(60, 70) },
            ]
        );
    }

    /// Real-time bytes inside a message change nothing; system-exclusive is gathered whole; a system common message
    /// ends running status.
    #[test]
    fn system_messages() {
        let got = parse(&[0x90, 60, 0xF8, 100, 0xF0, 0x7E, 0x7F, 0x09, 0x01, 0xF7, 0x91, 61, 1, 0xF2, 0, 0, 62, 1]);
        assert_eq!(got, vec![Message::NoteOn { channel: 0, key: 60, velocity: 100 }, Message::SysEx(vec![0xF0, 0x7E, 0x7F, 0x09, 0x01, 0xF7]), Message::NoteOn { channel: 1, key: 61, velocity: 1 }]);
    }

    /// The reset is acknowledged, UART mode is entered with an acknowledge, bytes then go to MIDI, and a reset in UART
    /// mode leaves it without one.
    #[test]
    fn reset_and_uart_mode() {
        let mut mpu = Mpu401::new(44_100);
        mpu.record = true;
        assert_eq!(mpu.read(0x331, 10), 0xBF);
        mpu.write(0x331, 0xFF, 20);
        assert_eq!(mpu.read(0x331, 30) & 0x80, 0);
        assert!(mpu.irq_up());
        assert_eq!(mpu.read(0x330, 40), ACK);
        assert!(!mpu.irq_up());
        mpu.write(0x330, 0x90, 50); // not in UART mode: nothing
        mpu.write(0x331, 0x3F, 60);
        assert_eq!(mpu.read(0x330, 70), ACK);
        assert!(mpu.uart());
        for b in [0xC0, 19, 0x90, 48, 127] {
            mpu.write(0x330, b, 80);
        }
        assert_eq!(mpu.played, vec![Message::Control { channel: 0, control: Control::Program(19) }, Message::NoteOn { channel: 0, key: 48, velocity: 127 }]);
        mpu.write(0x331, 0xFF, 90);
        assert!(!mpu.uart());
        assert_eq!(mpu.read(0x331, 100) & 0x80, 0x80);
    }

    /// Through the engine: a note played on channel 1 makes sound, at the host's rate, and stops when let go.
    #[test]
    fn heard_through_the_engine() {
        let rate = 44_100;
        let mut mpu = Mpu401::with_synth(Synth::new(rate, None));
        let tick = |s: f64| (s * super::super::opl::OSC_HZ) as u64;
        mpu.write(0x331, 0x3F, 0);
        for b in [0xC0, 0, 0x90, 69, 110] {
            mpu.write(0x330, b, tick(0.01));
        }
        mpu.run_to_tick(tick(0.5));
        let on = mpu.take();
        assert!((22_000..=22_100).contains(&on.len()), "{}", on.len());
        let loud = on.iter().fold(0f32, |a, f| a.max(f[0].abs()));
        assert!(loud > 0.01, "{loud}");
        mpu.write(0x330, 0x80, tick(0.5));
        mpu.write(0x330, 69, tick(0.5));
        mpu.write(0x330, 0, tick(0.5));
        mpu.run_to_tick(tick(4.0));
        let after = mpu.take();
        let tail = after[after.len() - 4410..].iter().fold(0f32, |a, f| a.max(f[0].abs()));
        assert!(tail < loud / 20.0, "{tail} {loud}");
    }
}
