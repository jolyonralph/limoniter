//! The four chips joined up with their RAM: a bus cycle at a time, and the pixels that go by in it.

use super::andrea::{Andrea, BEAMEN, BEAMLCK, NTSC, Out, Owner, PAL, Show, Way};
use super::linda::Linda;
use super::mary::{self, Mary};
use super::monica::{Monica, WIDTH};
use super::reg::*;
use crate::reg::{BEAMCON0, COPINS, NONE, VBSTOP, VBSTRT, VTOTAL};

/// Rows kept of a picture: the finest screen has 1084 lines.
pub const HEIGHT: usize = 1100;

/// What the processor asks of the chip bus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// A longword, or the four of its 16-byte line beginning with it.
    Read { address: u32, burst: bool },
    /// A longword, with the bits that are to change.
    Write { address: u32, data: u32, mask: u32 },
    /// Below $200 a word, in the lower half; from there a longword.
    ReadRegister(u16),
    WriteRegister(u16, u32),
}

/// The lines from outside the chips.
#[derive(Clone, Copy, Debug, Default)]
#[derive(limoniter_kept::Kept)]
pub struct Lines {
    pub ports: bool,
    pub external: bool,
    pub disk_bit: Option<bool>,
    /// A CD drive's digital sound.
    pub digital: Option<super::mary::digital::Frame>,
}

/// Where in the picture what's meant to be seen is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[derive(limoniter_kept::Kept)]
pub struct Frame {
    pub left: usize,
    pub top: usize,
    pub width: usize,
    pub height: usize,
    /// Two frames make a picture, a line of each in turn.
    pub interlaced: bool,
    /// Pixels a second, pixels in a line, and lines in a frame.
    pub pixel_rate: u32,
    pub line: u32,
    pub lines: u32,
}

/// The rates the clock generator beside the chips has for PIXCLKSEL to choose from. The document leaves these to
/// whoever builds the machine, but for the first, which is the native one: these are the rates it gives for the
/// monitors it names.
pub const PIXEL_CLOCKS: [u32; 8] = [0, 28_636_363, 36_000_000, 31_682_785, 64_010_695, 43_985_454, 49_983_471, 110_000_000];

#[derive(limoniter_kept::Kept)]
pub struct Board {
    pub andrea: Andrea,
    pub linda: Linda,
    pub monica: Monica,
    pub mary: Mary,
    pub lines: Lines,
    /// Longwords.
    pub memory: Vec<u32>,
    /// The picture being drawn, a line of it to each row, as 0x00RRGGBB.
    pub picture: Vec<u32>,
    pub frame: Frame,
    /// Frames begun.
    pub frames: u64,
    /// BUSCLKs since it was made, and how many a second.
    pub busclks: u64,
    pub bus_rate: u32,
    row: usize,
    next_row: usize,
    /// Whether this frame is one of two interlaced, and if so whether it has the upper lines.
    fields: Option<bool>,
    /// Pixel clocks Monica hasn't been given yet, and how each cycle's share is counted.
    owed: u32,
    part: u64,
    black: bool,
    /// BUSCLKs left over from the last cycle's colour clocks.
    spare: u32,
    /// What each register was last written with, two bytes to each, for a debugger.
    pub held: Vec<u32>,
}

impl Board {
    /// So many megabytes of RAM: 1, 2, 4 or 8.
    pub fn new(ntsc: bool, megabytes: usize) -> Board {
        assert!(megabytes.is_power_of_two() && megabytes <= 8);
        // The bus of a machine for PAL is as much slower as its older ones' were, so that old programs' lines hold as
        // many cycles. (Chosen: the document has one rate, NTSC's.)
        let bus_rate = if ntsc { 14_318_181 } else { 14_187_576 };
        Board {
            andrea: Andrea::new(ntsc),
            linda: Linda::default(),
            monica: Monica::default(),
            mary: Mary::default(),
            lines: Lines::default(),
            memory: vec![0; megabytes << 18],
            picture: vec![0; WIDTH * HEIGHT],
            frame: Frame::default(),
            frames: 0,
            busclks: 0,
            bus_rate,
            row: 0,
            next_row: 0,
            fields: None,
            owed: 0,
            part: 0,
            black: true,
            spare: 0,
            held: vec![0; 0x800],
        }
    }

    pub fn reset(&mut self) {
        self.held.fill(0);
        let (joy, pot_lines) = (self.mary.joy, self.mary.pot_lines);
        self.andrea.reset();
        self.monica = Monica::default();
        self.linda = Linda::default();
        self.mary = Mary::default();
        (self.mary.joy, self.mary.pot_lines) = (joy, pot_lines);
    }

    /// What a start-up ROM made for these chips would do first: sets the beam up for a television, and says what RAM
    /// there is. Kickstart 3.1 knows nothing of it, so the machine does it before the processor's first instruction.
    pub fn start_monitor(&mut self) {
        let ntsc = self.andrea.ntsc;
        let (standard, last, top) = if ntsc { (NTSC, 262, 20) } else { (PAL, 312, 25) };
        let table = [
            (BEAMCON0, 0),
            (HTOTALX, if ntsc { 909 } else { 907 }),
            (HBSTRTX, 0x020),
            (HBSTOPX, 0x0AE),
            (HSSTRTX, 0x048),
            (HSSTOPX, 0x08C),
            (VTOTAL, last),
            (VBSTRT, 0),
            (VBSTOP, top),
            (BEAMCON0, u32::from(standard | BEAMEN | BEAMLCK)),
            // Four banks of a megabyte, all there and all video RAM.
            (0x47C, 0x9999),
        ];
        for (rga, data) in table {
            self.access(Access::WriteRegister(rga, data));
        }
    }

    fn at(&self, address: u32) -> usize {
        address as usize >> 2 & (self.memory.len() - 1)
    }

    pub fn word(&self, address: u32) -> u16 {
        (self.memory[self.at(address)] >> if address & 2 == 0 { 16 } else { 0 }) as u16
    }

    pub fn put_word(&mut self, address: u32, word: u16) {
        let at = self.at(address);
        let (shift, long) = (if address & 2 == 0 { 16 } else { 0 }, self.memory[at]);
        self.memory[at] = long & !(0xFFFF << shift) | u32::from(word) << shift;
    }

    /// Longwords from an address on, round and round inside their 16-byte line.
    fn burst(&self, address: u32, count: u16) -> [u32; 4] {
        std::array::from_fn(|i| if i < usize::from(count) { self.memory[self.at(address & !15 | (address + i as u32 * 4) & 15)] } else { 0 })
    }

    /// A bus cycle. What the processor wants is done if it's given the cycle, with the data read; else it waits.
    pub fn clock(&mut self, wanted: Option<Access>) -> (Option<[u32; 4]>, Out) {
        let urgent = matches!(wanted, Some(Access::ReadRegister(PRITEST) | Access::WriteRegister(PRISET, _)));
        let mut out = self.andrea.out(wanted.is_some(), urgent);
        let mut answer = None;
        let (mut taken, mut digital_taken) = (false, false);
        let (mut rga, mut written) = (out.rga, out.data[0]);
        let mut data = [0; 4];
        match (out.owner, out.way) {
            (Owner::Processor, _) => match wanted {
                Some(Access::Read { address, burst }) => {
                    out.longs = if burst { 4 } else { 1 };
                    answer = Some(self.burst(address, out.longs));
                }
                Some(Access::Write { address, data, mask }) => {
                    let at = self.at(address);
                    self.memory[at] = self.memory[at] & !mask | data & mask;
                    answer = Some([data; 4]);
                }
                Some(Access::ReadRegister(from)) => answer = Some([self.read(from); 4]),
                Some(Access::WriteRegister(to, value)) => {
                    (rga, written) = (to, if to < 0x200 { value & 0xFFFF } else { value });
                    answer = Some([value; 4]);
                }
                None => {}
            },
            (Owner::Graphics(_), _) => {
                let (plane, first, odd) = self.andrea.linda();
                for i in 0..usize::from(out.longs) {
                    self.linda.take(plane, first + i, odd, self.memory[self.at(out.address + i as u32 * 4)]);
                }
            }
            (_, Way::Read) if out.longs == 0 => {
                data = [u32::from(self.word(out.address)); 4];
                written = data[0];
            }
            (_, Way::Read) => {
                data = self.burst(out.address, out.longs);
                written = data[0];
                // An old register is on one half of the bus or the other, by its address.
                if out.owner == Owner::Copper && rga < 0x200 && rga != COPINS {
                    written = if rga & 2 == 0 { data[0] >> 16 } else { data[0] & 0xFFFF };
                }
            }
            (Owner::Disk, Way::Write) if out.longs == 1 => {
                let at = self.at(out.address);
                self.memory[at] = self.mary.read(out.rga).unwrap_or(0);
                (rga, digital_taken) = (NONE, true);
            }
            (Owner::Disk, Way::Write) => {
                let word = self.mary.read(out.rga).unwrap_or(0) as u16;
                self.put_word(out.address, word);
                (rga, taken) = (NONE, true);
            }
            (_, Way::Write) if out.longs == 0 => self.put_word(out.address, out.data[0] as u16),
            (_, Way::Write) => {
                for i in 0..usize::from(out.longs) {
                    let at = self.at(out.address + i as u32 * 4);
                    self.memory[at] = out.data[i];
                }
            }
            _ => {}
        }
        // Wide sprites' pictures come more than a longword at once.
        let mut wide = false;
        if let Owner::Sprite(n) = out.owner
            && out.longs == 4
        {
            let each = self.andrea.sprite_longs(n);
            wide = (SPRDATX..SPRPOSX).contains(&rga);
            if wide {
                self.monica.sprite_data(rga, &data[..each]);
                if each == 2 {
                    self.monica.sprite_data(rga + 4, &data[2..]);
                }
            } else if each == 2 {
                // Its position and its control, twice each.
                self.monica.write(rga, data[0]);
                self.andrea.sprite_position(rga, data[0]);
                (rga, written) = (rga + 4, data[2]);
            }
        }
        if out.owner == Owner::Overlay {
            self.catch_up();
            self.monica.overlay(&data);
            wide = true;
        }
        if rga != NONE && !wide {
            if Monica::at_once(rga) {
                self.catch_up();
            }
            self.monica.write(rga, written);
            self.held[usize::from(rga >> 1 & 0x7FF)] = written;
        }
        let busclks = out.busclks();
        self.spare += busclks;
        let ticks = self.spare / 4;
        self.spare %= 4;
        self.mary.clock(&mary::In {
            rga: if wide || rga == COPINS { NONE } else { rga },
            data: written,
            disk_word_taken: taken,
            digital_taken,
            vertical_blank: self.andrea.frame_begun(),
            ports: self.lines.ports,
            external: self.lines.external,
            disk_bit: self.lines.disk_bit,
            digital: self.lines.digital,
            ticks: ticks as u8,
        });
        let turns = self.mary.turns();
        self.andrea.clock(&out, &data, if wide { NONE } else { rga }, written, turns);
        self.busclks += u64::from(busclks);
        self.pixels(busclks);
        (answer, out)
    }

    /// A register as it is (see `debug::Debugged::chip_register`). Reading some of them changes the chips, so copies of
    /// those are read.
    pub fn register(&self, offset: u16) -> u32 {
        let (by, bits) = match offset & 0xFFE {
            DMACONX => (DMACONRX, !0),
            INTENAX => (INTENARX, !0),
            INTREQX => (INTREQRX, !0),
            ADKCONX => (ADKCONRX, !0),
            offset @ COLORNW.. => (offset - COLORNW + COLORNR, !0),
            offset => crate::debug::read_by(offset),
        };
        let (mut andrea, mut mary) = (self.andrea, self.mary);
        let graphics = || if matches!(by, BPLOFFR | COLORNR..=0xFFE | 0x07C | 0x00E) { self.monica.clone().read(by) } else { None };
        andrea.read(by).or_else(graphics).or_else(|| mary.read(by)).map_or(self.held[usize::from(offset >> 1 & 0x7FF)], |long| long & bits)
    }

    fn read(&mut self, rga: u16) -> u32 {
        self.catch_up();
        self.andrea.read(rga).or_else(|| self.monica.read(rga)).or_else(|| self.mary.read(rga)).unwrap_or(0xFFFF)
    }

    /// The pixel clocks of so many BUSCLKs.
    fn pixels(&mut self, busclks: u32) {
        let rate = PIXEL_CLOCKS[self.andrea.pixel_clock()];
        let pixels = if rate == 0 {
            busclks
        } else {
            self.part += u64::from(busclks) * u64::from(rate);
            let pixels = self.part / u64::from(self.bus_rate);
            self.part %= u64::from(self.bus_rate);
            pixels as u32
        };
        let events = self.andrea.beam_on(pixels);
        if events == Default::default() {
            self.owed += pixels;
            return;
        }
        let mut given = 0;
        if let Some(at) = events.line {
            self.owed += at;
            given = at;
            self.catch_up();
            self.monica.reset();
            let line = usize::from(self.andrea.raster());
            // As the frame before ended: the copper may say so only some way down each, and the rows above are of it too.
            if events.frame {
                self.fields = self.andrea.interlaced();
            }
            self.next_row = match self.fields {
                Some(long) => line * 2 + usize::from(!long),
                None => line,
            }
            .min(HEIGHT - 1);
            if events.frame {
                self.frames += 1;
                self.measure();
            }
        }
        if let Some(at) = events.latch {
            self.owed += at.saturating_sub(given);
            given = given.max(at);
            self.catch_up();
            if let Some((show, open, row)) = self.andrea.shown() {
                match show {
                    Show::New => self.linda.flip(),
                    Show::Same => {}
                    Show::Nothing => self.linda.blank(),
                }
                self.linda.unpack(row);
                self.monica.latch(open);
            }
            self.black = self.andrea.black();
        }
        if let Some((mode, planes, count)) = events.fetch {
            self.linda.begin(mode, planes, count);
        }
        self.owed += pixels - given;
    }

    /// Monica's pixels up to now.
    pub fn catch_up(&mut self) {
        let pixels = std::mem::take(&mut self.owed);
        if pixels > 0 {
            self.monica.run(pixels, self.black, &self.linda, &mut self.picture, &mut self.row, self.next_row);
        }
    }

    fn measure(&mut self) {
        let ([left, top], [right, bottom]) = self.andrea.visible();
        let interlaced = self.fields.is_some();
        let doubled = 1 + usize::from(interlaced);
        // Monica counts from 4 where Andrea is at 22.
        let left = usize::from(left).saturating_sub(18);
        // One of two interlaced frames can be a line shorter, so the last row isn't always drawn.
        let (top, bottom) = (usize::from(top) * doubled, (usize::from(bottom) * doubled - usize::from(interlaced)).min(HEIGHT));
        let (line, lines) = self.andrea.size();
        let rate = PIXEL_CLOCKS[self.andrea.pixel_clock()];
        self.frame = Frame {
            left,
            top,
            // Blanking begins a few pixels into the next row, which are left out.
            width: usize::from(right).saturating_sub(18).min(line as usize + 4).min(WIDTH).saturating_sub(left),
            height: bottom.saturating_sub(top),
            interlaced,
            pixel_rate: if rate == 0 { self.bus_rate } else { rate },
            line,
            lines,
        };
    }

    /// The rest of a disk write done at once.
    pub fn rush_disk(&mut self, put: impl FnMut(bool)) {
        let mut mary = self.mary;
        mary.rush_disk(|| { let at = self.andrea.next_disk_word(); self.word(at) }, put);
        self.mary = mary;
    }

    pub fn hurry_disk(&mut self, most: usize, bit: impl FnMut() -> Option<bool>) {
        let mut words = Vec::new();
        self.mary.hurry_disk(most, bit, |word| words.push(word));
        for word in words {
            let at = self.andrea.next_disk_word();
            self.put_word(at, word);
        }
    }

    /// Waits for the bus and does what the processor wants.
    pub fn access(&mut self, wanted: Access) -> [u32; 4] {
        loop {
            if let (Some(data), _) = self.clock(Some(wanted)) {
                return data;
            }
        }
    }

    /// On to the start of the next frame.
    pub fn frame(&mut self) {
        let now = self.frames;
        while self.frames == now {
            self.clock(None);
        }
        self.catch_up();
    }

    /// A pixel of the picture, by its line and its place along it as DIWSTRTX counts them. It was asked for a line
    /// before it's shown.
    pub fn pixel(&self, line: usize, x: usize) -> u32 {
        self.picture[(line + 1) * WIDTH + x]
    }
}
