//! A CD-ROM drive for the AAA machine, chosen as the hard disk's port was, but as fast as a double-speed drive of its
//! time and no faster: it's told a block and how many, and reads them into memory of its own while the processor goes
//! on, 150 a second, and then they're moved to where they're wanted all at once. A disc can go in or out while the machine runs.
//!
//! At $D80100, longwords. Read: 0 says "CDRM", 4 how many blocks of 2048 bytes are on the disc (0 with none), 8 has bit 0
//! set if there's a disc and bit 1 if the drive's asking for an interrupt, and $0C how often a disc has gone in or out
//! since the machine was switched on. Written: 8 with bit 1 set takes the interrupt back, $10 the first block, $14 how
//! many, $18 the address, and $1C 1 to read them, 3 to move them when they're there, or 0 to give up. $1C then says 3
//! while it's reading, 4 when they're there, 0 when they've been moved, 1 if it couldn't, and 2 if there's no disc. $20, read and written, has bit 0 set if a disc going in or out is to
//! ask for an interrupt: at level 2, as an expansion board's would; and bit 2 if the end of a read is, which is bit 3 of 8.
//!
//! It reads on by itself after a read, up to 64 KB, so one that goes on from there needn't wait for what's come already.
//! What it's playing it has in its memory too: sound that's read from about where it's playing comes at once. Moving to
//! another part of the disc takes no time, which on a real drive it would.
//!
//! Its sound tracks are played by the drive itself, as a real one plays them, beside the machine's own sound. $24 says
//! which track is first and which last, in its halves. A track's number written to $28, or $AA for the disc's end, has $28
//! say its first block and $2C what it is: 0 nothing, 1 data, 2 sound. $30 and $34, written, are the first block to play
//! and the one to stop before, and $38 what to do: 0 stop, 1 play, 2 pause, 3 go on. $38 then says 0 nothing, 1 playing,
//! 2 paused, 3 played to the end, and 4 that it couldn't. $3C says which block it's at, and $40, read and written, is how
//! loud, left and right, up to $8000. Bit 2 of 8 is an interrupt for having come to the end, asked for by bit 1 of $20.
//! And 2 written to $1C reads sound blocks into memory, 2352 bytes each, as samples of 16 bits, left and right by turns.
//!
//! $44, read and written, has bit 0 set to put its digital output on Mary's disk input in place of the floppy drives,
//! for a program to have the sound as it's played: 44,100 pairs a second all the while, silent when nothing's playing,
//! and as loud as they are on the disc whatever $40 says.
//!
//! A reset stops it, and clears $20, $44 and what it's asking for, and sets it as loud as it goes.

use super::mary::digital::Frame;
use super::harddisk::{BEGIN, Blocks, LONG};

pub const BLOCK: u32 = 2048;
/// The most blocks at once, and as many as it reads ahead.
const MOST: u32 = 32;
/// Blocks a second: twice what sound needs.
const SPEED: u64 = 150;
/// How near to where it's playing sound can be read at once.
const NEAR: u32 = 8;
/// What $1C says while it's reading, and then until it's told to move what it's read.
const READING: u32 = 3;
const THERE: u32 = 4;
/// A disc's sector with everything that's in it, as some images have them, and how it begins.
const RAW: u64 = 2352;
const SYNC: [u8; 12] = [0, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 0];

/// Samples in a block of sound, and how many a second.
const SAMPLES: usize = 588;
const RATE: u32 = 44_100;
/// The disc's end, as a track.
const END: u32 = 0xAA;
pub const LOUDEST: u32 = 0x8000;

/// What's in a track's blocks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[derive(limoniter_kept::Kept)]
pub enum Kind {
    /// Bytes from one block to the next, and where in the first what it holds begins.
    Data { step: u64, first: u64 },
    /// Whether its samples have their high byte first.
    Sound { high_first: bool },
}

#[derive(Clone, Copy, Debug)]
#[derive(limoniter_kept::Kept)]
pub struct Track {
    /// Its first block on the disc, and how many it has.
    pub block: u32,
    pub blocks: u32,
    pub kind: Kind,
    /// Which image it's in, and where in that it begins.
    pub image: usize,
    pub at: u64,
}

/// A disc's images, and the tracks in them in order.
pub struct Disc {
    images: Vec<Box<dyn Blocks>>,
    tracks: Vec<Track>,
}

impl Disc {
    /// An image of blocks alone (ISO) or of whole sectors (BIN). None if it's too short to have a block.
    pub fn new(mut image: Box<dyn Blocks>) -> Option<Disc> {
        let mut head = [0; 16];
        let raw = image.length() >= RAW && image.read(0, &mut head) && head[..12] == SYNC;
        // The second kind of sector has eight bytes more before what it holds.
        let (step, first) = if raw { (RAW, if head[15] == 2 { 24 } else { 16 }) } else { (u64::from(BLOCK), 0) };
        // A last sector that's cut short after what it holds is still one.
        let blocks = (image.length() + step).saturating_sub(first + u64::from(BLOCK)) / step;
        let track = Track { block: 0, blocks: blocks.try_into().unwrap_or(u32::MAX), kind: Kind::Data { step, first }, image: 0, at: 0 };
        (blocks > 0).then(|| Disc { images: vec![image], tracks: vec![track] })
    }

    /// One of several tracks. None if they aren't in order, or there are none, or more than a disc can have.
    pub fn of(images: Vec<Box<dyn Blocks>>, tracks: Vec<Track>) -> Option<Disc> {
        let good = (1..100).contains(&tracks.len())
            && tracks.iter().all(|track| track.blocks > 0 && track.image < images.len() && track.block.checked_add(track.blocks).is_some())
            && tracks.windows(2).all(|pair| pair[0].block + pair[0].blocks <= pair[1].block);
        good.then_some(Disc { images, tracks })
    }

    pub fn blocks(&self) -> u32 {
        self.tracks.last().map_or(0, |track| track.block + track.blocks)
    }

    pub fn tracks(&self) -> &[Track] {
        &self.tracks
    }

    /// The track a block's in, if it's in one: there can be gaps between them.
    fn track_of(&self, block: u32) -> Option<Track> {
        self.tracks.iter().find(|track| (track.block..track.block + track.blocks).contains(&block)).copied()
    }

    fn read(&mut self, block: u32, to: &mut [u8]) -> bool {
        let Some(track) = self.track_of(block) else { return false };
        let Kind::Data { step, first } = track.kind else { return false };
        let count = to.len() as u32 / BLOCK;
        let from = block - track.block;
        if count > track.blocks - from {
            return false;
        }
        let image = &mut self.images[track.image];
        if step == u64::from(BLOCK) {
            return image.read(track.at + u64::from(from) * step, to);
        }
        (u64::from(from)..).zip(to.chunks_mut(BLOCK as usize)).all(|(n, to)| image.read(track.at + n * step + first, to))
    }

    /// A block of sound, which between two tracks is silence. False if it's data, or can't be read.
    pub fn sound(&mut self, block: u32, to: &mut [[i16; 2]]) -> bool {
        to.fill([0; 2]);
        let Some(track) = self.track_of(block) else { return block < self.blocks() };
        let Kind::Sound { high_first } = track.kind else { return false };
        let mut bytes = [0; RAW as usize];
        let read = self.images[track.image].read(track.at + u64::from(block - track.block) * RAW, &mut bytes);
        let sample = if high_first { i16::from_be_bytes } else { i16::from_le_bytes };
        for (&[a, b, c, d], to) in bytes.as_chunks::<4>().0.iter().zip(to).filter(|_| read) {
            *to = [sample([a, b]), sample([c, d])];
        }
        read
    }
}

/// What's being read: what's left of it.
#[derive(Clone, Copy, Debug)]
#[derive(limoniter_kept::Kept)]
struct Job {
    block: u32,
    count: u32,
    /// Whole blocks of sound.
    sound: bool,
    begun: bool,
}

/// Where it's reading: the block that's next, and when it began on that, in the bus's clocks.
#[derive(Clone, Copy, Debug, Default)]
#[derive(limoniter_kept::Kept)]
struct Head {
    next: Option<u32>,
    since: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[derive(limoniter_kept::Kept)]
enum Playing {
    #[default]
    Not,
    Yes,
    Paused,
    Done,
    Failed,
}

/// The drive's own player.
#[derive(limoniter_kept::Kept)]
struct Player {
    state: Playing,
    /// Where it's to go from and stop before, as asked, and where it is and stops.
    from: u32,
    to: u32,
    block: u32,
    end: u32,
    samples: [[i16; 2]; SAMPLES],
    at: usize,
    /// The machine's clocks a second, and those counted towards the next sample.
    clocks: u32,
    counted: u32,
    now: [i16; 2],
    volume: u32,
    link: Link,
}

/// The digital output.
#[derive(Clone, Copy, Debug, Default)]
#[derive(limoniter_kept::Kept)]
struct Link {
    on: bool,
    /// Which pair of a block's 192 is next.
    pair: u8,
    /// The right one, which goes half a pair's time after the left.
    right: Option<i16>,
    sent: Option<Frame>,
}

impl Link {
    fn send(&mut self, sample: i16, right: bool) {
        let (mark, kind) = if right { (0x96, 9) } else if self.pair == 0 { (0x9C, 5) } else { (0x93, 9) };
        // The status says, a bit a pair, that it's sound for people at home, and from a CD, which is the ninth.
        let data = u32::from(sample as u16) << 12 | u32::from(self.pair == 8) << 30;
        self.sent = Some(Frame { mark, data: data | (data.count_ones() & 1) << 31 | kind });
        if right {
            self.pair = (self.pair + 1) % 192;
        }
    }
}

impl Default for Player {
    fn default() -> Player {
        Player { state: Playing::Not, from: 0, to: 0, block: 0, end: 0, samples: [[0; 2]; SAMPLES], at: 0, clocks: 3_546_895, counted: 0, now: [0; 2], volume: LOUDEST << 16 | LOUDEST, link: Link::default() }
    }
}

#[derive(Default)]
#[derive(limoniter_kept::Kept)]
pub struct CdRom {
    #[kept(skip)]
    disc: Option<Disc>,
    changes: u32,
    block: u32,
    count: u32,
    address: u32,
    result: u32,
    job: Option<Job>,
    /// Blocks come as fast as they can be read, rather than at a drive's speed. Playing is as it always is.
    pub fast: bool,
    /// What's been read, in longwords.
    held: Vec<u32>,
    head: Head,
    listening: bool,
    /// The interrupts it asks for, till they're taken back: for another disc, and for having played to the end.
    changed: bool,
    ended: bool,
    listening_for_end: bool,
    /// And for having read what was asked for.
    read: bool,
    listening_for_read: bool,
    chosen: u32,
    player: Player,
}

impl CdRom {
    /// A disc put in, in the place of any that's there, or the one that's there taken out.
    pub fn change(&mut self, disc: Option<Disc>) {
        if disc.is_none() && self.disc.is_none() {
            return;
        }
        self.disc = disc;
        self.changes = self.changes.wrapping_add(1);
        self.changed |= self.listening;
        self.head = Head::default();
        if self.job.is_some() {
            self.over(2);
        }
        if matches!(self.player.state, Playing::Yes | Playing::Paused) {
            self.finish(Playing::Failed);
        }
        self.player.state = Playing::Not;
    }

    /// For a machine of so many clocks a second.
    pub fn at(clocks: u32) -> CdRom {
        CdRom { player: Player { clocks, ..Player::default() }, ..CdRom::default() }
    }

    pub fn reset(&mut self) {
        (self.listening, self.changed, self.listening_for_end, self.ended) = (false, false, false, false);
        (self.job, self.result, self.listening_for_read, self.read) = (None, 0, false, false);
        self.player = Player { clocks: self.player.clocks, ..Player::default() };
    }

    /// Whether it's asking for an interrupt.
    pub fn asking(&self) -> bool {
        self.changed || self.ended || self.read
    }

    /// Whether `clock` has anything to do.
    #[inline(always)]
    pub fn busy(&self) -> bool {
        self.plays() || self.player.link.on
    }

    pub fn linked(&self) -> bool {
        self.player.link.on
    }

    /// What the digital output sent in the last clock.
    #[inline(always)]
    pub fn sent(&mut self) -> Option<Frame> {
        self.player.link.sent.take()
    }

    #[inline(always)]
    pub fn plays(&self) -> bool {
        self.player.state == Playing::Yes
    }

    fn finish(&mut self, state: Playing) {
        self.player.state = state;
        self.player.now = [0; 2];
        self.ended |= self.listening_for_end;
    }

    /// A clock of the machine's: the sound there is of it, left and right.
    pub fn clock(&mut self) -> [i16; 2] {
        self.player.counted += RATE;
        if self.player.counted < self.player.clocks {
            if self.player.counted * 2 >= self.player.clocks
                && let Some(right) = self.player.link.right.take()
            {
                self.player.link.send(right, true);
            }
            return self.player.now;
        }
        self.player.counted -= self.player.clocks;
        let pair = if self.plays() { self.next_pair() } else { None };
        if self.player.link.on {
            let [left, right] = pair.unwrap_or_default();
            self.player.link.send(left, false);
            self.player.link.right = Some(right);
        }
        let volume = self.player.volume;
        let loud = |sample: i16, volume: u32| ((i32::from(sample) * volume.min(LOUDEST) as i32) >> 15) as i16;
        self.player.now = pair.map_or([0; 2], |[left, right]| [loud(left, volume >> 16), loud(right, volume & 0xFFFF)]);
        self.player.now
    }

    /// The next samples on the disc. None as it stops, at the end or because it can't be read.
    fn next_pair(&mut self) -> Option<[i16; 2]> {
        if self.player.at == SAMPLES {
            self.player.block += 1;
            self.player.at = 0;
        }
        if self.player.at == 0 {
            if self.player.block >= self.player.end {
                self.finish(Playing::Done);
                return None;
            }
            let block = self.player.block;
            let read = self.disc.as_mut().is_some_and(|disc| disc.sound(block, &mut self.player.samples));
            if !read {
                self.finish(Playing::Failed);
                return None;
            }
        }
        self.player.at += 1;
        Some(self.player.samples[self.player.at - 1])
    }

    fn play(&mut self, what: u32) {
        let blocks = self.disc.as_ref().map_or(0, Disc::blocks);
        let player = &mut self.player;
        match what {
            0 => {
                player.state = Playing::Not;
                player.now = [0; 2];
            }
            1 => {
                (player.block, player.end, player.at) = (player.from, player.to, 0);
                self.ended = false;
                if player.from < player.to && player.to <= blocks {
                    player.state = Playing::Yes;
                } else {
                    self.finish(Playing::Failed);
                }
            }
            2 if player.state == Playing::Yes => player.state = Playing::Paused,
            3 if player.state == Playing::Paused => player.state = Playing::Yes,
            _ => {}
        }
    }

    /// Where the track that's been chosen begins, and what it is.
    fn chosen(&self) -> (u32, u32) {
        let Some(disc) = &self.disc else { return (0, 0) };
        if self.chosen == END {
            return (disc.blocks(), 0);
        }
        let track = (self.chosen as usize).checked_sub(1).and_then(|n| disc.tracks.get(n));
        track.map_or((0, 0), |track| (track.block, if matches!(track.kind, Kind::Data { .. }) { 1 } else { 2 }))
    }

    pub fn register(&self, offset: u32) -> u32 {
        match offset & 0xFC {
            0 => u32::from_be_bytes(*b"CDRM"),
            4 => self.disc.as_ref().map_or(0, Disc::blocks),
            8 => u32::from(self.disc.is_some()) | u32::from(self.changed) << 1 | u32::from(self.ended) << 2 | u32::from(self.read) << 3,
            0x0C => self.changes,
            0x1C => if self.job.is_some() { READING } else { self.result },
            0x20 => u32::from(self.listening) | u32::from(self.listening_for_end) << 1 | u32::from(self.listening_for_read) << 2,
            0x24 => self.disc.as_ref().map_or(0, |disc| 1 << 16 | disc.tracks.len() as u32),
            0x28 => self.chosen().0,
            0x2C => self.chosen().1,
            0x30 => self.player.from,
            0x34 => self.player.to,
            0x38 => self.player.state as u32,
            0x3C => self.player.block,
            0x40 => self.player.volume,
            0x44 => u32::from(self.player.link.on),
            _ => 0,
        }
    }

    /// A longword written. True if what's been read is now to be moved, by `give`.
    pub fn set(&mut self, offset: u32, data: u32) -> bool {
        match offset & 0xFC {
            8 => {
                self.changed &= data & 2 == 0;
                self.ended &= data & 4 == 0;
                self.read &= data & 8 == 0;
            }
            0x10 => self.block = data,
            0x14 => self.count = data,
            0x18 => self.address = data,
            0x20 => (self.listening, self.listening_for_end, self.listening_for_read) = (data & 1 != 0, data & 2 != 0, data & 4 != 0),
            0x28 => self.chosen = data,
            0x30 => self.player.from = data,
            0x34 => self.player.to = data,
            0x38 => self.play(data),
            0x40 => self.player.volume = data,
            0x44 => self.player.link = Link { on: data & 1 != 0, ..self.player.link },
            0x1C if data == 0 => (self.job, self.result) = (None, 1),
            0x1C if data == 3 => return self.job.is_none() && self.result == THERE,
            0x1C if self.job.is_none() => {
                let Some(disc) = &self.disc else {
                    self.over(2);
                    return false;
                };
                let on_it = self.block.checked_add(self.count).is_some_and(|end| end <= disc.blocks());
                if !(on_it && (1..=MOST).contains(&self.count) && self.address & 3 == 0 && matches!(data, 1 | 2)) {
                    self.over(1);
                    return false;
                }
                self.held.clear();
                self.job = Some(Job { block: self.block, count: self.count, sound: data == 2, begun: false });
            }
            _ => {}
        }
        false
    }

    /// What's been read goes into memory, which is from the address asked for on. The processor's clocks it took.
    pub fn give(&mut self, memory: &mut [u32]) -> u32 {
        let place = memory.get_mut(..self.held.len());
        self.result = u32::from(place.is_none());
        if let Some(place) = place {
            place.copy_from_slice(&self.held);
        }
        BEGIN + self.held.len() as u32 * LONG
    }

    pub fn address(&self) -> u32 {
        self.address
    }

    /// The end of a read, whichever way it went.
    fn over(&mut self, result: u32) {
        (self.job, self.result) = (None, result);
        self.read |= self.listening_for_read;
    }

    /// Whether `step` has anything to do.
    #[inline(always)]
    pub fn reading(&self) -> bool {
        self.job.is_some()
    }

    /// The next block of what's being read, if it's come by now, in the bus's clocks.
    pub fn step(&mut self, now: u64) {
        let (Some(mut job), Some(disc)) = (self.job, self.disc.as_mut()) else { return };
        let each = u64::from(self.player.clocks) * 4 / SPEED;
        let playing = matches!(self.player.state, Playing::Yes | Playing::Paused);
        if !(job.sound && playing && job.block.abs_diff(self.player.block) <= NEAR) {
            if !job.begun {
                let ahead = now.saturating_sub(u64::from(MOST) * each);
                self.head.since = if self.head.next == Some(job.block) { self.head.since.max(ahead) } else { now };
                job.begun = true;
                self.job = Some(job);
            }
            if !self.fast && now < self.head.since + each {
                return;
            }
            self.head = Head { next: Some(job.block + 1), since: self.head.since + each };
        }
        let read = if job.sound {
            let mut samples = [[0; 2]; SAMPLES];
            let read = disc.sound(job.block, &mut samples);
            self.held.extend(samples.map(|[left, right]| u32::from(left as u16) << 16 | u32::from(right as u16)));
            read
        } else {
            let mut bytes = [0; BLOCK as usize];
            let read = disc.read(job.block, &mut bytes);
            self.held.extend(bytes.as_chunks::<4>().0.iter().map(|&four| u32::from_be_bytes(four)));
            read
        };
        (job.block, job.count) = (job.block + 1, job.count - 1);
        self.job = Some(job);
        if !read {
            self.over(1);
        } else if job.count == 0 {
            self.over(THERE);
        }
    }
}
