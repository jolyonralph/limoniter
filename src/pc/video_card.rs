//! The EGA and VGA as cards in the PC's slots (see `card`): the card (`ega`) with Limoniter's own option ROM
//! (`video_rom`) at C0000h, its ports and memory windows as the card's registers place them, its vertical retrace
//! interrupt on IRQ 2, and its picture. And the PC1640's Paradise EGA (`pega`) as its board has it, answering the
//! CGA's, MDA's and Hercules' ports and memory too.

use super::card::{Card, Picture, Slot};
use super::ega::{Ega, Model, Monitor};
use super::font;
use super::pega::Pega;
use std::any::Any;
use std::ops::RangeInclusive;

pub struct EgaCard {
    pub ega: Ega,
    pub rom: Vec<u8>,
    slot: Slot,
}

impl EgaCard {
    pub fn new(model: Model, monitor: Monitor) -> EgaCard {
        EgaCard { ega: Ega::new(model, monitor), rom: super::video_rom::build(model, monitor), slot: Slot::default() }
    }

    fn dot(&self, clock: u64) -> u64 {
        self.slot.dot(clock)
    }

    fn rom_range(&self) -> RangeInclusive<u32> {
        super::video_rom::ADDRESS..=super::video_rom::ADDRESS + self.rom.len() as u32 - 1
    }
}

impl Card for EgaCard {
    fn name(&self) -> String {
        match self.ega.model {
            Model::Vga => "VGA".to_string(),
            Model::Ega { kilobytes } => format!("EGA ({kilobytes}K)"),
        }
    }

    fn plug(&mut self, slot: Slot) {
        self.slot = slot;
    }

    fn ports(&self) -> Vec<RangeInclusive<u16>> {
        let base = if self.ega.misc & 1 != 0 { 0x3D0 } else { 0x3B0 };
        vec![0x3C0..=0x3CF, base + 4..=base + 5, base + 0x0A..=base + 0x0A]
    }

    fn memory(&self) -> Vec<RangeInclusive<u32>> {
        let mut windows = vec![self.rom_range()];
        if self.ega.is_vga() || self.ega.misc & 0x02 != 0 {
            windows.push(match self.ega.gc[6] >> 2 & 3 {
                0 => 0xA0000..=0xBFFFF,
                1 => 0xA0000..=0xAFFFF,
                2 => 0xB0000..=0xB7FFF,
                _ => 0xB8000..=0xBFFFF,
            });
        }
        windows
    }

    fn option_rom(&self) -> Option<u32> {
        Some(super::video_rom::ADDRESS)
    }

    fn io_read(&mut self, port: u16, clock: u64) -> (u8, u32) {
        let dot = self.dot(clock);
        (self.ega.io_read(port, dot).unwrap_or(0xFF), 0)
    }

    fn io_write(&mut self, port: u16, value: u8, clock: u64) -> u32 {
        let dot = self.dot(clock);
        self.ega.io_write(port, value, dot);
        0
    }

    fn memory_read(&mut self, address: u32, clock: u64) -> (u8, u32) {
        if self.rom_range().contains(&address) {
            return (self.rom[(address - super::video_rom::ADDRESS) as usize], 0);
        }
        let dot = self.dot(clock);
        self.ega.run_to(dot);
        match self.ega.read(address) {
            Some(v) => (v, super::ega::MEMORY_WAIT),
            None => (0xFF, 0),
        }
    }

    fn memory_write(&mut self, address: u32, value: u8, clock: u64) -> u32 {
        if self.rom_range().contains(&address) {
            return 0;
        }
        let dot = self.dot(clock);
        self.ega.run_to(dot);
        if self.ega.write(address, value) { super::ega::MEMORY_WAIT } else { 0 }
    }

    fn run_to(&mut self, clock: u64) {
        let dot = self.dot(clock);
        self.ega.run_to(dot);
    }

    fn irq(&self) -> u8 {
        if self.ega.irq() { 1 << 2 } else { 0 }
    }

    fn picture(&self) -> Option<Picture> {
        let (width, height, rgba) = self.ega.picture();
        (width > 0 && height > 0).then_some(Picture { width, height, rgba, aspect: 4.0 / 3.0 })
    }

    fn frames(&self) -> u64 {
        self.ega.frames
    }

    fn reset(&mut self) {
        let fresh = Ega::new(self.ega.model, self.ega.monitor);
        let planes = std::mem::take(&mut self.ega.planes);
        let frames = self.ega.frames;
        self.ega = fresh;
        self.ega.planes = planes;
        self.ega.frames = frames;
    }

    fn save(&self) -> Vec<u8> {
        self.ega.save()
    }

    fn load(&mut self, state: &[u8]) -> bool {
        self.ega.load(state)
    }

    fn describe(&self) -> Vec<String> {
        self.ega.describe()
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// The PC1640's display: the Paradise EGA with 256K and Amstrad's enhanced colour monitor.
pub struct PegaCard {
    pub pega: Pega,
    rom: Vec<u8>,
    slot: Slot,
}

impl PegaCard {
    const MODEL: Model = Model::Ega { kilobytes: 256 };
    const MONITOR: Monitor = Monitor::Enhanced;

    pub fn new() -> PegaCard {
        PegaCard { pega: Self::fresh(), rom: super::video_rom::build(Self::MODEL, Self::MONITOR), slot: Slot::default() }
    }

    fn fresh() -> Pega {
        Pega::new(Self::MONITOR, font::own_cga(true), font::own_mda())
    }

    fn rom_at(&self, address: u32) -> Option<u8> {
        self.rom.get(address.checked_sub(super::video_rom::ADDRESS)? as usize).copied()
    }
}

impl Card for PegaCard {
    fn name(&self) -> String {
        "Paradise EGA (256K)".to_string()
    }

    fn plug(&mut self, slot: Slot) {
        self.slot = slot;
    }

    fn ports(&self) -> Vec<RangeInclusive<u16>> {
        vec![0x3B0..=0x3BB, 0x3BF..=0x3DF]
    }

    fn memory(&self) -> Vec<RangeInclusive<u32>> {
        let rom = super::video_rom::ADDRESS..=super::video_rom::ADDRESS + self.rom.len() as u32 - 1;
        // The windows its registers can open, in the 32K steps they're made of.
        std::iter::once(rom).chain((0xA0000..0xC0000).step_by(0x8000).filter(|a| self.pega.claims(*a)).map(|a| a..=a + 0x7FFF)).collect()
    }

    fn option_rom(&self) -> Option<u32> {
        Some(super::video_rom::ADDRESS)
    }

    fn io_read(&mut self, port: u16, clock: u64) -> (u8, u32) {
        (self.pega.io_read(port, self.slot.dot(clock)).unwrap_or(0xFF), 0)
    }

    fn io_write(&mut self, port: u16, value: u8, clock: u64) -> u32 {
        self.pega.io_write(port, value, self.slot.dot(clock));
        0
    }

    fn memory_read(&mut self, address: u32, clock: u64) -> (u8, u32) {
        if let Some(v) = self.rom_at(address) {
            return (v, 0);
        }
        self.pega.run_to(self.slot.dot(clock));
        self.pega.read(address).map_or((0xFF, 0), |v| (v, super::ega::MEMORY_WAIT))
    }

    fn memory_write(&mut self, address: u32, value: u8, clock: u64) -> u32 {
        if self.rom_at(address).is_some() {
            return 0;
        }
        self.pega.run_to(self.slot.dot(clock));
        if self.pega.write(address, value) { super::ega::MEMORY_WAIT } else { 0 }
    }

    fn run_to(&mut self, clock: u64) {
        self.pega.run_to(self.slot.dot(clock));
    }

    fn irq(&self) -> u8 {
        if self.pega.ega.irq() { 1 << 2 } else { 0 }
    }

    fn picture(&self) -> Option<Picture> {
        let (width, height, rgba) = self.pega.ega.picture();
        (width > 0 && height > 0).then_some(Picture { width, height, rgba, aspect: 4.0 / 3.0 })
    }

    fn frames(&self) -> u64 {
        self.pega.ega.frames
    }

    fn reset(&mut self) {
        let old = std::mem::replace(&mut self.pega, Self::fresh());
        self.pega.ega.planes = old.ega.planes;
        self.pega.ega.frames = old.ega.frames;
    }

    fn save(&self) -> Vec<u8> {
        self.pega.save()
    }

    fn load(&mut self, state: &[u8]) -> bool {
        self.pega.load(state)
    }

    fn describe(&self) -> Vec<String> {
        let mut lines = vec![format!("{:?}", self.pega.emulation)];
        lines.extend(self.pega.ega.describe());
        lines
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}
