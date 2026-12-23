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

    The types the 8088 and 8086 work with, from MartyPC's cpu_common and bytequeue modules, cut down to what
    Limoniter's processor uses.
*/


/// A byte read from the instruction queue: the first of an instruction (or of a prefix), or one after it.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum QueueType {
    First,
    Subsequent,
}

/// Who read a byte from the queue: the bus interface unit's own decoding, or the execution unit's microcode.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum QueueReader {
    Biu,
    Eu,
}

/// Reading the bytes of an instruction, through the prefetch queue when it runs, or straight from memory for a
/// disassembly.
pub trait ByteQueue {
    fn wait(&mut self, cycles: u32);
    fn wait_i(&mut self, cycles: u32, instr: &[u16]);
    fn q_read_u8(&mut self, dtype: QueueType, reader: QueueReader) -> u8;
    fn q_read_i8(&mut self, dtype: QueueType, reader: QueueReader) -> i8;
    fn q_read_u16(&mut self, dtype: QueueType, reader: QueueReader) -> u16;
    fn q_read_i16(&mut self, dtype: QueueType, reader: QueueReader) -> i16;
    /// Sets the microcode line being run, for MartyPC's tracing; Limoniter keeps the number but doesn't show it.
    fn set_pc(&mut self, pc: u16);
    // Looking ahead at an instruction's operands without fetching them is only for a disassembly, which Limoniter
    // does with its own disassembler, so these give nothing.
    fn q_peek_u8(&mut self) -> u8 {
        0
    }
    fn q_peek_i8(&mut self) -> i8 {
        0
    }
    fn q_peek_u16(&mut self) -> u16 {
        0
    }
    fn q_peek_i16(&mut self) -> i16 {
        0
    }
    fn q_peek_farptr16(&mut self) -> (u16, u16) {
        (0, 0)
    }
}

/// An offset moved by a signed displacement, wrapping round within the segment.
pub fn relative_offset_u16(base: u16, offset: i16) -> u16 {
    base.wrapping_add(offset as u16)
}

pub const OPCODE_PREFIX_ED: u32 = 0b_0100_0000_0000_0000;
pub const OPCODE_PREFIX_ES_OVERRIDE: u32 = 0b_0000_0000_0100;
pub const OPCODE_PREFIX_CS_OVERRIDE: u32 = 0b_0000_0000_1000;
pub const OPCODE_PREFIX_SS_OVERRIDE: u32 = 0b_0000_0001_0000;
pub const OPCODE_PREFIX_DS_OVERRIDE: u32 = 0b_0000_0010_0000;
pub const OPCODE_SEG_OVERRIDE_MASK: u32 = 0b_0000_0011_1100;
pub const OPCODE_PREFIX_LOCK: u32 = 0b_0000_1000_0000;
pub const OPCODE_PREFIX_REP1: u32 = 0b_0001_0000_0000;
pub const OPCODE_PREFIX_REP2: u32 = 0b_0010_0000_0000;
pub const OPCODE_PREFIX_REP3: u32 = 0b_0100_0000_0000;
pub const OPCODE_PREFIX_REP4: u32 = 0b_1000_0000_0000;
pub const OPCODE_PREFIX_REPMASK: u32 = 0b1111_0000_0000;
// Some CPUs can restore up to 3 prefixes when returning to an interrupted string operation.
// The first two bits of the prefixes field stores the number of prefixes to restore from 0-3.

#[derive(Debug, Default, PartialEq)]
pub enum ExecutionResult {
    #[default]
    Okay,
    OkayJump,
    OkayRep,
    ExecutionError(String),
    ExceptionError(CpuException),
    Halt,
}

#[derive(Debug, Copy, Clone, Default, PartialEq)]
pub enum CpuException {
    #[default]
    NoException,
    DivideError,
    BoundsException,
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Register8 {
    AL,
    CL,
    DL,
    BL,
    AH,
    CH,
    DH,
    BH,
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Register16 {
    AX,
    CX,
    DX,
    BX,
    SP,
    BP,
    SI,
    DI,
    ES,
    CS,
    SS,
    DS,
    PC,
    InvalidRegister,
}

#[derive(Copy, Clone, Default, Debug, PartialEq, Eq)]
pub enum Segment {
    None,
    ES,
    #[default]
    CS,
    SS,
    DS,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum QueueOp {
    #[default]
    Idle,
    First,
    Flush,
    Subsequent,
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub enum CpuAddress {
    Flat(u32),
    Segmented(u16, u16),
    Offset(u16),
}

pub fn calc_linear_address(segment: u16, offset: u16) -> u32 {
    (((segment as u32) << 4) + offset as u32) & 0xFFFFFu32
}


#[derive(Copy, Clone, Debug)]
pub enum OperandType {
    Immediate8(u8),
    Immediate16(u16),
    Immediate8s(i8),
    Relative8(i8),
    Relative16(i16),
    Offset8(u16),
    Offset16(u16),
    Register8(Register8),
    Register16(Register16),
    AddressingMode(AddressingMode, OperandSize),
    FarAddress(u16, u16),
    M16Pair(u16, u16),
    NoOperand,
    InvalidOperand,
}

impl OperandType {
    #[inline(always)]
    pub fn is_address(&self) -> bool {
        matches!(self, OperandType::AddressingMode(_, _))
    }
    #[inline(always)]
    pub fn is_register(&self) -> bool {
        matches!(self, OperandType::Register8(_) | OperandType::Register16(_))
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub enum OperandSize {
    #[default]
    NoOperand,
    NoSize,
    Operand8,
    Operand16,
}

#[derive(Copy, Clone, Debug)]
pub enum Displacement {
    NoDisp,
    Pending8,
    Pending16,
    Disp8(i8),
    Disp16(i16),
}

#[derive(Copy, Clone, Debug)]
pub enum AddressingMode {
    BxSi,
    BxDi,
    BpSi,
    BpDi,
    Si,
    Di,
    Disp16(Displacement),
    Bx,
    BxSiDisp8(Displacement),
    BxDiDisp8(Displacement),
    BpSiDisp8(Displacement),
    BpDiDisp8(Displacement),
    SiDisp8(Displacement),
    DiDisp8(Displacement),
    BpDisp8(Displacement),
    BxDisp8(Displacement),
    BxSiDisp16(Displacement),
    BxDiDisp16(Displacement),
    BpSiDisp16(Displacement),
    BpDiDisp16(Displacement),
    SiDisp16(Displacement),
    DiDisp16(Displacement),
    BpDisp16(Displacement),
    BxDisp16(Displacement),
    RegisterMode,
    RegisterIndirect(Register16),
}


impl Displacement {
    pub fn get_i16(&self) -> i16 {
        match self {
            Displacement::Disp8(disp) => *disp as i16,
            Displacement::Disp16(disp) => *disp,
            _ => 0,
        }
    }
    pub fn get_u16(&self) -> u16 {
        match self {
            Displacement::Disp8(disp) => (*disp as i16) as u16,
            Displacement::Disp16(disp) => *disp as u16,
            _ => 0,
        }
    }
}


#[derive(Copy, Clone)]
pub enum OperandSelect {
    FirstOperand,
    SecondOperand,
}

#[derive(Clone, Debug, PartialEq)]
pub enum InstructionWidth {
    Byte,
    Word,
}

impl InstructionWidth {
    #[inline(always)]
    pub fn sign_mask(&self) -> u16 {
        match self {
            InstructionWidth::Byte => 0x80,
            InstructionWidth::Word => 0x8000,
        }
    }
}

impl From<InstructionWidth> for OperandSize {
    fn from(iw: InstructionWidth) -> Self {
        match iw {
            InstructionWidth::Byte => OperandSize::Operand8,
            InstructionWidth::Word => OperandSize::Operand16,
        }
    }
}
impl From<&InstructionWidth> for OperandSize {
    fn from(iw: &InstructionWidth) -> Self {
        match iw {
            InstructionWidth::Byte => OperandSize::Operand8,
            InstructionWidth::Word => OperandSize::Operand16,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Instruction {
    pub decode_idx: usize,
    pub opcode: u8,
    pub prefixes: u32,
    pub address: u32,
    pub size: u32,
    pub width: InstructionWidth,
    pub mnemonic: Mnemonic,
    pub xi: Option<Xi>,
    pub segment_override: Option<Segment>,
    pub operand1_type: OperandType,
    pub operand2_type: OperandType,
}

impl Default for Instruction {
    fn default() -> Self {
        Self {
            decode_idx: 0,
            opcode: 0,
            prefixes: 0,
            address: 0,
            size: 1,
            width: InstructionWidth::Byte,
            mnemonic: Mnemonic::NOP,
            xi: None,
            segment_override: None,
            operand1_type: OperandType::NoOperand,
            operand2_type: OperandType::NoOperand,
        }
    }
}


/// The ALU operation specifier 'Xi' determines the ALU operation by decoding 5 bits from the group
/// decode rom, opcode, and optionally modrm. We don't bother decoding Xi. Instead, Xi is stored
/// in the precalculated decode table.
#[derive(Copy, Clone, Default, Debug)]
pub enum Xi {
    #[default]
    ADD,
    ADC,
    OR,
    SBB,
    SUB,
    CMP,
    AND,
    XOR,
    ROL,
    ROR,
    RCL,
    RCR,
    SHL,
    SHR,
    SETMO,
    SETMOC,
    SAR,
    PASS,
    DAA,
    DAS,
    AAA,
    AAS,
    INC,
    DEC,
    NOT,
    NEG,
    INC2,
    DEC2,
}

/* ----------------------- Addition & Subtraction ------------------------- */

pub trait AluNeg: Sized {
    fn alu_neg(self) -> (Self, bool, bool, bool);
}

pub trait AluSub<Rhs = Self>: Sized {
    fn alu_sub(self, rhs: Rhs) -> (Self, bool, bool, bool);
}

pub trait AluSbb<Rhs = Self>: Sized {
    fn alu_sbb(self, rhs: Rhs, carry: bool) -> (Self, bool, bool, bool);
}
pub trait AluAdd<Rhs = Self>: Sized {
    fn alu_add(self, rhs: Rhs) -> (Self, bool, bool, bool);
}

pub trait AluAdc<Rhs = Self>: Sized {
    fn alu_adc(self, rhs: Rhs, carry: bool) -> (Self, bool, bool, bool);
}

macro_rules! impl_neg {
    ($prim:ty) => {
        impl AluNeg for $prim {
            /// Negation
            ///
            /// Implemented as Sub(0 - Self)
            /// Flags are identical for Sub
            fn alu_neg(self) -> (Self, bool, bool, bool) {
                0.alu_sub(self)
            }
        }
    };
}

macro_rules! impl_sub {
    ($prim:ty) => {
        impl AluSub for $prim {
            /// Subtraction
            ///
            /// Carry flag is set if Unsigned overflow occurred
            /// Overflow flag is set if Signed overflow occurred
            /// AF flag is set if borrow from top nibble
            fn alu_sub(self, rhs: Self) -> (Self, bool, bool, bool) {
                let (result, carry) = self.overflowing_sub(rhs);
                let overflow = (self ^ rhs) & (self ^ result) & (1 << (<$prim>::BITS - 1)) != 0;
                let aux_carry = ((self ^ rhs ^ result) & 0x10) != 0;
                (result, carry, overflow, aux_carry)
            }
        }
    };
}

macro_rules! impl_sbb {
    ($prim:ty) => {
        impl AluSbb for $prim {
            /// Subtraction with borrow from carry flag
            ///
            /// Carry flag is set if Unsigned overflow occurred
            /// Overflow flag is set if Signed overflow occurred
            /// AF flag is set if borrow from top nibble
            fn alu_sbb(self, rhs: Self, carry_in: bool) -> (Self, bool, bool, bool) {
                let lhs_w: u32 = self as u32;
                let rhs_w: u32 = rhs as u32;
                let result: u32;
                let mut carry: bool;

                (result, carry) = lhs_w.overflowing_sub(rhs_w.wrapping_add(carry_in as u32)); // DEST := (DEST – (SRC + CF));
                carry = if <$prim>::BITS == 32 {
                    carry
                }
                else {
                    result & (0xFFFFFFFF << <$prim>::BITS) != 0
                };

                let overflow = (lhs_w ^ rhs_w) & (lhs_w ^ result) & (1 << (<$prim>::BITS - 1)) != 0; // Signed overflow
                let aux_carry = ((lhs_w ^ rhs_w ^ result) & 0x10) != 0; // Borrow from upper nibble

                (result as Self, carry, overflow, aux_carry)
            }
        }
    };
}

macro_rules! impl_add {
    ($prim:ty) => {
        impl AluAdd for $prim {
            /// Addition
            ///
            /// Carry flag is set if Unsigned overflow occurred
            /// Overflow flag is set if Signed overflow occurred
            /// AF flag is set if borrow from top nibble
            fn alu_add(self, rhs: Self) -> (Self, bool, bool, bool) {
                let (result, carry) = self.overflowing_add(rhs);
                let overflow = (self ^ result) & (rhs ^ result) & (1 << (<$prim>::BITS - 1)) != 0;
                let aux_carry = ((self ^ rhs ^ result) & 0x10) != 0;
                (result, carry, overflow, aux_carry)
            }
        }
    };
}

macro_rules! impl_adc {
    ($prim:ty) => {
        impl AluAdc for $prim {
            /// Addition with carry from carry flag
            ///
            /// Carry flag is set if Unsigned overflow occurred
            /// Overflow flag is set if Signed overflow occurred
            /// AF flag is set if borrow from top nibble
            fn alu_adc(self, rhs: Self, carry_in: bool) -> (Self, bool, bool, bool) {
                let lhs_w: u32 = self as u32;
                let rhs_w: u32 = rhs as u32;
                let result: u32;
                let mut carry: bool;

                (result, carry) = lhs_w.overflowing_add(rhs_w.wrapping_add(carry_in as u32)); // DEST := (DEST + (SRC + CF));
                carry = if <$prim>::BITS == 32 {
                    carry
                }
                else {
                    result & (0xFFFFFFFF << <$prim>::BITS) != 0
                };

                let overflow = (lhs_w ^ result) & (rhs_w ^ result) & (1 << (<$prim>::BITS - 1)) != 0; // Signed overflow
                let aux_carry = ((lhs_w ^ rhs_w ^ result) & 0x10) != 0; // Borrow from upper nibble

                (result as Self, carry, overflow, aux_carry)
            }
        }
    };
}

impl_neg!(u8);
impl_neg!(u16);
impl_sub!(u8);
impl_sub!(u16);
impl_sbb!(u8);
impl_sbb!(u16);
impl_add!(u8);
impl_add!(u16);
impl_adc!(u8);
impl_adc!(u16);

/* ------------------------- Bitwise operations ---------------------------- */

pub trait AluShiftLeft: Sized {
    fn alu_shl(self, count: u8) -> (Self, bool, bool);
}

macro_rules! impl_shl {
    ($prim:ty) => {
        impl AluShiftLeft for $prim {
            fn alu_shl(mut self, mut count: u8) -> (Self, bool, bool) {
                let mut carry = false;
                let mut overflow = false;
                while count > 0 {
                    carry = self >> (<$prim>::BITS - 1) != 0;
                    self <<= 1;
                    overflow = carry ^ (self & (1 << (<$prim>::BITS - 1)) != 0);
                    count -= 1;
                }
                (self, carry, overflow)
            }
        }
    };
}

pub trait AluShiftLeftAf: Sized {
    fn alu_shl_af(self, count: u8) -> (Self, bool, bool, bool);
}

macro_rules! impl_shl_af {
    ($prim:ty) => {
        impl AluShiftLeftAf for $prim {
            fn alu_shl_af(mut self, mut count: u8) -> (Self, bool, bool, bool) {
                let mut carry = false;
                let mut overflow = false;
                let mut aux_carry = false;
                while count > 0 {
                    carry = self >> (<$prim>::BITS - 1) != 0;
                    self <<= 1;
                    overflow = carry ^ (self & (1 << (<$prim>::BITS - 1)) != 0);
                    aux_carry = (self & 0x10) != 0;
                    count -= 1;
                }
                (self, carry, overflow, aux_carry)
            }
        }
    };
}

pub trait AluShiftRight: Sized {
    fn alu_shr(self, count: u8) -> (Self, bool);
}

macro_rules! impl_shr {
    ($prim:ty) => {
        impl AluShiftRight for $prim {
            fn alu_shr(mut self, mut count: u8) -> (Self, bool) {
                let mut carry = false;
                while count > 0 {
                    carry = self & 0x01 != 0;
                    self >>= 1;
                    count -= 1;
                }
                (self, carry)
            }
        }
    };
}

pub trait AluRotateLeft: Sized {
    fn alu_rol(self, count: u8) -> (Self, bool, bool);
}

macro_rules! impl_rol {
    ($prim:ty) => {
        impl AluRotateLeft for $prim {
            fn alu_rol(mut self, count: u8) -> (Self, bool, bool) {
                let mut carry = 0 as $prim;
                let mut overflow = false;
                for _ in 0..count {
                    carry = self & (1 << (<$prim>::BITS - 1));
                    self <<= 1;
                    overflow = (carry != 0) ^ (self & (1 << (<$prim>::BITS - 1)) != 0);
                    self |= carry >> (<$prim>::BITS - 1);
                }
                (self, carry != 0, overflow)
            }
        }
    };
}

pub trait AluRotateCarryLeft: Sized {
    fn alu_rcl(self, count: u8, carry: bool) -> (Self, bool, bool);
}

macro_rules! impl_rcl {
    ($prim:ty) => {
        impl AluRotateCarryLeft for $prim {
            fn alu_rcl(mut self, count: u8, carry: bool) -> (Self, bool, bool) {
                let mut carry = carry as $prim;
                let mut overflow = false;
                for _ in 0..count {
                    let saved_carry = carry;
                    carry = self >> (<$prim>::BITS - 1);
                    self <<= 1;
                    self |= saved_carry;
                    overflow = (carry != 0) ^ (self & (1 << (<$prim>::BITS - 1)) != 0);
                }
                (self, carry != 0, overflow)
            }
        }
    };
}

pub trait AluRotateRight: Sized {
    fn alu_ror(self, count: u8) -> (Self, bool, bool);
}

macro_rules! impl_ror {
    ($prim:ty) => {
        impl AluRotateRight for $prim {
            fn alu_ror(mut self, count: u8) -> (Self, bool, bool) {
                let mut carry = 0 as $prim;
                let mut overflow = false;
                for _ in 0..count {
                    carry = self & 0x01;
                    self >>= 1;
                    overflow = (carry != 0) ^ (self & (1 << (<$prim>::BITS - 2)) != 0);
                    self |= carry << (<$prim>::BITS - 1);
                }
                (self, carry != 0, overflow)
            }
        }
    };
}

pub trait AluRotateCarryRight: Sized {
    fn alu_rcr(self, count: u8, carry: bool) -> (Self, bool, bool);
}

macro_rules! impl_rcr {
    ($prim:ty) => {
        impl AluRotateCarryRight for $prim {
            fn alu_rcr(mut self, count: u8, carry: bool) -> (Self, bool, bool) {
                let mut carry = carry as $prim << (<$prim>::BITS - 1);
                let mut overflow = false;
                for _ in 0..count {
                    let saved_carry = carry;
                    carry = (self & 1) << (<$prim>::BITS - 1);   // (<$prim>::BITS - 1);
                    self >>= 1;
                    overflow = (saved_carry != 0) ^ (self & (1 << (<$prim>::BITS - 2)) != 0);
                    self |= saved_carry;
                }
                (self, carry != 0, overflow)
            }
        }
    }
}

pub trait AluShiftArithmeticRight: Sized {
    fn alu_sar(self, count: u8) -> (Self, bool);
}

macro_rules! impl_sar {
    ($prim:ty) => {
        impl AluShiftArithmeticRight for $prim {
            fn alu_sar(mut self, count: u8) -> (Self, bool) {
                let mut carry = false;
                let ho_bit = self & (1 << (<$prim>::BITS - 1));
                for _ in 0..count {
                    carry = self & 0x01 != 0;
                    self >>= 1;
                    self |= ho_bit;
                }
                (self, carry)
            }
        }
    };
}

impl_shl!(u8);
impl_shl!(u16);
impl_shl_af!(u8);
impl_shl_af!(u16);
impl_shr!(u8);
impl_shr!(u16);
impl_sar!(u8);
impl_sar!(u16);
impl_rol!(u8);
impl_rol!(u16);
impl_rcl!(u8);
impl_rcl!(u16);
impl_ror!(u8);
impl_ror!(u16);
impl_rcr!(u8);
impl_rcr!(u16);



/// Mnemonics for x86 instructions
#[allow(dead_code)]
#[derive(PartialEq, Copy, Clone, Debug, Default)]
pub enum Mnemonic {
    #[default]
    Invalid,
    NoOpcode,
    Group,
    Extension,
    Prefix,
    NOP,
    AAA,
    AAD,
    AAM,
    AAS,
    ADC,
    ADD,
    AND,
    CALL,
    CALLF,
    CBW,
    CLC,
    CLD,
    CLI,
    CMC,
    CMP,
    CMPSB,
    CMPSW,
    CWD,
    DAA,
    DAS,
    DEC,
    DIV,
    ESC,
    WAIT,
    HLT,
    IDIV,
    IMUL,
    IN,
    INC,
    INT,
    INT3,
    INTO,
    IRET,
    JB,
    JBE,
    JCXZ,
    JL,
    JLE,
    JMP,
    JMPF,
    JNB,
    JNBE,
    JNL,
    JNLE,
    JNO,
    JNP,
    JNS,
    JNZ,
    JO,
    JP,
    JS,
    JZ,
    LAHF,
    LDS,
    LEA,
    LES,
    LOCK,
    LODSB,
    LODSW,
    LOOP,
    LOOPNE,
    LOOPE,
    MOV,
    MOVSB,
    MOVSW,
    MUL,
    NEG,
    NOT,
    OR,
    OUT,
    POP,
    POPF,
    PUSH,
    PUSHF,
    RCL,
    RCR,
    REP,
    REPNE,
    REPE,
    RETF,
    RETN,
    ROL,
    ROR,
    SAHF,
    SALC,
    SAR,
    SBB,
    SCASB,
    SCASW,
    SETMO,
    SETMOC,
    SHL,
    SHR,
    STC,
    STD,
    STI,
    STOSB,
    STOSW,
    SUB,
    TEST,
    XCHG,
    XLAT,
    XOR,
    // 186 Instructions
    PUSHA,
    POPA,
    BOUND,
    INSB,
    INSW,
    OUTSB,
    OUTSW,
    ENTER,
    LEAVE,
    // V20 Instructions
    UNDEF,
    FPO2,
    TEST1,
    CLR1,
    SET1,
    NOT1,
    ADD4S,
    SUB4S,
    CMP4S,
    ROL4,
    ROR4,
    BINS,
    BEXT,
    BRKEM,
}

impl Default for CpuAddress {
    fn default() -> Self {
        CpuAddress::Segmented(0xFFFF, 0)
    }
}
