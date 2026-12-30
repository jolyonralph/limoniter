//! A DSP3210 on the board, as Commodore's AA3000 had one: a byte written at $DD0080 controls it and a longword read at
//! $DD005C shows how it is, and both processors share all the memory. The same two are at $09000004 and $09000000,
//! where they are for a card in an A3000's processor slot.
//!
//! It has the memory at 100 ns a longword, as the main processor does, one of them at a time, and video RAM and the ROM at one each a
//! chip bus cycle's worth. (Chosen: it doesn't take cycles away from the chips, which the four channels' sound at most
//! would notice.) Everything else is a bus error to it, the older chips' registers being half as wide as its bus.

use crate::aa::codec::Codec;
use limoniter_dsp3210::{Bus, BusError, Dsp, Size};

/// Its rate. Commodore's was to be 50 or 66 MHz.
pub const CLOCK: u32 = 50_000_000;
/// Clocks for a longword of the memory both have.
const FAST: u32 = 5;
/// And of video RAM or ROM.
const SLOW: u32 = 14;
/// The longest it goes without looking whether there's something to send.
const LOOK: u64 = 50;

/// The control byte: out of reset; its request for INT1 stays till it's taken away; it may ask the processor for levels 6
/// and 2; and, 0 for asking, its interrupts 1 and 0.
pub const RUN: u8 = 0x80;
const STICKY: u8 = 0x40;
const ALLOW_6: u8 = 0x20;
const ALLOW_2: u8 = 0x10;

#[derive(limoniter_kept::Kept)]
pub struct Card {
    pub dsp: Dsp,
    control: u8,
    /// Its clocks in one of the board's, and how far it's got.
    rate: f64,
    pub clock: u64,
    /// Until when it has the memory.
    pub busy: u64,
    /// The sixteen-bit sound on its serial port, if there is any, and when that's next to be looked at.
    pub codec: Option<Codec>,
    look: u64,
    /// A debugger's.
    #[kept(skip)]
    pub stops: Option<Box<Stops>>,
}

/// The memory it sees: the processor's own up to an address, video RAM and the ROM.
pub struct Shared<'a> {
    pub fast: &'a mut [u32],
    pub fast_end: u32,
    pub video: &'a mut [u32],
    pub rom: &'a [u32],
    /// Whether the last instruction had any of the memory both have.
    used: bool,
}

impl Shared<'_> {
    fn long(&mut self, address: u32) -> Result<&mut u32, BusError> {
        let from = self.fast_end - self.fast.len() as u32 * 4;
        if (from..self.fast_end).contains(&address) {
            self.used = true;
            return self.fast.get_mut((address - from) as usize >> 2).ok_or(BusError);
        }
        self.video.get_mut(address as usize >> 2).ok_or(BusError)
    }
}

impl Bus for Shared<'_> {
    fn read(&mut self, address: u32, size: Size) -> Result<u32, BusError> {
        let up = (4 - size as u32 - (address & 3)) * 8;
        let long = if (0xF8_0000..0x100_0000).contains(&address) {
            self.rom[address as usize >> 2 & (self.rom.len() - 1)]
        } else {
            *self.long(address)?
        };
        Ok(long >> up & !0 >> (32 - 8 * size as u32))
    }
    fn write(&mut self, address: u32, size: Size, data: u32) -> Result<(), BusError> {
        let up = (4 - size as u32 - (address & 3)) * 8;
        let mask = (!0 >> (32 - 8 * size as u32)) << up;
        let long = self.long(address)?;
        *long = *long & !mask | data << up & mask;
        Ok(())
    }
    fn clocks(&self, address: u32) -> u32 {
        if address >= self.fast_end - self.fast.len() as u32 * 4 { FAST } else { SLOW }
    }
}

/// What a debugger asks of it: where to stop, and whether it has. It's stopped before an instruction, and stays there
/// however far the rest of the machine goes on.
#[derive(Clone, Debug, Default)]
pub struct Stops {
    pub at: Vec<u32>,
    /// Instructions to do before stopping wherever that is.
    pub steps: Option<u32>,
    /// The instruction it's to do without stopping at it, which is where it had stopped.
    pub passing: bool,
    pub stopped: bool,
}

impl Stops {
    /// Whether it's to stop before the instruction at `pc`.
    fn here(&mut self, pc: u32) -> bool {
        let passing = std::mem::take(&mut self.passing);
        self.stopped = match &mut self.steps {
            Some(0) => true,
            Some(left) => {
                *left -= 1;
                false
            }
            None => !passing && self.at.contains(&pc),
        };
        self.stopped
    }

    /// On from where it stopped: for so many instructions, or until one of the places.
    pub fn go(&mut self, steps: Option<u32>) {
        (self.steps, self.passing, self.stopped) = (steps, self.stopped, false);
    }
}

impl Card {
    pub fn new(bus_rate: f64) -> Card {
        Card { dsp: Dsp::new(), control: 0, rate: f64::from(CLOCK) / bus_rate, clock: 0, busy: 0, codec: None, look: 0, stops: None }
    }

    /// With the sixteen-bit sound the Amiga 3000+ had on its serial port.
    pub fn with_codec(mut self) -> Card {
        self.codec = Some(Codec::default());
        self
    }

    pub fn running(&self) -> bool {
        !self.dsp.idle() || self.next_word().is_some()
    }

    /// When a word's to go by its serial port, if one is.
    fn next_word(&self) -> Option<f64> {
        self.codec.as_ref()?.next(&self.dsp)
    }

    /// On to one of the board's clocks.
    pub fn run(&mut self, busclks: f64, shared: (&mut [u32], u32, &mut [u32], &[u32])) {
        let to = (busclks * self.rate) as u64;
        let (fast, fast_end, video, rom) = shared;
        let mut shared = Shared { fast, fast_end, video, rom, used: false };
        while self.clock < to {
            if self.clock >= self.look && self.codec.is_some() {
                let word = self.next_word();
                if word.is_some_and(|due| due <= self.clock as f64) && let Some(codec) = &mut self.codec {
                    codec.exchange(&mut self.dsp, self.clock as f64, f64::from(CLOCK));
                }
                // What the program does to its port is seen this soon.
                self.look = self.next_word().map_or(self.clock + LOOK, |due| due.ceil() as u64);
            }
            if self.dsp.idle() {
                // To the next word, or there's nothing more to do.
                match self.next_word() {
                    Some(due) if due < to as f64 => {
                        self.clock = self.clock.max(due.ceil() as u64);
                        self.look = self.clock;
                    }
                    _ => {
                        self.clock = to;
                        break;
                    }
                }
                continue;
            }
            if let Some(stops) = &mut self.stops
                && (stops.stopped || self.dsp.coming().is_some_and(|pc| stops.here(pc)))
            {
                // The time it's held for is lost to it, as to a chip whose clock is stopped.
                self.clock = to;
                break;
            }
            self.clock += u64::from(self.dsp.step(&mut shared));
            if std::mem::take(&mut shared.used) {
                self.busy = self.clock;
            }
        }
        for (n, bit) in [(0, 1), (1, 2)] {
            if std::mem::take(&mut self.dsp.acknowledged[n]) && (n == 0 || self.control & STICKY == 0) {
                self.control |= bit;
                self.dsp.request[n] = false;
            }
        }
    }
    /// How long the memory's still taken for, in the board's clocks.
    pub fn wait(&self, busclks: f64) -> f64 {
        (self.busy as f64 / self.rate - busclks).max(0.0)
    }

    pub fn write(&mut self, control: u8, busclks: f64) {
        let started = control & !self.control & RUN != 0;
        self.control = control;
        self.dsp.request = [control & 1 == 0, control & 2 == 0];
        if started {
            self.clock = (busclks * self.rate) as u64;
            self.look = self.clock;
            self.dsp.acknowledged = [false; 2];
            self.dsp.reset(false);
        } else if control & RUN == 0 {
            self.dsp.reset(true);
            self.codec = self.codec.as_ref().map(|_| Codec::default());
        }
    }
    pub fn read(&self) -> u8 {
        self.control & 0xF3 | (self.asks(6) as u8 ^ 1) << 3 | (self.asks(7) as u8 ^ 1) << 2
    }
    fn asks(&self, pin: u8) -> bool {
        self.dsp.bio_pins() >> pin & 1 == 0
    }
    /// Whether it wants the processor's level 2, and 6.
    pub fn interrupts(&self) -> (bool, bool) {
        (self.control & ALLOW_2 != 0 && self.asks(7), self.control & ALLOW_6 != 0 && self.asks(6))
    }
}
