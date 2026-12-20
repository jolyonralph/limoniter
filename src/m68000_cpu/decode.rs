//! What each of the 65,536 first words is on the 68000, worked out once. A word that's none of its instructions,
//! or that asks for an addressing mode the instruction hasn't, is `Illegal`.

use super::alu::Shift;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Logic {
    Or,
    And,
    Eor,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sum {
    Add,
    Sub,
    Cmp,
    Or,
    And,
    Eor,
}

/// What's done to a bit.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Bit {
    Test,
    Change,
    Clear,
    Set,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum One {
    Negx,
    Clr,
    Neg,
    Not,
}

/// An operand's bytes, as the instruction's word has them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Size {
    B,
    W,
    L,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Illegal,
    LineA,
    LineF,
    Move(Size),
    MoveA(Size),
    MoveQ,
    /// <ea> with a data register, to the register.
    ToRegister(Sum, Size),
    /// A data register with <ea>, to <ea>.
    ToPlace(Sum, Size),
    Immediate(Sum, Size),
    /// ADDQ and SUBQ.
    Quick { add: bool, size: Size },
    /// ADDA, SUBA and CMPA.
    Address(Sum, Size),
    /// ADDX and SUBX.
    Extended { add: bool, size: Size },
    Cmpm(Size),
    One(One, Size),
    Tst(Size),
    Tas,
    /// ABCD and SBCD.
    Decimal { add: bool },
    Nbcd,
    MulU,
    MulS,
    DivU,
    DivS,
    Chk,
    BitByRegister(Bit),
    BitByNumber(Bit),
    ShiftRegister(Shift, bool, Size),
    ShiftMemory(Shift, bool),
    MoveP,
    MoveMToMemory(Size),
    MoveMToRegisters(Size),
    Lea,
    Pea,
    Jmp,
    Jsr,
    Bcc,
    Bsr,
    DBcc,
    Scc,
    Exg,
    Swap,
    Ext(Size),
    Link,
    Unlk,
    LogicStatus { what: Logic, whole: bool },
    MoveFromSr,
    MoveToCcr,
    MoveToSr,
    MoveToUsp,
    MoveFromUsp,
    Trap,
    TrapV,
    Reset,
    Nop,
    Stop,
    Rte,
    Rtr,
    Rts,
}

/// The addressing modes as one number: 0 to 6 the mode field's own, then (xxx).W, (xxx).L, d16(PC), d8(PC,Xn) and
/// #n. Sets of them are a bit each.
const ALL: u16 = 0xFFF;
const DATA: u16 = ALL & !(1 << 1);
const NUMBER: u16 = 1 << 11;
const ALTERABLE: u16 = 0x1FF;
const DATA_ALTERABLE: u16 = ALTERABLE & DATA;
const MEMORY_ALTERABLE: u16 = DATA_ALTERABLE & !1;
const AFTER: u16 = 1 << 3;
const BEFORE: u16 = 1 << 4;
/// Those with an address to take that don't step it.
const CONTROL: u16 = DATA & !1 & !NUMBER & !AFTER & !BEFORE;

pub fn table() -> &'static [Kind; 0x10000] {
    static TABLE: std::sync::OnceLock<Box<[Kind; 0x10000]>> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        let all: Vec<Kind> = (0..=0xFFFF).map(kind_of).collect();
        all.into_boxed_slice().try_into().expect("a kind for each of 65,536 words")
    })
}

fn size(field: u16) -> Option<Size> {
    [Some(Size::B), Some(Size::W), Some(Size::L), None][usize::from(field & 3)]
}

fn kind_of(op: u16) -> Kind {
    decode(op).unwrap_or(Kind::Illegal)
}

fn decode(op: u16) -> Option<Kind> {
    let (mode, reg) = (op >> 3 & 7, op & 7);
    let place = if mode < 7 { mode } else { 7 + reg };
    let allows = |set: u16| place < 12 && set >> place & 1 != 0;
    let allowed = |set: u16, kind: Kind| allows(set).then_some(kind);
    // Where an address register may be read, but never as a byte.
    let readable = |size: Size| if size == Size::B { DATA } else { ALL };
    let high = op >> 9 & 7;
    let eighth = op & 0x100 != 0;
    let field = op >> 6 & 3;
    let bit = || [Bit::Test, Bit::Change, Bit::Clear, Bit::Set][usize::from(field)];
    match op >> 12 {
        0 if eighth && mode == 1 => Some(Kind::MoveP),
        0 if eighth => allowed(if field == 0 { DATA } else { DATA_ALTERABLE }, Kind::BitByRegister(bit())),
        0 if high == 4 => allowed(if field == 0 { DATA & !NUMBER } else { DATA_ALTERABLE }, Kind::BitByNumber(bit())),
        0 => {
            let sum = [Sum::Or, Sum::And, Sum::Sub, Sum::Add, Sum::Cmp, Sum::Eor, Sum::Cmp, Sum::Cmp][usize::from(high)];
            let logic = match sum {
                Sum::Or => Some(Logic::Or),
                Sum::And => Some(Logic::And),
                Sum::Eor => Some(Logic::Eor),
                _ => None,
            };
            match (logic, size(field)?) {
                _ if high == 7 => None,
                (Some(what), size @ (Size::B | Size::W)) if place == 11 => Some(Kind::LogicStatus { what, whole: size == Size::W }),
                (_, size) => allowed(DATA_ALTERABLE, Kind::Immediate(sum, size)),
            }
        }
        line @ 1..=3 => {
            let size = [Size::B, Size::L, Size::W][usize::from(line) - 1];
            let to = op >> 6 & 7;
            let to = if to < 7 { to } else { 7 + high };
            if !allows(readable(size)) || to > 8 {
                None
            } else if to == 1 {
                (size != Size::B).then_some(Kind::MoveA(size))
            } else {
                Some(Kind::Move(size))
            }
        }
        4 if eighth => match field {
            2 => allowed(DATA, Kind::Chk),
            3 => allowed(CONTROL, Kind::Lea),
            _ => None,
        },
        4 => match (high, field) {
            (0, 3) => allowed(DATA_ALTERABLE, Kind::MoveFromSr),
            (2, 3) => allowed(DATA, Kind::MoveToCcr),
            (3, 3) => allowed(DATA, Kind::MoveToSr),
            (0..=3, 0..=2) => allowed(DATA_ALTERABLE, Kind::One([One::Negx, One::Clr, One::Neg, One::Not][usize::from(high)], size(field)?)),
            (4, 0) => allowed(DATA_ALTERABLE, Kind::Nbcd),
            (4, 1) if mode == 0 => Some(Kind::Swap),
            (4, 1) => allowed(CONTROL, Kind::Pea),
            (4, _) if mode == 0 => Some(Kind::Ext(if field == 2 { Size::W } else { Size::L })),
            (4, _) => allowed(CONTROL & ALTERABLE | BEFORE, Kind::MoveMToMemory(if field == 2 { Size::W } else { Size::L })),
            (5, 3) => allowed(DATA_ALTERABLE, Kind::Tas),
            (5, _) => allowed(DATA_ALTERABLE, Kind::Tst(size(field)?)),
            (6, 2 | 3) => allowed(CONTROL | AFTER, Kind::MoveMToRegisters(if field == 2 { Size::W } else { Size::L })),
            (7, 2) => allowed(CONTROL, Kind::Jsr),
            (7, 3) => allowed(CONTROL, Kind::Jmp),
            (7, 1) => match (mode, reg) {
                (0 | 1, _) => Some(Kind::Trap),
                (2, _) => Some(Kind::Link),
                (3, _) => Some(Kind::Unlk),
                (4, _) => Some(Kind::MoveToUsp),
                (5, _) => Some(Kind::MoveFromUsp),
                (6, 0) => Some(Kind::Reset),
                (6, 1) => Some(Kind::Nop),
                (6, 2) => Some(Kind::Stop),
                (6, 3) => Some(Kind::Rte),
                (6, 5) => Some(Kind::Rts),
                (6, 6) => Some(Kind::TrapV),
                (6, 7) => Some(Kind::Rtr),
                _ => None,
            },
            _ => None,
        },
        5 => match size(field) {
            None if mode == 1 => Some(Kind::DBcc),
            None => allowed(DATA_ALTERABLE, Kind::Scc),
            Some(size) => allowed(ALTERABLE & readable(size), Kind::Quick { add: !eighth, size }),
        },
        6 => Some(if op >> 8 & 15 == 1 { Kind::Bsr } else { Kind::Bcc }),
        7 => (!eighth).then_some(Kind::MoveQ),
        line @ (8 | 0xC) => {
            let sum = if line == 8 { Sum::Or } else { Sum::And };
            match (eighth, size(field)) {
                (false, None) => allowed(DATA, if line == 8 { Kind::DivU } else { Kind::MulU }),
                (true, None) => allowed(DATA, if line == 8 { Kind::DivS } else { Kind::MulS }),
                (false, Some(size)) => allowed(DATA, Kind::ToRegister(sum, size)),
                (true, Some(Size::B)) if mode < 2 => Some(Kind::Decimal { add: line == 0xC }),
                (true, Some(Size::W)) if mode < 2 && line == 0xC => Some(Kind::Exg),
                (true, Some(Size::L)) if mode == 1 && line == 0xC => Some(Kind::Exg),
                (true, Some(size)) => allowed(MEMORY_ALTERABLE, Kind::ToPlace(sum, size)),
            }
        }
        line @ (9 | 0xD) => {
            let sum = if line == 9 { Sum::Sub } else { Sum::Add };
            match (eighth, size(field)) {
                (_, None) => allowed(ALL, Kind::Address(sum, if eighth { Size::L } else { Size::W })),
                (false, Some(size)) => allowed(readable(size), Kind::ToRegister(sum, size)),
                (true, Some(size)) if mode < 2 => Some(Kind::Extended { add: line == 0xD, size }),
                (true, Some(size)) => allowed(MEMORY_ALTERABLE, Kind::ToPlace(sum, size)),
            }
        }
        0xB => match (eighth, size(field)) {
            (_, None) => allowed(ALL, Kind::Address(Sum::Cmp, if eighth { Size::L } else { Size::W })),
            (false, Some(size)) => allowed(readable(size), Kind::ToRegister(Sum::Cmp, size)),
            (true, Some(size)) if mode == 1 => Some(Kind::Cmpm(size)),
            (true, Some(size)) => allowed(DATA_ALTERABLE, Kind::ToPlace(Sum::Eor, size)),
        },
        0xE => {
            let shift = |n: u16| [Shift::Arithmetic, Shift::Logical, Shift::ThroughX, Shift::Around][usize::from(n & 3)];
            match size(field) {
                None if high < 4 => allowed(MEMORY_ALTERABLE, Kind::ShiftMemory(shift(high), eighth)),
                None => None,
                Some(size) => Some(Kind::ShiftRegister(shift(op >> 3), eighth, size)),
            }
        }
        0xA => Some(Kind::LineA),
        _ => Some(Kind::LineF),
    }
}
