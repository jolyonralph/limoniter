//! The Acorn Atom's tapes as the sound they are, for the built-in Atom: its own 300 baud tones played into its tape
//! input (from an .atm file, a UEF or a recording of a real tape), and what a program saves through its tone output
//! read back into files.
//!
//! The Atom writes each bit as 3.33 ms of tone, a one as eight waves of 2400 Hz and a zero as four of 1200 Hz, each
//! byte a zero start bit, eight bits from the lowest, and stop bits of tone. A file goes in blocks of up to 256
//! bytes, each after a leader of tone: four `*`s, the name and a carriage return, a flag (bit 7 set when more
//! blocks follow, bit 6 when the block has data, bit 5 when it isn't the first), the block's number, its length
//! less one, where the file runs and where the block loads (each high byte first), then, after a short tone, the
//! data and a checksum: every byte from the first asterisk to the end of the data added up. That's the Atom's cassette format
//! as BeebWiki's "Acorn cassette format" and MAME's Atom tape code (BSD licence, read to check, nothing copied)
//! give it. The tone output is port C of the 8255: PC1 lets the 2.4 kHz clock through and PC0 is the level, as
//! the Atom's technical manual and MAME's driver wire them.

use crate::bbc_tape::Piece;

/// Half a wave of 2400 Hz and of 1200 Hz, in microseconds (the Atom's 1 MHz cycles): its 2403.85 Hz clock.
pub const SHORT: u32 = 208;
pub const LONG: u32 = 416;
/// A half wave longer than this is a long one (1200 Hz); longer than `BREAK`, the tone has stopped.
const SPLIT: u32 = 312;
const BREAK: u32 = 900;
/// A bit at 300 baud, in seconds, and a byte with its start and stop bits as a UEF counts it.
const BIT: f64 = 1.0 / 300.0;
const BYTE: f64 = 10.0 / 300.0;

/// The sound on the tape: stretches of one level, each so many microseconds long, one after another.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Signal {
    pub parts: Vec<(u32, bool)>,
}

impl Signal {
    fn push(&mut self, micros: u32, level: bool) {
        if micros == 0 {
            return;
        }
        match self.parts.last_mut() {
            Some((length, last)) if *last == level => *length += micros,
            _ => self.parts.push((micros, level)),
        }
    }

    fn waves(&mut self, count: u32, half: u32) {
        for _ in 0..count {
            self.push(half, true);
            self.push(half, false);
        }
    }

    /// Carrier tone: so many waves of 2400 Hz.
    pub fn tone(&mut self, cycles: u32) {
        self.waves(cycles, SHORT);
    }

    pub fn silence(&mut self, seconds: f64) {
        self.push((seconds * 1_000_000.0) as u32, false);
    }

    /// A byte at 300 baud: its start bit, its bits from the lowest, and two stop bits.
    pub fn byte(&mut self, byte: u8) {
        self.waves(4, LONG);
        for bit in 0..8 {
            if byte >> bit & 1 == 1 {
                self.waves(8, SHORT);
            } else {
                self.waves(4, LONG);
            }
        }
        self.waves(16, SHORT);
    }

    /// How long it plays, in seconds.
    #[cfg(test)]
    pub fn seconds(&self) -> f64 {
        self.parts.iter().map(|(micros, _)| f64::from(*micros)).sum::<f64>() / 1_000_000.0
    }

    /// The tones a UEF's pieces make, every byte at the Atom's 300 baud.
    pub fn from_pieces(pieces: &[Piece]) -> Signal {
        let mut signal = Signal::default();
        for piece in pieces {
            match piece {
                Piece::Tone(cycles) => signal.tone(*cycles),
                Piece::Byte(byte, _) => signal.byte(*byte),
                Piece::Gap(seconds) => signal.silence(*seconds),
            }
        }
        signal
    }

    /// A recording of a tape (a WAV, or another sound file `sound` reads): where it crosses zero, as the tape
    /// reader finds it, becomes the level the Atom hears.
    pub fn from_recording(bytes: &[u8], name: &str) -> Result<Signal, String> {
        let recording = crate::tape_read::load(bytes, name)?;
        let channel = crate::tape_read::better_channel(&recording, None);
        let samples = recording.channels.get(channel).ok_or_else(|| crate::i18n::tr("The recording has no sound in it."))?;
        let edges = crate::tape_read::edges(samples, recording.rate, &crate::tape_read::Options::default());
        let mut signal = Signal::default();
        let mut level = !edges.first_rising;
        let mut from = 0.0;
        for time in &edges.times {
            signal.push(((time - from) * 1_000_000.0).round() as u32, level);
            level = !level;
            from = *time;
        }
        if read_files(&signal.pieces()).is_empty() {
            return Err(crate::i18n::tr("No Atom program could be heard in this recording: the Atom's tapes are 300 baud tones, with blocks that start with four asterisks.").into());
        }
        Ok(signal)
    }

    /// An .atm file as the Atom would have saved it: each block after its leader.
    pub fn from_atm(bytes: &[u8]) -> Result<Signal, String> {
        let (name, load, exec, data) = crate::atom_machine::read_atm(bytes)?;
        let mut signal = Signal::default();
        for (number, (header, body)) in blocks(&name, load, exec, &data).into_iter().enumerate() {
            signal.tone(if number == 0 { 7200 } else { 4800 });
            header.iter().for_each(|b| signal.byte(*b));
            signal.tone(1200);
            body.iter().for_each(|b| signal.byte(*b));
        }
        signal.tone(2400);
        Ok(signal)
    }

    /// The tones read back: each byte (at 300 baud), with the carrier between them where there's more than a
    /// little, and silence where the tone stops.
    pub fn pieces(&self) -> Vec<Piece> {
        // The half waves, short or long, or a break where the level holds too long; then each run of them as bits.
        let mut bits: Vec<(f64, Option<bool>)> = Vec::new();
        let mut time = 0.0;
        let mut run: Option<(bool, u32, f64)> = None;
        let end_run = |run: &mut Option<(bool, u32, f64)>, bits: &mut Vec<(f64, Option<bool>)>| {
            if let Some((short, count, from)) = run.take() {
                let (per, value) = if short { (16, true) } else { (8, false) };
                let count = (count + per / 2) / per;
                for i in 0..count {
                    bits.push((from + f64::from(i) * BIT, Some(value)));
                }
            }
        };
        for (micros, _) in &self.parts {
            let length = *micros;
            if length >= BREAK {
                end_run(&mut run, &mut bits);
                bits.push((time, None));
            } else {
                let short = length < SPLIT;
                match &mut run {
                    Some((kind, count, _)) if *kind == short => *count += 1,
                    _ => {
                        end_run(&mut run, &mut bits);
                        run = Some((short, 1, time));
                    }
                }
            }
            time += f64::from(length) / 1_000_000.0;
        }
        end_run(&mut run, &mut bits);
        // Bytes: a zero starts one, eight bits follow, and a one ends it.
        let mut pieces = Vec::new();
        let mut idle_from: Option<f64> = None;
        let mut silent = false;
        let mut at = 0;
        while at < bits.len() {
            match bits[at] {
                (_, None) => {
                    silent = true;
                    at += 1;
                }
                (start, Some(false)) if at + 9 < bits.len() && bits[at + 1..at + 10].iter().all(|(_, b)| b.is_some()) && bits[at + 9].1 == Some(true) => {
                    let byte = bits[at + 1..at + 9].iter().enumerate().fold(0u8, |byte, (i, (_, b))| byte | (u8::from(*b == Some(true)) << i));
                    if silent {
                        pieces.push(Piece::Gap(0.5));
                        silent = false;
                    }
                    if let Some(from) = idle_from {
                        let idle = start - from;
                        if idle >= 0.05 {
                            pieces.push(Piece::Tone((idle * 2400.0).round() as u32));
                        }
                    }
                    pieces.push(Piece::Byte(byte, BYTE));
                    idle_from = Some(start + BYTE);
                    at += 10;
                }
                (time, Some(_)) => {
                    if idle_from.is_none() || silent {
                        idle_from = Some(time);
                    }
                    at += 1;
                }
            }
        }
        pieces
    }
}

/// The blocks of a file as the Atom saves it: each block's header, and its data with the checksum.
pub fn blocks(name: &str, load: u16, exec: u16, data: &[u8]) -> Vec<(Vec<u8>, Vec<u8>)> {
    let name: Vec<u8> = name.bytes().filter(|b| (0x21..0x7F).contains(b) && *b != b'"').take(13).collect();
    let chunks: Vec<&[u8]> = if data.is_empty() { vec![&[]] } else { data.chunks(256).collect() };
    let end = u32::from(load) + data.len() as u32;
    let mut flag_before = 0u8;
    let mut out = Vec::new();
    for (number, chunk) in chunks.iter().enumerate() {
        let last = number + 1 == chunks.len();
        let low = if number == 0 { ((end >> 11) & 0x1F) as u8 } else { (flag_before >> 2) & 0x1F };
        let flag = if last { 0 } else { 0x80 } | if chunk.is_empty() { 0 } else { 0x40 } | if number == 0 { 0 } else { 0x20 } | low;
        flag_before = flag;
        let at = load.wrapping_add((number * 256) as u16);
        let mut header = b"****".to_vec();
        header.extend(&name);
        header.push(0x0D);
        header.push(flag);
        header.extend((number as u16).to_be_bytes());
        header.push((chunk.len().max(1) - 1) as u8);
        header.extend(exec.to_be_bytes());
        header.extend(at.to_be_bytes());
        let mut body = chunk.to_vec();
        let sum = header.iter().chain(chunk.iter()).fold(0u8, |sum, b| sum.wrapping_add(*b));
        body.push(sum);
        out.push((header, body));
    }
    out
}

/// The files on a tape, from its bytes: each as an .atm (its name, then the file), the blocks put together in
/// order. A block whose checksum is wrong is left out.
pub fn read_files(pieces: &[Piece]) -> Vec<(String, Vec<u8>)> {
    scan_files(pieces).0.into_iter().map(|(file, _)| file).collect()
}

/// The files on a tape that are whole, and the names of those that aren't (a block missing, or its checksum wrong).
pub fn read_whole_files(pieces: &[Piece]) -> (Vec<(String, Vec<u8>)>, Vec<String>) {
    let (files, bad) = scan_files(pieces);
    let (whole, damaged): (Vec<_>, Vec<_>) = files.into_iter().partition(|(_, whole)| *whole);
    let mut names: Vec<String> = damaged.into_iter().map(|((name, _), _)| name).chain(bad).collect();
    names.sort();
    names.dedup();
    (whole.into_iter().map(|(file, _)| file).collect(), names)
}

/// A file's name and its .atm, and whether all its blocks were there and good.
type Scanned = ((String, Vec<u8>), bool);

/// Each file, and the names on the blocks whose checksum was wrong.
fn scan_files(pieces: &[Piece]) -> (Vec<Scanned>, Vec<String>) {
    let mut bad: Vec<String> = Vec::new();
    let bytes: Vec<u8> = pieces.iter().filter_map(|p| if let Piece::Byte(b, _) = p { Some(*b) } else { None }).collect();
    let mut files: Vec<(String, u16, u16, Vec<u8>)> = Vec::new();
    // For each file: whether it's whole so far, and the number its next block should have.
    let mut state: Vec<(bool, u16)> = Vec::new();
    let mut open = false;
    let mut at = 0;
    while at + 4 <= bytes.len() {
        if bytes[at..at + 4] != *b"****" {
            at += 1;
            continue;
        }
        let start = at + 4;
        let Some(name_end) = bytes[start..bytes.len().min(start + 14)].iter().position(|b| *b == 0x0D).map(|p| start + p) else {
            at += 1;
            continue;
        };
        let Some(fields) = bytes.get(name_end + 1..name_end + 9) else { break };
        let flag = fields[0];
        let length = if flag & 0x40 != 0 { usize::from(fields[3]) + 1 } else { 0 };
        let exec = u16::from_be_bytes([fields[4], fields[5]]);
        let load = u16::from_be_bytes([fields[6], fields[7]]);
        let data_at = name_end + 9;
        let Some(data) = bytes.get(data_at..data_at + length) else { break };
        let Some(sum) = bytes.get(data_at + length) else { break };
        let worked = bytes[at..data_at + length].iter().fold(0u8, |s, b| s.wrapping_add(*b));
        at = data_at + length + 1;
        if worked != *sum {
            bad.push(String::from_utf8_lossy(&bytes[start..name_end]).into_owned());
            continue;
        }
        let name = String::from_utf8_lossy(&bytes[start..name_end]).into_owned();
        let first = flag & 0x20 == 0;
        let number = u16::from_be_bytes([fields[1], fields[2]]);
        match files.last_mut() {
            Some((last_name, _, _, kept)) if open && !first && *last_name == name => {
                kept.extend_from_slice(data);
                if let Some((whole, next)) = state.last_mut() {
                    *whole &= number == *next;
                    *next = number.wrapping_add(1);
                }
            }
            _ => {
                // The file before this one never had its last block.
                if open && let Some((whole, _)) = state.last_mut() {
                    *whole = false;
                }
                files.push((name, load, exec, data.to_vec()));
                state.push((first && number == 0, number.wrapping_add(1)));
            }
        }
        open = flag & 0x80 != 0;
    }
    if open && let Some((whole, _)) = state.last_mut() {
        *whole = false;
    }
    let files = files.into_iter().zip(state).map(|((name, load, exec, data), (whole, _))| ((name.clone(), crate::atom_machine::atm(&name, load, exec, &data)), whole)).collect();
    (files, bad)
}

/// The tape in the Atom's cassette player, played a microsecond at a time while it's playing. The Atom has no
/// motor control: the tape plays from the panel's button, or by itself once a load from F9 has been typed.
#[derive(Clone, Debug)]
pub struct Player {
    signal: Signal,
    at: usize,
    left: u32,
    pub playing: bool,
    played: u64,
    total: u64,
}

impl Player {
    pub fn new(signal: Signal) -> Player {
        let left = signal.parts.first().map_or(0, |p| p.0);
        let total = signal.parts.iter().map(|p| u64::from(p.0)).sum();
        Player { signal, at: 0, left, playing: false, played: 0, total }
    }

    /// A microsecond on: the level the tape gives (low when stopped or at its end).
    pub fn tick(&mut self) -> bool {
        if !self.playing {
            return false;
        }
        while self.left == 0 {
            self.at += 1;
            match self.signal.parts.get(self.at) {
                Some((micros, _)) => self.left = *micros,
                None => {
                    self.playing = false;
                    return false;
                }
            }
        }
        self.left -= 1;
        self.played += 1;
        self.signal.parts[self.at].1
    }

    pub fn ended(&self) -> bool {
        self.at >= self.signal.parts.len()
    }

    /// How far through it is, from 0 to 1.
    pub fn progress(&self) -> f32 {
        if self.total == 0 { 1.0 } else { self.played as f32 / self.total as f32 }
    }
}

/// What a program sends to the tone output, as it changes: the time (in the Atom's microseconds) and PC0 and PC1.
#[derive(Clone, Debug, Default)]
pub struct Recorder {
    changes: Vec<(u64, u8)>,
    last: u8,
}

impl Recorder {
    /// Port C has been written: its two low bits noted if they've changed.
    pub fn port_c(&mut self, clock: u64, port_c: u8) {
        let bits = port_c & 3;
        if bits != self.last {
            self.changes.push((clock, bits));
            self.last = bits;
        }
    }

    /// Whether a program looks to have saved something: the output has changed more than setting up would.
    pub fn busy(&self) -> bool {
        self.changes.len() >= 40
    }

    /// The sound sent, up to now: with PC0 and PC1 both set, the 2.4 kHz clock; with PC0 alone, high; else low.
    pub fn signal(&self, now: u64) -> Signal {
        let mut signal = Signal::default();
        for (i, (from, bits)) in self.changes.iter().enumerate() {
            let to = self.changes.get(i + 1).map_or(now, |c| c.0).max(*from);
            match bits {
                3 => {
                    let mut t = *from;
                    while t < to {
                        let next = ((t / u64::from(SHORT)) + 1) * u64::from(SHORT);
                        let next = next.min(to);
                        signal.push((next - t) as u32, (t / u64::from(SHORT)) & 1 == 1);
                        t = next;
                    }
                }
                1 => signal.push((to - from) as u32, true),
                _ => signal.push((to - from) as u32, false),
            }
        }
        signal
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// The tones as a 16-bit, 44.1 kHz WAV, a little quiet and with a hum under them, as a recording of a tape is.
    pub fn wav(signal: &Signal) -> Vec<u8> {
        let rate = 44_100.0;
        let mut samples: Vec<i16> = Vec::new();
        let mut time = 0.0;
        for (micros, level) in &signal.parts {
            let end = time + f64::from(*micros) / 1_000_000.0;
            while (samples.len() as f64) / rate < end {
                let t = samples.len() as f64 / rate;
                let hum = (t * 50.0 * std::f64::consts::TAU).sin() * 0.05;
                samples.push((((if *level { 0.4 } else { -0.4 }) + hum) * 32767.0) as i16);
            }
            time = end;
        }
        let mut wav = b"RIFF".to_vec();
        wav.extend((36 + samples.len() as u32 * 2).to_le_bytes());
        wav.extend(b"WAVEfmt ");
        wav.extend(16u32.to_le_bytes());
        wav.extend([1, 0, 1, 0]);
        wav.extend(44_100u32.to_le_bytes());
        wav.extend((44_100u32 * 2).to_le_bytes());
        wav.extend([2, 0, 16, 0]);
        wav.extend(b"data");
        wav.extend((samples.len() as u32 * 2).to_le_bytes());
        samples.iter().for_each(|s| wav.extend(s.to_le_bytes()));
        wav
    }

    fn program() -> Vec<u8> {
        (0..300u32).map(|i| (i * 7 + 3) as u8).collect()
    }

    #[test]
    fn a_files_blocks_have_their_headers_flags_and_checksums() {
        let blocks = blocks("GAME", 0x2900, 0xC2B2, &program());
        assert_eq!(blocks.len(), 2, "300 bytes: 256 and 44");
        let (header, body) = &blocks[0];
        assert_eq!(&header[..9], b"****GAME\r");
        let end = 0x2900 + 300;
        assert_eq!(header[9], 0x80 | 0x40 | ((end >> 11) & 0x1F) as u8, "more to come, has data, and the end's top bits");
        assert_eq!(&header[10..], &[0, 0, 255, 0xC2, 0xB2, 0x29, 0x00]);
        assert_eq!(body.len(), 257);
        let (header, body) = &blocks[1];
        assert_eq!(header[9] & 0xE0, 0x40 | 0x20, "the last, with data, not the first");
        assert_eq!(&header[10..], &[0, 1, 43, 0xC2, 0xB2, 0x2A, 0x00], "block 1 loads 256 on");
        // The kernel sets its sum to 0 before it looks for the asterisks, so they're in it.
        let sum = header.iter().chain(&body[..44]).fold(0u8, |s, b| s.wrapping_add(*b));
        assert_eq!(body[44], sum);
    }

    #[test]
    fn an_atm_turned_into_tones_reads_back_the_same() {
        let atm = crate::atom_machine::atm("GAME", 0x2900, 0xC2B2, &program());
        let signal = Signal::from_atm(&atm).unwrap();
        assert!(signal.parts.iter().all(|(micros, _)| [SHORT, LONG].contains(micros) || *micros > BREAK), "only the Atom's two tones");
        let seconds = signal.seconds();
        assert!((15.0..25.0).contains(&seconds), "300 bytes and two blocks' leaders at 300 baud: {seconds}s");
        let pieces = signal.pieces();
        assert_eq!(read_files(&pieces), vec![("GAME".to_string(), atm.clone())]);
        // And through a UEF and back.
        let uef = crate::media::write::uef::write(&pieces, crate::media::write::uef::Target::Atom);
        let again = crate::bbc_tape::read_uef(&uef).unwrap();
        assert_eq!(read_files(&Signal::from_pieces(&again).pieces()), vec![("GAME".to_string(), atm)]);
    }

    #[test]
    fn a_recording_of_the_tones_is_heard_as_the_atom_would() {
        let atm = crate::atom_machine::atm("REC", 0x3000, 0x3000, &[0xA9, 0x41, 0x60]);
        let wav = wav(&Signal::from_atm(&atm).unwrap());
        let heard = Signal::from_recording(&wav, "tape.wav").unwrap();
        assert_eq!(read_files(&heard.pieces()), vec![("REC".to_string(), atm)]);
        assert!(Signal::from_recording(&wav[..2000], "short.wav").is_err(), "nothing in a moment of leader");
    }

    #[test]
    fn the_output_is_the_clock_through_pc1_or_pc0s_level() {
        let mut recorder = Recorder::default();
        recorder.port_c(1000, 0x04);
        assert!(recorder.changes.is_empty(), "the speaker's bit isn't the tape's");
        recorder.port_c(1040, 0x03);
        recorder.port_c(2080, 0x01);
        recorder.port_c(3000, 0x00);
        let signal = recorder.signal(4000);
        // 1040 to 2080 the clock: 1040 is 5 halves of 208 in, so from high, five halves; then high, then low.
        assert_eq!(signal.parts, vec![(208, true), (208, false), (208, true), (208, false), (208 + 920, true), (1000, false)]);
        let mut playing = Player::new(signal);
        assert!(!playing.tick(), "a tape that isn't playing gives nothing");
        playing.playing = true;
        assert!(playing.tick());
        let levels: Vec<bool> = (0..4000).map(|_| playing.tick()).collect();
        assert_eq!(levels.iter().filter(|l| **l).count(), 207 + 208 + 1128, "every microsecond of high");
        assert!(playing.ended() && !playing.playing);
    }
}
