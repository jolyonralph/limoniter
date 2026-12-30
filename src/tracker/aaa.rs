//! Songs for the AAA Amiga: eight tracks on Mary's eight channels, with samples of 8 or 16 bits at rates of their own.
//!
//! The song that's edited is a FastTracker 2 module with a block after its last sample, which other trackers leave
//! alone, that has what an .xm can't say: which channel each track plays on, its sides and volume, how far the sound is
//! divided, and each sample's rate exactly ([`Setup`]).
//!
//! What a program plays is another thing: [`pack`] has the player work out every tick of the song, and keeps only what
//! each writes to the chips, so that nothing's left to work out. They're made as code, which the replayer in
//! `data/aaa-replay` jumps to, or as lists that the copper plays.

use super::play::ticks::{self, Sound, State};
use super::program::{self, Do};
use super::{Loop, Sample, Song};
use std::collections::HashMap;

pub const TRACKS: usize = 8;

/// How a track is played.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Track {
    /// Which of the chip's channels, 0 to 7: no two tracks have the same.
    pub channel: u8,
    pub left: bool,
    pub right: bool,
    /// 0 to 64, over what its notes have.
    pub volume: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setup {
    pub tracks: [Track; TRACKS],
    /// The whole sound divided by two to this, 0 to 3 (ADKCONX's bits 25 and 24): a channel at full volume is half of
    /// the most that a side can have.
    pub divide: u8,
}

impl Default for Setup {
    fn default() -> Setup {
        // Left, right, right, left, as Paula's four are, and so again; and loud enough for four at once on a side.
        Setup { tracks: std::array::from_fn(|n| Track { channel: n as u8, left: matches!(n % 4, 0 | 3), right: matches!(n % 4, 1 | 2), volume: 64 }), divide: 1 }
    }
}

const MAGIC: &[u8; 8] = b"LimAAA8\x1A";

/// What the block in the file has.
pub struct Saved {
    pub setup: Setup,
    /// Each sample's rate, in the order they come.
    pub rates: Vec<u32>,
    /// The programs of the instruments that have one, by number from 0.
    pub programs: Vec<(usize, Vec<Do>)>,
    /// How long the block is.
    pub length: usize,
}

impl Setup {
    /// Puts a track on a channel, and the one that had it on the channel that this one leaves.
    pub fn put_on(&mut self, track: usize, channel: u8) {
        let old = self.tracks[track].channel;
        for other in &mut self.tracks {
            if other.channel == channel {
                other.channel = old;
            }
        }
        self.tracks[track].channel = channel;
    }

    /// The block in the file, with the rate of each sample in the order they come (0 for one that only has its relative
    /// note and finetune), and the instruments' programs.
    pub fn to_bytes(&self, rates: &[u32], programs: &[(usize, &[Do])]) -> Vec<u8> {
        let mut body = vec![1, self.divide];
        for track in &self.tracks {
            body.extend([track.channel, u8::from(track.right) | u8::from(track.left) << 1, track.volume]);
        }
        body.extend((rates.len() as u16).to_le_bytes());
        rates.iter().for_each(|rate| body.extend(rate.to_le_bytes()));
        if !programs.is_empty() {
            body.extend(program::to_bytes(programs));
        }
        [&MAGIC[..], &(body.len() as u32).to_le_bytes(), &body].concat()
    }

    /// The block at the start of these bytes.
    pub fn read(bytes: &[u8]) -> Option<Saved> {
        let length = u32::from_le_bytes(bytes.strip_prefix(MAGIC)?.get(..4)?.try_into().ok()?) as usize;
        let body = bytes.get(12..12usize.checked_add(length)?)?;
        let mut setup = Setup { divide: body.get(1)? & 3, ..Setup::default() };
        for (track, saved) in setup.tracks.iter_mut().zip(body.get(2..26)?.as_chunks::<3>().0) {
            *track = Track { channel: saved[0] & 7, right: saved[1] & 1 != 0, left: saved[1] & 2 != 0, volume: saved[2].min(64) };
        }
        // Two tracks on a channel would cut each other's notes.
        let used = setup.tracks.iter().fold(0u8, |used, track| used | 1 << track.channel);
        if used != 0xFF {
            setup.tracks.iter_mut().enumerate().for_each(|(n, track)| track.channel = n as u8);
        }
        let count = usize::from(u16::from_le_bytes(body.get(26..28)?.try_into().ok()?));
        let rates = body[28..].as_chunks::<4>().0.iter().take(count).map(|rate| u32::from_le_bytes(*rate)).collect();
        let programs = program::read(body.get(28 + count * 4..).unwrap_or(&[]));
        Some(Saved { setup, rates, programs, length: 12 + length })
    }
}

/// A sample's rate at the middle note by its relative note and finetune, which is all that an .xm says of it.
pub fn rate_of(relative: i8, finetune: i8) -> u32 {
    (8363.0 * 2f64.powf((f64::from(relative) + f64::from(finetune) / 128.0) / 12.0)).round() as u32
}

/// And the relative note and finetune nearest to a rate, for other trackers.
pub fn notes_of(rate: u32) -> (i8, i8) {
    let steps = (12.0 * 128.0 * (f64::from(rate.max(1)) / 8363.0).log2()).round() as i32;
    let relative = (steps + 64).div_euclid(128).clamp(-96, 95);
    (relative as i8, (steps - relative * 128).clamp(-128, 127) as i8)
}

// ---------- What a program plays ----------

/// Colour clocks a second, which periods are counted in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Clock {
    #[default]
    Pal,
    Ntsc,
}

impl Clock {
    pub fn hertz(self) -> f64 {
        match self {
            Clock::Pal => 3_546_895.0,
            Clock::Ntsc => 3_579_545.0,
        }
    }
}

/// Mary's registers, as offsets from $DFF000.
const DMACONX: u32 = 0x290;
const ADKCONX: u32 = 0x28C;
const COPJMP2: u32 = 0x08A;
const SETCLR: u32 = 1 << 31;
const LC: u32 = 0;
const LEN: u32 = 4;
const PER: u32 = 8;
const VOL: u32 = 12;
const CTL: u32 = 20;
/// CTL's bits: to stop at the end, a period in 64ths, and samples of 16 bits.
const STOP: u32 = 1 << 6;
const FINE: u32 = 1 << 5;
const SIXTEEN: u32 = 1 << 4;

fn register(channel: u8, which: u32) -> u32 {
    let n = u32::from(channel);
    if n < 4 { 0x2A0 + n * 24 + which } else { 0x4A0 + (n - 4) * 24 + which }
}

/// A channel's DMA, by longwords.
fn enable(channel: u8) -> u32 {
    if channel < 4 { 1 << channel } else { 1 << (16 + channel - 4) }
}

/// The song's data, in the replayer's form. All its numbers are longwords, the highest byte first.
#[derive(Clone, Debug, PartialEq)]
pub struct Packed {
    /// For any memory.
    pub song: Vec<u8>,
    /// For the chips' memory, at a multiple of 4.
    pub samples: Vec<u8>,
    pub writer: Writer,
    pub ticks: usize,
    /// How many ticks' lists had to be kept, the rest being the same as others.
    pub lists: usize,
    /// The most registers that a tick writes, and how many on average.
    pub most: usize,
    pub average: f32,
    pub seconds: f64,
    /// Whether every tick is as long as a frame at so many a second, so that a frame can play one: its tempo is the same
    /// all through.
    pub frames_a_second: Option<f64>,
}

/// The largest block that a length can say, in bytes: a multiple of 4.
const BLOCK: usize = 65_534 * 2;

/// A sample as the chips have it: blocks one after another, of which a loop goes back to one.
struct Placed {
    /// Where its first frame is in the samples, and how many bytes a frame has.
    at: usize,
    each: usize,
    /// In frames: all of it, and where the loop goes back to.
    end: usize,
    again: Option<usize>,
    /// Frames of nothing put in front, so that the loop starts at a longword.
    front: usize,
}

/// Puts a sample in the chips' memory. The loop's to begin at a longword and be a number of longwords, and what comes
/// before its first time round must last `least` frames, for the next address to be written in.
fn place(sample: &Sample, least: usize, out: &mut Vec<u8>) -> Placed {
    let wide = sample.bits > 8;
    let (each, unit) = if wide { (2, 2) } else { (1, 4) };
    let looped = sample.loop_kind != Loop::None && sample.loop_end > sample.loop_start;
    let (mut front, mut again) = (0, None);
    let mut frames;
    if looped {
        let mut round = sample.data[sample.loop_start..sample.loop_end].to_vec();
        if sample.loop_kind == Loop::PingPong {
            round.extend(sample.data[sample.loop_start..sample.loop_end].iter().rev());
        }
        while !round.len().is_multiple_of(unit) {
            round = round.repeat(2);
        }
        front = (unit - sample.loop_start % unit) % unit;
        frames = vec![0; front];
        frames.extend(&sample.data[..sample.loop_start]);
        let mut start = frames.len();
        frames.extend(&round);
        // It's all played once and then the loop. One that begins where the sample does needs nothing written.
        while start > 0 && frames.len() < least {
            start = frames.len();
            frames.extend(&round);
        }
        again = Some(start);
    } else {
        // It stops by itself at its end, which has to be a longword's.
        frames = sample.data.clone();
        frames.resize(frames.len().next_multiple_of(unit), 0);
    }
    let at = out.len();
    for &frame in &frames {
        if wide { out.extend(frame.to_be_bytes()) } else { out.push((frame >> 8) as u8) }
    }
    Placed { at, each, end: frames.len(), again, front }
}

/// Puts one in as it is, for its instrument's program to have parts of it go round.
fn place_as_it_is(sample: &Sample, out: &mut Vec<u8>) -> Placed {
    place(&Sample { loop_kind: Loop::None, ..sample.clone() }, 0, out)
}

/// What a channel has been told, so as not to tell it again, and where its sample has got to.
#[derive(Clone, Copy, Default, PartialEq)]
struct Told {
    period: u32,
    volume: u32,
    control: u32,
    /// Its note, by the sample; none when it's off.
    sample: Option<usize>,
    /// The block that's playing: from and to, in frames, and how far it's gone.
    from: usize,
    to: usize,
    along: f64,
    /// It's in the sample as it is, and where it'll have come to the end of the part that goes round.
    plain: bool,
    end: usize,
    /// The part that its instrument's program has going round.
    round: Option<(usize, usize)>,
    /// What the registers have of where to go on to: an address in the samples and how many frames.
    written: (usize, usize),
}

/// One tick's writes. The volumes come first, for the replayer to turn them down.
#[derive(Default)]
struct List {
    volumes: Vec<[u32; 2]>,
    off: u32,
    moves: Vec<[u32; 2]>,
    on: u32,
    /// Which of the moves have an address in the samples.
    addresses: Vec<usize>,
}

/// Who's to do the writing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Writer {
    /// The lists are its code: a MOVE for each register, and an RTS.
    #[default]
    Processor,
    /// They're its own lists.
    Copper,
}

impl List {
    /// As it's kept, and where in that the addresses are; and how many writes it is.
    fn made(&self, writer: Writer) -> (Vec<u8>, Vec<usize>, usize) {
        let mut moves: Vec<([u32; 2], bool)> = Vec::new();
        moves.extend((self.off != 0).then_some(([DMACONX, self.off], false)));
        moves.extend(self.moves.iter().enumerate().map(|(n, &write)| (write, self.addresses.contains(&n))));
        moves.extend((self.on != 0).then_some(([DMACONX, SETCLR | self.on], false)));
        let count = self.volumes.len() + moves.len();
        let (mut bytes, mut addresses) = (Vec::new(), Vec::new());
        match writer {
            Writer::Processor => {
                // The volumes are put by as well, for when the song's to be turned down.
                for &[register, volume] in &self.volumes {
                    let channel = if register < 0x400 { (register - 0x2A0) / 24 } else { 4 + (register - 0x4A0) / 24 };
                    // MOVE.L #volume,D0; MOVE.L D0,(register,A1); MOVE.L D0,(4 and so on,A2)
                    bytes.extend(0x203C_u16.to_be_bytes());
                    bytes.extend(volume.to_be_bytes());
                    [0x2340, register as u16, 0x2540, 4 + channel as u16 * 4].iter().for_each(|word| bytes.extend(word.to_be_bytes()));
                }
                for ([register, data], address) in moves {
                    // MOVE.L #data,(register,A1)
                    bytes.extend(0x237C_u16.to_be_bytes());
                    addresses.extend(address.then_some(bytes.len()));
                    bytes.extend(data.to_be_bytes());
                    bytes.extend((register as u16).to_be_bytes());
                }
                // RTS, and to a longword's end by a NOP.
                bytes.extend([0x4E, 0x75]);
                if !bytes.len().is_multiple_of(4) {
                    bytes.extend([0x4E, 0x71]);
                }
            }
            Writer::Copper => {
                for ([register, data], address) in self.volumes.iter().map(|&volume| (volume, false)).chain(moves).chain([([COPJMP2, 0], false)]) {
                    bytes.extend(register.to_be_bytes());
                    addresses.extend(address.then_some(bytes.len()));
                    bytes.extend(data.to_be_bytes());
                }
            }
        }
        (bytes, addresses, count)
    }
}

/// Numbers less than 0 in the table of ticks are orders: what it is in bits 24 to 30, and a number below.
fn order(kind: u32, number: u32) -> u32 {
    1 << 31 | kind << 24 | number
}
const TEMPO: u32 = 1;
const MARK: u32 = 2;
const END: u32 = 3;

struct Packer {
    clock: f64,
    placed: Vec<Option<Placed>>,
    /// Those that have parts go round, as they are.
    plain: Vec<Option<Placed>>,
    told: [Told; TRACKS],
}

impl Packer {
    /// The period, and CTL's bit for one in 64ths, for a rate.
    fn period(&self, rate: f64) -> (u32, u32) {
        let fine = (self.clock * 64.0 / rate.max(1.0)).round();
        if fine <= 65_535.0 { ((fine as u32).max(1) << 16, FINE) } else { (((self.clock / rate.max(1.0)).round().min(65_535.0) as u32) << 16, 0) }
    }

    /// The sample that a channel plays, as it's in the chips' memory.
    fn found(&self, sample: usize, plain: bool) -> Option<&Placed> {
        if plain { &self.plain } else { &self.placed }.get(sample)?.as_ref()
    }

    /// Where a channel's block goes on to, if it does: whether in the sample as it is, from and to, and the end of what
    /// that's a part of.
    fn next(&self, told: &Told) -> Option<(bool, usize, usize, usize)> {
        let sample = told.sample?;
        let (plain, from, end) = if told.to < told.end {
            (told.plain, told.to, told.end)
        } else if let Some((from, end)) = told.round.filter(|_| self.found(sample, true).is_some()) {
            (true, from, end)
        } else {
            let placed = self.found(sample, told.plain)?;
            (told.plain, placed.again?, placed.end)
        };
        let each = self.found(sample, plain)?.each;
        Some((plain, from, (from + BLOCK / each).min(end), end))
    }

    /// Moves a channel's sample on by a tick, and writes what comes after the block that it's in when it has been in it
    /// for long enough to be sure of that.
    fn follow(&mut self, channel: usize, state: &State, seconds: f64, list: &mut List) {
        let mut told = self.told[channel];
        let Some(each) = told.sample.and_then(|sample| self.found(sample, told.plain)).map(|placed| placed.each) else { return };
        let gone = state.rate * seconds;
        told.along += gone;
        while told.along >= (told.to - told.from) as f64 {
            told.along -= (told.to - told.from) as f64;
            let Some((plain, from, to, end)) = self.next(&told) else {
                // It has played to its end and stopped.
                self.told[channel].sample = None;
                return;
            };
            (told.plain, told.from, told.to, told.end) = (plain, from, to, end);
        }
        // The chip may not have taken up a long block yet; of short ones it has had one by now.
        let length = (told.to - told.from) as f64;
        if length >= gone && told.along < gone / 4.0 {
            self.told[channel] = told;
            return;
        }
        told.round = state.round;
        let n = channel as u8;
        if let Some((plain, from, to, _)) = self.next(&told) {
            let Some(at) = told.sample.and_then(|sample| self.found(sample, plain)).map(|placed| placed.at + from * each) else { return };
            if at != told.written.0 {
                list.addresses.push(list.moves.len());
                list.moves.push([register(n, LC), at as u32]);
            }
            if to - from != told.written.1 {
                list.moves.push([register(n, LEN), ((to - from) * each / 2) as u32]);
            }
            told.written = (at, to - from);
            // What would have stopped has been given something to go on to.
            if told.control & STOP != 0 {
                told.control &= !STOP;
                list.moves.push([register(n, CTL), told.control]);
            }
        } else if told.control & STOP == 0 {
            // The last of a long one.
            told.control |= STOP;
            list.moves.push([register(n, CTL), told.control]);
        }
        self.told[channel] = told;
    }

    /// What a channel's told to be as the player has it.
    fn tell(&mut self, channel: usize, state: &State, seconds: f64, list: &mut List) {
        let n = channel as u8;
        let struck = match state.sound {
            Sound::Struck { sample, offset, part } if self.found(sample, part).is_some() => Some((sample, offset, part)),
            Sound::Off => {
                if self.told[channel].sample.take().is_some() {
                    list.off |= enable(n);
                }
                return;
            }
            Sound::None => return,
            _ => None,
        };
        let (period, fine) = self.period(state.rate);
        let volume = ((state.volume * 2047.0).round().clamp(0.0, 2047.0) as u32) << 20;
        // The first note of a channel that nothing's known of has all of it written.
        let first = self.told[channel].period == 0;
        if first || volume != self.told[channel].volume {
            self.told[channel].volume = volume;
            list.volumes.push([register(n, VOL), volume]);
        }
        let mut control = fine | u32::from(state.left) << 1 | u32::from(state.right) | self.told[channel].control & (STOP | SIXTEEN);
        if let Some((sample, offset, part)) = struck
            && let Some(placed) = self.found(sample, part)
        {
            let unit = if placed.each == 2 { 2 } else { 4 };
            // A tick and a half is what it needs for what comes next to be written in time.
            let least = (state.rate * seconds * 1.5) as usize;
            let round = state.round.filter(|_| self.found(sample, true).is_some());
            // From part of the way in, to the nearest longword.
            let from = if offset == 0 { 0 } else { ((offset + placed.front) / unit * unit).min(placed.end - unit) };
            let (plain, from, end) = match (round, placed.again) {
                (Some((from, end)), _) if part => (true, from, end),
                // Too little left before it goes round, and it starts there.
                (Some((again, end)), _) if placed.end - from < least => (true, again, end),
                (None, Some(again)) if from > 0 && placed.end - from < least => (false, again, placed.end),
                _ => (false, from, placed.end),
            };
            let Some(placed) = self.found(sample, plain) else { return };
            let to = (from + BLOCK / placed.each).min(end);
            let stops = to == end && placed.again.is_none() && round.is_none();
            control = fine | control & 3 | if placed.each == 2 { SIXTEEN } else { 0 } | if stops { STOP } else { 0 };
            list.off |= enable(n);
            list.on |= enable(n);
            list.addresses.push(list.moves.len());
            let at = placed.at + from * placed.each;
            list.moves.push([register(n, LC), at as u32]);
            list.moves.push([register(n, LEN), ((to - from) * placed.each / 2) as u32]);
            // A block that comes round to itself needs nothing more.
            let told = &mut self.told[channel];
            (told.sample, told.from, told.to, told.along) = (Some(sample), from, to, 0.0);
            (told.plain, told.end, told.round, told.written) = (plain, end, round, (at, to - from));
        }
        let told = &mut self.told[channel];
        if told.sample.is_none() {
            return;
        }
        if first || period != told.period {
            told.period = period;
            list.moves.push([register(n, PER), period]);
        }
        if first || control != told.control {
            told.control = control;
            list.moves.push([register(n, CTL), control]);
        }
    }

    /// The writes that take the channels from how they are to how the song had them somewhere else.
    fn go_back_to(&mut self, wanted: &[Told; TRACKS], struck: impl Fn(usize) -> bool, list: &mut List) {
        for (channel, want) in wanted.iter().enumerate() {
            let n = channel as u8;
            let have = self.told[channel];
            // One that hadn't played yet may ring on until it does.
            if want.period == 0 {
                self.told[channel] = *want;
                continue;
            }
            if have.volume != want.volume && !list.volumes.iter().any(|w| w[0] == register(n, VOL)) {
                list.volumes.push([register(n, VOL), want.volume]);
            }
            for (register, have, want) in [(register(n, PER), have.period, want.period), (register(n, CTL), have.control, want.control)] {
                if have != want && !list.moves.iter().any(|w| w[0] == register) {
                    list.moves.push([register, want]);
                }
            }
            // The part that goes round, in a note that's playing on.
            if want.round.is_some() && want.sample == have.sample && want.written != have.written && !struck(channel)
                && let Some(placed) = want.sample.and_then(|sample| self.found(sample, true))
            {
                list.addresses.push(list.moves.len());
                list.moves.push([register(n, LC), want.written.0 as u32]);
                list.moves.push([register(n, LEN), (want.written.1 * placed.each / 2) as u32]);
            }
            if want.sample.is_none() && have.sample.is_some() && !struck(channel) {
                list.off |= enable(n);
            }
            self.told[channel] = *want;
        }
    }
}

/// The song as the replayer has it.
pub fn pack(song: &Song, clock: Clock, writer: Writer) -> Result<Packed, String> {
    let Some(setup) = song.aaa.as_ref() else { return Err(crate::i18n::tr("Only a song for the AAA Amiga can be made into that.").into()) };
    let played = ticks::work_out(song);
    if played.ticks.is_empty() {
        return Err(crate::i18n::tr("There's nothing in the song to play.").into());
    }
    // Only the samples that are played, and how long before each might come round: two ticks at the fastest it's played.
    let mut fastest = vec![None::<f64>; song.samples.len()];
    let mut plain = vec![false; song.samples.len()];
    let mut now = [None; TRACKS];
    for tick in &played.ticks {
        for (track, state) in tick.tracks.iter().enumerate() {
            // What begins by going round a part of itself is only needed as it is.
            if let Sound::Struck { sample, part, .. } = state.sound {
                now[track] = Some((sample, part));
            }
            if let Some((sample, _)) = now[track].filter(|_| state.round.is_some()) {
                plain[sample] = true;
            }
            if let Some((sample, false)) = now[track].filter(|_| !matches!(state.sound, Sound::Off | Sound::None)) {
                let frames = state.rate * tick.seconds() * 2.0;
                fastest[sample] = Some(fastest[sample].unwrap_or(0.0).max(frames));
            }
        }
    }
    let mut samples = Vec::new();
    let placed = song.samples.iter().zip(&fastest).map(|(sample, fastest)| fastest.filter(|_| !sample.data.is_empty()).map(|frames| place(sample, frames.ceil() as usize, &mut samples))).collect::<Vec<_>>();
    let plain = song.samples.iter().zip(&placed).zip(plain).map(|((sample, placed), wanted)| wanted.then(|| match placed {
        // It's there as it is already.
        Some(placed) if sample.loop_kind != Loop::PingPong && placed.front == 0 && placed.end >= sample.data.len() && placed.again.is_none_or(|again| again == sample.loop_start) => Placed { again: None, ..*placed },
        _ => place_as_it_is(sample, &mut samples),
    })).collect();
    let mut packer = Packer { clock: clock.hertz(), placed, plain, told: Default::default() };

    let mut lists = Lists::new(writer);
    let mut table = Vec::new();
    // Where each tick is in the table, and how the channels were after it.
    let (mut places, mut after) = (Vec::with_capacity(played.ticks.len()), Vec::with_capacity(played.ticks.len()));
    let mut tempo = 0;
    let mut seconds = 0.0;
    for tick in &played.ticks {
        places.push(table.len());
        if tick.tempo != tempo {
            tempo = tick.tempo;
            table.push(order(TEMPO, tempo));
        }
        if let Some(mark) = tick.mark {
            table.push(order(MARK, u32::from(mark)));
        }
        let mut list = List::default();
        for (track, state) in tick.tracks.iter().enumerate() {
            let channel = usize::from(setup.tracks[track].channel);
            if !matches!(state.sound, Sound::Struck { .. }) {
                packer.follow(channel, state, tick.seconds(), &mut list);
            }
            packer.tell(channel, state, tick.seconds(), &mut list);
        }
        table.push(lists.keep(&list, true));
        after.push(packer.told);
        seconds += tick.seconds();
    }
    // Round again: the first tick there, and what puts the channels as they were when it was played the first time.
    if let Some(again) = played.again {
        let tick = &played.ticks[again];
        let mut list = List::default();
        let struck: Vec<usize> = (0..TRACKS).filter(|&track| matches!(tick.tracks[track].sound, Sound::Struck { .. })).map(|track| usize::from(setup.tracks[track].channel)).collect();
        for &channel in &struck {
            let track = setup.tracks.iter().position(|track| usize::from(track.channel) == channel).unwrap_or(0);
            packer.tell(channel, &tick.tracks[track], tick.seconds(), &mut list);
        }
        packer.go_back_to(&after[again], |channel| struck.contains(&channel), &mut list);
        table.push(order(TEMPO, tick.tempo));
        if let Some(mark) = tick.mark {
            table.push(order(MARK, u32::from(mark)));
        }
        table.push(lists.keep(&list, false));
        // The table goes on from the tick after that one.
        let next = places.get(again + 1).copied().unwrap_or(places[again]);
        table.push(order(END, next as u32));
    } else {
        table.push(order(END, 0xFF_FFFF));
    }
    // What to write before starting at each place in the order: all the channels off, and then as they'd be.
    let silent = [Told::default(); TRACKS];
    let positions: Vec<[u32; 3]> = played.positions.iter().map(|&tick| {
        let Some(tick) = tick else { return [u32::MAX, 0, 0] };
        let before = if tick == 0 { &silent } else { &after[tick - 1] };
        let mut list = List { off: 0x000F_000F, ..List::default() };
        for (channel, told) in before.iter().enumerate() {
            list.volumes.push([register(channel as u8, VOL), told.volume]);
            list.moves.push([register(channel as u8, PER), told.period]);
            list.moves.push([register(channel as u8, CTL), told.control]);
        }
        list.moves.push([ADKCONX, 7 << 24]);
        list.moves.push([ADKCONX, SETCLR | u32::from(setup.divide) << 24]);
        [places[tick] as u32, lists.keep(&list, false), played.ticks[tick].tempo]
    }).collect();
    let tempos: Vec<u32> = played.ticks.iter().map(|tick| tick.tempo).collect();
    Ok(lists.finished(&table, &positions, samples, &tempos, seconds))
}

/// The ticks' lists, each kept once.
struct Lists {
    writer: Writer,
    lists: Vec<u8>,
    found: HashMap<Vec<u8>, u32>,
    /// Where in them the samples' addresses are.
    addresses: Vec<u32>,
    most: usize,
    all: usize,
}

impl Lists {
    fn new(writer: Writer) -> Lists {
        let mut lists = Lists { writer, lists: Vec::new(), found: HashMap::new(), addresses: Vec::new(), most: 0, all: 0 };
        // The first is of nothing, for a copper that calls a song that isn't playing.
        lists.keep(&List::default(), false);
        lists
    }

    /// Where a list is in the song, which it's put in if there's none like it; `count` for one that's a tick's.
    fn keep(&mut self, list: &List, count: bool) -> u32 {
        let (made, at, moves) = list.made(self.writer);
        if count {
            self.most = self.most.max(moves);
            self.all += moves;
        }
        let (lists, addresses) = (&mut self.lists, &mut self.addresses);
        *self.found.entry(made).or_insert_with_key(|made| {
            let start = 40 + lists.len();
            addresses.extend(at.iter().map(|&at| (start + at) as u32));
            lists.extend(made);
            start as u32
        })
    }

    /// The song with its table of ticks and its places to begin: each a tick, a list to write first and a tempo.
    fn finished(self, table: &[u32], positions: &[[u32; 3]], samples: Vec<u8>, tempos: &[u32], seconds: f64) -> Packed {
        // A header of ten longwords, the lists, the table of ticks, the places in the order, and where the samples'
        // addresses are.
        let Lists { writer, lists, found, addresses, most, all } = self;
        let table_at = 40 + lists.len() as u32;
        let positions_at = table_at + table.len() as u32 * 4;
        let addresses_at = positions_at + positions.len() as u32 * 12;
        let whose = if writer == Writer::Processor { 1 } else { 2 };
        let header = [u32::from_be_bytes(*b"LTA8"), whose, table_at, table.len() as u32, positions_at, positions.len() as u32, addresses_at, addresses.len() as u32, samples.len() as u32, tempos[0]];
        let positions = positions.iter().map(|&[tick, list, tempo]| [if tick == u32::MAX { tick } else { table_at + tick * 4 }, list, tempo]).collect::<Vec<_>>();
        let bytes = |longs: &[u32]| longs.iter().flat_map(|long| long.to_be_bytes()).collect::<Vec<u8>>();
        let steady = tempos.iter().all(|&tempo| tempo == tempos[0]);
        Packed {
            song: [bytes(&header), lists, bytes(table), bytes(positions.as_flattened()), bytes(&addresses)].concat(),
            writer,
            samples,
            ticks: tempos.len(),
            lists: found.len(),
            most,
            average: all as f32 / tempos.len() as f32,
            seconds,
            frames_a_second: steady.then(|| f64::from(tempos[0]) * 0.4),
        }
    }
}

/// One of Paula's voices in a tick, for a song that's played elsewhere and kept as it is: where its samples are and how
/// many bytes, its period in colour clocks and its volume of 64, whether it's on, and whether it began in this tick.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Voice {
    pub start: usize,
    pub length: usize,
    pub period: u16,
    pub volume: u8,
    pub on: bool,
    pub struck: bool,
}

/// Puts what voices play where the chips can fetch it: a longword's start, for a number of longwords.
struct Bank<'a> {
    samples: &'a [u8],
    out: Vec<u8>,
    /// Where a part is, and how long it's come to be.
    parts: HashMap<(usize, usize), (usize, usize)>,
}

impl Bank<'_> {
    fn place(&mut self, start: usize, length: usize) -> (usize, usize) {
        let length = length.clamp(2, 2 * BLOCK);
        if let Some(&part) = self.parts.get(&(start, length)) {
            return part;
        }
        let byte = |n: usize| self.samples.get(n).copied().unwrap_or(0);
        // Twice over if that's what it takes; a channel can only say so much, and then its end is left out.
        let times = if length.is_multiple_of(4) || length * 2 > BLOCK { 1 } else { 2 };
        let whole = (length * times / 4 * 4).min(BLOCK / 4 * 4);
        let at = self.out.len();
        self.out.extend((0..whole).map(|n| byte(start + n % length)));
        self.parts.insert((start, length), (at, whole));
        (at, whole)
    }
}

/// A song kept just as another player has it: its ticks, a second's worth of which are 0.4 of the tempo, and the one that
/// comes after the last. `sides` are each voice's: left and right.
pub fn pack_voices(ticks: &[[Voice; TRACKS]], tempos: &[u32], again: Option<usize>, sides: &[[bool; 2]; TRACKS], divide: u8, samples: &[u8], writer: Writer) -> Result<Packed, String> {
    if ticks.is_empty() || ticks.len() != tempos.len() {
        return Err(crate::i18n::tr("There's nothing in the song to play.").into());
    }
    #[derive(Clone, Copy, Default, PartialEq)]
    struct Has {
        part: (usize, usize),
        period: u16,
        volume: u8,
        on: bool,
    }
    // One long run of samples for all that's straight already, and only the rest put in again.
    let used = {
        let mut used = vec![false; samples.len()];
        for voice in ticks.as_flattened().iter().filter(|voice| voice.on && voice.start.is_multiple_of(4) && voice.length.is_multiple_of(4) && voice.length <= BLOCK / 4 * 4) {
            let end = (voice.start + voice.length).min(samples.len());
            if voice.start < end && !(used[voice.start] && used[end - 1]) {
                used[voice.start..end].fill(true);
            }
        }
        used
    };
    let mut bank = Bank { samples, out: Vec::new(), parts: HashMap::new() };
    // The longwords that are used, and where each has gone.
    let mut gone = vec![usize::MAX; samples.len().div_ceil(4)];
    for (n, four) in samples.chunks(4).enumerate() {
        if used[n * 4..(n * 4 + 4).min(samples.len())].contains(&true) {
            gone[n] = bank.out.len();
            bank.out.extend(four);
            bank.out.resize(bank.out.len().next_multiple_of(4), 0);
        }
    }
    let mut place = |voice: &Voice| {
        let straight = voice.start.is_multiple_of(4) && voice.length.is_multiple_of(4) && voice.length > 0 && voice.start + voice.length <= samples.len();
        if straight {
            let at = gone[voice.start / 4];
            // It may have been left out, or have a gap in it.
            if at != usize::MAX && gone[(voice.start + voice.length - 4) / 4] == at + voice.length - 4 {
                return (at, voice.length);
            }
        }
        bank.place(voice.start, voice.length)
    };
    let mut lists = Lists::new(writer);
    let (mut table, mut places, mut after) = (Vec::new(), Vec::new(), Vec::new());
    let mut has = [Has::default(); TRACKS];
    let (mut tempo, mut seconds) = (0, 0.0);
    let volume_of = |volume: u8| (u32::from(volume.min(64)) * 2_047 / 64) << 20;
    let period_of = |period: u16| u32::from(period.max(1)) << 16;
    let write = |has: &Has, voice: &Voice, part: (usize, usize), first: bool, n: usize, list: &mut List| {
        let channel = n as u8;
        if voice.on && (!has.on || voice.struck || first) {
            list.off |= enable(channel);
            list.on |= enable(channel);
        } else if !voice.on && has.on {
            list.off |= enable(channel);
        }
        if first || voice.volume != has.volume {
            list.volumes.push([register(channel, VOL), volume_of(voice.volume)]);
        }
        if first || voice.struck || part.0 != has.part.0 {
            list.addresses.push(list.moves.len());
            list.moves.push([register(channel, LC), part.0 as u32]);
        }
        if first || voice.struck || part.1 != has.part.1 {
            list.moves.push([register(channel, LEN), part.1 as u32 / 2]);
        }
        if first || voice.period != has.period {
            list.moves.push([register(channel, PER), period_of(voice.period)]);
        }
    };
    // Those not heard of yet have it all written at their first.
    let mut met = [false; TRACKS];
    for (tick, &now) in ticks.iter().zip(tempos) {
        places.push(table.len());
        if now != tempo {
            tempo = now;
            table.push(order(TEMPO, tempo));
        }
        let mut list = List::default();
        for (n, voice) in tick.iter().enumerate() {
            if !voice.on && !has[n].on {
                continue;
            }
            // One that's just gone off needn't be told anything else.
            let voice = if voice.on { *voice } else { Voice { volume: has[n].volume, period: has[n].period, ..*voice } };
            let part = if voice.on { place(&voice) } else { has[n].part };
            let first = !std::mem::replace(&mut met[n], true);
            write(&has[n], &voice, part, first, n, &mut list);
            if first {
                list.moves.push([register(n as u8, CTL), u32::from(sides[n][0]) << 1 | u32::from(sides[n][1])]);
            }
            has[n] = Has { part, period: voice.period, volume: voice.volume, on: voice.on };
        }
        table.push(lists.keep(&list, true));
        after.push(has);
        seconds += 2.5 / f64::from(now);
    }
    if let Some(again) = again.filter(|&again| again < ticks.len()) {
        // The tick it goes back to, from how things are now.
        let mut list = List::default();
        for (n, voice) in ticks[again].iter().enumerate().filter(|(n, _)| met[*n]) {
            let want = after[again][n];
            let voice = Voice { period: want.period, volume: want.volume, struck: voice.struck, on: want.on, ..*voice };
            write(&has[n], &voice, want.part, false, n, &mut list);
        }
        table.push(order(TEMPO, tempos[again]));
        table.push(lists.keep(&list, false));
        let next = places.get(again + 1).copied().unwrap_or(places[again]);
        table.push(order(END, next as u32));
    } else {
        table.push(order(END, 0xFF_FFFF));
    }
    let mut list = List { off: 0x000F_000F, ..List::default() };
    for (n, sides) in sides.iter().enumerate() {
        list.volumes.push([register(n as u8, VOL), 0]);
        list.moves.push([register(n as u8, CTL), u32::from(sides[0]) << 1 | u32::from(sides[1])]);
    }
    list.moves.push([ADKCONX, 7 << 24]);
    list.moves.push([ADKCONX, SETCLR | u32::from(divide) << 24]);
    let positions = [[0, lists.keep(&list, false), tempos[0]]];
    Ok(lists.finished(&table, &positions, bank.out, tempos, seconds))
}

// ---------- The files that are exported ----------

/// The replayer, for any program, and the example that plays a song with it.
const REPLAYER: &str = include_str!("../../data/aaa-replay/replay.i");
const PLAYER: &str = include_str!("../../data/aaa-replay/player.s");

/// A song's files by name: the song, its samples, and with `program` the source of a program that plays it, with all that
/// it includes.
pub fn files(packed: &Packed, stem: &str, clock: Clock, program: bool) -> Vec<(String, Vec<u8>)> {
    let mut files = vec![(format!("{stem}.lta"), packed.song.clone()), (format!("{stem}.smp"), packed.samples.clone())];
    if program {
        let mut player = PLAYER.replace("\r\n", "\n").replace("\"song.", &format!("\"{stem}."));
        // The example's screen has 60 frames a second.
        if packed.frames_a_second != Some(60.0) {
            player = player.replace("FRAMES\tequ\t1", "FRAMES\tequ\t0");
        }
        if packed.writer == Writer::Copper {
            player = player.replace("FRAMES\tequ\t1", "FRAMES\tequ\t0").replace("LT_COPPER\tequ\t0", "LT_COPPER\tequ\t1");
        }
        if clock == Clock::Ntsc {
            player = player.replace("LT_SHOW\tequ\t1", "LT_CLOCK\tequ\t1789773\nLT_SHOW\tequ\t1");
        }
        files.push((format!("{stem}.s"), player.into_bytes()));
        files.push(("replay.i".into(), REPLAYER.into()));
        for name in ["aaa.i", "start.i"] {
            if let Some((_, bytes)) = crate::aaa_manual::files().iter().find(|(file, _)| file.strip_prefix("examples/") == Some(name)) {
                files.push((name.into(), bytes.to_vec()));
            }
        }
    }
    files
}
