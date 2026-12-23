//! The Intel 8088 and 8086, cycle by cycle: the processors of the IBM PC and XT (the 8088, with its byte-wide bus
//! and four-byte prefetch queue) and of the Amstrad PC1512 and PC1640 (the 8086, a word-wide bus and six bytes of
//! queue). The bus interface unit runs a clock at a time through the T-states of each bus cycle (T1 to T4, with
//! the board's wait states), filling the queue whenever it has room and the execution unit doesn't need the bus,
//! and the execution unit spends the clocks the chip's microcode spends on each instruction and each addressing
//! mode. So the timing of every bus cycle is the real chip's, which is what demos like 8088 MPH count on.
//!
//! The processor drives `crate::pc::bus::Bus` and owns it: `Cpu::new(model, bus)`, then `step` to run one
//! instruction (and take any interrupt waiting after it), or `run` to go on to a clock. `state` and `set_state`
//! give the registers and flags.
//!
//! This processor is a port of the 8088/8086 core of MartyPC by Daniel Balsom, under the MIT licence below. MartyPC's
//! timing was worked out from reenigne's disassembly of the 8086 microcode and checked cycle by cycle against real
//! chips with the Arduino8088; Limoniter's port changes how it meets the board (the `Bus` trait), leaves out
//! MartyPC's debugger, validator and logging, and keeps its registers without `unsafe`.
//!
//! Each of the port's files keeps MartyPC's notice:
#![allow(clippy::upper_case_acronyms, clippy::too_many_arguments)]
/*
    MartyPC
    https://github.com/dbalsom/martypc

    Copyright 2022-2026 Daniel Balsom

    Permission is hereby granted, free of charge, to any person obtaining a
    copy of this software and associated documentation files (the “Software”),
    to deal in the Software without restriction, including without limitation
    the rights to use, copy, modify, merge, publish, distribute, sublicense,
    and/or sell copies of the Software, and to permit persons to whom the
    Software is furnished to do so, subject to the following conditions:

    The above copyright notice and this permission notice shall be included in
    all copies or substantial portions of the Software.

    THE SOFTWARE IS PROVIDED “AS IS”, WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
    IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
    FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
    AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
    LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
    FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
    DEALINGS IN THE SOFTWARE.
*/

/// Spends one clock for each microcode line named (the lines are reenigne's numbering, kept as MartyPC kept them).
macro_rules! cycles_mc {
    ($self:ident, $($arg:expr),*) => {
        $(
            $self.cycle_i($arg);
        )*
    };
}

/// Spends a number of clocks.
macro_rules! cycles {
    ($self:ident, $n:literal) => {
        $self.cycles($n)
    };
}

mod addressing;
mod alu;
mod bcd;
mod biu;
mod common;
mod cycle;
mod decode;
mod execute;
mod execute_fn;
mod gdr;
mod interrupt;
mod jump;
mod microcode;
mod modrm;
mod muldiv;
mod queue;
mod stack;
mod step;
mod string;
#[cfg(test)]
mod tests;

#[allow(unused_imports)] // For the machine, which comes later in 0.26.
pub use step::Stop;

use crate::pc::bus::Bus;
use biu::BusWidth;
use common::*;
use microcode::*;
use queue::InstructionQueue;
use decode::*;
use gdr::*;
use modrm::*;
use muldiv::*;
use std::fmt;
use std::fmt::Display;

/// Which chip: the 8088 (byte bus, four-byte queue) or the 8086 (word bus, six bytes).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Model {
    I8088,
    I8086,
}

/// The registers and flags, to show, save and put back.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Registers {
    pub ax: u16,
    pub bx: u16,
    pub cx: u16,
    pub dx: u16,
    pub sp: u16,
    pub bp: u16,
    pub si: u16,
    pub di: u16,
    pub cs: u16,
    pub ds: u16,
    pub ss: u16,
    pub es: u16,
    pub ip: u16,
    pub flags: u16,
}

impl Registers {
    /// The flags as letters, each shown when set: O D I T S Z A P C.
    pub fn flags_text(&self) -> String {
        let names = [(11, 'O'), (10, 'D'), (9, 'I'), (8, 'T'), (7, 'S'), (6, 'Z'), (4, 'A'), (2, 'P'), (0, 'C')];
        names.iter().map(|(bit, c)| if self.flags >> bit & 1 != 0 { *c } else { '-' }).collect()
    }

    /// All the registers on three lines, as a debugger shows them.
    pub fn text(&self) -> String {
        format!(
            "AX={:04X} BX={:04X} CX={:04X} DX={:04X} SP={:04X} BP={:04X} SI={:04X} DI={:04X}\n\
             CS={:04X} DS={:04X} SS={:04X} ES={:04X} IP={:04X}\n\
             FLAGS={:04X} {}",
            self.ax, self.bx, self.cx, self.dx, self.sp, self.bp, self.si, self.di, self.cs, self.ds, self.ss, self.es,
            self.ip, self.flags, self.flags_text().chars().map(|c| format!(" {c}")).collect::<String>()
        )
    }
}

/// What the processor's pins (and its 8288 bus controller's) show in one clock, as the SingleStepTests record them.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Pins {
    /// Address latch enable: set in T1, when the address is on the bus.
    pub ale: bool,
    pub address: u32,
    /// The segment shown on S3 and S4.
    pub segment: Segment,
    /// The bus controller's strobes, each set while active: memory read, advanced memory write, memory write, I/O
    /// read, advanced I/O write, I/O write.
    pub mrdc: bool,
    pub amwc: bool,
    pub mwtc: bool,
    pub iorc: bool,
    pub aiowc: bool,
    pub iowc: bool,
    pub bhe: bool,
    pub data: u16,
    /// The bus status on S0 to S2: passive except in T1 and T2 of a cycle.
    pub status: BusStatus,
    pub t: TCycle,
    /// What was done with the queue in the clock before: `QueueOp::First` for an instruction's first byte.
    pub queue_op: QueueOp,
    pub queue_byte: u8,
}

const INTERRUPT_VEC_LEN: usize = 4;
const QUEUE_MAX: usize = 6;
const FETCH_DELAY: u8 = 2;

/// One of the processor's 16-bit general registers, which can also be used as two bytes.
#[derive(Copy, Clone, Default)]
pub struct GeneralRegister {
    w: u16,
}

impl GeneralRegister {
    #[inline(always)]
    pub fn x(&self) -> u16 {
        self.w
    }
    #[inline(always)]
    pub fn set_x(&mut self, value: u16) {
        self.w = value;
    }
    #[inline(always)]
    pub fn incr_x(&mut self) {
        self.w = self.w.wrapping_add(1);
    }
    #[inline(always)]
    pub fn decr_x(&mut self) {
        self.w = self.w.wrapping_sub(1);
    }
    #[inline(always)]
    pub fn h(&self) -> u8 {
        (self.w >> 8) as u8
    }
    #[inline(always)]
    pub fn set_h(&mut self, value: u8) {
        self.w = (self.w & 0x00FF) | (value as u16) << 8;
    }
    #[inline(always)]
    pub fn incr_h(&mut self) {
        self.set_h(self.h().wrapping_add(1));
    }
    #[inline(always)]
    pub fn decr_h(&mut self) {
        self.set_h(self.h().wrapping_sub(1));
    }
    #[inline(always)]
    pub fn l(&self) -> u8 {
        self.w as u8
    }
    #[inline(always)]
    pub fn set_l(&mut self, value: u8) {
        self.w = (self.w & 0xFF00) | value as u16;
    }
    #[inline(always)]
    pub fn incr_l(&mut self) {
        self.set_l(self.l().wrapping_add(1));
    }
    #[inline(always)]
    pub fn decr_l(&mut self) {
        self.set_l(self.l().wrapping_sub(1));
    }
}

pub const CPU_FLAG_CARRY: u16 = 0b0000_0000_0000_0001;
pub const CPU_FLAG_RESERVED1: u16 = 0b0000_0000_0000_0010;
pub const CPU_FLAG_PARITY: u16 = 0b0000_0000_0000_0100;
pub const CPU_FLAG_RESERVED3: u16 = 0b0000_0000_0000_1000;
pub const CPU_FLAG_AUX_CARRY: u16 = 0b0000_0000_0001_0000;
pub const CPU_FLAG_RESERVED5: u16 = 0b0000_0000_0010_0000;
pub const CPU_FLAG_ZERO: u16 = 0b0000_0000_0100_0000;
pub const CPU_FLAG_SIGN: u16 = 0b0000_0000_1000_0000;
pub const CPU_FLAG_TRAP: u16 = 0b0000_0001_0000_0000;
pub const CPU_FLAG_INT_ENABLE: u16 = 0b0000_0010_0000_0000;
pub const CPU_FLAG_DIRECTION: u16 = 0b0000_0100_0000_0000;
pub const CPU_FLAG_OVERFLOW: u16 = 0b0000_1000_0000_0000;

/*
const CPU_FLAG_RESERVED12: u16 = 0b0001_0000_0000_0000;
const CPU_FLAG_RESERVED13: u16 = 0b0010_0000_0000_0000;
const CPU_FLAG_RESERVED14: u16 = 0b0100_0000_0000_0000;
const CPU_FLAG_RESERVED15: u16 = 0b1000_0000_0000_0000;
*/

const CPU_FLAGS_RESERVED_ON: u16 = 0b1111_0000_0000_0010;
const CPU_FLAGS_RESERVED_OFF: u16 = !(CPU_FLAG_RESERVED3 | CPU_FLAG_RESERVED5);

const FLAGS_POP_MASK: u16 = 0b0000_1111_1101_0101;

const REGISTER_HI_MASK: u16 = 0b0000_0000_1111_1111;
const REGISTER_LO_MASK: u16 = 0b1111_1111_0000_0000;

pub const MAX_INSTRUCTION_SIZE: usize = 15;

const OPCODE_REGISTER_SELECT_MASK: u8 = 0b0000_0111;

// The parity flag is calculated from the lower 8 bits of an alu operation regardless
// of the operand width.  It is trivial to precalculate an 8-bit parity table.
pub const PARITY_TABLE: [bool; 256] = {
    let mut table = [false; 256];
    let mut index = 0;
    loop {
        table[index] = index.count_ones() % 2 == 0;
        index += 1;

        if index == 256 {
            break;
        }
    }
    table
};

pub const REGISTER8_LUT: [Register8; 8] = [
    Register8::AL,
    Register8::CL,
    Register8::DL,
    Register8::BL,
    Register8::AH,
    Register8::CH,
    Register8::DH,
    Register8::BH,
];

pub const REGISTER16_LUT: [Register16; 8] = [
    Register16::AX,
    Register16::CX,
    Register16::DX,
    Register16::BX,
    Register16::SP,
    Register16::BP,
    Register16::SI,
    Register16::DI,
];

pub const SREGISTER_LUT: [Register16; 8] = [
    Register16::ES,
    Register16::CS,
    Register16::SS,
    Register16::DS,
    Register16::ES,
    Register16::CS,
    Register16::SS,
    Register16::DS,
];


pub enum Flag {
    Carry,
    Parity,
    AuxCarry,
    Zero,
    Sign,
    Trap,
    Interrupt,
    Direction,
    Overflow,
}

#[derive(Default, Debug)]
pub enum RepType {
    #[default]
    NoRep,
    Rep,
    Repne,
    Repe,
    MulDiv,
}

#[allow(dead_code)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum InterruptType {
    NMI,
    Exception,
    Software,
    Hardware,
}

#[derive(Copy, Clone, Default, Debug, PartialEq)]
pub enum BusPendingType {
    #[default]
    None,
    EuEarly,
    EuLate,
}

#[derive(Copy, Clone, Default, Debug, PartialEq)]
pub enum FetchState {
    #[default]
    Normal,
    PausedFull,
    Delayed(u8),
    Suspended,
    Halted,
}

#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub enum TransferSize {
    #[default]
    Byte = 1,
    Word = 2,
}

#[derive(Default)]
pub struct I8288 {
    // Command bus
    mrdc:  bool,
    amwc:  bool,
    mwtc:  bool,
    iorc:  bool,
    aiowc: bool,
    iowc:  bool,
    inta:  bool,
    // Control output
    _dtr:  bool,
    ale:   bool,
    _pden: bool,
    _den:  bool,
}

pub struct Cpu<B: Bus> {
    /// The board, which the processor drives.
    pub bus: B,
    model: Model,
    /// Clocks since the processor was made.
    clock: u64,
    /// A read cycle's data, from the board at T2 until the chip latches it at T3 or the last wait state.
    read_data: u16,
    /// An instruction with the LOCK prefix is running.
    lock_prefix: bool,
    /// The NMI line as last seen, to find its rising edge.
    nmi_line: bool,
    /// Whether to keep each clock's pins in `pins`.
    pub recording: bool,
    pub pins: Vec<Pins>,

    a: GeneralRegister,
    b: GeneralRegister,
    c: GeneralRegister,
    d: GeneralRegister,
    sp: u16,
    bp: u16,
    si: u16,
    di: u16,
    cs: u16,
    ds: u16,
    ss: u16,
    es: u16,
    //ip:    u16,
    flags: u16,

    address_bus: u32,
    address_latch: u32,
    data_bus: u16,
    bhe: bool,         // Bus High Enable. Set when the high (odd) byte of the data bus is valid.
    last_ea: u16,      // Last calculated effective address. Used by 0xFE instructions
    i8288: I8288,      // Intel 8288 Bus Controller
    pc: u16,           // Program counter points to the next instruction to be fetched
    mc_pc: u16,        // Microcode program counter.
    nx: bool,
    rni: bool,
    ea_opr: u16, // Operand loaded by EALOAD. Masked to 8 bits as appropriate.

    intr: bool,         // State of INTR line
    intr_pending: bool, // INTR line active and not processed
    in_int: bool,
    int_count: u64,
    iret_count: u64,
    interrupt_inhibit: bool,

    // BIU stuff
    bus_width: BusWidth,
    ready: bool, // READY line from 8284
    ready_next: bool,
    queue: InstructionQueue,
    fetch_size: TransferSize,
    fetch_state: FetchState,
    bus_pending: BusPendingType, // Has the EU requested a bus operation?
    queue_op: QueueOp,
    last_queue_op: QueueOp,
    queue_byte: u8,
    last_queue_byte: u8,
    last_queue_len: usize,
    t_cycle: TCycle,             // The current cycle of the main bus cycle (T1-T4)
    ta_cycle: TaCycle,           // The current cycle of the bus address cycle (Tr-T0)
    bus_status: BusStatus,       // The current bus status type, valid on T1-T2.
    bus_status_latch: BusStatus, // The current bus status type, valid on T1-T4.
    pl_status: BusStatus,        // The upcoming (pipelined) bus status type.
    pl_slot: bool,
    bus_segment: Segment,
    transfer_size: TransferSize, // Width of current bus transfer
    operand_size: OperandSize,   // Width of the operand being transferred
    transfer_n: u32,             // Current transfer number (Either 1 or 2, for byte or word operand, respectively)
    final_transfer: bool, // Flag that determines if the current bus transfer is the final transfer for this bus request
    bus_wait_states: u32,
    io_wait_states: u32,
    lock: bool, // LOCK pin. Asserted during 2nd INTA bus cycle.

    // Halt-related stuff
    halted: bool,
    halt_not_hold: bool, // Internal halt signal
    wake_timer: u32,

    is_error:   bool,

    // Rep prefix handling
    in_rep: bool,
    rep_init: bool,
    rep_mnemonic: Mnemonic,
    rep_type: RepType,

    cycle_num: u64,
    halt_cycles: u64,
    instr_cycle: u32,
    device_cycles: u32,
    int_elapsed: u32,
    instr_elapsed: u32,
    instruction_count: u64,
    i: Instruction, // Currently executing instruction
    instruction_ip: u16,
    instruction_reentrant: bool, // Is an instruction reentrant? (REP stringop, HLT)
    last_cs: u16,
    last_ip: u16,
    last_intr: bool,
    jumped: bool,
    exception: CpuException,
    instruction_address: u32,

    exec_result: ExecutionResult,

    // Breakpoints

    reset_vector: CpuAddress,
    reset_queue:  Option<Vec<u8>>,


    enable_wait_states: bool,


    
    
    
    
    
    
    
    



    // Interrupt scheduling

    clk0: bool,

    // DMA stuff

    // Trap stuff
    trap_enable_delay:  u32,  // Number of cycles to delay trap flag enablement.
    trap_disable_delay: u32,  // Number of cycles to delay trap flag disablement.
    trap_suppressed:    bool, // Suppress trap handling for the last executed instruction.

    nmi: bool,           // Status of NMI line.
    nmi_triggered: bool, // Has NMI been edge-triggered?

    halt_resume_delay: u32,

}

#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, PartialOrd)]
pub enum TaCycle {
    #[default]
    Tr = 0, // T-Request. This is the cycle on which the EU or prefetcher requests a bus cycle.
    Ts = 1, // T-Start. This is the cycle on which the first cycle of address calculation occurs.
    T0 = 2, // T-Zero. This is the cycle on which address calculation completes. T0 may be repeated.
    Td = 3, // T-done. Not a real cycle state, but indicates that no address cycle is in progress.
    Ta = 4, // T-abort. Signals that the address cycle has been aborted.
}

impl TaCycle {
    #[inline]
    pub(crate) fn in_address_cycle(&self) -> bool {
        matches!(self, TaCycle::Tr | TaCycle::Ts | TaCycle::T0)
    }
}

impl Display for TaCycle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TaCycle::Tr => write!(f, "Tr"),
            TaCycle::Ts => write!(f, "Ts"),
            TaCycle::T0 => write!(f, "T0"),
            TaCycle::Td => write!(f, "  "),
            TaCycle::Ta => write!(f, "Ta"),
        }
    }
}

/// The traditional bus cycle model of the 8088 includes T-states from T1 to T4. The CPU executes
/// 'Ti' or idle T-states when not in an active bus transaction.
/// Tinit is not a real T-cycle but a state that indicates a new bus cycle has just been initiated
/// and should be moved to a valid state.
#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, PartialOrd)]
pub enum TCycle {
    Tinit,
    #[default]
    Ti,
    T1,
    T2,
    T3,
    Tw,
    T4,
}

impl Display for TCycle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TCycle::Tinit => write!(f, "Tx"),
            TCycle::Ti => write!(f, "Ti"),
            TCycle::T1 => write!(f, "T1"),
            TCycle::T2 => write!(f, "T2"),
            TCycle::T3 => write!(f, "T3"),
            TCycle::Tw => write!(f, "Tw"),
            TCycle::T4 => write!(f, "T4"),
        }
    }
}

/// The 8088 has 8 possible bus cycle types. These are advertised as an octal value on CPU status
/// pins S0-S2 in Maximum mode.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub enum BusStatus {
    InterruptAck = 0, // IRQ Acknowledge
    IoRead = 1,       // IO Read
    IoWrite = 2,      // IO Write
    Halt = 3,         // Halt
    CodeFetch = 4,    // Code Access
    MemRead = 5,      // Memory Read
    MemWrite = 6,     // Memory Write
    #[default]
    Passive = 7, // Passive
}

impl Display for BusStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BusStatus::InterruptAck => write!(f, "INTA"),
            BusStatus::IoRead => write!(f, "IOR "),
            BusStatus::IoWrite => write!(f, "IOW "),
            BusStatus::Halt => write!(f, "HALT"),
            BusStatus::CodeFetch => write!(f, "CODE"),
            BusStatus::MemRead => write!(f, "MEMR"),
            BusStatus::MemWrite => write!(f, "MEMW"),
            BusStatus::Passive => write!(f, "PASV"),
        }
    }
}

impl<B: Bus> Cpu<B> {
    /// A processor of a model on a bus, just reset: it starts at FFFF:0000 as the real chip does.
    pub fn new(model: Model, bus: B) -> Self {
        let mut cpu = Cpu {
            bus,
            model,
            clock: 0,
            read_data: 0,
            lock_prefix: false,
            nmi_line: false,
            recording: false,
            pins: Vec::new(),
            a: Default::default(),
            b: Default::default(),
            c: Default::default(),
            d: Default::default(),
            sp: Default::default(),
            bp: Default::default(),
            si: Default::default(),
            di: Default::default(),
            cs: Default::default(),
            ds: Default::default(),
            ss: Default::default(),
            es: Default::default(),
            flags: Default::default(),
            address_bus: Default::default(),
            address_latch: Default::default(),
            data_bus: Default::default(),
            bhe: Default::default(),
            last_ea: Default::default(),
            i8288: Default::default(),
            pc: Default::default(),
            mc_pc: Default::default(),
            nx: Default::default(),
            rni: Default::default(),
            ea_opr: Default::default(),
            intr: Default::default(),
            intr_pending: Default::default(),
            in_int: Default::default(),
            int_count: Default::default(),
            iret_count: Default::default(),
            interrupt_inhibit: Default::default(),
            bus_width: Default::default(),
            ready: Default::default(),
            ready_next: Default::default(),
            queue: Default::default(),
            fetch_size: Default::default(),
            fetch_state: Default::default(),
            bus_pending: Default::default(),
            queue_op: Default::default(),
            last_queue_op: Default::default(),
            queue_byte: Default::default(),
            last_queue_byte: Default::default(),
            last_queue_len: Default::default(),
            t_cycle: Default::default(),
            ta_cycle: Default::default(),
            bus_status: Default::default(),
            bus_status_latch: Default::default(),
            pl_status: Default::default(),
            pl_slot: Default::default(),
            bus_segment: Default::default(),
            transfer_size: Default::default(),
            operand_size: Default::default(),
            transfer_n: Default::default(),
            final_transfer: Default::default(),
            bus_wait_states: Default::default(),
            io_wait_states: Default::default(),
            lock: Default::default(),
            halted: Default::default(),
            halt_not_hold: Default::default(),
            wake_timer: Default::default(),
            is_error: Default::default(),
            in_rep: Default::default(),
            rep_init: Default::default(),
            rep_mnemonic: Default::default(),
            rep_type: Default::default(),
            cycle_num: Default::default(),
            halt_cycles: Default::default(),
            instr_cycle: Default::default(),
            device_cycles: Default::default(),
            int_elapsed: Default::default(),
            instr_elapsed: Default::default(),
            instruction_count: Default::default(),
            i: Default::default(),
            instruction_ip: Default::default(),
            instruction_reentrant: Default::default(),
            last_cs: Default::default(),
            last_ip: Default::default(),
            last_intr: Default::default(),
            jumped: Default::default(),
            exception: Default::default(),
            instruction_address: Default::default(),
            exec_result: Default::default(),
            reset_vector: Default::default(),
            reset_queue: Default::default(),
            enable_wait_states: Default::default(),
            clk0: Default::default(),
            trap_enable_delay: Default::default(),
            trap_disable_delay: Default::default(),
            trap_suppressed: Default::default(),
            nmi: Default::default(),
            nmi_triggered: Default::default(),
            halt_resume_delay: Default::default(),
        };
        match model {
            Model::I8088 => {
                cpu.queue.set_size(4, 1);
                cpu.fetch_size = TransferSize::Byte;
                cpu.bus_width = BusWidth::Byte;
            }
            Model::I8086 => {
                cpu.queue.set_size(6, 2);
                cpu.fetch_size = TransferSize::Word;
                cpu.bus_width = BusWidth::Word;
            }
        }
        cpu.enable_wait_states = true;
        cpu.reset_vector = CpuAddress::Segmented(0xFFFF, 0x0000);
        cpu.reset();
        cpu
    }

    pub fn reset(&mut self) {



        self.set_register16(Register16::AX, 0);
        self.set_register16(Register16::BX, 0);
        self.set_register16(Register16::CX, 0);
        self.set_register16(Register16::DX, 0);
        self.set_register16(Register16::SP, 0);
        self.set_register16(Register16::BP, 0);
        self.set_register16(Register16::SI, 0);
        self.set_register16(Register16::DI, 0);
        self.set_register16(Register16::ES, 0);

        self.set_register16(Register16::SS, 0);
        self.set_register16(Register16::DS, 0);

        self.flags = CPU_FLAGS_RESERVED_ON;

        self.queue.flush();

        if let CpuAddress::Segmented(segment, offset) = self.reset_vector {
            self.set_register16(Register16::CS, segment);
            self.set_register16(Register16::PC, offset);
        }
        else {
            panic!("Invalid CpuAddress for reset vector.");
        }

        self.address_latch = 0;
        self.bus_status = BusStatus::Passive;
        self.bus_status_latch = BusStatus::Passive;
        self.t_cycle = TCycle::Ti;
        self.ta_cycle = TaCycle::Td;
        self.pl_status = BusStatus::Passive;
        self.pl_slot = false;

        self.fetch_state = FetchState::Normal;

        self.instruction_count = 0;
        self.int_count = 0;
        self.iret_count = 0;
        self.instr_cycle = 0;
        self.cycle_num = 1;
        self.halt_cycles = 0;
        self.ready = true;
        self.ready_next = true;
        self.in_rep = false;
        self.halted = false;
        self.halt_not_hold = false;
        self.interrupt_inhibit = false;
        self.intr_pending = false;
        self.in_int = false;
        self.is_error = false;
        //self.int_flags = vec![0; 256];
        //self.io_flags = vec![0; 0x10000];

        self.instruction_reentrant = false;
        self.last_ip = 0;
        self.last_cs = 0;
        self.last_intr = false;
        self.jumped = false;
        self.exception = CpuException::NoException;

        self.queue_op = QueueOp::Idle;
        self.last_queue_op = QueueOp::Idle;

        self.i8288.ale = false;
        self.i8288.mrdc = false;
        self.i8288.amwc = false;
        self.i8288.mwtc = false;
        self.i8288.iorc = false;
        self.i8288.aiowc = false;
        self.i8288.iowc = false;



        self.nx = false;
        self.rni = false;

        self.halt_resume_delay = 4;


        

        // Reset takes 6 cycles before first fetch
        self.cycle();
        self.biu_fetch_suspend();
        cycles_mc!(self, 0x1e4, 0x1e5);

        // If reset queue contents are provided, set the queue contents instead of flushing.
        if let Some(reset_queue) = self.reset_queue.clone() {
            self.set_queue_contents(&reset_queue);
        }
        else {

            self.biu_queue_flush();
        }
        self.reset_queue = None;

        cycles_mc!(self, 0x1e6, 0x1e7, 0x1e8);

        
        

        
    }

    pub fn get_instruction_ct(&self) -> u64 {
        self.instruction_count
    }

    #[inline(always)]
    pub fn a0(&self) -> bool {
        self.address_latch & 1 == 1
    }

    pub fn flush_piq(&mut self) {
        // Rewind PC to the start of the instruction before flushing, so we will re-fetch it
        self.pc = self.pc.wrapping_sub(self.queue.len_p() as u16);
        self.queue.flush();
    }

    /// Calculate the value of IP as needed. The IP register on the 808X is not a physical register,
    /// but produced on demand by adjusting PC by the size of the queue.
    #[inline]
    pub fn ip(&self) -> u16 {
        self.pc.wrapping_sub(self.queue.len_p() as u16)
    }

    #[inline]
    pub fn ip_v(&self) -> u16 {
        self.pc.wrapping_sub(self.queue.len() as u16)
    }

    /// Return the IP value for disassembly purposes. We wish to adjust the real value of IP in
    /// certain circumstances, such as when a reentrant instruction is being executed. This is so
    /// that reentrant instructions stay in the disassembly viewer until completed.
    pub fn disassembly_ip(&self) -> u16 {
        if self.instruction_reentrant {
            self.pc.wrapping_sub(self.queue.len_p() as u16 + self.i.size as u16)
        }
        else {
            self.pc.wrapping_sub(self.queue.len_p() as u16)
        }
    }

    pub fn flat_sp(&self) -> u32 {
        Self::calc_linear_address(self.ss, self.sp)
    }

    /// Execute the CORR (Correct PC) microcode routine.
    /// This is used to correct the PC in anticipation of a jump or call, where the queue will
    /// be flushed. Unlike most microcode instructions, CORR takes two cycles to execute.
    #[inline(always)]
    pub fn corr(&mut self) {
        self.pc = self.pc.wrapping_sub(self.queue.len() as u16);
        self.cycle_i(MC_CORR);
    }

    #[allow(dead_code)]
    pub fn in_rep(&self) -> bool {
        self.in_rep
    }

    pub fn get_csip(&self) -> CpuAddress {
        CpuAddress::Segmented(self.cs, self.ip())
    }

    #[inline(always)]
    pub fn have_wait_states(&self) -> bool {
        self.bus_wait_states > 0 || self.io_wait_states > 0
    }

    #[inline(always)]
    pub fn is_last_wait_t3tw(&self) -> bool {
        !self.have_wait_states()
    }

    #[inline]
    pub fn is_last_wait(&self) -> bool {
        match self.t_cycle {
            TCycle::T3 | TCycle::Tw => self.is_last_wait_t3tw(),
            _ => false,
        }
    }

    #[inline]
    pub fn is_before_last_wait(&self) -> bool {
        match self.t_cycle {
            TCycle::T1 | TCycle::T2 => true,
            TCycle::T3 | TCycle::Tw => self.is_last_wait_t3tw(),
            _ => false,
        }
    }

    #[inline]
    pub fn is_before_t3(&self) -> bool {
        matches!(self.t_cycle, TCycle::T1 | TCycle::T2)
    }

    

    pub fn is_error(&self) -> bool {
        self.is_error
    }

    pub fn set_nmi(&mut self, nmi_state: bool) {
        if !nmi_state {
            self.nmi_triggered = false;
        }
        self.nmi = nmi_state;
    }

    #[inline(always)]
    pub fn set_flag(&mut self, flag: Flag) {
        self.flags |= match flag {
            Flag::Carry => CPU_FLAG_CARRY,
            Flag::Parity => CPU_FLAG_PARITY,
            Flag::AuxCarry => CPU_FLAG_AUX_CARRY,
            Flag::Zero => CPU_FLAG_ZERO,
            Flag::Sign => CPU_FLAG_SIGN,
            Flag::Trap => CPU_FLAG_TRAP,
            Flag::Interrupt => {
                // Only inhibit interrupts if the interrupt flag was not previously set
                if !self.get_flag(Flag::Interrupt) {
                    self.interrupt_inhibit = true;
                }
                CPU_FLAG_INT_ENABLE
            }
            Flag::Direction => CPU_FLAG_DIRECTION,
            Flag::Overflow => CPU_FLAG_OVERFLOW,
        };
    }

    #[inline(always)]
    pub fn clear_flag(&mut self, flag: Flag) {
        self.flags &= match flag {
            Flag::Carry => !CPU_FLAG_CARRY,
            Flag::Parity => !CPU_FLAG_PARITY,
            Flag::AuxCarry => !CPU_FLAG_AUX_CARRY,
            Flag::Zero => !CPU_FLAG_ZERO,
            Flag::Sign => !CPU_FLAG_SIGN,
            Flag::Trap => !CPU_FLAG_TRAP,
            Flag::Interrupt => !CPU_FLAG_INT_ENABLE,
            Flag::Direction => !CPU_FLAG_DIRECTION,
            Flag::Overflow => !CPU_FLAG_OVERFLOW,
        };
    }

    /// Set the specified bitmask of flags, unchecked.
    #[inline(always)]
    fn set_flags(&mut self, flags: u16) {
        self.flags |= flags;
    }

    /// Clear the specified bitmask of flags, unchecked.
    #[inline(always)]
    fn clear_flags(&mut self, flags: u16) {
        self.flags &= !flags;
    }

    #[inline]
    pub fn set_flags_safe(&mut self, mut flags: u16) {
        // Clear reserved 0 flags
        flags &= CPU_FLAGS_RESERVED_OFF;
        // Set reserved 1 flags
        flags |= CPU_FLAGS_RESERVED_ON;

        self.flags = flags;
    }

    #[inline(always)]
    pub fn set_flag_state(&mut self, flag: Flag, state: bool) {
        if state {
            self.set_flag(flag)
        }
        else {
            self.clear_flag(flag)
        }
    }

    pub fn store_flags(&mut self, bits: u16) {
        // Clear SF, ZF, AF, PF & CF flags
        let flag_mask = !(CPU_FLAG_CARRY | CPU_FLAG_PARITY | CPU_FLAG_AUX_CARRY | CPU_FLAG_ZERO | CPU_FLAG_SIGN);
        self.flags &= flag_mask;

        // Copy flag state
        self.flags |= bits & !flag_mask;
    }

    pub fn load_flags(&mut self) -> u16 {
        // Return 8 LO bits of flags register
        self.flags & 0x00FF
    }

    #[inline]
    pub fn get_flag(&self, flag: Flag) -> bool {
        self.flags
            & match flag {
                Flag::Carry => CPU_FLAG_CARRY,
                Flag::Parity => CPU_FLAG_PARITY,
                Flag::AuxCarry => CPU_FLAG_AUX_CARRY,
                Flag::Zero => CPU_FLAG_ZERO,
                Flag::Sign => CPU_FLAG_SIGN,
                Flag::Trap => CPU_FLAG_TRAP,
                Flag::Interrupt => CPU_FLAG_INT_ENABLE,
                Flag::Direction => CPU_FLAG_DIRECTION,
                Flag::Overflow => CPU_FLAG_OVERFLOW,
            }
            != 0
    }

    

    #[inline]
    pub fn get_register8(&self, reg: Register8) -> u8 {
        match reg {
            Register8::AH => self.a.h(),
            Register8::AL => self.a.l(),
            Register8::BH => self.b.h(),
            Register8::BL => self.b.l(),
            Register8::CH => self.c.h(),
            Register8::CL => self.c.l(),
            Register8::DH => self.d.h(),
            Register8::DL => self.d.l(),
        }
    }

    #[inline]
    pub fn get_register16(&self, reg: Register16) -> u16 {
        match reg {
            Register16::AX => self.a.x(),
            Register16::BX => self.b.x(),
            Register16::CX => self.c.x(),
            Register16::DX => self.d.x(),
            Register16::SP => self.sp,
            Register16::BP => self.bp,
            Register16::SI => self.si,
            Register16::DI => self.di,
            Register16::CS => self.cs,
            Register16::DS => self.ds,
            Register16::SS => self.ss,
            Register16::ES => self.es,
            Register16::PC => self.pc,
            _ => panic!("Invalid register"),
        }
    }

    #[inline]
    pub fn get_flags(&self) -> u16 {
        self.flags
    }

    pub fn set_register_a(&mut self, value: u16) {
        match self.i.width {
            InstructionWidth::Byte => self.a.set_l(value as u8),
            InstructionWidth::Word => self.a.set_x(value),
        }
    }

    // Set one of the 8 bit registers.
    #[inline]
    pub fn set_register8(&mut self, reg: Register8, value: u8) {
        match reg {
            Register8::AH => self.a.set_h(value),
            Register8::AL => self.a.set_l(value),
            Register8::BH => self.b.set_h(value),
            Register8::BL => self.b.set_l(value),
            Register8::CH => self.c.set_h(value),
            Register8::CL => self.c.set_l(value),
            Register8::DH => self.d.set_h(value),
            Register8::DL => self.d.set_l(value),
        }
    }

    // Set one of the 16 bit registers.
    #[inline]
    pub fn set_register16(&mut self, reg: Register16, value: u16) {
        match reg {
            Register16::AX => self.a.set_x(value),
            Register16::BX => self.b.set_x(value),
            Register16::CX => self.c.set_x(value),
            Register16::DX => self.d.set_x(value),
            Register16::SP => self.sp = value,
            Register16::BP => self.bp = value,
            Register16::SI => self.si = value,
            Register16::DI => self.di = value,
            Register16::CS => self.cs = value,
            Register16::DS => self.ds = value,
            Register16::SS => self.ss = value,
            Register16::ES => self.es = value,
            Register16::PC => self.pc = value,
            _ => panic!("bad register16"),
        }
    }

    #[inline]
    pub fn set_pc(&mut self, value: u16) {
        self.pc = value;
    }

    /// Converts a Register8 into a Register16.
    /// Only really useful for r forms of FE.03-07 which operate on 8 bits of a memory
    /// operand but 16 bits of a register operand. We don't support 'hybrid' 8/16 bit
    /// instruction templates, so we have to convert.
    #[inline]
    pub fn reg8to16(reg: Register8) -> Register16 {
        match reg {
            Register8::AH => Register16::AX,
            Register8::AL => Register16::AX,
            Register8::BH => Register16::BX,
            Register8::BL => Register16::BX,
            Register8::CH => Register16::CX,
            Register8::CL => Register16::CX,
            Register8::DH => Register16::DX,
            Register8::DL => Register16::DX,
        }
    }

    #[inline]
    pub fn decrement_register8(&mut self, reg: Register8) {
        match reg {
            Register8::AH => self.a.decr_h(),
            Register8::AL => self.a.decr_l(),
            Register8::BH => self.b.decr_h(),
            Register8::BL => self.b.decr_l(),
            Register8::CH => self.c.decr_h(),
            Register8::CL => self.c.decr_l(),
            Register8::DH => self.d.decr_h(),
            Register8::DL => self.d.decr_l(),
        }
    }

    #[inline]
    pub fn decrement_register16(&mut self, reg: Register16) {
        match reg {
            Register16::AX => self.a.decr_x(),
            Register16::BX => self.b.decr_x(),
            Register16::CX => self.c.decr_x(),
            Register16::DX => self.d.decr_x(),
            Register16::SP => self.sp = self.sp.wrapping_sub(1),
            Register16::BP => self.bp = self.bp.wrapping_sub(1),
            Register16::SI => self.si = self.si.wrapping_sub(1),
            Register16::DI => self.di = self.di.wrapping_sub(1),
            Register16::CS => self.cs = self.cs.wrapping_sub(1),
            Register16::DS => self.ds = self.ds.wrapping_sub(1),
            Register16::SS => self.ss = self.ss.wrapping_sub(1),
            Register16::ES => self.es = self.es.wrapping_sub(1),
            _ => {}
        }
    }

    pub fn set_reset_vector(&mut self, reset_vector: CpuAddress) {
        self.reset_vector = reset_vector;
    }

    pub fn get_reset_vector(&self) -> CpuAddress {
        self.reset_vector
    }

    pub fn reset_address(&mut self) {
        if let CpuAddress::Segmented(segment, offset) = self.reset_vector {
            self.cs = segment;
            self.pc = offset;
        }
    }


    pub fn resume(&mut self) {
        if self.halted {
            //

            // It takes 6 or 7 cycles after INTR to enter INTA.
            // 3 of these are resuming from suspend, so not accounted from here.
            
            //

            self.cycles(self.halt_resume_delay);
        }
        self.halted = false;
    }

    /// Set the status of the CPU's INTR line.
    #[inline]
    pub fn set_intr(&mut self, status: bool) {
        self.intr = status;
    }

    /// The registers and flags, as the next instruction will find them.
    pub fn registers(&self) -> Registers {
        Registers {
            ax: self.a.x(),
            bx: self.b.x(),
            cx: self.c.x(),
            dx: self.d.x(),
            sp: self.sp,
            bp: self.bp,
            si: self.si,
            di: self.di,
            cs: self.cs,
            ds: self.ds,
            ss: self.ss,
            es: self.es,
            ip: self.ip(),
            flags: self.flags,
        }
    }

    /// Puts registers and flags in, between instructions. A new CS or IP starts the queue again from there.
    pub fn set_registers(&mut self, r: &Registers) {
        self.a.set_x(r.ax);
        self.b.set_x(r.bx);
        self.c.set_x(r.cx);
        self.d.set_x(r.dx);
        self.sp = r.sp;
        self.bp = r.bp;
        self.si = r.si;
        self.di = r.di;
        self.ds = r.ds;
        self.ss = r.ss;
        self.es = r.es;
        self.set_flags_safe(r.flags);
        if r.cs != self.cs || r.ip != self.ip() {
            self.cs = r.cs;
            self.pc = r.ip;
            self.queue.flush();
            self.in_rep = false;
            self.fetch_state = FetchState::Normal;
        }
    }

    pub fn model(&self) -> Model {
        self.model
    }

    pub fn is_halted(&self) -> bool {
        self.halted
    }

    /// The linear address of the next instruction.
    pub fn address(&self) -> u32 {
        Self::calc_linear_address(self.cs, self.ip())
    }

    /// The bytes waiting in the prefetch queue, oldest first.
    pub fn queue_bytes(&self) -> Vec<u8> {
        let mut q = [0u8; QUEUE_MAX];
        let n = self.queue.len();
        self.queue.to_slice(&mut q);
        q[..n].to_vec()
    }

    fn record_cycle(&mut self) {
        let t = match self.t_cycle {
            TCycle::Tinit => TCycle::T1,
            t => t,
        };
        let status = match self.t_cycle {
            TCycle::T1 | TCycle::T2 | TCycle::Tinit => self.bus_status_latch,
            _ => BusStatus::Passive,
        };
        // A T1 with nothing on the bus is really an idle clock.
        let t = if t == TCycle::T1 && status == BusStatus::Passive { TCycle::Ti } else { t };
        self.pins.push(Pins {
            ale: self.i8288.ale,
            address: self.address_latch,
            segment: self.bus_segment,
            mrdc: self.i8288.mrdc,
            amwc: self.i8288.amwc,
            mwtc: self.i8288.mwtc,
            iorc: self.i8288.iorc,
            aiowc: self.i8288.aiowc,
            iowc: self.i8288.iowc,
            bhe: self.bhe,
            data: self.data_bus,
            status,
            t,
            queue_op: self.last_queue_op,
            queue_byte: self.last_queue_byte,
        });
    }

    pub fn set_reset_queue_contents(&mut self, contents: &[u8]) {
        self.reset_queue = Some(contents.to_vec());
    }

    /// Set queue contents to the specified byte vector.
    pub fn set_queue_contents(&mut self, contents: &[u8]) {
        self.pc = self.pc.wrapping_sub(self.queue.len() as u16);
        self.queue.flush();
        for (i, byte) in contents.iter().enumerate() {
            if i < self.queue.size() {
                self.queue.push8(*byte);
                self.pc = self.pc.wrapping_add(1);
            }
        }


        // Synthesize validator fetch events that represent filling the queue
        

        // Update fetch state
        if !self.queue.has_room_for_fetch() {
            self.fetch_state = FetchState::PausedFull;
        }
        else {
            self.fetch_state = FetchState::Normal;
        }
    }
}
