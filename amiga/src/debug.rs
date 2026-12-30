//! What a debugger needs of a machine, whichever it is: an instruction at a time, the registers, and memory looked at and
//! changed with nothing disturbed. A machine that isn't being debugged runs by its own `frame`, and nothing here is in
//! its way.

pub use limoniter_m68030::Look;
use limoniter_m68000::{Acknowledge, Bus, BusError, Cycle, USER_DATA};

/// D0 to D7, A0 to A7, the status register and the address of the next instruction.
pub type Registers = [u32; 18];
pub const SR: usize = 16;
pub const PC: usize = 17;

/// Where a frame being run an instruction at a time began, and the beam's line when it was last looked at.
#[derive(Clone, Copy, Debug, Default)]
pub struct Mark {
    pub(crate) began: u64,
    pub(crate) line: u16,
    /// The processor's clock by which it's over whatever the beam does.
    pub(crate) last: u64,
}

/// What a copper's doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Doing {
    /// Nothing, until the next frame or a jump.
    #[default]
    Stopped,
    Running,
    /// In a WAIT.
    Waiting,
}

/// A copper, and the instruction it's in or is to do next.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct CopperNow {
    pub doing: Doing,
    pub at: u32,
    /// Its instructions are of longwords (AAA).
    pub long: bool,
    /// AAA's: 3 the frame's list, 2 after a wait, 1 the blitter's finishing, 0 none.
    pub level: u8,
}

/// What the chips are doing.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Chips {
    /// The beam's line and how far along it's gone: colour clocks, or AAA's pixels.
    pub beam: (u16, u16),
    /// AAA's: the line of the picture being sent, which may be sent more than once.
    pub raster: Option<u16>,
    pub copper: CopperNow,
    pub lists: Vec<u32>,
    pub blitting: bool,
    /// How many planes are shown, or the kind of pixel where it isn't planes; and where each is being read.
    pub shown: u8,
    pub mode: crate::aaa::reg::Mode,
    pub planes: Vec<u32>,
}

pub trait Debugged {
    fn registers(&self) -> Registers;
    fn set_register(&mut self, which: usize, value: u32);
    /// A byte of memory as the processor would read it, from its cache if memory hasn't been told of it yet; None where
    /// there's no memory. The chips' registers are `chip_register`'s.
    fn look(&self, address: u32) -> Option<u8>;
    /// Changes a byte of RAM; whether there's any there.
    fn change(&mut self, address: u32, byte: u8) -> bool;
    /// A custom register as it is, by its offset from $DFF000: what it reads as, or was last written with. One that sets
    /// and clears bits has them as they are now. A word below $200, and from there a longword.
    fn chip_register(&self, offset: u16) -> Option<u32>;
    fn chips(&self) -> Chips;
    /// Its signal processor, if it has one.
    fn dsp(&mut self) -> Option<&mut crate::aaa::dsp::Card> {
        None
    }
    /// One instruction, or an exception that's due, and the machine brought up to it: the vector of the exception it ended
    /// in, or 0. `look` is told of each read and write of data it made.
    fn one(&mut self, look: Option<&mut Look>) -> u8;
    /// For running a frame by `one`: where it is now, and whether the frame has ended since.
    fn mark(&self) -> Mark;
    fn ended(&mut self, mark: &mut Mark) -> bool;
    /// The bytes sent by the serial port so far, which is where a program's debugging words go.
    fn sent(&self) -> &[u8];
    /// Whether it has an FPU, without which its instructions are left to exceptions.
    fn has_fpu(&self) -> bool;
}

/// The register that a write-only one's bits are read by.
pub(crate) fn read_by(offset: u16) -> (u16, u32) {
    match offset {
        0x096 => (0x002, 0x07FF),
        0x09A => (0x01C, 0x7FFF),
        0x09C => (0x01E, 0x7FFF),
        0x09E => (0x010, 0x7FFF),
        _ => (offset, !0),
    }
}

/// The bus of a 68000 that's watched.
pub(crate) struct Watched<'a, 'b, B> {
    pub bus: &'a mut B,
    pub look: &'a mut Look<'b>,
}

impl<B> Watched<'_, '_, B> {
    fn tell(&mut self, write: bool, cycle: Cycle, word: u16) {
        if cycle.function & 3 != USER_DATA {
            return;
        }
        match (cycle.upper, cycle.lower) {
            (true, true) => (self.look)(write, cycle.address, 2, word.into()),
            (true, false) => (self.look)(write, cycle.address, 1, u32::from(word >> 8)),
            (false, true) => (self.look)(write, cycle.address | 1, 1, u32::from(word & 0xFF)),
            (false, false) => {}
        }
    }
}

impl<B: Bus> Bus for Watched<'_, '_, B> {
    fn read(&mut self, cycle: Cycle) -> Result<(u16, u32), BusError> {
        let answer = self.bus.read(cycle)?;
        self.tell(false, cycle, answer.0);
        Ok(answer)
    }
    fn write(&mut self, cycle: Cycle, data: u16) -> Result<u32, BusError> {
        self.tell(true, cycle, data);
        self.bus.write(cycle, data)
    }
    fn interrupt_level(&mut self, clock: u64) -> u8 {
        self.bus.interrupt_level(clock)
    }
    fn acknowledge(&mut self, level: u8, clock: u64) -> (Acknowledge, u32) {
        self.bus.acknowledge(level, clock)
    }
    fn reset_devices(&mut self, clock: u64) {
        self.bus.reset_devices(clock);
    }
}

/// The parts of `Debugged` that are the later processors' own.
pub(crate) mod later {
    use super::{PC, Registers, SR};
    use limoniter_m68030::{Model, State};

    pub fn registers(state: &State) -> Registers {
        std::array::from_fn(|n| match n {
            SR => state.sr.into(),
            PC => state.pc,
            _ => state.r[n],
        })
    }

    pub fn set_register(state: &mut State, which: usize, value: u32) {
        match which {
            SR => state.set_sr(value as u16),
            PC => state.go_to(value),
            _ => state.r[which & 15] = value,
        }
    }

    pub fn has_fpu(state: &State) -> bool {
        // The 68060 can have its own turned off, and then its system does the same as without one.
        state.fpu.is_some() && (state.model != Model::M68060 || state.sixty.pcr & 2 == 0)
    }
}

pub(crate) fn byte_of(long: u32, address: u32) -> u8 {
    (long >> ((3 - (address & 3)) * 8)) as u8
}

pub(crate) fn put_byte(long: &mut u32, address: u32, byte: u8) {
    let up = (3 - (address & 3)) * 8;
    *long = *long & !(0xFF << up) | u32::from(byte) << up;
}

#[cfg(test)]
#[path = "tests/debug.rs"]
mod tests;
