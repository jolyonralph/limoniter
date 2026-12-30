//! Andrea (1204): the beam, who has the bus in each cycle, and the addresses of everything the chips fetch. The
//! beam counts pixels and the bus its own clock, so she has two sides here: `out` and `clock` for a bus cycle, and
//! `beam_on` for the pixels that went by in it.

mod blitter;
mod copper;

use super::mary::Turns;
use super::monica::ddf;
use super::reg::*;
use crate::reg::*;
use blitter::Blitter;
use copper::Copper;

/// BUSCLKs in a bus cycle, and in one that carries a burst of four longwords.
pub const CYCLE: u32 = 4;
pub const BURST: u32 = 7;
/// BUSCLKs between refreshes: 15.6 microseconds.
const REFRESH: u32 = 224;
/// The bytes of a row of video RAM, which its serial side takes at once.
const ROW: u32 = 2048;
/// The pixel of a line at which registers held for it are taken up.
const LATCH: u16 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Owner {
    #[default]
    Free,
    Processor,
    Refresh,
    Interrupt,
    Disk,
    Audio(u8),
    Sprite(u8),
    /// A plane, or one of the hybrid kind's three.
    Graphics(u8),
    Overlay,
    Copper,
    Blitter,
}

/// The overlay's fetches, which go to Monica as she shows the line, 128 pixels at a time.
#[derive(Clone, Copy, Debug, Default)]
#[derive(limoniter_kept::Kept)]
struct Overlay {
    due: bool,
    /// How many more the line has, and where the beam is to be for the next.
    left: u8,
    next: u16,
    /// Where the row began, for lines that are sent again.
    row: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[derive(limoniter_kept::Kept)]
pub enum Way {
    /// No memory in it.
    #[default]
    None,
    Read,
    Write,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Out {
    pub owner: Owner,
    /// The register the data is for.
    pub rga: u16,
    pub address: u32,
    pub way: Way,
    /// Longwords, or none for one word. Four of them are a burst; graphics may have many, by the RAM's serial side.
    pub longs: u16,
    /// What she writes herself: the blitter's, or an interrupt's bits.
    pub data: [u32; 4],
}

impl Out {
    pub fn busclks(&self) -> u32 {
        if self.longs > 1 && !matches!(self.owner, Owner::Graphics(_)) { BURST } else { CYCLE }
    }
}

#[derive(Clone, Copy, Debug, Default)]
#[derive(limoniter_kept::Kept)]
struct Sprite {
    pointer: u32,
    start: u16,
    stop: u16,
    on: bool,
    /// Longwords in a row of each plane, from SPRxPOSX.
    longs: u8,
    /// Fetches left on this line, and whether they're for its control words.
    due: u8,
    control: bool,
}

/// What Linda is to show next: the line just fetched, the one she has again (repeated, or the rest of a packed one's
/// four), or nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[derive(limoniter_kept::Kept)]
pub enum Show {
    New,
    Same,
    #[default]
    Nothing,
}

/// A line's fetch.
#[derive(Clone, Copy, Debug, Default)]
#[derive(limoniter_kept::Kept)]
struct Fetch {
    mode: Mode,
    /// Words of each plane, and the longwords of this one that have come.
    words: u16,
    done: u16,
    /// Planes left, the one going on included.
    left: u8,
    /// BUSCLKs that the RAM's serial side has still to go for what it has.
    shifting: u32,
}

/// Things that happen at a pixel, counted from where the pixels given began.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[derive(limoniter_kept::Kept)]
pub struct Events {
    pub line: Option<u32>,
    pub latch: Option<u32>,
    /// The fetch of a line has begun: its kind, planes and pixels, for Linda.
    pub fetch: Option<(Mode, u8, u32)>,
    pub frame: bool,
}

#[derive(Clone, Copy, Debug)]
#[derive(limoniter_kept::Kept)]
pub struct Andrea {
    pub ntsc: bool,
    h: u16,
    /// The line of the picture being sent, and the line programs see, which differ when a picture is made to fill a
    /// finer screen by sending each line more than once.
    raster: u16,
    v: u16,
    repeated: u8,
    long_frame: bool,
    long_line: bool,
    dmacon: u16,
    dmaconx: u32,
    beamcon: u16,
    htotal: u16,
    hblank: [u16; 2],
    vtotal: u16,
    vblank: [u16; 2],
    bplcon0: u16,
    /// A genlock's fitted, whose sync the beam goes by.
    pub genlock: bool,
    bplcon3: u16,
    diwstrt: u16,
    diwstop: u16,
    window: bool,
    /// Lines since the window opened, for the packed kinds.
    row: u8,
    ddf: [u16; 2],
    modulo: [i16; 2],
    pub(crate) planes: [u32; 16],
    fetch: Fetch,
    /// What this line has fetched; and for the line being shown, that and its window and row.
    show: Show,
    shown: (Show, bool, u8),
    sprites: [Sprite; 8],
    overlay: Overlay,
    copper: Copper,
    blitter: Blitter,
    disk: u32,
    /// Where the disk's next sector is to go.
    disk_next: u32,
    samples: [u32; 8],
    sounds: [u32; 8],
    turns: Turns,
    refresh: u32,
    /// Interrupts to be put in Mary's register, by a cycle of their own.
    interrupts: u32,
    /// Cycles the copper may use without COPPRI.
    odd: bool,
    /// The blitter had the last cycle that it and the processor both wanted.
    blitter_last: bool,
    pub general: u32,
    pub attributes: u32,
    frame_begun: bool,
}

impl Andrea {
    pub fn new(ntsc: bool) -> Andrea {
        Andrea {
            ntsc,
            h: 0,
            raster: 0,
            v: 0,
            repeated: 0,
            long_frame: true,
            long_line: false,
            dmacon: 0,
            dmaconx: PROPRI,
            beamcon: 0,
            htotal: 909,
            hblank: [0; 2],
            vtotal: 312,
            vblank: [0, 0],
            bplcon0: 0,
            genlock: false,
            bplcon3: 0,
            diwstrt: 0,
            diwstop: 0,
            window: false,
            row: 0,
            ddf: [0; 2],
            modulo: [0; 2],
            planes: [0; 16],
            fetch: Fetch::default(),
            show: Show::Nothing,
            shown: (Show::Nothing, false, 0),
            sprites: [Sprite { longs: 1, ..Sprite::default() }; 8],
            overlay: Overlay::default(),
            copper: Copper::default(),
            blitter: Blitter::default(),
            disk: 0,
            disk_next: 0,
            samples: [0; 8],
            sounds: [0; 8],
            turns: Turns::default(),
            refresh: 0,
            interrupts: 0,
            odd: false,
            blitter_last: false,
            general: 0,
            attributes: 0,
            frame_begun: false,
        }
    }

    /// The reset line: with BEAMLCK set, what drives the monitor stays.
    pub fn reset(&mut self) {
        let old = *self;
        *self = Andrea { planes: [0; 16], attributes: old.attributes, ..Andrea::new(old.ntsc) };
        if old.beamcon & BEAMLCK != 0 {
            (self.beamcon, self.htotal, self.hblank, self.vtotal, self.vblank) = (old.beamcon, old.htotal, old.hblank, old.vtotal, old.vblank);
            (self.h, self.raster) = (old.h, old.raster);
        }
    }

    /// The line and pixel, as programs see them.
    pub fn beam(&self) -> (u16, u16) {
        (self.v, self.h)
    }

    /// What it's doing, for a debugger.
    pub fn now(&self) -> crate::debug::Chips {
        let shown = plane_count(self.bplcon0);
        crate::debug::Chips {
            beam: (self.v, self.h),
            raster: Some(self.raster),
            copper: self.copper.now(self.long(COPEN)),
            lists: [&self.copper.lists[..], &[self.copper.after_blit]].concat(),
            blitting: self.blitter.busy(),
            shown,
            mode: Mode::of(self.bplcon0, self.bplcon3),
            planes: self.planes.iter().take(usize::from(shown)).copied().collect(),
        }
    }

    /// The line of the picture being sent.
    pub fn raster(&self) -> u16 {
        self.raster
    }

    /// Where the picture may show, as the blanking has it: the first pixel and line, and those after the last.
    pub fn visible(&self) -> ([u16; 2], [u16; 2]) {
        ([self.hblank[1], self.vblank[1]], [self.htotal + 1 + self.hblank[0], self.vtotal + 1 + self.vblank[0]])
    }

    /// Interlaced, and if so whether this is the frame with the upper lines.
    pub fn interlaced(&self) -> Option<bool> {
        (self.bplcon0 & 4 != 0).then_some(self.long_frame)
    }

    /// Pixels in a line, and lines in a frame.
    pub fn size(&self) -> (u32, u32) {
        (u32::from(self.htotal) + 1, u32::from(self.last_line()) + 1)
    }

    /// Which of the clock generator's rates is asked for.
    pub fn pixel_clock(&self) -> usize {
        if self.bplcon0 & ENBPLCN3 != 0 { usize::from(self.bplcon3 >> 9 & 7) } else { 0 }
    }

    /// Nothing is to be shown: no monitor is set up, or the beam is going back up.
    pub fn black(&self) -> bool {
        self.beamcon & BEAMEN == 0 || self.raster < self.vblank[1]
    }

    fn enabled(&self, channel: u16) -> bool {
        self.dmacon & (DMAEN | channel) == DMAEN | channel
    }

    /// The channel's DMA, and by longwords.
    fn long(&self, channel: u16) -> bool {
        self.dmaconx & u32::from(channel) != 0
    }

    fn last_line(&self) -> u16 {
        // Two interlaced frames of a television come to an odd number of lines: one has a line fewer.
        let short = self.beamcon & (NTSC | PAL) != 0 && self.bplcon0 & 4 != 0 && !self.long_frame;
        self.vtotal - u16::from(short)
    }

    /// Where the beam is said to be along its line. With ERSY it waits at the line's end for a genlock's sync, and if
    /// there's none it stands still, which is how Kickstart finds that out. (Chosen: it's only said to, so the picture
    /// goes on.)
    fn across(&self) -> u16 {
        if self.bplcon0 & ERSY != 0 && !self.genlock { self.htotal } else { self.h }
    }

    fn new_modes(&self) -> bool {
        self.bplcon0 & ENBPLCN3 != 0
    }

    /// Times each line is sent.
    fn repeats(&self) -> u8 {
        if self.new_modes() && self.bplcon3 & LINERPTEN != 0 { 4 - (self.bplcon3 >> 7 & 3) as u8 } else { 1 }
    }

    pub fn read(&mut self, rga: u16) -> Option<u32> {
        let long = |v: u16, h: u16| u32::from(v) << 16 | u32::from(h);
        Some(match rga {
            DMACONR => u32::from(self.dmacon | u16::from(self.blitter.busy()) << 14 | u16::from(self.blitter.zero()) << 13),
            DMACONRX => self.dmaconx & 0x01FF_98BF | u32::from(self.dmacon & (BLTPRI | DMAEN | BPLEN | BLTEN)) | u32::from(self.blitter.busy()) << 14 | u32::from(self.blitter.zero()) << 13,
            // A single system is $40, and the bit below that says NTSC, as the older ones have it.
            VPOSR => u32::from(self.long_frame) << 15 | 0x4000 | u32::from(self.ntsc) << 12 | u32::from(self.long_line && self.ntsc) << 7 | u32::from(self.v >> 8),
            VHPOSR => u32::from(self.v << 8 | self.across() >> 2 & 0xFF),
            VHPOSRX => long(self.v, self.across()),
            VPPOSRN => long(self.raster, self.across()),
            COINTRER => self.copper.enabled(),
            GENERALR => self.general,
            RAMATRN => self.attributes,
            PRITEST => self.dmaconx & (PROPRI | u32::from(BLTPRI)),
            BLTPATRNR => self.blitter.pattern(),
            _ => return None,
        })
    }

    pub fn next_disk_word(&mut self) -> u32 {
        let at = self.disk;
        self.disk += 2;
        at
    }

    /// Who has this cycle and for what. `wanted` is whether the processor asks for it, and `urgent` that what it asks
    /// for is PRITEST or PRISET, which go before the blitter whatever they say.
    pub fn out(&self, wanted: bool, urgent: bool) -> Out {
        let none = Out { rga: NONE, ..Out::default() };
        if self.overlay.due {
            // It can't wait for anything.
            return Out { owner: Owner::Overlay, rga: BPLOVRDAT, address: self.planes[1] & !15, way: Way::Read, longs: 4, ..none };
        }
        if self.refresh >= REFRESH {
            return Out { owner: Owner::Refresh, ..none };
        }
        if self.interrupts != 0 {
            return Out { owner: Owner::Interrupt, rga: INTREQX, data: [SETCLRX | self.interrupts; 4], ..none };
        }
        if self.enabled(DSKEN) && let Some(write) = self.turns.disk {
            let (rga, way) = if write { (DSKDAT, Way::Read) } else { (DSKDATR, Way::Write) };
            return Out { owner: Owner::Disk, rga, address: self.disk, way, ..none };
        }
        if self.enabled(DSKEN) && self.long(DSKEN) && let Some(next) = self.turns.digital {
            return Out { owner: Owner::Disk, rga: DSKDATRX, address: if next { self.disk_next } else { self.disk } & !3, way: Way::Write, longs: 1, ..none };
        }
        if let Some((n, (restart, long))) = self.turns.audio.iter().enumerate().find_map(|(n, turn)| turn.map(|turn| (n, turn))) {
            let address = if restart { self.samples[n] } else { self.sounds[n] };
            let rga = match (n, long) {
                (0..4, false) => AUD + n as u16 * 16 + 10,
                (0..4, true) => AUDX + n as u16 * 24 + 16,
                (_, false) => AUD4DAT + (n as u16 - 4) * 2,
                (_, true) => AUDN + (n as u16 - 4) * 24 + 16,
            };
            return Out { owner: Owner::Audio(n as u8), rga, address, way: Way::Read, longs: u16::from(long), ..none };
        }
        if let Some(out) = self.sprite(0) {
            return out;
        }
        if self.fetch.left > 0 && self.fetch.shifting == 0 {
            let plane = self.fetching();
            let address = (self.planes[plane] & !3) + u32::from(self.fetch.done) * 4;
            let longs = (self.fetch_longs(plane) - self.fetch.done).min(((ROW - address % ROW) / 4) as u16);
            return Out { owner: Owner::Graphics(plane as u8), address, way: Way::Read, longs, ..none };
        }
        if let Some(out) = (1..8).find_map(|n| self.sprite(n)) {
            return out;
        }
        if (self.odd || self.copper.priority) && let Some((rga, address, long)) = self.copper_wants() {
            return Out { owner: Owner::Copper, rga, address, way: Way::Read, longs: u16::from(long), ..none };
        }
        let blit = if self.enabled(BLTEN) { self.blitter.wants() } else { None };
        let processor = wanted
            && (blit.is_none() || urgent || {
                let (first, last) = (self.dmaconx & PROPRI != 0, self.dmaconx & u32::from(BLTPRI) != 0);
                !last && (first || self.blitter_last)
            });
        if processor {
            return Out { owner: Owner::Processor, ..none };
        }
        match blit {
            Some(turn) => {
                let way = if turn.write { Way::Write } else { Way::Read };
                Out { owner: Owner::Blitter, address: turn.address, way, longs: u16::from(turn.longs), data: self.blitter.output(), ..none }
            }
            None => none,
        }
    }

    fn copper_wants(&self) -> Option<(u16, u32, bool)> {
        if self.enabled(COPEN) || self.dmacon & DMAEN != 0 && self.long(COPEN) { self.copper.wants(self.long(COPEN)) } else { None }
    }

    fn sprite(&self, n: usize) -> Option<Out> {
        let sprite = &self.sprites[n];
        if sprite.due == 0 {
            return None;
        }
        let long = self.long(SPREN);
        // The first of two fetches is POS or DATA, the second CTL or DATB; one burst has both of a 64-bit one.
        let second = sprite.due == 1 && !(long && sprite.longs == 2);
        let n16 = n as u16;
        let rga = match (long, sprite.control) {
            (false, control) => SPR + n16 * 8 + if control { 0 } else { 4 } + u16::from(second) * 2,
            (true, true) => SPRPOSX + n16 * 8 + u16::from(second) * 4,
            (true, false) => SPRDATX + n16 * 8 + u16::from(second) * 4,
        };
        let longs = if !long { 0 } else if sprite.longs == 1 { 1 } else { 4 };
        Some(Out { owner: Owner::Sprite(n as u8), rga, address: sprite.pointer, way: Way::Read, longs, data: [0; 4] })
    }

    /// Longwords in each plane of a sprite's row, for the board to share out a burst by.
    pub fn sprite_longs(&self, n: u8) -> usize {
        usize::from(self.sprites[usize::from(n)].longs)
    }

    /// The pointer of the plane being fetched. The hybrid kind's red, green and blue are bitplanes 5's, 3's and 1's.
    fn fetching(&self) -> usize {
        let left = usize::from(self.fetch.left) - 1;
        if self.fetch.mode == Mode::Hybrid { left * 2 } else { left }
    }

    /// A plane's longwords: one that starts half way through one may need another.
    fn fetch_longs(&self, plane: usize) -> u16 {
        (self.fetch.words + (self.planes[plane] >> 1 & 1) as u16).div_ceil(2)
    }

    /// Where in the line what she's fetching now goes: the plane or colour, the longword, and whether the plane
    /// starts at a longword's second half.
    pub fn linda(&self) -> (usize, usize, bool) {
        let plane = self.fetching();
        let place = if self.fetch.mode == Mode::Hybrid { plane / 2 } else { plane };
        (place, usize::from(self.fetch.done), self.planes[plane] & 2 != 0)
    }

    /// At the latch, what's to be shown on this line: what Linda does, whether the window is open, and which of its
    /// four lines for the packed kinds. Nothing for a line that's sent again, which goes on as it was.
    pub fn shown(&self) -> Option<(Show, bool, usize)> {
        (self.repeated == 0).then_some((self.shown.0, self.shown.1, usize::from(self.shown.2)))
    }

    /// A sprite's lines, which come in the same burst as its control longword.
    pub fn sprite_position(&mut self, rga: u16, data: u32) {
        self.write(rga, data);
    }

    /// The end of a bus cycle: what it was, the data that came by it, and the register written with what.
    pub fn clock(&mut self, out: &Out, data: &[u32; 4], rga: u16, written: u32, turns: Turns) {
        let busclks = out.busclks();
        self.refresh += busclks;
        self.fetch.shifting = self.fetch.shifting.saturating_sub(busclks);
        self.frame_begun = false;
        match out.owner {
            Owner::Refresh => self.refresh -= REFRESH,
            Owner::Interrupt => self.interrupts = 0,
            Owner::Overlay => {
                self.overlay.due = false;
                self.planes[1] = self.planes[1].wrapping_add(16);
            }
            Owner::Disk => self.disk = out.address + if out.longs == 0 { 2 } else { 4 },
            Owner::Audio(n) => self.sounds[usize::from(n)] = out.address + if out.longs == 0 { 2 } else { 4 },
            Owner::Sprite(n) => {
                let sprite = &mut self.sprites[usize::from(n)];
                sprite.pointer += if out.longs == 0 { 2 } else { u32::from(out.longs) * 4 };
                sprite.due -= 1;
            }
            Owner::Graphics(plane) => {
                let i = usize::from(plane);
                self.fetch.done += out.longs;
                // The serial side gives two longwords a BUSCLK, while others use the bus.
                self.fetch.shifting = u32::from(out.longs).div_ceil(2);
                if self.fetch.done >= self.fetch_longs(i) {
                    self.planes[i] = self.planes[i].wrapping_add(u32::from(self.fetch.words) * 2).wrapping_add_signed(i32::from(self.modulo[i & 1]));
                    (self.fetch.done, self.fetch.left) = (0, self.fetch.left - 1);
                }
            }
            _ => {}
        }
        self.turns = turns;
        let blitting = self.blitter.busy();
        // The copper, then what it wrote, then whatever's to begin between its instructions.
        if self.dmacon & DMAEN != 0 && (self.enabled(COPEN) || self.long(COPEN)) {
            let v = if self.beamcon & COPRSEL != 0 { self.raster } else { self.v };
            let word = (out.owner == Owner::Copper).then_some(data[0]);
            if word.is_some() || self.odd || self.copper.priority {
                self.copper.clock((v, self.h), self.htotal.max(63), self.long(COPEN), word, blitting);
            }
        }
        self.odd = !self.odd;
        // The blitter works inside when it needs no bus, whoever has that.
        if self.enabled(BLTEN) && (out.owner == Owner::Blitter || self.blitter.wants().is_none()) && self.blitter.clock(data) {
            self.interrupts |= 1 << 6;
            self.copper.blit_done();
        }
        match out.owner {
            Owner::Blitter => self.blitter_last = true,
            Owner::Processor => self.blitter_last = false,
            _ => {}
        }
        if rga != NONE {
            self.write(rga, written);
        }
        if self.dmacon & DMAEN != 0 && (self.enabled(COPEN) || self.long(COPEN)) {
            self.copper.settle();
        }
    }

    /// The beam moves on by so many pixels: fewer than a line has.
    pub fn beam_on(&mut self, pixels: u32) -> Events {
        let mut events = Events::default();
        let mut gone = 0;
        let line = self.htotal.max(63) + 1;
        // Nearly always there's nothing on the way.
        let to = u32::from(self.h) + pixels;
        let on_the_way = |at: u16| at > self.h && u32::from(at) <= to;
        if to < u32::from(line) && !on_the_way(LATCH) && !on_the_way(self.ddf[0]) && !(self.overlay.left > 0 && on_the_way(self.overlay.next)) {
            self.h = to as u16;
            return events;
        }
        while gone < pixels {
            // To the next pixel at which something is to happen, or the end.
            let line = self.htotal.max(63) + 1;
            let next = [LATCH, self.ddf[0], if self.overlay.left > 0 { self.overlay.next } else { line }, line].into_iter().filter(|&at| at > self.h).min().unwrap_or(line);
            let step = u32::from(next.saturating_sub(self.h).max(1)).min(pixels - gone);
            self.h += step as u16;
            gone += step;
            if self.h >= line {
                self.h = 0;
                events.line = Some(gone);
                events.frame |= self.next_line();
            }
            if self.h == LATCH {
                events.latch = Some(gone);
                self.latched();
                self.begin_overlay();
            } else if self.overlay.left > 0 && self.h == self.overlay.next {
                // Each is asked for as the one before it begins to show.
                (self.overlay.due, self.overlay.left, self.overlay.next) = (true, self.overlay.left - 1, self.overlay.next + 128);
            }
            if self.h == self.ddf[0] && self.h != 0 {
                events.fetch = self.begin_fetch().or(events.fetch);
            }
        }
        events
    }

    /// True if a frame begins.
    fn next_line(&mut self) -> bool {
        self.long_line = !self.long_line;
        let frame = self.raster >= self.last_line();
        if frame || self.repeated + 1 >= self.repeats() {
            self.shown = (std::mem::take(&mut self.show), self.window, self.row);
            // What wasn't fetched by now is too late for Linda.
            if self.fetch.left > 0 {
                self.fetch.left = 0;
                self.interrupts |= VIDOVR;
            }
        }
        if frame {
            self.raster = 0;
            self.long_frame = self.bplcon0 & 4 == 0 || !self.long_frame;
            (self.v, self.repeated) = (0, 0);
            self.window = false;
            self.copper.frame();
            self.frame_begun = true;
        } else {
            self.raster += 1;
            self.repeated += 1;
            if self.repeated < self.repeats() {
                return false;
            }
            (self.v, self.repeated) = (self.v + 1, 0);
        }
        if self.v == self.diwstop {
            self.window = false;
        } else if self.v == self.diwstrt {
            (self.window, self.row) = (true, 0);
        } else {
            self.row = (self.row + 1) & 3;
        }
        // None of them starts before the blank's over: what's left from the frame before can say so, by accident.
        let first = self.first_sprite_line();
        for sprite in &mut self.sprites {
            if self.v == sprite.stop || self.v <= first {
                sprite.on = false;
            } else if self.v == sprite.start {
                sprite.on = true;
            }
        }
        frame
    }

    /// Where their first control words are fetched. Blanking's counted in lines sent, and the sprites' places in lines
    /// of the picture, which may be sent twice.
    fn first_sprite_line(&self) -> u16 {
        (self.vblank[1] / u16::from(self.repeats())).max(1)
    }

    /// After the latch: the last line's picture has gone to Linda's other side, and the sprites ask for this one's.
    fn latched(&mut self) {
        if self.repeated > 0 || !(self.enabled(SPREN) || self.dmacon & DMAEN != 0 && self.long(SPREN)) {
            return;
        }
        let first = self.first_sprite_line();
        for sprite in &mut self.sprites {
            sprite.control = self.v == first || self.v == sprite.stop;
            let wants = self.v >= first && (sprite.control || sprite.on);
            sprite.due = if !wants { 0 } else if self.dmaconx & u32::from(SPREN) != 0 && sprite.longs == 2 { 1 } else { 2 };
        }
    }

    /// The overlay's first fetch of a line, which has one more than its pixels need, for it's always a set ahead.
    fn begin_overlay(&mut self) {
        self.overlay.left = 0;
        if !self.shown.1 || self.dmacon & DMAEN == 0 || self.dmaconx & OVRLAYEN == 0 || Mode::of(self.bplcon0, self.bplcon3) == Mode::Planes {
            return;
        }
        if self.repeated == 0 {
            self.overlay.row = self.planes[1];
        }
        self.planes[1] = self.overlay.row;
        let pixels = self.ddf[1].saturating_sub(self.ddf[0]) + 32;
        // Forty pixels on from DDFSTRT, and Monica is 18 behind.
        self.overlay = Overlay { due: true, left: (pixels / 128) as u8, next: self.ddf[0] + 60, row: self.overlay.row };
    }

    /// At DDFSTRT: the line's fetch, if it has one.
    fn begin_fetch(&mut self) -> Option<(Mode, u8, u32)> {
        let mode = Mode::of(self.bplcon0, self.bplcon3);
        let planes = plane_count(self.bplcon0);
        if self.repeated > 0 || !self.window || !self.enabled(BPLEN) || planes == 0 {
            return None;
        }
        if mode.packed() && self.row != 0 {
            self.show = Show::Same;
            return None;
        }
        let across = u32::from(self.ddf[1].saturating_sub(self.ddf[0]));
        // The older chips fetch whole units of eight colour clocks.
        let across = if self.new_modes() { across + 32 } else { across.div_ceil(32) * 32 + 32 };
        let coarse = u32::from(self.bplcon0 & HIRES == 0);
        let words = (mode.bits() * across / 16) >> coarse;
        self.show = Show::New;
        let count = match mode {
            Mode::Planes => planes,
            Mode::Hybrid => 3,
            _ => 1,
        };
        self.fetch = Fetch { mode, words: words as u16, done: 0, left: if words == 0 { 0 } else { count }, shifting: self.fetch.shifting };
        Some((mode, planes, words * 16 / mode.bits()))
    }

    /// The display's registers, for finding faults.
    #[cfg(test)]
    pub fn said(&self) -> String {
        format!(
            "bplcon0 {:04X} 3 {:04X} beamcon {:04X} ddf {:?} diw {}-{} dmacon {:04X} dmaconx {:08X} v {} htotal {} hblank {:?} vtotal {} vblank {:?} planes {:X?} {:?}",
            self.bplcon0, self.bplcon3, self.beamcon, self.ddf, self.diwstrt, self.diwstop, self.dmacon, self.dmaconx, self.v, self.htotal, self.hblank, self.vtotal, self.vblank, self.planes, self.copper
        )
    }

    pub fn frame_begun(&self) -> bool {
        self.frame_begun
    }

    fn write(&mut self, rga: u16, data: u32) {
        let word = data as u16;
        let pointer = |to: &mut u32| *to = if rga & 2 == 0 { *to & 0xFFFF | (data & 0x1FFF) << 16 } else { *to & 0xFFFF_0000 | data & 0xFFFE };
        // An old horizontal value counts four pixels, and a total or a blanking edge comes at the last of them.
        let old = |word: u16| (word & 0xFF) << 2;
        match rga {
            VPOSW => {
                self.long_frame = word & 0x8000 != 0;
                self.v = self.v & 0xFF | (word & 7) << 8;
                self.raster = self.v;
            }
            VHPOSW => {
                self.v = self.v & 0x700 | word >> 8;
                (self.raster, self.h) = (self.v, (word & 0xFF) << 2);
            }
            VHPOSWX => {
                self.v = (data >> 16) as u16 & 0x7FF;
                (self.raster, self.h) = (self.v, word & 0x7FF);
            }
            DSKPTH | DSKPTL => pointer(&mut self.disk),
            DSKPTX => self.disk = data & !1,
            DSKBKPT => self.disk_next = data & 0xFF_FFFE,
            0x0A0..=0x0DE if rga & 12 == 0 => pointer(&mut self.samples[usize::from((rga - AUD) >> 4)]),
            AUDX..=0x2FC if (rga - AUDX).is_multiple_of(24) => self.samples[usize::from((rga - AUDX) / 24)] = data & !1,
            AUDN..=0x4FC if (rga - AUDN).is_multiple_of(24) => self.samples[4 + usize::from((rga - AUDN) / 24)] = data & !1,
            COPCON => self.copper.danger = word & 2 != 0,
            COP1LCH..=COP2LCL | COP1LCX | COP2LCX | COP3LC | COP4LC => self.copper.set_list(rga, data),
            COPJMP1 => self.copper.jump(0),
            COPJMP2 => self.copper.jump(1),
            COPJMP3 => self.copper.jump(2),
            COPJMP4 => self.copper.jump(3),
            COPBLITLC => self.copper.after_blit = data & !1,
            COINTREW => self.copper.enable(data),
            COPRET => self.copper.back(),
            COPRETC => {
                self.copper.blits = false;
                self.copper.back();
            }
            DIWSTRT => self.diwstrt = word >> 8,
            // The older chips' rule for the ninth bit, until DIWHIGH is written.
            DIWSTOP => self.diwstop = word >> 8 | (!word >> 7 & 0x100),
            DIWHIGH => {
                self.diwstrt = self.diwstrt & 0xFF | (word & 7) << 8;
                self.diwstop = self.diwstop & 0xFF | (word >> 8 & 7) << 8;
            }
            DIWSTRTX => self.diwstrt = (data >> 16) as u16 & 0x7FF,
            DIWSTOPX => self.diwstop = (data >> 16) as u16 & 0x7FF,
            DDFSTRT => self.ddf[0] = ddf(word),
            DDFSTOP => self.ddf[1] = ddf(word),
            DMACON => {
                let bits = word & 0x07FF;
                self.dmacon = if word & SETCLR != 0 { self.dmacon | bits } else { self.dmacon & !bits };
                // An old bit has the last word over the same channel's new one, whichever way it's set.
                self.dmaconx &= !u32::from(bits & 0x00BF);
                self.master(bits & BLTPRI != 0, word & SETCLR != 0);
            }
            DMACONX => {
                let (on, bits) = (data & SETCLRX != 0, data & 0x01FF_9BFF);
                self.dmaconx = if on { self.dmaconx | bits } else { self.dmaconx & !bits };
                // One master, one set of bitplanes and one blitter, whichever register is used.
                let shared = word & (DMAEN | BPLEN | BLTEN);
                self.dmacon = if on { self.dmacon | shared } else { self.dmacon & !shared };
                if on {
                    self.dmacon &= !(word & (COPEN | SPREN | DSKEN | 15));
                }
                self.dmacon |= if on { word & DSKEN } else { 0 };
                self.master(word & BLTPRI != 0, on);
                self.copper.priority = if data & COPPRI != 0 { on } else { self.copper.priority };
                self.blitter.bursts = self.dmaconx & BBRSTENX != 0;
            }
            PRISET => self.dmaconx = self.dmaconx & !(PROPRI | u32::from(BLTPRI)) | data & (PROPRI | u32::from(BLTPRI)),
            BPLCON0 => self.bplcon0 = word,
            BPLCON3 => self.bplcon3 = word,
            BPL1MOD => self.modulo[0] = (word & 0xFFFE) as i16,
            BPL2MOD => self.modulo[1] = (word & 0xFFFE) as i16,
            0x0E0..=0x0FE => pointer(&mut self.planes[usize::from((rga - BPLPT) >> 2)]),
            BPLPTX..=0x3F4 => self.planes[usize::from((rga - BPLPTX) >> 2)] = data & !1,
            BPL7PT..=0x5FC => self.planes[6 + usize::from((rga - BPL7PT) >> 2)] = data & !1,
            0x120..=0x13E => pointer(&mut self.sprites[usize::from((rga - SPRPT) >> 2)].pointer),
            SPRPTX..=0x33C => self.sprites[usize::from((rga - SPRPTX) >> 2)].pointer = data & !1,
            0x140..=0x17E => {
                let sprite = &mut self.sprites[usize::from((rga - SPR) >> 3)];
                match rga & 6 {
                    0 => (sprite.start, sprite.longs) = (sprite.start & 0x100 | word >> 8, 1),
                    2 => {
                        sprite.start = sprite.start & 0xFF | (word & 4) << 6;
                        sprite.stop = word >> 8 | (word & 2) << 7;
                    }
                    _ => {}
                }
            }
            SPRPOSX..=0x3BC => {
                let sprite = &mut self.sprites[usize::from((rga - SPRPOSX) >> 3)];
                if rga & 4 == 0 {
                    sprite.start = (data >> 16) as u16 & 0x7FF;
                    sprite.stop = word & 0x7FF;
                    sprite.longs = if data >> 28 & 1 != 0 { 4 } else if data >> 27 & 1 != 0 { 2 } else { 1 };
                }
            }
            // ECS programs write these for monitors of their own, and never set BEAMLCK or BEAMEN, which mean other
            // things there. So while it's locked they do nothing; a write with BEAMEN alone unlocks it. (Chosen: by the
            // document any write counts.)
            BEAMCON0 if self.beamcon & BEAMLCK != 0 && word & (BEAMLCK | BEAMEN) == 0 => {}
            BEAMCON0 => self.beamcon = word,
            HTOTAL..=VBSTOP if self.beamcon & BEAMLCK != 0 => {}
            HTOTAL => self.htotal = old(word) + 3,
            HTOTALX => self.htotal = word & 0x7FF,
            HBSTRT => self.hblank[0] = old(word),
            HBSTRTX => self.hblank[0] = word & 0x7FF,
            HBSTOP => self.hblank[1] = old(word),
            HBSTOPX => self.hblank[1] = word & 0x7FF,
            VTOTAL => self.vtotal = (word & 0x7FF).max(1),
            VBSTRT => self.vblank[0] = word & 0x7FF,
            VBSTOP => self.vblank[1] = word & 0x7FF,
            GENERALW => self.general = data,
            0x47C => self.attributes = data,
            0x040..=0x074 | 0x244..=0x278 | 0x43C..=0x470 => self.blitter.write(rga, data),
            _ => {}
        }
    }

    /// BLTPRI, which both registers have.
    fn master(&mut self, named: bool, on: bool) {
        if named {
            self.dmaconx = if on { self.dmaconx | u32::from(BLTPRI) } else { self.dmaconx & !u32::from(BLTPRI) };
            self.dmacon = if on { self.dmacon | BLTPRI } else { self.dmacon & !BLTPRI };
        }
    }
}

/// BEAMCON0's bits.
pub const COPRSEL: u16 = 1 << 15;
pub const BEAMLCK: u16 = 1 << 10;
pub const NTSC: u16 = 1 << 6;
pub const PAL: u16 = 1 << 5;
pub const BEAMEN: u16 = 1 << 4;
