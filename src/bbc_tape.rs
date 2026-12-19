//! Tapes for the built-in BBC Micro and Electron: a UEF file played as the cassette's tones and bytes, at the
//! tape's own speed or fast, into the BBC's 6850 ACIA (through its serial ULA) or the Electron's ULA; and what a
//! program saves, recorded as the same pieces (`Recorder`) for `media::write::uef` to keep as a UEF.
//!
//! A UEF's chunks are Thomas Harte's UEF specification's: &0100 bytes (each a start bit, eight bits and a stop
//! bit at 1200 baud), &0104 bytes in a stated format, &0110 and &0111 the carrier tone (its length in cycles of
//! 2400 Hz), &0112 and &0116 gaps, &0113 a change of baud rate. The 6850's status bits, its receive interrupt and
//! how DCD's bit holds until the status and data have been read are Motorola's MC6850 data sheet's; that the BBC's
//! serial ULA raises DCD while it hears the carrier tone is the BBC Micro service manual's.

/// What's on the tape, in order.
#[derive(Clone, Debug, PartialEq)]
pub enum Piece {
    /// The carrier tone, for so many cycles of 2400 Hz.
    Tone(u32),
    /// A byte, and how long it takes (bits at the tape's baud rate, start and stop bits included), in seconds.
    Byte(u8, f64),
    /// Silence, in seconds.
    Gap(f64),
}

/// What the tape gives the machine as it plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heard {
    /// The carrier tone has started.
    Carrier,
    /// It has stopped: bytes or silence follow.
    Quiet,
    Byte(u8),
}

/// A UEF's pieces; a gzipped UEF (as they're often kept) is unpacked first.
pub fn read_uef(bytes: &[u8]) -> Result<Vec<Piece>, String> {
    let bytes = if bytes.starts_with(&[0x1F, 0x8B]) { crate::media::gunzip_bytes(bytes)? } else { bytes.to_vec() };
    if !bytes.starts_with(b"UEF File!\0") || bytes.len() < 12 {
        return Err(crate::i18n::tr("This isn't a UEF tape: it doesn't start with \"UEF File!\".").into());
    }
    let word = |at: usize| u32::from(u16::from_le_bytes([bytes[at], bytes[at + 1]]));
    let mut pieces = Vec::new();
    let mut baud = 1200.0;
    let mut at = 12;
    while at + 6 <= bytes.len() {
        let id = word(at);
        let length = u32::from_le_bytes([bytes[at + 2], bytes[at + 3], bytes[at + 4], bytes[at + 5]]) as usize;
        let body = &bytes[at + 6..(at + 6 + length).min(bytes.len())];
        match id {
            0x0100 => pieces.extend(body.iter().map(|b| Piece::Byte(*b, 10.0 / baud))),
            0x0104 if body.len() >= 3 => {
                // Data bits, parity and stop bits: the bytes take that many bits each.
                let bits = f64::from(body[0]) + 1.0 + f64::from(u8::from(body[1] != b'N')) + f64::from((body[2] as i8).unsigned_abs());
                pieces.extend(body[3..].iter().map(|b| Piece::Byte(*b, bits / baud)));
            }
            0x0110 if body.len() >= 2 => pieces.push(Piece::Tone(u32::from(u16::from_le_bytes([body[0], body[1]])))),
            0x0111 if body.len() >= 4 => {
                // Carrier, a dummy byte (&AA), then more carrier.
                pieces.push(Piece::Tone(u32::from(u16::from_le_bytes([body[0], body[1]]))));
                pieces.push(Piece::Byte(0xAA, 10.0 / baud));
                pieces.push(Piece::Tone(u32::from(u16::from_le_bytes([body[2], body[3]]))));
            }
            // A gap in 1/(twice the baud rate)s, or in seconds as a float.
            0x0112 if body.len() >= 2 => pieces.push(Piece::Gap(f64::from(u16::from_le_bytes([body[0], body[1]])) / (baud * 2.0))),
            0x0116 if body.len() >= 4 => pieces.push(Piece::Gap(f64::from(f32::from_le_bytes([body[0], body[1], body[2], body[3]])))),
            0x0113 if body.len() >= 4 => {
                let rate = f64::from(f32::from_le_bytes([body[0], body[1], body[2], body[3]]));
                if rate > 0.0 {
                    baud = rate;
                }
            }
            0x0117 if body.len() >= 2 => baud = f64::from(u16::from_le_bytes([body[0], body[1]])).max(1.0),
            _ => {}
        }
        at += 6 + length;
    }
    if pieces.is_empty() {
        return Err(crate::i18n::tr("This UEF tape has nothing on it that Limoniter can play.").into());
    }
    Ok(pieces)
}

/// Whether bytes read as a tokenised BBC BASIC program: lines that each start with &0D and say how long they are,
/// ending &0D &FF.
pub fn looks_like_basic(bytes: &[u8]) -> bool {
    let mut at = 0;
    while at + 1 < bytes.len() {
        if bytes[at] != 0x0D {
            return false;
        }
        if bytes[at + 1] == 0xFF {
            return at > 0;
        }
        let length = usize::from(*bytes.get(at + 3).unwrap_or(&0));
        if length < 4 {
            return false;
        }
        at += length;
    }
    false
}

/// The first file on a tape, from its first block's header: its name, load and execution addresses.
pub fn first_file(pieces: &[Piece]) -> Option<(String, u32, u32)> {
    let bytes: Vec<u8> = pieces.iter().filter_map(|p| if let Piece::Byte(b, _) = p { Some(*b) } else { None }).collect();
    let start = bytes.iter().position(|b| *b == b'*')? + 1;
    let end = start + bytes.get(start..start + 11)?.iter().position(|b| *b == 0)?;
    let name = String::from_utf8_lossy(&bytes[start..end]).to_string();
    let long = |at: usize| bytes.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    Some((name, long(end + 1)?, long(end + 5)?))
}

/// A tape in the cassette player.
#[derive(Clone, Debug)]
pub struct Tape {
    pieces: Vec<Piece>,
    at: usize,
    /// How far into the piece it's played, in seconds.
    into: f64,
    /// Fast: the tones and gaps cut short and the bytes sent as quickly as the machine takes them.
    pub fast: bool,
    started: bool,
    /// Whether the carrier tone is playing.
    carrier: bool,
}

impl Tape {
    pub fn new(pieces: Vec<Piece>) -> Tape {
        Tape { pieces, at: 0, into: 0.0, fast: true, started: false, carrier: false }
    }

    #[cfg(test)]
    pub fn from_uef(bytes: &[u8]) -> Result<Tape, String> {
        Ok(Tape::new(read_uef(bytes)?))
    }

    /// How long a piece plays for.
    fn length(&self, piece: &Piece) -> f64 {
        let real = match piece {
            Piece::Tone(cycles) => f64::from(*cycles) / 2400.0,
            Piece::Byte(_, seconds) => *seconds,
            Piece::Gap(seconds) => *seconds,
        };
        if !self.fast {
            return real;
        }
        match piece {
            Piece::Tone(_) => real.min(0.02),
            Piece::Byte(..) => real.min(0.001),
            Piece::Gap(_) => real.min(0.002),
        }
    }

    /// Plays on for a time, in seconds, while its motor runs; what was heard. A byte is heard when it's over, a
    /// tone when it starts.
    pub fn play(&mut self, seconds: f64) -> Vec<Heard> {
        let mut heard = Vec::new();
        let mut left = seconds;
        while self.at < self.pieces.len() {
            let piece = self.pieces[self.at].clone();
            if !self.started {
                self.started = true;
                let tone = matches!(piece, Piece::Tone(_));
                if tone != self.carrier {
                    self.carrier = tone;
                    heard.push(if tone { Heard::Carrier } else { Heard::Quiet });
                }
            }
            let length = self.length(&piece);
            if self.into + left < length {
                self.into += left;
                break;
            }
            left -= length - self.into;
            if let Piece::Byte(byte, _) = piece {
                heard.push(Heard::Byte(byte));
            }
            self.at += 1;
            self.into = 0.0;
            self.started = false;
        }
        if self.at >= self.pieces.len() && self.carrier {
            self.carrier = false;
            heard.push(Heard::Quiet);
        }
        heard
    }

    #[cfg(test)]
    pub fn ended(&self) -> bool {
        self.at >= self.pieces.len()
    }

    /// How far through it is, from 0 to 1, by its pieces.
    pub fn progress(&self) -> f32 {
        if self.pieces.is_empty() { 1.0 } else { self.at as f32 / self.pieces.len() as f32 }
    }

}

/// What a program saves to tape on the built-in BBC Micro, Master or Electron: the bytes it sends, and the carrier
/// tone between them. While the motor runs with the cassette chosen, a line with nothing to send is the 2400 Hz
/// tone, so the tone is the time between bytes (by the machine's own clock), as BeebEm records it; the bytes
/// themselves are kept whole. The motor stopping stops the tape, so nothing is recorded while it's off.
#[derive(Clone, Debug)]
pub struct Recorder {
    pieces: Vec<Piece>,
    /// Whether the tape is moving past the head: the motor on, the cassette chosen.
    running: bool,
    /// When the line last fell idle (a byte's end, or the motor starting), in seconds of the machine's clock.
    idle_from: f64,
    /// Fast: each byte takes a little of its time on the tape (see `FAST_BYTE`).
    pub fast: bool,
}

/// How long a byte takes when saving fast, in seconds: a quarter of its real time. It can't be nothing. The MOS sends
/// whatever byte is waiting each time the ACIA is ready for one, trusting the last to have kept it busy long enough for
/// the next to have been worked out, so a line that's free at once is sent the same byte over and over.
const FAST_BYTE: f64 = 0.002;

/// The shortest idle stretch kept as tone: a little longer than two bytes, so the moments a program spends between
/// one byte and the next don't split a block (which a machine reading it would take for a new block's start).
const SHORTEST_TONE: f64 = 0.02;

impl Default for Recorder {
    fn default() -> Recorder {
        Recorder { pieces: Vec::new(), running: false, idle_from: 0.0, fast: true }
    }
}

impl Recorder {
    /// The motor started or stopped (or the cassette was chosen or left), at a time on the machine's clock.
    pub fn set_running(&mut self, on: bool, now: f64) {
        if on == self.running {
            return;
        }
        if on {
            self.idle_from = now;
        } else {
            self.tone_until(now);
        }
        self.running = on;
    }

    pub fn running(&self) -> bool {
        self.running
    }

    fn tone_until(&mut self, now: f64) {
        let idle = now - self.idle_from;
        if idle >= SHORTEST_TONE {
            let cycles = (idle * 2400.0).round() as u32;
            match self.pieces.last_mut() {
                Some(Piece::Tone(before)) => *before += cycles,
                _ => self.pieces.push(Piece::Tone(cycles)),
            }
        }
        self.idle_from = self.idle_from.max(now);
    }

    /// A byte sent at a baud rate, at a time: recorded if the tape is moving. Gives back how long the line is busy
    /// with it, in seconds: the time before the next can be sent (a little when saving fast).
    pub fn byte(&mut self, byte: u8, baud: f64, now: f64) -> f64 {
        let length = 10.0 / baud.max(1.0);
        let busy = if self.fast { length.min(FAST_BYTE) } else { length };
        if self.running {
            self.tone_until(now);
            self.pieces.push(Piece::Byte(byte, length));
            self.idle_from = now + busy;
        }
        busy
    }

    /// Whether anything has been saved.
    pub fn written(&self) -> bool {
        self.pieces.iter().any(|p| matches!(p, Piece::Byte(..)))
    }

    /// What's on the tape up to now, the tone still playing included.
    pub fn pieces(&self, now: f64) -> Vec<Piece> {
        let mut copy = self.clone();
        if copy.running {
            copy.tone_until(now);
        }
        copy.pieces
    }
}

/// The 6850 ACIA as the BBC's cassette uses it: what's received, and the carrier's DCD. DCD's bit follows the
/// carrier (the serial ULA raises it while it hears the tone and drops it as the bytes start, so the MOS takes
/// the byte after the tone as the block's sync byte); its rising edge interrupts, the interrupt cleared by
/// reading the status and then the data.
#[derive(Clone, Debug, Default)]
pub struct Acia {
    pub control: u8,
    pub status: u8,
    pub data: u8,
    dcd_interrupt: bool,
    status_read: bool,
    /// The byte last written, until the machine has sent it (see `transmitted`).
    pub sending: Option<u8>,
}

pub const RDRF: u8 = 0x01;
pub const TDRE: u8 = 0x02;
pub const DCD: u8 = 0x04;
pub const OVRN: u8 = 0x20;
pub const IRQ: u8 = 0x80;

impl Acia {
    pub fn reset(&mut self) {
        self.sending = None;
        self.status = TDRE | (self.status & DCD);
        self.dcd_interrupt = false;
        self.status_read = false;
    }

    fn update_irq(&mut self) {
        let receive = self.control & 0x80 != 0 && (self.status & (RDRF | OVRN) != 0 || self.dcd_interrupt);
        let transmit = self.control & 0x60 == 0x20 && self.status & TDRE != 0;
        if receive || transmit {
            self.status |= IRQ;
        } else {
            self.status &= !IRQ;
        }
    }

    pub fn irq(&self) -> bool {
        self.status & IRQ != 0
    }

    pub fn read(&mut self, register: u8) -> u8 {
        if register & 1 == 0 {
            self.status_read = true;
            return self.status;
        }
        let data = self.data;
        self.status &= !(RDRF | OVRN);
        if std::mem::take(&mut self.status_read) {
            self.dcd_interrupt = false;
        }
        self.update_irq();
        data
    }

    pub fn write(&mut self, register: u8, value: u8) {
        if register & 1 == 0 {
            if value & 3 == 3 {
                // Master reset.
                self.reset();
            }
            self.control = value;
        } else {
            // The byte waits to be sent; its register is full until the machine says it's gone.
            self.sending = Some(value);
            self.status &= !TDRE;
        }
        self.update_irq();
    }

    /// The byte being sent has gone: its register is empty again, and interrupts if asked to.
    pub fn transmitted(&mut self) {
        self.sending = None;
        self.status |= TDRE;
        self.update_irq();
    }

    /// What the cassette gives it.
    pub fn hear(&mut self, heard: Heard) {
        match heard {
            Heard::Carrier => {
                if self.status & DCD == 0 {
                    self.status |= DCD;
                    self.dcd_interrupt = true;
                }
            }
            Heard::Quiet => self.status &= !DCD,
            Heard::Byte(byte) => {
                self.status &= !DCD;
                if self.status & RDRF != 0 {
                    self.status |= OVRN;
                }
                self.data = byte;
                self.status |= RDRF;
            }
        }
        self.update_irq();
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A UEF of chunks given as (id, body).
    pub fn uef(chunks: &[(u16, Vec<u8>)]) -> Vec<u8> {
        let mut out = b"UEF File!\0\x0A\x00".to_vec();
        for (id, body) in chunks {
            out.extend_from_slice(&id.to_le_bytes());
            out.extend_from_slice(&(body.len() as u32).to_le_bytes());
            out.extend_from_slice(body);
        }
        out
    }

    /// The cassette filing system's CRC: CCITT's polynomial, from zero, high bit first.
    fn crc(bytes: &[u8]) -> u16 {
        bytes.iter().fold(0u16, |crc, b| (0..8).fold(crc ^ (u16::from(*b) << 8), |c, _| if c & 0x8000 != 0 { (c << 1) ^ 0x1021 } else { c << 1 }))
    }

    /// A block as the cassette filing system writes it: the sync byte, its header (name, load and execution
    /// addresses, block number, length, flag, next file) and its CRC, then the data and its CRC.
    pub fn cfs_block(name: &str, load: u32, exec: u32, number: u16, data: &[u8], last: bool) -> Vec<u8> {
        let mut header = name.as_bytes().to_vec();
        header.push(0);
        header.extend(load.to_le_bytes());
        header.extend(exec.to_le_bytes());
        header.extend(number.to_le_bytes());
        header.extend((data.len() as u16).to_le_bytes());
        header.push(if last { 0x80 } else { 0 });
        header.extend([0; 4]);
        let mut out = vec![b'*'];
        out.extend(&header);
        out.extend(crc(&header).to_be_bytes());
        out.extend(data);
        out.extend(crc(data).to_be_bytes());
        out
    }

    #[test]
    fn a_uef_is_read_as_tones_bytes_and_gaps() {
        let tape = uef(&[(0x0110, 1200u16.to_le_bytes().to_vec()), (0x0100, b"*AB".to_vec()), (0x0112, 2400u16.to_le_bytes().to_vec())]);
        let pieces = read_uef(&tape).unwrap();
        assert_eq!(pieces.len(), 5);
        assert_eq!(pieces[0], Piece::Tone(1200));
        assert_eq!(pieces[1], Piece::Byte(b'*', 10.0 / 1200.0));
        assert_eq!(pieces[4], Piece::Gap(1.0));
        assert!(read_uef(b"not a tape").is_err());
    }

    #[test]
    fn a_tape_plays_at_its_own_speed_or_fast() {
        let pieces = vec![Piece::Tone(2400), Piece::Byte(1, 10.0 / 1200.0), Piece::Byte(2, 10.0 / 1200.0)];
        let mut tape = Tape::new(pieces.clone());
        tape.fast = false;
        assert_eq!(tape.play(0.5), vec![Heard::Carrier], "half way through a second of tone");
        assert_eq!(tape.play(0.5), vec![Heard::Quiet], "the tone over, a byte starts");
        assert_eq!(tape.play(0.009), vec![Heard::Byte(1)]);
        assert_eq!(tape.play(0.01), vec![Heard::Byte(2)]);
        assert!(tape.ended());
        let mut fast = Tape::new(pieces);
        assert_eq!(fast.play(0.03), vec![Heard::Carrier, Heard::Quiet, Heard::Byte(1), Heard::Byte(2)], "a second of tone cut short");
    }

    #[test]
    fn a_tapes_first_file_and_basic_are_told() {
        let program = crate::basic_more::tokenise_bbc(&["10 PRINT 1"]).unwrap();
        assert!(looks_like_basic(&program));
        assert!(!looks_like_basic(&[0xA9, 0x01, 0x60]));
        let mut header = b"*GAME\0".to_vec();
        header.extend_from_slice(&0xFFFF_1900u32.to_le_bytes());
        header.extend_from_slice(&0xFFFF_8023u32.to_le_bytes());
        let pieces = read_uef(&uef(&[(0x0110, 100u16.to_le_bytes().to_vec()), (0x0100, header)])).unwrap();
        assert_eq!(first_file(&pieces), Some(("GAME".to_string(), 0xFFFF_1900, 0xFFFF_8023)));
    }

    #[test]
    fn the_acia_takes_bytes_and_holds_dcd_until_read() {
        let mut acia = Acia::default();
        acia.write(0, 3);
        acia.write(0, 0x85);
        assert_eq!(acia.status & (TDRE | IRQ), TDRE);
        acia.hear(Heard::Carrier);
        assert!(acia.irq() && acia.status & DCD != 0, "the carrier interrupts");
        acia.read(0);
        acia.read(1);
        assert!(!acia.irq(), "status then data clears the interrupt");
        assert_ne!(acia.status & DCD, 0, "but DCD's bit stays while the carrier's heard");
        acia.hear(Heard::Quiet);
        acia.hear(Heard::Byte(0x2A));
        assert_eq!(acia.read(0) & (RDRF | DCD), RDRF, "the sync byte comes with the carrier gone");
        assert_eq!(acia.read(1), 0x2A);
        assert_eq!(acia.status & (RDRF | DCD | IRQ), 0);
    }
}
