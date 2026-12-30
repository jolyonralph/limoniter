//! Agnus, the ECS one (8372A), and AA's Alice, which is the same with wider fetches of bitplanes and sprites, eight
//! bitplanes, and the beam as programmed: the beam, who has the chip bus at each clock, the copper, and the pointers to the
//! bitplanes and sprites, the blitter, and the turns Paula asks for: the disk's and the sound's.

pub(crate) mod blitter;
mod copper;

use crate::chip::{Chip, Set};
use crate::reg::{self, *};
use crate::paula::Turns;
use blitter::{Blitter, Turn};
use copper::Copper;

/// The last colour clock of a line, which has 227.
pub const LAST_CLOCK: u16 = 226;
/// Bitplanes aren't fetched before this clock of a line, nor a new unit begun after `FETCH_STOP`.
const FETCH_START: u16 = 0x18;
const FETCH_STOP: u16 = 0xD8;
const SPRITES_AT: u16 = 0x15;

/// What has the chip bus for a clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[derive(limoniter_kept::Kept)]
pub enum Owner {
    /// The processor may have it.
    #[default]
    Free,
    Refresh,
    Disk,
    Audio(u8),
    Bitplane(u8),
    Sprite(u8),
    Copper,
    Blitter,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Out {
    pub owner: Owner,
    /// The register the word on the bus is for.
    pub rga: u16,
    /// Where in chip RAM the word is, when `read`.
    pub address: u32,
    pub read: bool,
    /// The words read at once: more than one only for AA's bitplanes and sprites.
    pub words: u32,
    /// The blitter's word, to be written to `address`.
    pub write: Option<u16>,
    /// Paula's disk word is to be kept at `address`: `rga` has her put it on the bus.
    pub keep: bool,
    /// Pulsed on a frame's first clock, for Paula to interrupt the processor with.
    pub vertical_blank: bool,
    /// Pulsed the clock after a blit's last, for the same.
    pub blitter_done: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct In {
    pub rga: u16,
    pub data: u16,
    /// What Paula wants.
    pub turns: Turns,
    /// The processor is waiting for the bus.
    pub waiting: bool,
}

impl Default for In {
    fn default() -> In {
        In { rga: NONE, data: 0, turns: Turns { audio: [None; 4], disk: None }, waiting: false }
    }
}

/// A sprite's channel: its pointer and the lines it's on.
#[derive(Clone, Copy, Debug, Default)]
#[derive(limoniter_kept::Kept)]
struct Sprite {
    pointer: u32,
    start: u16,
    stop: u16,
    on: bool,
    /// On AA, its lines are each shown twice if FMODE lets any be.
    doubled: bool,
}

#[derive(Clone, Copy, Debug)]
#[derive(limoniter_kept::Kept)]
pub struct Agnus {
    /// What it's wired as, and what it counts as now, which ECS can change.
    wired_ntsc: bool,
    ntsc: bool,
    beamcon: u16,
    /// The programmed beam's last clock and line, and its vertical blank's end.
    total: [u16; 2],
    /// Where its horizontal blank ends and begins, in eighths of a clock, and where the vertical one begins.
    blank_end: u16,
    sides: [u16; 2],
    blank_start: u16,
    fmode: u16,
    set: Set,
    h: u16,
    v: u16,
    long_frame: bool,
    interlace: bool,
    dmacon: u16,
    bplcon0: u16,
    /// A genlock's fitted, whose sync the beam goes by.
    pub genlock: bool,
    diwstrt: u16,
    diwstop: u16,
    diwhigh: u16,
    ddfstrt: u16,
    ddfstop: u16,
    modulo: [i16; 2],
    pub(crate) planes: [u32; 8],
    /// The line is inside the display window.
    window: bool,
    /// Fetching bitplanes, and how far through its unit of eight clocks, or more on AA.
    fetching: bool,
    phase: u8,
    /// DDFSTOP has gone by, so the next unit is the last; and this is that one.
    stopping: bool,
    last: bool,
    sprites: [Sprite; 8],
    copper: Copper,
    blitter: Blitter,
    blitter_done: bool,
    turns: Turns,
    disk: u32,
    /// Each channel's sample (AUDxLC), and where in it it is.
    samples: [u32; 4],
    sounds: [u32; 4],
    /// The clocks the blitter has kept the processor waiting: after three it gives one up, unless told not to.
    kept_waiting: u8,
}

/// The plane each clock of a unit fetches, from 1; 0 is a clock left to others.
const LOW: [u8; 8] = [0, 4, 6, 2, 0, 3, 5, 1];
/// AA's, with its two more.
const EIGHT: [u8; 8] = [8, 4, 6, 2, 7, 3, 5, 1];
const HIGH: [u8; 8] = [4, 2, 3, 1, 4, 2, 3, 1];
const SUPER: [u8; 8] = [2, 1, 2, 1, 2, 1, 2, 1];

impl Agnus {
    pub fn new(ntsc: bool, set: Set) -> Agnus {
        Agnus {
            wired_ntsc: ntsc,
            ntsc,
            beamcon: 0,
            total: [LAST_CLOCK, 0],
            blank_end: 0,
            sides: [0; 2],
            blank_start: 0,
            fmode: 0,
            set,
            h: 0,
            v: 0,
            long_frame: true,
            interlace: false,
            dmacon: 0,
            bplcon0: 0,
            genlock: false,
            diwstrt: 0,
            diwstop: 0,
            diwhigh: 0,
            ddfstrt: 0,
            ddfstop: 0,
            modulo: [0; 2],
            planes: [0; 8],
            window: false,
            fetching: false,
            phase: 0,
            stopping: false,
            last: false,
            sprites: [Sprite::default(); 8],
            copper: Copper::default(),
            blitter: Blitter::default(),
            blitter_done: false,
            turns: Turns::default(),
            disk: 0,
            samples: [0; 4],
            sounds: [0; 4],
            kept_waiting: 0,
        }
    }

    /// As it's wired.
    pub fn wired_ntsc(&self) -> bool {
        self.wired_ntsc
    }

    /// The clocks in a line and the lines in this frame, if they're as a program set them and not a television's.
    pub fn programmed(&self) -> Option<(u16, u16)> {
        (self.beamcon & VARBEAMEN != 0).then(|| (self.last_clock() + 1, self.last_line() + 1))
    }

    /// What's shown of a programmed beam's picture: from which super-high pixel of its lines to which, and from which
    /// line to which.
    pub fn shown(&self) -> [u16; 4] {
        let (whole, lines) = ((self.last_clock() + 1) * 8, self.last_line() + 1);
        let [left, right] = self.sides;
        let across = if left < right && right <= whole { [left, right] } else if right < left && left < whole { [left, whole] } else { [0, whole] };
        let down = if self.beamcon & VARVBEN != 0 && self.blank_end < lines { [self.blank_end, if self.blank_start > self.blank_end { self.blank_start.min(lines) } else { lines }] } else { [0, lines] };
        [across[0], across[1], down[0], down[1]]
    }

    fn last_clock(&self) -> u16 {
        if self.beamcon & VARBEAMEN != 0 { self.total[0].clamp(32, LAST_CLOCK) } else { LAST_CLOCK }
    }

    pub fn set(&self) -> Set {
        self.set
    }

    /// If the picture is interlaced, whether this is the long frame, whose lines are the upper of each pair.
    pub fn interlaced(&self) -> Option<bool> {
        self.interlace.then_some(self.long_frame)
    }

    /// Where a disk word goes, and on to the next.
    pub fn next_disk_word(&mut self) -> u32 {
        let at = self.disk;
        self.disk = (self.disk + 2) & 0x1F_FFFE;
        at
    }

    /// The beam: the line, and the colour clock along it.
    pub fn beam(&self) -> (u16, u16) {
        (self.v, self.h)
    }

    /// What it's doing, for a debugger.
    pub fn now(&self) -> crate::debug::Chips {
        let shown = self.plane_count();
        crate::debug::Chips { beam: (self.v, self.h), copper: self.copper.now(), lists: self.copper.lists.to_vec(), blitting: self.blitter.busy, shown, planes: self.planes.iter().take(usize::from(shown)).copied().collect(), ..Default::default() }
    }

    /// What it puts on the data bus when one of its registers is read.
    pub fn read(&self, rga: u16) -> Option<u16> {
        match rga {
            DMACONR => Some(self.dmacon | u16::from(self.blitter.busy) << 14 | u16::from(self.blitter.zero) << 13),
            VPOSR => Some(u16::from(self.long_frame) << 15 | if self.ntsc { 0x1000 } else { 0 } | [0, 0x2000, 0x2200][self.set as usize] | self.v >> 8),
            // With ERSY the beam waits at the line's end for a genlock's sync, and if there's none it stands still, which
            // is how Kickstart finds that out. Only what's read does here, so the picture goes on.
            VHPOSR => Some(self.v << 8 | if self.bplcon0 & ERSY != 0 && !self.genlock { 226 } else { self.h & 0xFF }),
            _ => None,
        }
    }

    fn enabled(&self, channel: u16) -> bool {
        self.dmacon & (DMAEN | channel) == DMAEN | channel
    }

    /// The first line after the vertical blank, where the sprites' first control words are fetched.
    fn first_line(&self) -> u16 {
        if self.beamcon & VARVBEN != 0 {
            return self.blank_end;
        }
        if self.ntsc { 20 } else { 25 }
    }

    fn last_line(&self) -> u16 {
        if self.beamcon & VARBEAMEN != 0 {
            return self.total[1] + u16::from(self.interlace && self.long_frame);
        }
        (if self.ntsc { 261 } else { 311 }) + u16::from(self.long_frame)
    }

    /// The window's first line and the one after its last: DIWHIGH's bits once it has been written, and before that
    /// the older chips' rule for the ninth bit, that a stop below 128 is past 256.
    fn window_lines(&self) -> (u16, u16) {
        let (start, stop) = (self.diwstrt >> 8, self.diwstop >> 8);
        if self.diwhigh & WRITTEN != 0 {
            (start | (self.diwhigh & 7) << 8, stop | (self.diwhigh >> 8 & 7) << 8)
        } else {
            (start, stop | (!stop & 0x80) << 1)
        }
    }

    /// Whether bitplane fetching runs in this clock, how far through its unit it is and whether that's the last.
    fn fetch(&self) -> Option<(u8, bool)> {
        let (start, stop) = if self.beamcon & HARDDIS != 0 { (0, LAST_CLOCK) } else { (FETCH_START, FETCH_STOP) };
        if self.fetching {
            // DDFSTOP on a unit's first clock makes that unit the last.
            let last = if self.phase == 0 { self.stopping || self.h == self.ddfstop || self.h >= stop } else { self.last };
            Some((self.phase, last))
        } else {
            let starts = self.h == self.ddfstrt && (start..stop).contains(&self.h);
            (starts && self.window && self.enabled(BPLEN)).then_some((0, self.h == self.ddfstop))
        }
    }

    fn plane(&self) -> u8 {
        let Some((phase, _)) = self.fetch() else { return 0 };
        if !self.enabled(BPLEN) || !self.window {
            return 0;
        }
        // On AA a wide enough fetch leaves the rest of its unit to others.
        let order = match self.block() {
            2 => &SUPER,
            4 => &HIGH,
            _ if self.set == Set::Aa => &EIGHT,
            _ => &LOW,
        };
        let plane = order.get(usize::from(phase)).copied().unwrap_or(0);
        if plane <= self.plane_count() { plane } else { 0 }
    }

    fn plane_count(&self) -> u8 {
        if self.set == Set::Aa { reg::planes_aa(self.bplcon0, self.fmode) } else { reg::planes(self.bplcon0) }
    }

    /// The clocks in which each plane is fetched once: as many as its words take to be shown.
    fn block(&self) -> u8 {
        ((8 * reg::words(self.fmode)) >> reg::finer(self.bplcon0)) as u8
    }

    /// The sprite whose turn this clock is, and which of its two.
    fn sprite_turn(&self) -> Option<(usize, usize)> {
        let along = self.h.checked_sub(SPRITES_AT)?;
        (along < 32 && along & 1 == 0).then_some((usize::from(along >> 2), usize::from(along >> 1 & 1)))
    }

    /// Whether a sprite's two words on this line are its control words (rather than its picture), if it has any.
    fn sprite_wants(&self, sprite: &Sprite) -> Option<bool> {
        if !self.enabled(SPREN) || self.v < self.first_line() {
            None
        } else if self.v == self.first_line() || self.v == sprite.stop {
            Some(true)
        } else {
            (sprite.on || self.v == sprite.start).then_some(false)
        }
    }

    fn strobe(&self) -> u16 {
        if self.v < self.first_line() { STRVBL } else { STRHOR }
    }
}

/// Kept in DIWHIGH's unused top bit: it has been written since DIWSTRT or DIWSTOP was.
const WRITTEN: u16 = 1 << 15;

fn high(pointer: &mut u32, data: u16) {
    *pointer = *pointer & 0xFFFF | u32::from(data & 0x1F) << 16;
}

fn low(pointer: &mut u32, data: u16) {
    *pointer = *pointer & 0xFFFF_0000 | u32::from(data & 0xFFFE);
}

impl Chip for Agnus {
    type In = In;
    type Out = Out;

    fn out(&self) -> Out {
        let vertical_blank = self.v == 0 && self.h == 0;
        let none = Out { owner: Owner::Free, rga: NONE, address: 0, read: false, words: 1, write: None, keep: false, vertical_blank, blitter_done: self.blitter_done };
        // Refresh always has its turns, the first carrying the line's strobe.
        match self.h {
            1 => return Out { owner: Owner::Refresh, rga: self.strobe(), ..none },
            3 | 5 => return Out { owner: Owner::Refresh, ..none },
            h if h == self.last_clock() => return Out { owner: Owner::Refresh, ..none },
            7 | 9 | 11 if self.enabled(DSKEN) => match self.turns.disk {
                Some(true) => return Out { owner: Owner::Disk, rga: DSKDAT, address: self.disk, read: true, ..none },
                Some(false) => return Out { owner: Owner::Disk, rga: DSKDATR, address: self.disk, keep: true, ..none },
                None => {}
            },
            13 | 15 | 17 | 19 => {
                let n = usize::from(self.h - 13) / 2;
                if let Some(restart) = self.turns.audio[n].filter(|_| self.enabled(1 << n)) {
                    let address = if restart { self.samples[n] } else { self.sounds[n] };
                    return Out { owner: Owner::Audio(n as u8), rga: AUD + n as u16 * 16 + 10, address, read: true, ..none };
                }
            }
            _ => {}
        }
        let plane = self.plane();
        if plane > 0 {
            let (i, words) = (plane - 1, reg::words(self.fmode));
            return Out { owner: Owner::Bitplane(i), rga: BPL1DAT + u16::from(i) * 2, address: self.planes[usize::from(i)] & !(words * 2 - 1), read: true, words, ..none };
        }
        if let Some((n, half)) = self.sprite_turn()
            && let Some(control) = self.sprite_wants(&self.sprites[n])
        {
            let words = reg::words(self.fmode >> 2);
            // SPRxPOS and SPRxCTL, or SPRxDATA and SPRxDATB.
            let rga = SPR + n as u16 * 8 + if control { 0 } else { 4 } + half as u16 * 2;
            return Out { owner: Owner::Sprite(n as u8), rga, address: self.sprites[n].pointer & !(words * 2 - 1), read: true, words, ..none };
        }
        if self.h & 1 == 0 && self.enabled(COPEN)
            && let Some((rga, address)) = self.copper.wants()
        {
            return Out { owner: Owner::Copper, rga, address, read: true, ..none };
        }
        if self.enabled(BLTEN) && self.kept_waiting < 3 {
            match self.blitter.wants() {
                None | Some(Turn::Inside) => {}
                Some(Turn::D) => {
                    return Out { owner: Owner::Blitter, address: self.blitter.pointers[3], write: Some(self.blitter.output()), ..none };
                }
                Some(turn) => return Out { owner: Owner::Blitter, address: self.blitter.pointers[turn as usize], read: true, ..none },
            }
        }
        none
    }

    fn clock(&mut self, pins: &In) {
        let out = self.out();
        self.clock_from(pins, out);
    }
}

impl Agnus {
    /// A clock, by whoever has just looked at its pins and has no need to work them out again.
    #[inline]
    pub(crate) fn clock_from(&mut self, pins: &In, out: Out) {
        match out.owner {
            Owner::Bitplane(i) => {
                // The modulo is added with the plane's last word of the line.
                let i = usize::from(i);
                let words_left = self.phase + self.block() < 8;
                let ends = self.fetch().is_some_and(|(_, last)| last) && !words_left;
                // With its lines doubled, one modulo is for those that are to be seen again, and the other for the rest.
                let which = if self.fmode & BSCAN2 != 0 { usize::from((self.v ^ self.diwstrt >> 8) & 1) } else { i & 1 };
                let modulo = if ends { i32::from(self.modulo[which]) } else { 0 };
                self.planes[i] = self.planes[i].wrapping_add_signed(2 * out.words as i32 + modulo) & 0x1F_FFFE;
            }
            Owner::Sprite(n) => {
                // A sprite whose lines are doubled goes back over the first of each two.
                let again = self.fmode & SSCAN2 != 0 && (self.h - SPRITES_AT) & 2 != 0;
                let sprite = &mut self.sprites[usize::from(n)];
                let by = 2 * out.words;
                let again = again && sprite.on && sprite.doubled && (self.v ^ sprite.start) & 1 == 0 && self.v != sprite.stop;
                sprite.pointer = if again { sprite.pointer.wrapping_sub(by) } else { sprite.pointer + by } & 0x1F_FFFE;
            }
            Owner::Disk => self.disk = (self.disk + 2) & 0x1F_FFFE,
            Owner::Audio(n) => self.sounds[usize::from(n)] = (out.address + 2) & 0x1F_FFFE,
            _ => {}
        }
        self.turns = pins.turns;
        // The copper's even clocks, used or not: one that the display has keeps it waiting. The blitter only has those the
        // copper didn't want, so it never does: the copper goes on looking for the beam meanwhile.
        if self.h & 1 == 0 && self.enabled(COPEN) && matches!(out.owner, Owner::Copper | Owner::Free | Owner::Blitter) {
            self.copper.clock(self.v, self.h, out.owner == Owner::Copper, pins.data, self.blitter.busy);
        }
        // The blitter's turn, with the bus or inside. A clock given up to the processor isn't one.
        let given = self.kept_waiting >= 3;
        self.blitter_done = self.enabled(BLTEN) && !given && matches!(out.owner, Owner::Blitter | Owner::Free) && self.blitter.clock(pins.data);
        self.kept_waiting = if !pins.waiting || self.dmacon & BLTPRI != 0 || out.owner == Owner::Free {
            0
        } else {
            self.kept_waiting + u8::from(out.owner == Owner::Blitter)
        };
        // How far bitplane fetching has got.
        match self.fetch() {
            Some((phase, last)) if phase + 1 >= self.block().max(8) => {
                self.fetching = !last;
                self.phase = 0;
            }
            Some((phase, last)) => {
                self.fetching = true;
                self.phase = phase + 1;
                self.last = last;
            }
            None => {}
        }
        if self.h == self.ddfstop && self.fetching {
            self.stopping = true;
        }
        if self.h >= self.last_clock() {
            self.h = 0;
            self.fetching = false;
            self.phase = 0;
            self.stopping = false;
            self.v += 1;
            if self.v > self.last_line() {
                self.v = 0;
                self.long_frame = !self.interlace || !self.long_frame;
                self.copper.jump(0);
            }
            let (start, stop) = self.window_lines();
            // The top of the frame shuts it, unless it's to open right there.
            if self.v == stop {
                self.window = false;
            } else if self.v == start {
                self.window = true;
            } else if self.v == 0 {
                self.window = false;
            }
            // None of them starts before the blank's over: what's left from the frame before can say so, by accident.
            let first = self.first_line();
            for sprite in &mut self.sprites {
                if self.v == sprite.stop || self.v <= first {
                    sprite.on = false;
                } else if self.v == sprite.start {
                    sprite.on = true;
                }
            }
        } else {
            self.h += 1;
        }
        self.write(pins.rga, pins.data);
    }
}

impl Agnus {
    /// A register written, whoever wrote it.
    fn write(&mut self, rga: u16, data: u16) {
        // What ECS added isn't in the older chip.
        if self.set == Set::Ocs && matches!(rga, DIWHIGH | BLTCON0L | BLTSIZV | BLTSIZH | HTOTAL | VTOTAL | VBSTRT | VBSTOP | HBSTRT | HBSTOP | BEAMCON0) {
            return;
        }
        let data = if self.set == Set::Ocs && rga == BPLCON0 { data & !SHRES } else { data };
        match rga {
            VPOSW => {
                self.long_frame = data & 0x8000 != 0;
                self.v = self.v & 0xFF | (data & if self.set == Set::Ocs { 1 } else { 7 }) << 8;
            }
            VHPOSW => {
                self.v = self.v & 0x700 | data >> 8;
                self.h = (data & 0xFF).min(LAST_CLOCK);
            }
            DSKPTH => high(&mut self.disk, data),
            DSKPTL => low(&mut self.disk, data),
            0x0A0..=0x0DE => match rga & 14 {
                0 => high(&mut self.samples[usize::from((rga - AUD) >> 4)], data),
                2 => low(&mut self.samples[usize::from((rga - AUD) >> 4)], data),
                _ => {}
            },
            COPCON => self.copper.danger = data & 2 != 0,
            COP1LCH => high(&mut self.copper.lists[0], data),
            COP1LCL => low(&mut self.copper.lists[0], data),
            COP2LCH => high(&mut self.copper.lists[1], data),
            COP2LCL => low(&mut self.copper.lists[1], data),
            COPJMP1 => self.copper.jump(0),
            COPJMP2 => self.copper.jump(1),
            DIWSTRT | DIWSTOP => {
                self.diwhigh &= !WRITTEN;
                if rga == DIWSTRT { self.diwstrt = data } else { self.diwstop = data }
            }
            DIWHIGH => self.diwhigh = data | WRITTEN,
            FMODE if self.set == Set::Aa => self.fmode = data,
            HTOTAL => self.total[0] = data & 0xFF,
            VTOTAL => self.total[1] = data & 0x7FF,
            VBSTOP => self.blank_end = data & 0x7FF,
            VBSTRT => self.blank_start = data & 0x7FF,
            HBSTOP => self.sides[0] = (data & 0xFF) << 3 | data >> 8 & 7,
            HBSTRT => self.sides[1] = (data & 0xFF) << 3 | data >> 8 & 7,
            BEAMCON0 => (self.beamcon, self.ntsc) = (data, data & PAL == 0),
            DDFSTRT => self.ddfstrt = data & 0xFC,
            DDFSTOP => self.ddfstop = data & 0xFC,
            DMACON => {
                let bits = data & 0x07FF;
                self.dmacon = if data & SETCLR != 0 { self.dmacon | bits } else { self.dmacon & !bits };
            }
            BPLCON0 => {
                self.bplcon0 = data;
                self.interlace = data & 4 != 0;
            }
            BPL1MOD => self.modulo[0] = (data & 0xFFFE) as i16,
            BPL2MOD => self.modulo[1] = (data & 0xFFFE) as i16,
            0x0F8..=0x0FE if self.set != Set::Aa => {}
            0x0E0..=0x0FE => {
                let pointer = &mut self.planes[usize::from((rga - BPLPT) >> 2)];
                if rga & 2 == 0 { high(pointer, data) } else { low(pointer, data) }
            }
            0x120..=0x13E => {
                let pointer = &mut self.sprites[usize::from((rga - SPRPT) >> 2)].pointer;
                if rga & 2 == 0 { high(pointer, data) } else { low(pointer, data) }
            }
            // A sprite's control words, which Agnus takes the lines from and Denise the rest.
            0x140..=0x17E => {
                let sprite = &mut self.sprites[usize::from((rga - SPR) >> 3)];
                match rga & 6 {
                    0 => {
                        sprite.start = sprite.start & 0x300 | data >> 8;
                        sprite.doubled = data & 0x80 != 0;
                    }
                    2 => {
                        sprite.start = sprite.start & 0xFF | (data & 4) << 6;
                        sprite.stop = data >> 8 | (data & 2) << 7;
                        if self.set != Set::Ocs {
                            sprite.start |= (data & 0x40) << 3;
                            sprite.stop |= (data & 0x20) << 4;
                        }
                    }
                    _ => {}
                }
            }
            _ => self.blitter.write(rga, data),
        }
    }
}
