//! The PC put together: the processor, the board's chips and the cards in its slots, clocked together. The board
//! (`Board`) is what the processor drives: it answers each bus cycle, brings its chips up to the processor's clock
//! before each one, and holds the processor up for the wait states each part adds. `Pc` is the machine as the
//! window sees it: frames to run, keys, the picture, the sound, the debugger's stops and snapshots.
//!
//! The models: the IBM PC 5150 and XT 5160, the Compaq Portable, the PCjr and the Tandy 1000 with a 4.77 MHz 8088,
//! and the Amstrad PC1512 and PC1640 with an 8 MHz 8086. Each runs Limoniter's own BIOS (`bios.rs`), or the person's
//! own ROMs where they have them (the PCjr, Tandy and PC1640 only ours).
//!
//! The PCjr here is what its programs see, not all of its board: its video, sound, memory's speed and model byte are
//! its own, but the keyboard and the floppy disk are wired as the PC's are (the real one takes keys by NMI and has no
//! DMA), which its own BIOS hides from programs that ask it.

use super::amstrad::Amstrad;
use super::bus::{Answer, Bus, Cycle, Width};
use super::card::{Card, Decode, Picture, Slot};
use super::cga::{self, Cga};
use super::cpu::{Cpu, Model as CpuModel, Registers, Stop};
use super::dma::{Dma, Kind as DmaKind, Refresh};
use super::fdc::{Disk, DriveKind, Fdc};
use super::font::PcFont;
use super::hdc::{HardDisk, Hdc};
use super::jr::{self, JrVideo};
use super::keyboard::Keyboard;
use super::mda::{self, Mda};
use super::pic::Pic;
use super::pit::{PIT_HZ, Pit};
use super::ppi::{self, Ppi, Switches};
use super::speaker::Speaker;
use super::tandy_sound::{self, TandySound};
use std::collections::{BTreeSet, VecDeque};

/// The crystal every PC clock comes from: 14.31818 MHz, four times the NTSC colour carrier.
pub const CRYSTAL_HZ: f64 = 14_318_180.0;
/// The IBM PC's processor clock, the crystal divided by three.
pub const PC_HZ: f64 = CRYSTAL_HZ / 3.0;
/// The PC1512's 8086.
pub const PC1512_HZ: f64 = 8_000_000.0;
/// The processor clocks a DMA cycle holds the processor off the bus for (the 8237's four states and the hand-over).
const DMA_CLOCKS: u32 = 5;
/// The wait states of memory the PCjr's (and the Tandy's) video shares: an average, as IBM's manual gives it.
const JR_RAM_WAIT: u32 = 2;

/// Which PC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    /// The IBM PC 5150, with its cassette port.
    Ibm5150,
    /// The IBM XT 5160, with its hard disk adapter.
    Ibm5160,
    /// The Compaq Portable: an XT-like board with Compaq's own display, CGA whose text is drawn on a 640x400 grid
    /// as sharp as MDA's.
    CompaqPortable,
    /// The Amstrad PC1512: 8086 at 8 MHz, its 640x200 16-colour mode, its mouse, joystick and battery-backed clock.
    Pc1512,
    /// The Amstrad PC1640: the PC1512's board with 640K and the Paradise EGA on it.
    Pc1640,
    /// The IBM PCjr: 128K, its 16-colour modes with the picture in main memory, and its three-voice sound chip.
    Pcjr,
    /// The Tandy 1000: a PC with the PCjr's graphics and sound, and room for 640K.
    Tandy1000,
}

impl Model {
    pub const ALL: [Model; 7] =
        [Model::Ibm5150, Model::Ibm5160, Model::CompaqPortable, Model::Pcjr, Model::Tandy1000, Model::Pc1512, Model::Pc1640];

    /// What it's kept as in a saved machine's settings.
    pub fn id(self) -> &'static str {
        match self {
            Model::Ibm5150 => "5150",
            Model::Ibm5160 => "5160",
            Model::CompaqPortable => "compaq",
            Model::Pc1512 => "pc1512",
            Model::Pc1640 => "pc1640",
            Model::Pcjr => "pcjr",
            Model::Tandy1000 => "tandy1000",
        }
    }

    pub fn from_id(id: &str) -> Option<Model> {
        Model::ALL.into_iter().find(|m| m.id() == id)
    }

    /// Its name, which isn't translated.
    pub fn name(self) -> &'static str {
        match self {
            Model::Ibm5150 => "IBM PC 5150",
            Model::Ibm5160 => "IBM PC XT 5160",
            Model::CompaqPortable => "Compaq Portable",
            Model::Pc1512 => "Amstrad PC1512",
            Model::Pc1640 => "Amstrad PC1640",
            Model::Pcjr => "IBM PCjr",
            Model::Tandy1000 => "Tandy 1000",
        }
    }

    pub fn cpu_hz(self) -> f64 {
        if self.is_amstrad() { PC1512_HZ } else { PC_HZ }
    }

    /// Amstrad's two, with the 8086, the mouse port, the joystick and the clock chip.
    pub fn is_amstrad(self) -> bool {
        matches!(self, Model::Pc1512 | Model::Pc1640)
    }

    /// Whether its display is part of it, so there's no choosing one.
    pub fn has_own_display(self) -> bool {
        !matches!(self, Model::Ibm5150 | Model::Ibm5160)
    }

    /// The PCjr's and Tandy's video, whose picture is in the machine's own memory.
    fn jr(self) -> Option<jr::Kind> {
        match self {
            Model::Pcjr => Some(jr::Kind::Pcjr),
            Model::Tandy1000 => Some(jr::Kind::Tandy1000),
            _ => None,
        }
    }

    fn cpu(self) -> CpuModel {
        if self.is_amstrad() { CpuModel::I8086 } else { CpuModel::I8088 }
    }

    /// The byte at F000:FFFE that programs look at: FF for the PC, FE for the XT and those like it, FD for the PCjr.
    /// The Tandy 1000 has the PC's, and a 21h at F000:C000 that tells it apart.
    pub fn model_byte(self) -> u8 {
        match self {
            Model::Ibm5150 | Model::Tandy1000 => 0xFF,
            Model::Pcjr => 0xFD,
            _ => 0xFE,
        }
    }

    /// The memory it can have, K.
    pub fn memory_range(self) -> (u32, u32) {
        match self {
            Model::Ibm5150 => (64, 640),
            Model::Ibm5160 | Model::CompaqPortable => (128, 640),
            Model::Pc1512 => (512, 640),
            Model::Pc1640 => (640, 640),
            Model::Pcjr => (128, 128),
            Model::Tandy1000 => (128, 640),
        }
    }

    /// Whether it comes with the XT's hard disk adapter.
    pub fn has_hard_disk_adapter(self) -> bool {
        matches!(self, Model::Ibm5160 | Model::CompaqPortable)
    }
}

/// The display adapter on the board or in its first slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Display {
    Cga,
    Mda,
    Hercules,
    /// A card plugged in with `Pc::plug` (EGA, VGA) does the showing; the board has none of its own, and the
    /// display switches say "own BIOS".
    Card,
}

impl Display {
    pub const ALL: [Display; 4] = [Display::Cga, Display::Mda, Display::Hercules, Display::Card];

    pub fn id(self) -> &'static str {
        match self {
            Display::Cga => "cga",
            Display::Mda => "mda",
            Display::Hercules => "hercules",
            Display::Card => "card",
        }
    }

    pub fn from_id(id: &str) -> Option<Display> {
        Display::ALL.into_iter().find(|d| d.id() == id)
    }

    pub fn name(self) -> &'static str {
        match self {
            Display::Cga => "CGA",
            Display::Mda => "MDA",
            Display::Hercules => "Hercules",
            Display::Card => "EGA/VGA",
        }
    }
}

/// How a machine is put together.
#[derive(Clone, Debug)]
pub struct Config {
    pub model: Model,
    pub memory_kb: u32,
    pub display: Display,
    /// Floppy drives, 1 to 4.
    pub floppies: u8,
    /// The ROMs: Limoniter's own BIOS unless the person's are given.
    pub roms: Roms,
    /// The character ROM, if the person has one (IBM's 8K, for CGA and MDA alike).
    pub font_rom: Option<Vec<u8>>,
    pub sample_rate: u32,
    /// Composite colour from the CGA's composite output instead of its RGB one.
    pub composite: Option<cga::Output>,
}

impl Config {
    pub fn new(model: Model) -> Config {
        Config {
            model,
            memory_kb: 640,
            display: Display::Cga,
            floppies: 2,
            roms: Roms::Own,
            font_rom: None,
            sample_rate: 48_000,
            composite: None,
        }
    }
}

/// The system ROMs a machine runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Roms {
    /// Limoniter's own BIOS.
    Own,
    /// The person's: the BIOS (put at the top of memory, 8K at FE000h on IBM's, 16K at FC000h on the PC1512's),
    /// and IBM's cassette BASIC (32K at F6000h) when they have it.
    Theirs { bios: Vec<u8>, basic: Option<Vec<u8>> },
}

/// One I/O cycle, as the debugger's log keeps them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IoEntry {
    pub clock: u64,
    pub port: u16,
    pub value: u8,
    pub write: bool,
    /// Where the processor was: the linear address of the instruction.
    pub at: u32,
}

/// A card in a slot, with its decoding.
struct Plugged {
    card: Box<dyn Card>,
    decode: Decode,
}

/// Everything on the processor's bus.
pub struct Board {
    pub model: Model,
    pub slot: Slot,
    pub ram: Vec<u8>,
    /// F0000h to FFFFFh.
    pub rom: Vec<u8>,
    /// Limoniter's hard disk ROM at C8000h, when the machine has the hard disk adapter.
    pub disk_rom: Option<Vec<u8>>,
    pub pit: Pit,
    pub pic: Pic,
    pub dma: Dma,
    refresh: Refresh,
    pub ppi: Ppi,
    pub keyboard: Keyboard,
    pub speaker: Speaker,
    pub fdc: Fdc,
    pub hdc: Option<Hdc>,
    pub cga: Option<Cga>,
    pub mda: Option<Mda>,
    pub amstrad: Option<Amstrad>,
    /// The PCjr's or Tandy 1000's video, which draws from `ram`.
    pub jr: Option<JrVideo>,
    cards: Vec<Plugged>,
    /// The processor clock the board has been brought up to.
    pub clock: u64,
    /// Processor clocks a PIT clock lasts, and the clock of the next.
    pit_period: f64,
    pit_next: f64,
    /// Wait states owed to the processor for DMA cycles it was held off the bus for.
    dma_owed: u32,
    /// Port A0h: NMIs let through.
    nmi_enabled: bool,
    /// The debugger's breakpoints (linear addresses), and where a step over stops.
    pub breakpoints: BTreeSet<u32>,
    pub step_out: Option<u32>,
    /// The last address stopped at, so going on from a breakpoint goes past it.
    stopped_at: Option<u32>,
    /// The I/O log, when it's on.
    pub io_log: Option<VecDeque<IoEntry>>,
    /// The instruction now running, for the log.
    at: u32,
    pub composite: Option<cga::Output>,
    /// The PC1512's and PC1640's 8086 at 8 MHz.
    sixteen: bool,
    /// Bytes written to the hard disks since they were last saved.
    pub disk_writes: u64,
}

impl Board {
    fn new(config: &Config) -> Board {
        let model = config.model;
        let slot = Slot { cpu_hz: model.cpu_hz(), sample_rate: config.sample_rate, sixteen_bit: model.is_amstrad() };
        let (low, high) = model.memory_range();
        let memory = config.memory_kb.clamp(low, high);
        let font = |mda: bool| -> PcFont {
            let from_rom = config.font_rom.as_deref().and_then(|r| {
                if mda { super::font::mda_from_rom(r) } else { super::font::cga_from_rom(r, true) }
            });
            from_rom.unwrap_or_else(|| if mda { super::font::own_mda() } else { super::font::own_cga(false) })
        };
        let display = match model {
            Model::Pc1640 => Display::Card,
            _ if model.has_own_display() => Display::Cga,
            _ => config.display,
        };
        let switch_display = match display {
            Display::Cga => ppi::Display::Cga80,
            Display::Mda | Display::Hercules => ppi::Display::Mda,
            Display::Card => ppi::Display::Own,
        };
        let board = if model == Model::Ibm5150 { ppi::Board::Pc5150 } else { ppi::Board::Xt5160 };
        let switches = Switches {
            floppies: config.floppies.clamp(1, 4),
            fpu: false,
            board_ram_kb: memory.min(256),
            total_ram_kb: memory,
            display: switch_display,
        };
        let mut rom = vec![0xFF; 0x10000];
        match &config.roms {
            Roms::Own => rom.copy_from_slice(&super::bios::image(model)),
            Roms::Theirs { bios, basic } => {
                let n = bios.len().min(0x10000);
                rom[0x10000 - n..].copy_from_slice(&bios[bios.len() - n..]);
                if let Some(basic) = basic {
                    let n = basic.len().min(0x8000);
                    rom[0x6000..0x6000 + n].copy_from_slice(&basic[..n]);
                }
            }
        }
        let disk_rom = model.has_hard_disk_adapter().then(super::bios::disk_rom);
        let mut pc = Board {
            model,
            slot,
            ram: vec![0; memory as usize * 1024],
            rom,
            disk_rom,
            pit: Pit::new(false),
            pic: Pic::default(),
            dma: Dma::default(),
            refresh: Refresh::default(),
            ppi: Ppi::new(board, switches),
            keyboard: Keyboard::default(),
            speaker: Speaker::new(config.sample_rate),
            fdc: Fdc::new(true),
            hdc: model.has_hard_disk_adapter().then(Hdc::default),
            cga: (display == Display::Cga && model.jr().is_none()).then(|| Cga::new(font(false))),
            mda: matches!(display, Display::Mda | Display::Hercules).then(|| Mda::new(font(true), display == Display::Hercules)),
            amstrad: model.is_amstrad().then(Amstrad::new),
            jr: model.jr().map(|kind| {
                let mut video = JrVideo::new(kind, font(false));
                // The video's 128K is the first on the PCjr and the last on the Tandy.
                video.bank_base = if kind == jr::Kind::Pcjr { 0 } else { (memory - 128) * 1024 };
                video
            }),
            cards: Vec::new(),
            clock: 0,
            pit_period: model.cpu_hz() / PIT_HZ,
            pit_next: 0.0,
            dma_owed: 0,
            nmi_enabled: false,
            breakpoints: BTreeSet::new(),
            step_out: None,
            stopped_at: None,
            io_log: None,
            at: 0,
            composite: config.composite,
            sixteen: model.is_amstrad(),
            disk_writes: 0,
        };
        if let Some(cga) = pc.cga.as_mut() {
            // Neither the PC1512's display nor the Compaq's snows.
            cga.snow_enabled = matches!(model, Model::Ibm5150 | Model::Ibm5160);
        }
        pc
    }

    /// The crystal's dots at a processor clock.
    fn dot(&self, clock: u64) -> u64 {
        if self.sixteen { (clock as f64 * CRYSTAL_HZ / PC1512_HZ) as u64 } else { clock * 3 }
    }

    fn mda_dot(&self, clock: u64) -> u64 {
        if self.sixteen { (clock as f64 * mda::DOT_HZ / PC1512_HZ) as u64 } else { mda::dot_for_cpu_clock(clock) }
    }

    fn us(&self, clocks: u64) -> f64 {
        clocks as f64 * 1e6 / self.slot.cpu_hz
    }

    /// Brings every chip up to a processor clock.
    fn bring_to(&mut self, clock: u64) {
        if clock <= self.clock {
            return;
        }
        let from = self.clock;
        self.clock = clock;
        let until = clock as f64;
        while self.pit_next <= until {
            self.pit_next += self.pit_period;
            let outs = self.pit.tick();
            self.pic.set_irq(0, outs & 1 != 0);
            self.refresh.update(&mut self.dma, outs & 2 != 0);
            self.speaker.tick(outs & 4 != 0, self.ppi.speaker_data());
        }
        let us = self.us(clock - from);
        // The disks in small steps with the DMA between, so that a stretch of clocks with no bus cycle (a long
        // multiply, a halt) can't let a byte pass that the DMA would have taken.
        let mut left = us;
        while left > 0.0 {
            let step = left.min(8.0);
            left -= step;
            self.fdc.advance(step);
            if let Some(hdc) = self.hdc.as_mut() {
                hdc.advance(step);
            }
            self.dma_cycles();
        }
        self.keyboard.update(&mut self.ppi, us);
        if let Some(a) = self.amstrad.as_mut() {
            a.advance(us);
        }
        self.dma_cycles();
        self.lines();
        let dot = self.dot(clock);
        if let Some(cga) = self.cga.as_mut() {
            cga.run_to(dot);
        }
        if let Some(video) = self.jr.as_mut() {
            video.run_to(dot, &self.ram);
        }
        let mdot = self.mda_dot(clock);
        if let Some(mda) = self.mda.as_mut() {
            mda.run_to(mdot);
        }
        for p in &mut self.cards {
            p.card.run_to(clock);
        }
    }

    /// The interrupt lines into the 8259.
    fn lines(&mut self) {
        let mut cards = 0u8;
        for p in &self.cards {
            cards |= p.card.irq();
        }
        self.pic.set_irq(1, self.ppi.irq1());
        // On the PCjr IRQ 5 is the picture's vertical retrace.
        let retrace = self.model == Model::Pcjr && self.jr.as_ref().is_some_and(|v| v.in_retrace());
        self.pic.set_irq(5, self.hdc.as_ref().is_some_and(|h| h.irq()) || cards & 0x20 != 0 || retrace);
        self.pic.set_irq(6, self.fdc.irq() || cards & 0x40 != 0);
        for line in [2u8, 3, 4, 7] {
            self.pic.set_irq(line, cards >> line & 1 != 0);
        }
    }

    /// The DMA controller's cycles: memory refresh, the floppy, the hard disk and cards. The hard disk's adapter has a
    /// whole sector ready at once, but gives a byte at a time and lets the processor have the bus between them.
    fn dma_cycles(&mut self) {
        let mut disk_served = false;
        for _ in 0..2048 {
            let mut card_dreq = 0u8;
            for p in &self.cards {
                card_dreq |= p.card.dreq();
            }
            self.dma.set_dreq(1, card_dreq & 2 != 0);
            self.dma.set_dreq(2, self.fdc.dreq() || card_dreq & 4 != 0);
            self.dma.set_dreq(3, !disk_served && self.hdc.as_ref().is_some_and(|h| h.dreq()) || card_dreq & 8 != 0);
            let Some(channel) = self.dma.pending() else { return };
            let t = self.dma.transfer(channel);
            self.dma_owed += DMA_CLOCKS;
            match channel {
                0 => Refresh::served(&mut self.dma),
                2 if self.fdc.dreq() => {
                    match t.kind {
                        DmaKind::Write => {
                            let v = self.fdc.dma_read();
                            self.poke(t.address, v);
                        }
                        DmaKind::Read => {
                            let v = self.peek(t.address);
                            self.fdc.dma_write(v);
                        }
                        DmaKind::Verify => {
                            self.fdc.dma_read();
                        }
                    }
                    if t.terminal {
                        self.fdc.terminal_count();
                    }
                }
                3 if !disk_served && self.hdc.as_ref().is_some_and(|h| h.dreq()) => {
                    disk_served = true;
                    match t.kind {
                        DmaKind::Write => {
                            let v = self.hdc.as_mut().unwrap().dma_read();
                            self.poke(t.address, v);
                        }
                        DmaKind::Read => {
                            let v = self.peek(t.address);
                            self.hdc.as_mut().unwrap().dma_write(v);
                            self.disk_writes += 1;
                        }
                        DmaKind::Verify => {
                            self.hdc.as_mut().unwrap().dma_read();
                        }
                    }
                }
                _ => {
                    let Some(i) = self.cards.iter().position(|p| p.card.dreq() >> channel & 1 != 0) else { continue };
                    match t.kind {
                        DmaKind::Write => {
                            let v = self.cards[i].card.dma_read(channel);
                            self.poke(t.address, v);
                        }
                        DmaKind::Read => {
                            let v = self.peek(t.address);
                            self.cards[i].card.dma_write(channel, v);
                        }
                        DmaKind::Verify => {}
                    }
                    if t.terminal {
                        self.cards[i].card.terminal_count(channel);
                    }
                }
            }
        }
    }

    /// A byte of memory as the DMA controller and the debugger see it: no wait states, nothing moved on.
    pub fn peek(&self, address: u32) -> u8 {
        let a = address & 0xF_FFFF;
        if self.cards.iter().any(|p| p.decode.has_memory(a)) {
            // A card's memory can't be read without its taking part; the debugger sees FFh.
            return 0xFF;
        }
        match a {
            _ if (a as usize) < self.ram.len() => self.ram[a as usize],
            0xB8000..=0xBFFFF if self.jr.is_some() => self.jr_address(a).map_or(0xFF, |at| self.ram[at]),
            0xB0000..=0xBFFFF if self.mda.is_some() => {
                let m = self.mda.as_ref().unwrap();
                m.decode(a - 0xB0000).map_or(0xFF, |o| m.vram[o])
            }
            0xB8000..=0xBFFFF if self.cga.is_some() => match &self.amstrad {
                Some(am) => am.read_plane(self.cga.as_ref().unwrap(), a - 0xB8000),
                None => self.cga.as_ref().unwrap().vram[(a & 0x3FFF) as usize],
            },
            0xC8000..=0xC9FFF if self.disk_rom.is_some() => self.disk_rom.as_ref().unwrap()[(a - 0xC8000) as usize],
            0xF0000..=0xFFFFF => self.rom[(a - 0xF0000) as usize],
            _ => 0xFF,
        }
    }

    /// A byte written by the DMA controller or the debugger.
    pub fn poke(&mut self, address: u32, value: u8) {
        let a = address & 0xF_FFFF;
        match a {
            _ if (a as usize) < self.ram.len() => self.ram[a as usize] = value,
            0xB8000..=0xBFFFF if self.jr.is_some() => {
                if let Some(at) = self.jr_address(a) {
                    self.ram[at] = value;
                }
            }
            0xB0000..=0xBFFFF if self.mda.is_some() => {
                let m = self.mda.as_mut().unwrap();
                if let Some(o) = m.decode(a - 0xB0000) {
                    m.vram[o] = value;
                }
            }
            0xB8000..=0xBFFFF if self.cga.is_some() => match self.amstrad.as_mut() {
                Some(am) => am.write_planes(self.cga.as_mut().unwrap(), a - 0xB8000, value),
                None => self.cga.as_mut().unwrap().vram[(a & 0x3FFF) as usize] = value,
            },
            _ => {}
        }
    }

    /// Where in memory the PCjr's or Tandy's video window at B8000h leads now.
    fn jr_address(&self, address: u32) -> Option<usize> {
        self.jr.as_ref()?.cpu_address(address).map(|a| a as usize).filter(|a| *a < self.ram.len())
    }

    /// The wait states of main memory: the PCjr's video takes its turns with it.
    fn ram_wait(&self) -> u32 {
        if self.model == Model::Pcjr { JR_RAM_WAIT } else { 0 }
    }

    /// A byte read by the processor: the byte and its wait states.
    fn read_byte(&mut self, address: u32, clock: u64) -> (u8, u32) {
        let a = address & 0xF_FFFF;
        if let Some(p) = self.cards.iter_mut().find(|p| p.decode.has_memory(a)) {
            p.card.run_to(clock);
            return p.card.memory_read(a, clock);
        }
        if (a as usize) < self.ram.len() {
            return (self.ram[a as usize], self.ram_wait());
        }
        match a {
            0xB8000..=0xBFFFF if self.jr.is_some() => (self.peek(a), JR_RAM_WAIT),
            0xB0000..=0xBFFFF if self.mda.is_some() => {
                let dot = self.mda_dot(clock + 2);
                (self.mda.as_mut().unwrap().cpu_read(a - 0xB0000, dot).unwrap_or(0xFF), 1)
            }
            0xB8000..=0xBFFFF if self.cga.is_some() => {
                let dot = self.dot(clock + 2);
                let sixteen = self.sixteen;
                let cga = self.cga.as_mut().unwrap();
                let (v, wait) = cga.cpu_read(a - 0xB8000, dot);
                match &self.amstrad {
                    Some(am) => (am.read_plane(cga, a - 0xB8000), 2),
                    None => (v, if sixteen { 2 } else { wait }),
                }
            }
            _ => (self.peek(a), 0),
        }
    }

    fn write_byte(&mut self, address: u32, value: u8, clock: u64) -> u32 {
        let a = address & 0xF_FFFF;
        if let Some(p) = self.cards.iter_mut().find(|p| p.decode.has_memory(a)) {
            p.card.run_to(clock);
            return p.card.memory_write(a, value, clock);
        }
        if (a as usize) < self.ram.len() {
            self.ram[a as usize] = value;
            return self.ram_wait();
        }
        match a {
            0xB8000..=0xBFFFF if self.jr.is_some() => {
                self.poke(a, value);
                JR_RAM_WAIT
            }
            0xB0000..=0xBFFFF if self.mda.is_some() => {
                let dot = self.mda_dot(clock + 2);
                self.mda.as_mut().unwrap().cpu_write(a - 0xB0000, value, dot);
                1
            }
            0xB8000..=0xBFFFF if self.cga.is_some() => {
                let dot = self.dot(clock + 2);
                let cga = self.cga.as_mut().unwrap();
                match self.amstrad.as_mut() {
                    Some(am) => {
                        cga.run_to(dot);
                        am.write_planes(cga, a - 0xB8000, value);
                        2
                    }
                    None => cga.cpu_write(a - 0xB8000, value, dot),
                }
            }
            _ => 0,
        }
    }

    fn log(&mut self, port: u16, value: u8, write: bool, clock: u64) {
        let at = self.at;
        if let Some(log) = self.io_log.as_mut() {
            if log.len() >= 4096 {
                log.pop_front();
            }
            log.push_back(IoEntry { clock, port, value, write, at });
        }
    }

    pub fn port_read(&mut self, port: u16, clock: u64) -> u8 {
        let v = self.port_in(port, clock);
        self.log(port, v, false, clock);
        v
    }

    fn port_in(&mut self, port: u16, clock: u64) -> u8 {
        if let Some(p) = self.cards.iter_mut().find(|p| p.decode.has_port(port)) {
            p.card.run_to(clock);
            return p.card.io_read(port, clock).0;
        }
        let p = port & 0x3FF;
        if let Some(am) = self.amstrad.as_mut()
            && let Some(v) = am.io_read(p, self.cga.as_ref())
        {
            return v;
        }
        match p {
            0x00..=0x1F => self.dma.read(p & 0x0F),
            0x20..=0x3F => self.pic.read(p & 1),
            0x40..=0x5F => self.pit.read(p & 3),
            0x60..=0x7F => {
                let out2 = self.pit.out(2);
                self.ppi.read(p & 3, out2)
            }
            0x80..=0x9F => self.dma.read_page(p),
            0x320..=0x323 if self.hdc.is_some() => self.hdc.as_mut().unwrap().read(p),
            0x3F0..=0x3F7 => self.fdc.read(p),
            0x3D0..=0x3DF if self.cga.is_some() => {
                let dot = self.dot(clock + 2);
                self.cga.as_mut().unwrap().io_read(p, dot)
            }
            0x3D0..=0x3DF if self.jr.is_some() => {
                let dot = self.dot(clock + 2);
                self.jr.as_mut().unwrap().io_read(p, dot, &self.ram).unwrap_or(0xFF)
            }
            0x3B0..=0x3BF if self.mda.is_some() => {
                let dot = self.mda_dot(clock + 2);
                self.mda.as_mut().unwrap().io_read(p, dot)
            }
            _ => 0xFF,
        }
    }

    pub fn port_write(&mut self, port: u16, value: u8, clock: u64) {
        self.log(port, value, true, clock);
        if let Some(i) = self.cards.iter().position(|p| p.decode.has_port(port)) {
            let p = &mut self.cards[i];
            p.card.run_to(clock);
            p.card.io_write(port, value, clock);
            p.decode = Decode::of(p.card.as_ref());
            return;
        }
        let p = port & 0x3FF;
        if let Some(am) = self.amstrad.as_mut()
            && am.io_write(p, value)
        {
            return;
        }
        match p {
            0x00..=0x1F => self.dma.write(p & 0x0F, value),
            0x20..=0x3F => self.pic.write(p & 1, value),
            0x40..=0x5F => self.pit.write(p & 3, value),
            0x60..=0x7F => {
                self.ppi.write(p & 3, value);
                self.pit.set_gate(2, self.ppi.timer2_gate());
                // The PCjr's and Tandy's sound chip hears port B too (its multiplexer).
                if p == 0x61 {
                    let tick = self.dot(clock);
                    for c in &mut self.cards {
                        if let Some(t) = c.card.as_any_mut().downcast_mut::<TandySound>() {
                            t.port_b(value, tick);
                        }
                    }
                }
            }
            0x80..=0x9F => self.dma.write_page(p, value),
            0xA0..=0xBF => self.nmi_enabled = value & 0x80 != 0,
            0x320..=0x323 if self.hdc.is_some() => self.hdc.as_mut().unwrap().write(p, value),
            0x3F0..=0x3F7 => self.fdc.write(p, value),
            0x3D0..=0x3DF if self.cga.is_some() => {
                let dot = self.dot(clock + 2);
                self.cga.as_mut().unwrap().io_write(p, value, dot)
            }
            0x3D0..=0x3DF if self.jr.is_some() => {
                let dot = self.dot(clock + 2);
                self.jr.as_mut().unwrap().io_write(p, value, dot, &self.ram)
            }
            0x3B0..=0x3BF if self.mda.is_some() => {
                let dot = self.mda_dot(clock + 2);
                self.mda.as_mut().unwrap().io_write(p, value, dot)
            }
            _ => {}
        }
    }

    fn owed(&mut self) -> u32 {
        std::mem::take(&mut self.dma_owed)
    }
}

impl Bus for Board {
    fn memory_read(&mut self, cycle: Cycle) -> Answer {
        self.bring_to(cycle.clock);
        let (lo, w1) = self.read_byte(cycle.address, cycle.clock);
        let (data, wait) = match cycle.width {
            Width::Byte => (u16::from(lo), w1),
            Width::Word => {
                let (hi, w2) = self.read_byte(cycle.address + 1, cycle.clock);
                (u16::from(lo) | u16::from(hi) << 8, w1.max(w2))
            }
        };
        Answer::new(data, wait + self.owed())
    }

    fn memory_write(&mut self, cycle: Cycle, data: u16) -> u32 {
        self.bring_to(cycle.clock);
        let mut wait = self.write_byte(cycle.address, data as u8, cycle.clock);
        if cycle.width == Width::Word {
            wait = wait.max(self.write_byte(cycle.address + 1, (data >> 8) as u8, cycle.clock));
        }
        wait + self.owed()
    }

    fn io_read(&mut self, cycle: Cycle) -> Answer {
        self.bring_to(cycle.clock);
        let port = cycle.address as u16;
        let lo = self.port_read(port, cycle.clock);
        let data = match cycle.width {
            Width::Byte => u16::from(lo),
            Width::Word => u16::from(lo) | u16::from(self.port_read(port.wrapping_add(1), cycle.clock)) << 8,
        };
        // The PC's board adds a wait state to every I/O cycle.
        Answer::new(data, 1 + self.owed())
    }

    fn io_write(&mut self, cycle: Cycle, data: u16) -> u32 {
        self.bring_to(cycle.clock);
        let port = cycle.address as u16;
        self.port_write(port, data as u8, cycle.clock);
        if cycle.width == Width::Word {
            self.port_write(port.wrapping_add(1), (data >> 8) as u8, cycle.clock);
        }
        1 + self.owed()
    }

    fn acknowledge(&mut self, cycle: Cycle, second: bool) -> Answer {
        self.bring_to(cycle.clock);
        if second { Answer::data(u16::from(self.pic.acknowledge())) } else { Answer::data(0xFF) }
    }

    fn intr(&mut self, clock: u64) -> bool {
        self.bring_to(clock);
        self.pic.intr()
    }

    fn nmi(&mut self, _clock: u64) -> bool {
        self.nmi_enabled && self.ppi.nmi()
    }

    fn advance(&mut self, clock: u64) {
        self.bring_to(clock);
    }

    fn next_event(&mut self, clock: u64) -> u64 {
        // The next PIT clock is the soonest anything regular happens; the disks and keyboard move in microseconds,
        // which is longer than that.
        (self.pit_next.ceil() as u64).max(clock + 1)
    }

    fn pause(&mut self, address: u32, _clock: u64) -> bool {
        self.at = address;
        if self.step_out == Some(address) {
            self.step_out = None;
            self.stopped_at = Some(address);
            return true;
        }
        if !self.breakpoints.is_empty() && self.breakpoints.contains(&address) {
            if self.stopped_at.take() == Some(address) {
                return false;
            }
            self.stopped_at = Some(address);
            return true;
        }
        self.stopped_at = None;
        false
    }
}

/// A snapshot of a whole machine, to go back to.
pub struct Snapshot {
    registers: Registers,
    ram: Vec<u8>,
    cga: Option<(Vec<u8>, u8, u8, [u8; 18])>,
    mda: Option<(Vec<u8>, u8, u8, [u8; 18])>,
    amstrad: Option<Amstrad>,
    jr: Option<JrVideo>,
    pit: Pit,
    pic: Pic,
    dma: Dma,
    ppi: Ppi,
    fdc: Fdc,
    hdc: Option<Hdc>,
    cards: Vec<Vec<u8>>,
}

/// The machine.
pub struct Pc {
    pub cpu: Cpu<Board>,
    pub config: Config,
    /// Paused by the person or the debugger.
    pub paused: bool,
    /// Where it stopped, if the debugger stopped it.
    pub stopped: Option<u32>,
    caught_up: Option<std::time::Instant>,
    owed: f64,
    /// The last picture taken, and the frame count it was taken at.
    picture: Picture,
    picture_frame: u64,
    /// Keys typed in by a program (`type_text`): set 1 codes, down or up, and frames to wait before the next.
    typing: VecDeque<(u8, bool)>,
    typing_wait: u32,
}

impl Pc {
    pub fn new(config: Config) -> Pc {
        let board = Board::new(&config);
        let mut cpu = Cpu::new(config.model.cpu(), board);
        cpu.reset();
        let (model, rate) = (config.model, config.sample_rate);
        let card = config.display == Display::Card && !model.has_own_display();
        let mut pc = Pc {
            cpu,
            config,
            paused: false,
            stopped: None,
            caught_up: None,
            owed: 0.0,
            picture: Picture::default(),
            picture_frame: u64::MAX,
            typing: VecDeque::new(),
            typing_wait: 0,
        };
        // An EGA/VGA display is our VGA card in a slot, with its own BIOS at C0000h.
        if card {
            pc.plug(Box::new(super::video_card::EgaCard::new(super::ega::Model::Vga, super::ega::Monitor::Enhanced)));
            pc.reset();
        }
        if model == Model::Pc1640 {
            pc.plug(Box::new(super::video_card::PegaCard::new()));
            pc.reset();
        }
        match model {
            Model::Pcjr => pc.plug(Box::new(TandySound::new(tandy_sound::Model::Pcjr, rate))),
            Model::Tandy1000 => pc.plug(Box::new(TandySound::new(tandy_sound::Model::Tandy1000, rate))),
            _ => {}
        }
        pc
    }

    pub fn board(&self) -> &Board {
        &self.cpu.bus
    }

    pub fn board_mut(&mut self) -> &mut Board {
        &mut self.cpu.bus
    }

    pub fn model(&self) -> Model {
        self.config.model
    }

    /// Puts a card in the next slot.
    pub fn plug(&mut self, mut card: Box<dyn Card>) {
        let slot = self.cpu.bus.slot;
        card.plug(slot);
        let decode = Decode::of(card.as_ref());
        self.cpu.bus.cards.push(Plugged { card, decode });
    }

    /// The cards plugged in.
    pub fn cards(&self) -> impl Iterator<Item = &dyn Card> {
        self.cpu.bus.cards.iter().map(|p| p.card.as_ref())
    }

    pub fn card_mut<T: 'static>(&mut self) -> Option<&mut T> {
        self.cpu.bus.cards.iter_mut().find_map(|p| p.card.as_any_mut().downcast_mut::<T>())
    }

    /// Puts a floppy in a drive (0 is A:). The drive becomes the kind the disk needs.
    pub fn insert_floppy(&mut self, drive: usize, image: Vec<u8>, write_protected: bool) -> bool {
        let Some(disk) = Disk::from_image(image, write_protected) else { return false };
        let fdc = &mut self.cpu.bus.fdc;
        fdc.drives[drive].kind = DriveKind::for_geometry(disk.geometry);
        fdc.insert(drive, disk);
        true
    }

    /// How many floppy drives the board's switches say there are, which the BIOS reads as it starts.
    pub fn set_floppies(&mut self, count: u8) {
        self.cpu.bus.ppi.switches.floppies = count.clamp(1, 4);
    }

    pub fn eject_floppy(&mut self, drive: usize) -> Option<Disk> {
        self.cpu.bus.fdc.eject(drive)
    }

    pub fn floppy(&self, drive: usize) -> Option<&Disk> {
        self.cpu.bus.fdc.drives[drive].disk.as_ref()
    }

    /// Puts a hard disk on the adapter (0 is C:), making the adapter if there isn't one yet.
    pub fn attach_hard_disk(&mut self, unit: usize, disk: HardDisk) {
        let b = &mut self.cpu.bus;
        let hdc = b.hdc.get_or_insert_with(Hdc::default);
        hdc.disks[unit] = Some(disk);
        let shapes = [0, 1].map(|n| hdc.disks[n].as_ref().map(|d| d.geometry));
        // Our ROM's tables say what's there (the person's own BIOS on an XT still finds the drives through it).
        b.disk_rom = Some(super::bios::disk_rom_for(&shapes));
    }

    pub fn hard_disk(&self, unit: usize) -> Option<&HardDisk> {
        self.cpu.bus.hdc.as_ref().and_then(|h| h.disks[unit].as_ref())
    }

    /// The reset: the processor and every chip start again; memory is kept (the BIOS clears it).
    pub fn reset(&mut self) {
        let b = &mut self.cpu.bus;
        b.pit = Pit::new(false);
        b.pit_next = b.clock as f64;
        b.pic = Pic::default();
        b.dma = Dma::default();
        b.refresh = Refresh::default();
        let (board, switches) = (b.ppi.board, b.ppi.switches);
        b.ppi = Ppi::new(board, switches);
        b.keyboard = Keyboard::default();
        b.nmi_enabled = false;
        let drives = std::mem::replace(&mut b.fdc, Fdc::new(true)).drives;
        b.fdc.drives = drives;
        if let Some(h) = b.hdc.as_mut() {
            let disks = std::mem::take(&mut h.disks);
            *h = Hdc::default();
            h.disks = disks;
        }
        if let Some(a) = b.amstrad.as_mut() {
            a.reset();
        }
        if let Some(video) = b.jr.as_mut() {
            video.reset();
        }
        for p in &mut b.cards {
            p.card.reset();
            p.decode = Decode::of(p.card.as_ref());
        }
        self.cpu.reset();
        self.stopped = None;
        self.typing.clear();
    }

    /// Ctrl+Alt+Del, pressed on its keyboard.
    pub fn ctrl_alt_del(&mut self) {
        use super::keyboard::{ALT, CTRL};
        for (code, down) in [(CTRL, true), (ALT, true), (0x53, true), (0x53, false), (ALT, false), (CTRL, false)] {
            self.typing.push_back((code, down));
        }
    }

    pub fn clock(&self) -> u64 {
        self.cpu.clock()
    }

    /// The processor's clocks in a frame of the display (60 Hz CGA, 50 Hz MDA).
    pub fn frame_clocks(&self) -> u64 {
        let hz = if self.cpu.bus.mda.is_some() { 50.0 } else { 59.92 };
        (self.config.model.cpu_hz() / hz) as u64
    }

    /// Runs to a clock, or to a breakpoint.
    pub fn run_to(&mut self, until: u64) {
        if self.paused {
            return;
        }
        if let Stop::Pause(address) = self.cpu.run(until) {
            self.paused = true;
            self.stopped = Some(address);
        }
    }

    /// One frame's worth of running, with what's typed in by a program.
    pub fn frame(&mut self) {
        if self.paused {
            return;
        }
        if self.typing_wait > 0 {
            self.typing_wait -= 1;
        } else if let Some((code, down)) = self.typing.pop_front() {
            self.cpu.bus.keyboard.key(code, down);
            self.typing_wait = if down { 1 } else { 2 };
        }
        let until = self.cpu.clock() + self.frame_clocks();
        self.run_to(until);
    }

    /// Runs the frames due since last time, at the machine's own speed; after a long wait, only a few.
    pub fn catch_up(&mut self) {
        let now = std::time::Instant::now();
        let since = self.caught_up.replace(now).map_or(0.02, |then| (now - then).as_secs_f64());
        if self.paused {
            self.owed = 0.0;
            return;
        }
        self.owed = (self.owed + since * self.config.model.cpu_hz() / self.frame_clocks() as f64).min(4.0);
        while self.owed >= 1.0 {
            self.owed -= 1.0;
            self.frame();
        }
    }

    /// Runs one instruction and stops.
    pub fn step(&mut self) {
        self.cpu.step();
        self.paused = true;
        self.stopped = Some(self.cpu.address());
    }

    /// Runs one instruction, or a whole CALL, INT, LOOP or REP, and stops after it.
    pub fn step_over(&mut self) {
        let r = self.cpu.registers();
        let lines = self.disassembly(r.cs, r.ip, 1);
        let over = lines.first().filter(|l| {
            let t = l.text.to_ascii_lowercase();
            ["call", "int", "rep", "loop"].iter().any(|w| t.starts_with(w))
        });
        if let Some(l) = over {
            self.cpu.bus.step_out = Some(self.cpu.address() + l.bytes.len() as u32);
            self.go();
        } else {
            self.step();
        }
    }

    /// Goes on from a pause or a stop.
    pub fn go(&mut self) {
        self.paused = false;
        self.stopped = None;
    }

    pub fn pause(&mut self) {
        self.paused = true;
        self.stopped = Some(self.cpu.address());
    }

    /// A key on the PC's keyboard (set 1 code) going down or up.
    pub fn key(&mut self, code: u8, down: bool) {
        self.cpu.bus.keyboard.key(code, down);
    }

    /// Types text, as if keys were pressed one after another (what a US keyboard types).
    pub fn type_text(&mut self, text: &str) {
        use super::keyboard::LEFT_SHIFT;
        for ch in text.chars() {
            let Some((code, shift)) = super::keyboard::code_for_char(ch) else { continue };
            if shift {
                self.typing.push_back((LEFT_SHIFT, true));
            }
            self.typing.push_back((code, true));
            self.typing.push_back((code, false));
            if shift {
                self.typing.push_back((LEFT_SHIFT, false));
            }
        }
    }

    /// Whether everything typed in has gone to the machine.
    pub fn typed(&self) -> bool {
        self.typing.is_empty() && self.cpu.bus.keyboard.waiting() == 0
    }

    /// The PC1512's mouse: moved by counts, and its two buttons.
    pub fn mouse(&mut self, dx: i32, dy: i32, buttons: [bool; 2]) {
        let b = &mut self.cpu.bus;
        if let Some(a) = b.amstrad.as_mut() {
            for (code, down) in a.mouse(dx, dy, buttons) {
                b.keyboard.key(code, down);
            }
        }
    }

    /// The PC1512's joystick: up, down, left, right and its two buttons. They come to the PC as keys.
    pub fn joystick(&mut self, state: [bool; 6]) {
        let b = &mut self.cpu.bus;
        if let Some(a) = b.amstrad.as_mut() {
            for (code, down) in a.joystick(state) {
                b.keyboard.key(code, down);
            }
        }
    }

    /// The picture now: a card's if one is showing, else the board's adapter's.
    pub fn picture(&mut self) -> &Picture {
        let b = &self.cpu.bus;
        let frame = b.cga.as_ref().map(|c| c.frames).or(b.mda.as_ref().map(|m| m.frames)).or(b.jr.as_ref().map(|v| v.frames)).unwrap_or(0)
            + b.cards.iter().map(|p| p.card.frames()).sum::<u64>();
        if frame != self.picture_frame {
            self.picture_frame = frame;
            self.picture = self.make_picture();
        }
        &self.picture
    }

    fn make_picture(&self) -> Picture {
        let b = &self.cpu.bus;
        if let Some(p) = b.cards.iter().find_map(|p| p.card.picture()) {
            return p;
        }
        if let Some(cga) = &b.cga {
            if let Some(am) = &b.amstrad
                && let Some(p) = am.picture(cga)
            {
                return p;
            }
            if self.config.model == Model::CompaqPortable
                && let Some(p) = super::amstrad::compaq_text(cga)
            {
                return p;
            }
            return Picture {
                width: cga::WIDTH,
                height: cga::HEIGHT,
                rgba: cga.picture(b.composite.unwrap_or(cga::Output::Rgb)),
                aspect: cga::ASPECT,
            };
        }
        if let Some(video) = &b.jr {
            return Picture { width: jr::WIDTH, height: jr::HEIGHT, rgba: video.picture(), aspect: cga::ASPECT };
        }
        if let Some(mda) = &b.mda {
            return Picture { width: mda::WIDTH, height: mda::HEIGHT, rgba: mda.picture(), aspect: 4.0 / 3.0 };
        }
        Picture { width: 320, height: 200, rgba: vec![0; 320 * 200 * 4], aspect: 4.0 / 3.0 }
    }

    /// The sound made since last asked: stereo, at the sample rate the machine was made with.
    pub fn take_sound(&mut self) -> Vec<[f32; 2]> {
        let b = &mut self.cpu.bus;
        let speaker = b.speaker.take();
        // With a Tandy or PCjr sound chip the speaker is heard only when its multiplexer lets it through.
        let heard = b.cards.iter().all(|c| c.card.as_any().downcast_ref::<TandySound>().is_none_or(|t| t.speaker_heard()));
        let mut out: Vec<[f32; 2]> = speaker.into_iter().map(|s| if heard { [s, s] } else { [0.0; 2] }).collect();
        for p in &mut b.cards {
            let more = p.card.take_sound();
            if out.len() < more.len() {
                out.resize(more.len(), [0.0; 2]);
            }
            for (o, m) in out.iter_mut().zip(more) {
                o[0] += m[0];
                o[1] += m[1];
            }
        }
        out
    }

    /// The text on the screen in a text mode, a line each, for tests and the debugger.
    pub fn screen_text(&self) -> String {
        let b = &self.cpu.bus;
        let (vram, start, columns): (&[u8], usize, usize) = if let Some(cga) = &b.cga {
            let columns = if cga.mode & 1 != 0 { 80 } else { 40 };
            (&cga.vram, usize::from(cga.crtc.start_address()) * 2, columns)
        } else if let Some(mda) = &b.mda {
            (&mda.vram[..4096], usize::from(mda.crtc.start_address()) * 2, 80)
        } else if let Some(video) = &b.jr {
            (video.text_page(&b.ram), usize::from(video.crtc.start_address()) * 2, video.text_columns())
        } else {
            return String::new();
        };
        let mut s = String::new();
        for row in 0..25 {
            let line: String = (0..columns)
                .map(|c| {
                    let ch = vram[(start + (row * columns + c) * 2) % vram.len()];
                    if (0x20..0x7F).contains(&ch) { ch as char } else { ' ' }
                })
                .collect();
            s.push_str(line.trim_end());
            s.push('\n');
        }
        s
    }

    /// Keeps the whole machine as it is now, to go back to.
    pub fn snapshot(&self) -> Snapshot {
        let b = &self.cpu.bus;
        Snapshot {
            registers: self.cpu.registers(),
            ram: b.ram.clone(),
            cga: b.cga.as_ref().map(|c| (c.vram.clone(), c.mode, c.colour, c.crtc.regs)),
            mda: b.mda.as_ref().map(|m| (m.vram.clone(), m.mode, m.config, m.crtc.regs)),
            amstrad: b.amstrad.clone(),
            jr: b.jr.clone(),
            pit: b.pit.clone(),
            pic: b.pic.clone(),
            dma: b.dma.clone(),
            ppi: b.ppi.clone(),
            fdc: b.fdc.clone(),
            hdc: b.hdc.clone(),
            cards: b.cards.iter().map(|p| p.card.save()).collect(),
        }
    }

    /// Goes back to a snapshot. The processor starts again at the instruction it had got to (its prefetch queue
    /// and the bus cycle it was in aren't kept).
    pub fn restore(&mut self, s: &Snapshot) {
        let b = &mut self.cpu.bus;
        b.ram.clone_from(&s.ram);
        if let (Some(c), Some((vram, mode, colour, regs))) = (b.cga.as_mut(), &s.cga) {
            c.vram.clone_from(vram);
            c.mode = *mode;
            c.colour = *colour;
            c.crtc.regs = *regs;
        }
        if let (Some(m), Some((vram, mode, config, regs))) = (b.mda.as_mut(), &s.mda) {
            m.vram.clone_from(vram);
            m.mode = *mode;
            m.config = *config;
            m.crtc.regs = *regs;
        }
        if s.amstrad.is_some() {
            b.amstrad.clone_from(&s.amstrad);
        }
        if let (Some(video), Some(kept)) = (b.jr.as_mut(), &s.jr) {
            // Its registers and picture, at the time it is now.
            let (dot, frames) = (video.dot, video.frames);
            *video = kept.clone();
            (video.dot, video.frames) = (dot, frames.max(kept.frames));
        }
        b.pit = s.pit.clone();
        b.pic = s.pic.clone();
        b.dma = s.dma.clone();
        b.ppi = s.ppi.clone();
        b.fdc = s.fdc.clone();
        b.hdc.clone_from(&s.hdc);
        b.pit_next = b.clock as f64;
        for (p, state) in b.cards.iter_mut().zip(&s.cards) {
            if !state.is_empty() {
                p.card.load(state);
                p.decode = Decode::of(p.card.as_ref());
            }
        }
        self.cpu.set_registers(&s.registers);
        self.cpu.flush_piq();
    }

    /// The instructions from CS:IP, `n` of them.
    pub fn disassembly(&self, cs: u16, ip: u16, n: usize) -> Vec<super::cpu_view::Line> {
        super::cpu_view::disassemble(|a| self.cpu.bus.peek(a), cs, ip, n)
    }
}

#[cfg(test)]
#[path = "machine_tests.rs"]
mod tests;
