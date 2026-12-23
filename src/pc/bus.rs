//! What the 8088 and 8086 see of the PC around them: the bus. The processor drives it one bus cycle at a time, as
//! the chip's pins do, and the board answers each cycle with its data and the wait states it holds the processor
//! up for. So the board can count what costs time on a real PC: the wait state the IBM PC adds to every I/O cycle,
//! the DMA controller's memory refresh taking the bus, CGA holding the processor up while it reads its own memory,
//! and the slow 8-bit cards on the 8086's 16-bit bus.
//!
//! Clocks are the processor's: 4.77 MHz on the IBM PC (the 14.318 MHz crystal divided by three), and they never go
//! backwards from one call to the next. Each cycle carries the clock of its T1, the state the address goes out in;
//! a cycle with no wait states takes four clocks (T1 to T4), and each wait state (Tw) adds one between T3 and T4.
//! The processor also calls `advance` whenever it has run some clocks inside itself without the bus, and while
//! it waits in HLT, so the board's chips (the timer, the video, the sound) can be stepped in step with it.
//!
//! Interrupts come in on two lines. INTR is a level the processor looks at between instructions, when the
//! interrupt flag is set; it answers with two interrupt-acknowledge cycles, the second of which the 8259 answers
//! with the interrupt's vector. NMI can't be masked and is taken on the line's rising edge.

/// What a bus cycle is for: the status the processor puts on S0 to S2, which the 8288 bus controller turns into the
/// board's read and write strobes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// One of the two cycles of taking an interrupt from INTR.
    InterruptAcknowledge,
    IoRead,
    IoWrite,
    /// HLT has stopped the processor: no strobe comes from it, but the board sees the status.
    Halt,
    /// A read from memory to fill the prefetch queue.
    CodeFetch,
    /// A read from memory for an instruction's operand.
    MemoryRead,
    MemoryWrite,
}

/// The segment register an address was made from, which the processor shows on S3 and S4 during a memory cycle.
/// Nothing on the IBM PC looks at it, but a few boards did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SegmentUsed {
    Es,
    Ss,
    /// CS, and also what's shown for I/O, interrupt acknowledge and halt cycles, which have no segment.
    Cs,
    Ds,
}

/// How much of the data bus a cycle uses. The 8088's bus is a byte wide, so all its cycles are bytes. The 8086's is
/// a word wide: a word at an even address goes in one cycle, and a word at an odd address in two byte cycles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Width {
    Byte,
    Word,
}

/// One bus cycle, as the processor's pins show it at T1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cycle {
    pub kind: Kind,
    /// The address, 20 bits for memory (A0 to A19) and 16 for I/O ports (A0 to A15). For an interrupt acknowledge
    /// or a halt it's whatever the processor left on the pins, and means nothing.
    pub address: u32,
    pub width: Width,
    pub segment: SegmentUsed,
    /// Set while an instruction with the LOCK prefix runs (the processor's LOCK pin), when no other bus master is to
    /// come between its cycles.
    pub locked: bool,
    /// The clock of the cycle's T1.
    pub clock: u64,
}

/// The board's answer to a cycle that reads: the data, and the wait states it adds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Answer {
    /// The data read. A byte cycle's byte is in the low eight bits whatever its address (the processor does the
    /// steering of an 8086's odd byte from D8 to D15); a word cycle's byte at the even address is the low one.
    pub data: u16,
    /// Wait states (Tw) to put between T3 and T4.
    pub wait: u32,
}

impl Answer {
    pub fn new(data: u16, wait: u32) -> Answer {
        Answer { data, wait }
    }

    /// Data with no wait states.
    pub fn data(data: u16) -> Answer {
        Answer { data, wait: 0 }
    }
}

/// The memory, the ports and the devices, as the processor sees them.
pub trait Bus {
    /// A memory read: a code fetch or an operand.
    fn memory_read(&mut self, cycle: Cycle) -> Answer;
    /// A memory write. A byte cycle's byte is in the low eight bits of `data`, whatever its address. The answer is
    /// the wait states.
    fn memory_write(&mut self, cycle: Cycle, data: u16) -> u32;
    /// An I/O port read (IN, INS on later chips). A port that nothing answers reads as all ones on a PC, but that's
    /// the board's to say.
    fn io_read(&mut self, cycle: Cycle) -> Answer;
    /// An I/O port write (OUT). The answer is the wait states.
    fn io_write(&mut self, cycle: Cycle, data: u16) -> u32;
    /// One of the two interrupt-acknowledge cycles: the first (`second` false) tells the 8259 to settle which
    /// request it's answering, and the second's answer has the vector in its low byte. The first answer's data is
    /// not looked at.
    fn acknowledge(&mut self, cycle: Cycle, second: bool) -> Answer;
    /// Whether INTR is up at a clock. Looked at before each instruction, and during HLT.
    fn intr(&mut self, clock: u64) -> bool;
    /// Whether NMI is up at a clock. The processor takes an NMI when it sees the line go from down to up, so a
    /// line held up is taken once.
    fn nmi(&mut self, _clock: u64) -> bool {
        false
    }
    /// The processor has got to a clock without the bus (time inside itself, or waiting in HLT): the board brings
    /// its chips up to it. Also called before each bus cycle with its T1 clock, so a board may do all its stepping
    /// here and none in the cycle calls.
    fn advance(&mut self, _clock: u64) {}
    /// A halt cycle: HLT has stopped the processor until an interrupt.
    fn halt(&mut self, _cycle: Cycle) {}
    /// While halted, the clock at which something might next raise INTR or NMI, so the processor can go straight
    /// there rather than look every clock. Left alone it's the next clock, which is always right, only slower.
    fn next_event(&mut self, clock: u64) -> u64 {
        clock + 1
    }
    /// Whether `run` should stop before the instruction at a linear address: a breakpoint, or anything the machine
    /// wants to stop for. Left alone it's never, and costs nothing.
    fn pause(&mut self, _address: u32, _clock: u64) -> bool {
        false
    }
}

/// A flat megabyte of memory and 64K of ports with no wait states, nothing to interrupt and nothing to step: for
/// tests and for running code on its own.
pub struct FlatBus {
    pub memory: Vec<u8>,
    pub ports: Vec<u8>,
    /// Each cycle the processor made, in order, when `record` is set.
    pub cycles: Vec<(Cycle, u16)>,
    pub record: bool,
    /// The vector the second acknowledge cycle answers with.
    pub vector: u8,
    pub intr_line: bool,
    pub nmi_line: bool,
}

impl Default for FlatBus {
    fn default() -> FlatBus {
        FlatBus {
            memory: vec![0; 1 << 20],
            ports: vec![0xFF; 1 << 16],
            cycles: Vec::new(),
            record: false,
            vector: 8,
            intr_line: false,
            nmi_line: false,
        }
    }
}

impl FlatBus {
    fn log(&mut self, cycle: Cycle, data: u16) {
        if self.record {
            self.cycles.push((cycle, data));
        }
    }

    fn read_from(store: &[u8], mask: usize, cycle: &Cycle) -> u16 {
        let at = cycle.address as usize & mask;
        match cycle.width {
            Width::Byte => store[at] as u16,
            Width::Word => store[at] as u16 | (store[(at + 1) & mask] as u16) << 8,
        }
    }

    fn write_to(store: &mut [u8], mask: usize, cycle: &Cycle, data: u16) {
        let at = cycle.address as usize & mask;
        store[at] = data as u8;
        if cycle.width == Width::Word {
            store[(at + 1) & mask] = (data >> 8) as u8;
        }
    }
}

impl Bus for FlatBus {
    fn memory_read(&mut self, cycle: Cycle) -> Answer {
        let data = FlatBus::read_from(&self.memory, 0xF_FFFF, &cycle);
        self.log(cycle, data);
        Answer::data(data)
    }

    fn memory_write(&mut self, cycle: Cycle, data: u16) -> u32 {
        FlatBus::write_to(&mut self.memory, 0xF_FFFF, &cycle, data);
        self.log(cycle, data);
        0
    }

    fn io_read(&mut self, cycle: Cycle) -> Answer {
        let data = FlatBus::read_from(&self.ports, 0xFFFF, &cycle);
        self.log(cycle, data);
        Answer::data(data)
    }

    fn io_write(&mut self, cycle: Cycle, data: u16) -> u32 {
        FlatBus::write_to(&mut self.ports, 0xFFFF, &cycle, data);
        self.log(cycle, data);
        0
    }

    fn acknowledge(&mut self, cycle: Cycle, second: bool) -> Answer {
        let data = if second { self.vector as u16 } else { 0xFF };
        self.log(cycle, data);
        if second {
            self.intr_line = false;
        }
        Answer::data(data)
    }

    fn intr(&mut self, _clock: u64) -> bool {
        self.intr_line
    }

    fn nmi(&mut self, _clock: u64) -> bool {
        self.nmi_line
    }

    fn halt(&mut self, cycle: Cycle) {
        self.log(cycle, 0);
    }
}
