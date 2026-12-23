//! The PC's expansion slots: what a card plugged into one looks like to the machine around it. The machine
//! (`machine.rs`) owns the board's own chips; anything else on the bus, a video card (EGA, VGA, the Tandy's and PCjr's
//! video), a sound card (AdLib, Sound Blaster, MPU-401) or a disk adapter, is a `Card` in a slot.
//!
//! A card says which I/O ports and which memory it answers (its option ROM, if it has one, is one of its memory
//! windows), and the machine sends it every bus cycle that falls in them, byte by byte (the slots are eight bits
//! wide; an 8086's word cycle to a card is two byte cycles). A card can put up interrupt requests on the slot's IRQ
//! lines 2 to 7 and DMA requests on channels 1 to 3, and give the machine a picture and sound.
//!
//! Time is the processor's clock, which the machine hands every call: `run_to` is called before each cycle the card
//! answers and at least once a frame, so a card can do all its stepping there. The processor's speed is in the
//! `Slot` given to `plug` (4.77 MHz on the IBM PC, 8 MHz on the PC1512), with the crystal's dots if a card wants
//! them.
//!
//! Only one video card is shown at a time: the machine shows the first card whose `picture` gives one, and the
//! board's own CGA or MDA when none does. Sound from every card is mixed with the speaker's.

use std::any::Any;
use std::ops::RangeInclusive;

/// What the machine tells a card when it's plugged in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slot {
    /// The processor's clocks a second.
    pub cpu_hz: f64,
    /// The rate the machine wants sound at, frames a second.
    pub sample_rate: u32,
    /// Whether the processor is an 8086 (the PC1512): some cards look at it.
    pub sixteen_bit: bool,
}

impl Slot {
    /// The 14.31818 MHz crystal's dots at a processor clock, for cards timed by it (CGA-style video). On the IBM PC
    /// a processor clock is three dots.
    pub fn dot(&self, clock: u64) -> u64 {
        (clock as f64 * crate::pc::machine::CRYSTAL_HZ / self.cpu_hz) as u64
    }

    /// Microseconds at a processor clock.
    pub fn us(&self, clock: u64) -> f64 {
        clock as f64 * 1_000_000.0 / self.cpu_hz
    }
}

impl Default for Slot {
    fn default() -> Slot {
        Slot { cpu_hz: crate::pc::machine::CRYSTAL_HZ / 3.0, sample_rate: 48_000, sixteen_bit: false }
    }
}

/// A picture from a video card: RGBA, `width` by `height`, with how wide a monitor shows it for its height.
#[derive(Clone, Debug, Default)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
    /// Width over height as shown (4:3 for most monitors, whatever the pixels are).
    pub aspect: f32,
}

/// A card in one of the PC's slots.
pub trait Card: Any {
    /// What it's called in the machine's panel: "EGA", "Sound Blaster 2.0".
    fn name(&self) -> String;

    /// Called once when the card goes in, and again after `load`.
    fn plug(&mut self, _slot: Slot) {}

    /// The I/O ports it answers (16-bit port numbers; the PC decodes only ten bits, the machine passes them as the
    /// processor put them out).
    fn ports(&self) -> Vec<RangeInclusive<u16>>;

    /// The memory it answers, as 20-bit addresses: video memory, an option ROM (C0000h-F3FFFh, which the BIOS
    /// scans in 2K steps for 55h AAh), a card's RAM. Asked again after any port write the card answers, so a card
    /// can move or open its windows (EGA's memory map, a VGA's chain mode).
    fn memory(&self) -> Vec<RangeInclusive<u32>> {
        Vec::new()
    }

    /// Its option ROM's address, if it has one, for the panel and the BIOS's scan. The bytes come through
    /// `memory_read` like any other memory.
    fn option_rom(&self) -> Option<u32> {
        None
    }

    /// A read from a port it answers: the byte and the wait states (processor clocks) it adds.
    fn io_read(&mut self, port: u16, clock: u64) -> (u8, u32);
    /// A write to a port it answers: the wait states.
    fn io_write(&mut self, port: u16, value: u8, clock: u64) -> u32;

    /// A byte read from its memory, with the wait states.
    fn memory_read(&mut self, _address: u32, _clock: u64) -> (u8, u32) {
        (0xFF, 0)
    }
    /// A byte written to its memory (to a ROM it does nothing): the wait states.
    fn memory_write(&mut self, _address: u32, _value: u8, _clock: u64) -> u32 {
        0
    }

    /// Brings the card up to a processor clock. Clocks never go backwards.
    fn run_to(&mut self, _clock: u64) {}

    /// The IRQ lines (0 to 7) it holds up now, a bit each: bit 5 for IRQ 5. The board's 8259 sees each line as a level
    /// that a rising edge triggers, as on the PC's bus.
    fn irq(&self) -> u8 {
        0
    }

    /// The DMA channels (1 to 3) it's asking for now, a bit each.
    fn dreq(&self) -> u8 {
        0
    }
    /// A DMA cycle on a channel it asked for, memory to the card (a "read" transfer): the byte.
    fn dma_write(&mut self, _channel: usize, _value: u8) {}
    /// A DMA cycle from the card to memory (a "write" transfer): the card gives the byte.
    fn dma_read(&mut self, _channel: usize) -> u8 {
        0xFF
    }
    /// The DMA controller's terminal count on a channel the card is using.
    fn terminal_count(&mut self, _channel: usize) {}

    /// The last whole picture, if it's a video card that's showing one. None leaves the screen to the next card or
    /// the board's own adapter.
    fn picture(&self) -> Option<Picture> {
        None
    }
    /// Whole pictures made since power on, so the machine knows when to take a new one.
    fn frames(&self) -> u64 {
        0
    }

    /// The sound made since last asked, stereo frames at the slot's sample rate, up to the last `run_to`.
    fn take_sound(&mut self) -> Vec<[f32; 2]> {
        Vec::new()
    }

    /// The reset line (the machine's reset, not power off: memory may stay).
    fn reset(&mut self) {}

    /// Its whole state for a saved snapshot, and back. A card that can't be saved returns an empty Vec and is left
    /// as it is on load.
    fn save(&self) -> Vec<u8> {
        Vec::new()
    }
    fn load(&mut self, _state: &[u8]) -> bool {
        false
    }

    /// Lines for the debugger's panel: registers, modes. Each a line of text.
    fn describe(&self) -> Vec<String> {
        Vec::new()
    }

    /// For the panel and tests to reach the card's own type.
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
}

/// A card's ports and memory, kept by the machine and refreshed when the card says so.
#[derive(Clone, Debug, Default)]
pub struct Decode {
    pub ports: Vec<RangeInclusive<u16>>,
    pub memory: Vec<RangeInclusive<u32>>,
}

impl Decode {
    pub fn of(card: &dyn Card) -> Decode {
        Decode { ports: card.ports(), memory: card.memory() }
    }

    pub fn has_port(&self, port: u16) -> bool {
        self.ports.iter().any(|r| r.contains(&port))
    }

    pub fn has_memory(&self, address: u32) -> bool {
        self.memory.iter().any(|r| r.contains(&address))
    }
}
