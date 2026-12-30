//! What a debugger needs of the processor: an instruction run with every read and write of data told of, and what the
//! caches hold, which memory may not have been told of yet.

use crate::{BusError, Cpu, Model, State, Width};

/// Told of an access as the program makes it: whether it's a write, its address, its bytes, and the value.
pub type Look<'a> = dyn FnMut(bool, u32, u32, u32) + 'a;

/// A `Bus`, whichever it is. The processor's code is compiled again for the one that's watched, and this way it's
/// once for all machines.
pub trait Plain {
    fn plain_read(&mut self, address: u32, width: Width, function: u8, clock: u64) -> Result<(u32, u32), BusError>;
    fn plain_write(&mut self, address: u32, width: Width, data: u32, function: u8, clock: u64) -> Result<u32, BusError>;
    fn plain_cacheable(&self, address: u32) -> bool;
    fn plain_read_line(&mut self, address: u32, function: u8, clock: u64) -> Result<([u32; 4], u32), BusError>;
    fn plain_write_line(&mut self, address: u32, line: &[u32; 4], function: u8, clock: u64) -> Result<u32, BusError>;
    fn plain_moves_memory(&self, address: u32) -> bool;
    fn plain_interrupt_level(&mut self, clock: u64) -> u8;
    fn plain_acknowledge(&mut self, level: u8, clock: u64) -> u32;
    fn plain_reset_devices(&mut self, clock: u64);
}

impl<B: crate::Bus> Plain for B {
    fn plain_read(&mut self, address: u32, width: Width, function: u8, clock: u64) -> Result<(u32, u32), BusError> {
        self.read(address, width, function, clock)
    }
    fn plain_write(&mut self, address: u32, width: Width, data: u32, function: u8, clock: u64) -> Result<u32, BusError> {
        self.write(address, width, data, function, clock)
    }
    fn plain_cacheable(&self, address: u32) -> bool {
        self.cacheable(address)
    }
    fn plain_read_line(&mut self, address: u32, function: u8, clock: u64) -> Result<([u32; 4], u32), BusError> {
        self.read_line(address, function, clock)
    }
    fn plain_write_line(&mut self, address: u32, line: &[u32; 4], function: u8, clock: u64) -> Result<u32, BusError> {
        self.write_line(address, line, function, clock)
    }
    fn plain_moves_memory(&self, address: u32) -> bool {
        self.moves_memory(address)
    }
    fn plain_interrupt_level(&mut self, clock: u64) -> u8 {
        self.interrupt_level(clock)
    }
    fn plain_acknowledge(&mut self, level: u8, clock: u64) -> u32 {
        self.acknowledge(level, clock)
    }
    fn plain_reset_devices(&mut self, clock: u64) {
        self.reset_devices(clock);
    }
}

struct Watched<'a, 'b> {
    bus: &'a mut dyn Plain,
    look: &'a mut Look<'b>,
}

impl crate::Bus for Watched<'_, '_> {
    const WATCHED: bool = true;

    fn touched(&mut self, write: bool, address: u32, size: u32, value: u32) {
        (self.look)(write, address, size, value);
    }
    fn read(&mut self, address: u32, width: Width, function: u8, clock: u64) -> Result<(u32, u32), BusError> {
        self.bus.plain_read(address, width, function, clock)
    }
    fn write(&mut self, address: u32, width: Width, data: u32, function: u8, clock: u64) -> Result<u32, BusError> {
        self.bus.plain_write(address, width, data, function, clock)
    }
    fn cacheable(&self, address: u32) -> bool {
        self.bus.plain_cacheable(address)
    }
    fn read_line(&mut self, address: u32, function: u8, clock: u64) -> Result<([u32; 4], u32), BusError> {
        self.bus.plain_read_line(address, function, clock)
    }
    fn write_line(&mut self, address: u32, line: &[u32; 4], function: u8, clock: u64) -> Result<u32, BusError> {
        self.bus.plain_write_line(address, line, function, clock)
    }
    fn moves_memory(&self, address: u32) -> bool {
        self.bus.plain_moves_memory(address)
    }
    fn interrupt_level(&mut self, clock: u64) -> u8 {
        self.bus.plain_interrupt_level(clock)
    }
    fn acknowledge(&mut self, level: u8, clock: u64) -> u32 {
        self.bus.plain_acknowledge(level, clock)
    }
    fn reset_devices(&mut self, clock: u64) {
        self.bus.plain_reset_devices(clock);
    }
}

impl Cpu {
    /// As `step`, with every read and write of data told of, whether or not it gets past the caches. An exception's own
    /// frame is among them.
    #[inline(never)]
    pub fn step_watched(&mut self, bus: &mut dyn Plain, look: &mut Look) {
        self.step(&mut Watched { bus, look });
    }
}

impl State {
    fn later(&self) -> bool {
        matches!(self.model, Model::M68040 | Model::M68060)
    }

    /// The longword the data cache has for an address, where memory may not have been told of it yet.
    pub fn held_data(&self, address: u32) -> Option<u32> {
        if self.later() { self.forty.held(address, self.model == Model::M68060) } else { None }
    }

    /// A byte that a debugger has changed in memory, changed in the caches too, or forgotten by them.
    pub fn changed(&mut self, address: u32, byte: u8) {
        self.held_key = 0;
        self.instructions.clear();
        self.data.clear();
        if self.later() {
            self.forty.change_held(address, byte, self.model == Model::M68060);
        }
    }

    /// Goes on somewhere else, as a debugger asks.
    pub fn go_to(&mut self, address: u32) {
        self.pc = address;
        self.held_key = 0;
        self.stopped = false;
        self.trace_due = false;
        self.sixty.open = false;
    }
}
