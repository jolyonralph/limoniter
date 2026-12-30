//! What the V8 chip of the Macintosh LC does that no chip of the earlier Macs did: where everything is in memory, the video
//! with its colour table, the sound, and the registers that stand in for a second VIA.
//!
//! The memory map is in Apple's Designing Cards and Drivers for the Macintosh Family (third edition) and the Macintosh Color
//! Classic's developer note, whose chip goes on from this one; the stand-in for a VIA is as the Guide to the Macintosh Family
//! Hardware (second edition) has the IIci's; the rest is from what the LC's ROM asks of it.
//! The LC III's Sonora, which does the same work and more, is here as well: its map and screens are from the LC III's developer note,
//! and its registers from what the ROM does with them.

use super::Model;
use super::asc::Asc;
use super::egret::Egret;

/// Which register of the stand-in for a VIA an address is: its own are by the lowest lines, and with those at 0, the ones a VIA has
/// where that has them.
fn register(address: u32) -> u32 {
    match (address & 0x1F, address & 0x1E00) {
        (0, 0x1A00) => 0x03,
        (0, 0x1C00) => 0x13,
        (0, 0x1E00) => 0x02,
        (low, _) => low,
    }
}

/// The address lines that choose among everything on the board. The top one, which chooses the slot, comes separately.
const LINES: u32 = 0xFF_FFFF;
const MEGABYTE: usize = 0x10_0000;
const VRAM: usize = 0x8_0000;
/// Each line of the picture begins this many bytes after the last, however wide it is.
const STRIDE: usize = 1024;
/// Where the Classic II's picture is in the RAM on its board, whose two megabytes are at 8 MB.
const IN_RAM: usize = 0x1F_9A80;
/// The sound chip's buffer.
const BUFFER: usize = 1024;

/// The interrupts of the second VIA.
pub const SLOT: u8 = 0x02;
const SCSI: u8 = 0x08;
const SOUND: u8 = 0x10;
/// The slot interrupt that's the built-in video's, each time its picture ends.
const PICTURE_END: u8 = 0x40;

/// The screens it knows, by what their plug says.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Monitor {
    /// The one inside a Classic II, whose picture is in the ordinary RAM.
    Nine,
    /// The 12-inch colour one.
    Twelve,
    /// The 13-inch colour one, which is what a VGA screen passes for too.
    #[default]
    Thirteen,
    /// The portrait one, of 80 dots to the inch, whose colours are greys.
    Portrait,
}

impl Monitor {
    /// The ones that plug in.
    pub const ALL: [Monitor; 3] = [Monitor::Thirteen, Monitor::Twelve, Monitor::Portrait];

    /// Its name in settings.
    pub fn id(self) -> &'static str {
        match self {
            Monitor::Nine => "9",
            Monitor::Twelve => "12",
            Monitor::Thirteen => "13",
            Monitor::Portrait => "portrait",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Monitor::Nine => crate::i18n::tr("The one in it, 512 \u{D7} 342"),
            Monitor::Twelve => crate::i18n::tr("12-inch screen, 512 \u{D7} 384"),
            Monitor::Thirteen => crate::i18n::tr("13-inch screen, 640 \u{D7} 480"),
            Monitor::Portrait => crate::i18n::tr("Portrait screen, 640 \u{D7} 870"),
        }
    }

    pub fn size(self) -> (usize, usize) {
        match self {
            Monitor::Nine => (512, 342),
            Monitor::Twelve => (512, 384),
            Monitor::Thirteen => (640, 480),
            Monitor::Portrait => (640, 870),
        }
    }

    fn sense(self) -> u8 {
        match self {
            Monitor::Nine => 7,
            Monitor::Twelve => 2,
            Monitor::Thirteen => 6,
            Monitor::Portrait => 1,
        }
    }

    /// The clocks between its pictures: 60.15 a second and 66.67.
    fn frame(self) -> u64 {
        match self {
            Monitor::Nine | Monitor::Twelve => super::FRAME,
            Monitor::Thirteen => super::CLOCK * 3 / 200,
            Monitor::Portrait => super::CLOCK / 75,
        }
    }
}

/// What a megabyte of the first sixteen is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Place {
    /// RAM, from this byte of it on.
    Ram(u32),
    Rom,
    Slot,
    Devices,
    /// Sonora's video memory, and what says which Mac it's in.
    Video,
    Id,
    /// The ROM of a video card, or of what's taken for one.
    Card,
    Nothing,
}

#[derive(Default)]
struct Sound {
    /// Mode, control, buffer control, volume and the rest, as they're written.
    registers: [u8; 16],
    bytes: std::collections::VecDeque<u8>,
    last: u8,
    /// Its buffer has got half empty, or empty, since it was last asked.
    wants: bool,
}

pub struct V8 {
    pub vram: Vec<u8>,
    /// The bytes of RAM on the board itself, and in all: the rest is in the two sockets.
    on_board: usize,
    ram: usize,
    /// It's the Color Classic's Spice, whose sound is always on.
    spice: bool,
    pub monitor: Monitor,
    /// The registers that stand in for a second VIA.
    port_b: u8,
    memory: u8,
    video: u8,
    slots_wanted: u8,
    wanted: u8,
    /// Its flags, and the slots' interrupts, which are here as 1 for one that's asking.
    flags: u8,
    slots: u8,
    /// The colour table, its address and which of a colour's three is next.
    table: [[u8; 3]; 256],
    entry: u8,
    part: usize,
    table_control: u8,
    sound: Sound,
    pub egret: Egret,
    pub places: [Place; 16],
    /// It's the LC III's Sonora: 32-bit addresses, a memory register of its own kind and more registers for the video.
    sonora: bool,
    control: [u8; 8],
    /// The IIci's sound chip. That Mac has the two chips the V8 was made from: its picture is in the first bank of RAM, and its
    /// memory's in two banks, as big as each is, for the processor's MMU to bring together.
    asc: Option<Asc>,
    overlay: bool,
    /// When the picture being shown ends.
    pub picture_at: u64,
    /// When the next one begins, which ends the last one's interrupt on the IIci: the System waits for that line to go up and down.
    pub begins_at: u64,
}

impl V8 {
    pub fn new(model: Model, monitor: Monitor, ram: usize) -> V8 {
        let mut v8 = V8 {
            vram: vec![0; VRAM],
            on_board: model.on_board(),
            spice: model == Model::ColorClassic,
            ram,
            monitor,
            port_b: 0,
            memory: 0,
            video: 0,
            slots_wanted: 0,
            wanted: 0,
            flags: 0,
            slots: 0,
            table: [[0; 3]; 256],
            entry: 0,
            part: 0,
            table_control: 0,
            sound: Sound::default(),
            egret: if model == Model::ColorClassic { Egret::cuda() } else { Egret::default() },
            places: [Place::Nothing; 16],
            sonora: model == Model::Lc3,
            control: [0, 0, 7, 0, 0, 0, 0, 0],
            asc: (model == Model::Iici).then(Asc::default),
            overlay: true,
            picture_at: monitor.frame(),
            begins_at: u64::MAX,
        };
        v8.arrange(true);
        v8
    }

    /// A reset: the ROM is at the bottom of memory until it's read where it belongs.
    pub fn reset(&mut self) {
        (self.port_b, self.memory, self.video, self.wanted, self.slots_wanted, self.flags, self.slots) = (0, 0, 0, 0, 0, 0, 0);
        self.sound = Sound::default();
        self.asc = self.asc.take().map(|_| Asc::default());
        self.arrange(true);
    }

    /// Works out what's where in memory. The register says how big a pair of memory boards is in the sockets, and those are at the
    /// bottom with what's on the board after them; and the board's last two megabytes are always at 8 MB too.
    pub fn arrange(&mut self, overlay: bool) {
        self.overlay = overlay;
        let on_board = self.on_board;
        let sockets = self.ram.saturating_sub(on_board);
        let window = [0, 2, 4, 8][usize::from(self.memory >> 6)] * MEGABYTE;
        // And whether the board has two megabytes or four, the last two of which are looked for at 8 MB.
        let last_two = if self.memory & 0x20 != 0 { 0 } else { 2 * MEGABYTE };
        for (n, place) in self.places.iter_mut().enumerate() {
            let at = n * MEGABYTE;
            *place = match n {
                0..=9 if overlay => Place::Rom,
                8 | 9 if last_two < on_board => Place::Ram((last_two + at - 8 * MEGABYTE) as u32),
                0..=7 if at < window && sockets > 0 => Place::Ram((on_board + at % sockets) as u32),
                0..=7 if at >= window && at - window < on_board => Place::Ram((at - window) as u32),
                0..=9 => Place::Nothing,
                10..=13 => Place::Rom,
                14 => Place::Slot,
                _ => Place::Devices,
            };
        }
    }

    /// Where an address goes, as the chip's own address lines have it: the expansion slot's, which is empty, is none.
    #[inline(always)]
    pub fn decode(&self, address: u32) -> (Place, u32) {
        if self.sonora {
            return match address >> 20 {
                0..=9 if self.overlay => (Place::Rom, address),
                n @ 0..=0x3FF => (self.in_banks(n as usize), address),
                0x408..=0x40F => (Place::Rom, address),
                0x50F => (Place::Devices, 0xF0_0000 | address & 0xF_FFFF),
                0x60B => (Place::Video, address & 0xF_FFFF),
                0x5FF if address >= 0x5FFF_FFFC => (Place::Id, address),
                _ => (Place::Slot, address),
            };
        }
        if self.asc.is_some() {
            let [first, second] = self.banks();
            return match address >> 20 {
                0..=0x7F if self.overlay => (Place::Rom, address),
                n @ 0..=0x3F => (Place::Ram((n as usize % first * MEGABYTE) as u32), address),
                n @ 0x40..=0x7F if second > 0 => (Place::Ram(((first + n as usize % second) * MEGABYTE) as u32), address),
                0..=0x3FF => (Place::Nothing, address),
                0x400..=0x4FF => (Place::Rom, address),
                0x500..=0x5FF => (Place::Devices, 0xF0_0000 | address & 0x3_FFFF),
                _ => (Place::Slot, address),
            };
        }
        // The line for 32-bit addresses. Without it, the top byte is whatever the program has put there.
        if address >> 31 != 0 && self.port_b & 0x08 != 0 {
            return (Place::Slot, address);
        }
        let address = address & LINES;
        (self.places[(address >> 20) as usize], address)
    }

    /// The megabytes in each of the IIci's banks. The first is the smaller, as Apple advised: the picture's there, and slows the
    /// processor down in it.
    fn banks(&self) -> [usize; 2] {
        match self.ram / MEGABYTE {
            4 => [4, 0],
            5 => [1, 4],
            8 => [4, 4],
            16 => [16, 0],
            20 => [4, 16],
            32 => [16, 16],
            all => [all, 0],
        }
    }

    /// Which megabyte of the RAM is at one of Sonora's: the board's four are first and the module's after them. While the ROM finds out
    /// how big those are, the board's and each side of the module have 16 MB to themselves, where a smaller piece is there again and again.
    fn in_banks(&self, n: usize) -> Place {
        let (board, module) = (self.on_board / MEGABYTE, (self.ram - self.on_board) / MEGABYTE);
        // Modules of 2, 8 and 32 MB have half on each side.
        let sides = if matches!(module, 2 | 8 | 32) { 2 } else { 1 };
        let at = match (self.memory & 7, n / 16) {
            (7, 0) => n % board,
            (7, side @ 1..) if module > 0 && side <= sides => board + (side - 1) * module / sides + n % (module / sides),
            (7, _) => return Place::Nothing,
            _ if n < board => n,
            (size @ 1.., _) if n - board < (1 << (size - 1)).min(module) => n,
            _ => return Place::Nothing,
        };
        Place::Ram((at * MEGABYTE) as u32)
    }

    /// The interrupts of the second VIA that are asking.
    pub fn asks(&self) -> bool {
        self.flags() & self.wanted & 0x7F != 0
    }

    fn flags(&self) -> u8 {
        self.flags | if self.slots & self.slots_wanted & 0x78 != 0 { SLOT } else { 0 } | if self.sound.wants || self.asc.as_ref().is_some_and(|asc| asc.asks) { SOUND } else { 0 }
    }

    pub fn set_scsi(&mut self, irq: bool, wants_data: bool) {
        self.flags = self.flags & !(SCSI | 1) | if irq { SCSI } else { 0 } | u8::from(wants_data);
    }

    /// A register of the stand-in for a VIA.
    pub fn read_register(&mut self, address: u32) -> u8 {
        match register(address) {
            // Nothing's plugged into the IIci's sound socket.
            0x00 => self.port_b | if self.asc.is_some() { 0x40 } else { 0 },
            0x01 => self.memory,
            // The slots' lines, which are low for one that's asking.
            0x02 => !self.slots,
            0x03 => {
                let flags = self.flags();
                flags | if flags & self.wanted & 0x7F != 0 { 0x80 } else { 0 }
            }
            0x10 => self.video & !0x38 | self.monitor.sense() << 3,
            0x12 => self.slots_wanted,
            0x13 => self.wanted,
            _ => 0,
        }
    }

    /// Whether the memory is to be arranged afresh.
    pub fn write_register(&mut self, address: u32, value: u8) -> bool {
        let switch = |bits: &mut u8| *bits = if value & 0x80 != 0 { *bits | value & 0x7F } else { *bits & !value };
        match register(address) {
            0x00 => self.port_b = value,
            0x01 => {
                self.memory = value;
                return true;
            }
            0x02 => self.slots &= !value,
            0x03 => {
                if value & SOUND != 0 {
                    self.sound.wants = false;
                }
            }
            0x10 => self.video = value,
            0x12 => switch(&mut self.slots_wanted),
            0x13 => switch(&mut self.wanted),
            _ => {}
        }
        false
    }

    /// Sonora's video registers: whether it's off and the kind of screen, the bits of a dot, and the lines of the screen's plug.
    pub fn read_video(&mut self, address: u32) -> u8 {
        match address & 7 {
            // What the screen's plug says, but for the lines the Mac holds low.
            2 => self.control[2] & !0x70 | (self.monitor.sense() & self.control[2] & 7) << 4,
            n => self.control[n as usize],
        }
    }

    pub fn write_video(&mut self, address: u32, value: u8) {
        self.control[(address & 7) as usize] = value;
    }

    /// The IIci has the table's registers four bytes apart.
    fn of_table(&self, address: u32) -> u32 {
        if self.asc.is_some() { address >> 2 & 3 } else { address & 3 }
    }

    pub fn read_table(&mut self, address: u32) -> u8 {
        match self.of_table(address) {
            0 => self.entry,
            1 => {
                let value = self.table[usize::from(self.entry)][self.part];
                self.next_part();
                value
            }
            2 => self.table_control,
            _ => 0,
        }
    }

    pub fn write_table(&mut self, address: u32, value: u8) {
        match self.of_table(address) {
            0 => (self.entry, self.part) = (value, 0),
            1 => {
                self.table[usize::from(self.entry)][self.part] = value;
                self.next_part();
            }
            2 => self.table_control = value,
            _ => {}
        }
    }

    fn next_part(&mut self) {
        self.part += 1;
        if self.part == 3 {
            self.part = 0;
            self.entry = self.entry.wrapping_add(1);
        }
    }

    pub fn read_sound(&mut self, address: u32) -> u8 {
        if let Some(asc) = &mut self.asc {
            return asc.read(address);
        }
        match address & 0xFFF {
            0x800 => if self.sonora { 0xBC } else { 0xE8 },
            0x804 => {
                self.sound.wants = false;
                let held = self.sound.bytes.len();
                let one = u8::from(held <= BUFFER / 2) | u8::from(held == 0 || held == BUFFER) << 1;
                // Sonora has the second channel's flags too, which are the same.
                if self.sonora { one * 5 } else { one }
            }
            at @ 0x801..=0x80F => self.sound.registers[(at & 15) as usize],
            _ => 0,
        }
    }

    pub fn write_sound(&mut self, address: u32, value: u8) {
        if let Some(asc) = &mut self.asc {
            return asc.write(address, value);
        }
        match address & 0xFFF {
            0..=0x3FF => {
                if self.sound.bytes.len() < BUFFER {
                    self.sound.bytes.push_back(value);
                }
            }
            0x803 => {
                self.sound.registers[3] = value;
                if value & 0x80 != 0 {
                    self.sound.bytes.clear();
                    self.sound.last = 0x80;
                }
            }
            0x80A if self.spice && value & 1 != 0 => self.sound.bytes.clear(),
            0x804 | 0x800 => {}
            at @ 0x801..=0x80F => self.sound.registers[(at & 15) as usize] = value,
            _ => {}
        }
    }

    /// The next sample, one each line of the older screens, which is 22,255 a second; from -1 to 1 with the volume.
    pub fn sample(&mut self) -> f64 {
        if let Some(asc) = &mut self.asc {
            return asc.sample();
        }
        let sound = &mut self.sound;
        if sound.registers[1] & 1 == 0 && !self.spice && !self.sonora {
            return 0.0;
        }
        if let Some(byte) = sound.bytes.pop_front() {
            sound.last = byte;
            sound.wants |= matches!(sound.bytes.len(), 0 | 512);
        }
        (f64::from(sound.last) - 128.0) / 128.0 * f64::from(sound.registers[6] >> 5) / 7.0
    }

    /// The picture's end: its interrupt, and when the next is.
    pub fn end_picture(&mut self, ram: &[u8]) {
        let from = if self.asc.is_some() { 0..320 * 1024 } else { IN_RAM..IN_RAM + 512 / 8 * 342 };
        if (self.monitor == Monitor::Nine || self.asc.is_some())
            && let Some(picture) = ram.get(from)
        {
            self.vram[..picture.len()].copy_from_slice(picture);
        }
        self.slots |= PICTURE_END;
        if self.asc.is_some() {
            // 45 of the 525 lines, or 48 of the portrait screen's 918.
            self.begins_at = self.picture_at + self.monitor.frame() * if self.monitor == Monitor::Portrait { 48 } else { 45 } / if self.monitor == Monitor::Portrait { 918 } else { 525 };
        }
        self.picture_at += self.monitor.frame();
    }

    pub fn begin_picture(&mut self) {
        self.slots &= !PICTURE_END;
        self.begins_at = u64::MAX;
    }

    /// The picture's size. Sonora has another for each screen, with more dots across or fewer lines down, for thousands of colours.
    pub fn size(&self) -> (usize, usize) {
        match self.monitor {
            Monitor::Twelve if self.sonora && self.control[0] & 0x0F == 0x0A => (560, 384),
            Monitor::Thirteen if self.sonora && self.control[0] & 0x0F == 0x0E => (640, 400),
            monitor => monitor.size(),
        }
    }

    /// The picture as the video memory has it now.
    pub fn picture(&self, into: &mut Vec<[u8; 3]>) {
        let (width, height) = self.size();
        into.clear();
        if self.monitor == Monitor::Nine {
            into.extend(self.vram[..width / 8 * height].iter().flat_map(|byte| (0..8).map(move |bit| if byte << bit & 0x80 != 0 { [0; 3] } else { [0xFF; 3] })));
            return;
        }
        // Turned off, it's black.
        if if self.sonora { self.control[0] & 0x80 != 0 } else { self.video & 0x40 != 0 } {
            into.resize(width * height, [0; 3]);
            return;
        }
        let depth = if self.sonora { self.control[1] } else { self.video } & 7;
        // Sonora's lines have nothing between them, and nor do the IIci's.
        let stride = if self.sonora || self.asc.is_some() { (width << depth.min(4)) / 8 } else { STRIDE };
        for row in self.vram.chunks_exact(stride).take(height) {
            match depth {
                0..=2 => {
                    // The bits of a dot are the top ones of its place in the table, and the rest of that are ones. On the IIci they're the
                    // bottom ones.
                    let bits = 1 << depth;
                    let rest = 0xFF >> bits;
                    let low = if self.asc.is_some() { 8 - bits as u32 } else { 0 };
                    into.extend((0..width).map(|x| {
                        let at = x * bits;
                        self.table[usize::from((row[at / 8] << (at % 8) & !rest | rest).rotate_left(8 - low))]
                    }));
                }
                3 => into.extend(row[..width].iter().map(|dot| self.table[usize::from(*dot)])),
                _ => into.extend((0..width).map(|x| {
                    if x * 2 + 2 > stride {
                        return [0; 3];
                    }
                    let dot = u16::from_be_bytes([row[x * 2], row[x * 2 + 1]]);
                    [10, 5, 0].map(|shift| {
                        let five = (dot >> shift & 31) as u8;
                        five << 3 | five >> 2
                    })
                })),
            }
        }
        // The portrait screen shows greys, by the wire the others have for blue.
        if self.monitor == Monitor::Portrait {
            into.iter_mut().for_each(|dot| *dot = [dot[2]; 3]);
        }
    }
}
