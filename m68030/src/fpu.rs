//! The 68882, the floating-point coprocessor: its registers, its instructions and its exceptions. The arithmetic's in `float`.
//!
//! From the M68000 Family Programmer's Reference Manual. The real one works beside the processor, and has some of its instructions
//! overlap; here each is finished before the next begins, and takes about as long as it did.
//!
//! An exception that's been asked for comes when the next of its instructions begins, as the chip has it.

use super::execute::place;
use super::float::*;
use super::*;

/// The coprocessor as the program sees it.
#[derive(Clone, Copy, PartialEq, Debug)]
#[derive(limoniter_kept::Kept)]
pub struct Fpu {
    pub r: [Extended; 8],
    pub control: u32,
    pub status: u32,
    /// The address of the last instruction that worked something out.
    pub address: u32,
    /// It's done something since it was reset, so FSAVE has a state to save.
    pub(super) used: bool,
    /// The vector of an exception that's to be taken, or 0.
    pub(super) pending: u8,
    /// What the 68040's own would save for a handler, when it has something to.
    pub(super) held: Option<forty_fpu::Held>,
    /// And what the 68060's would.
    pub(super) kept: Option<sixty_fpu::Kept>,
}

impl Default for Fpu {
    fn default() -> Fpu {
        Fpu { r: [Extended::NAN; 8], control: 0, status: 0, address: 0, used: false, pending: 0, held: None, kept: None }
    }
}

const CONTROL_BITS: u32 = 0xFFF0;
const STATUS_BITS: u32 = 0x0FFF_FFF8;
/// The saved states: the 68882's version and how many bytes follow the first four, and where in them is whether there's an exception
/// waiting (0 if so).
const IDLE: u32 = 0x1F38_0000;
const NOT_WAITING: u32 = 1 << 27;

/// An instruction's answer.
enum Answer {
    /// To go in the register, once it's been made to fit.
    Number(Wide, Precision),
    /// As it is.
    Ready(Extended),
    /// Only the condition codes.
    Conditions(u32),
}

/// What came of one, with nothing yet changed by it.
pub(super) struct Worked {
    pub answer: Option<Extended>,
    /// FSINCOS's cosine.
    pub second: Option<Extended>,
    pub conditions: u32,
    pub exceptions: u32,
    /// The answer before it was made to fit.
    pub whole: Option<Wide>,
}

impl Fpu {
    pub(super) fn mode(&self) -> Mode {
        [Mode::Nearest, Mode::ToZero, Mode::Down, Mode::Up][(self.control >> 4 & 3) as usize]
    }

    pub(super) fn precision(&self) -> Precision {
        [EXTENDED, SINGLE, DOUBLE, DOUBLE][(self.control >> 6 & 3) as usize]
    }

    /// Notes an instruction's exceptions, and answers whether there's one the program wants to hear of.
    pub(super) fn raise(&mut self, exceptions: u32) -> bool {
        self.status = self.status & !0xFF00 | exceptions;
        let mut accrued = 0;
        for (which, bit) in [(BSUN | SNAN | OPERR, 7), (OVFL, 6), (DZ, 4), (INEX1 | INEX2 | OVFL, 3)] {
            accrued |= u32::from(exceptions & which != 0) << bit;
        }
        if exceptions & (UNFL | INEX2) == UNFL | INEX2 {
            accrued |= 1 << 5;
        }
        self.status |= accrued;
        let wanted = exceptions & self.control;
        // The first of them, by their places, and their vectors aren't in that order.
        for (bit, vector) in [(BSUN, 48), (SNAN, 54), (OPERR, 52), (OVFL, 53), (UNFL, 51), (DZ, 50), (INEX2 | INEX1, 49)] {
            if wanted & bit != 0 {
                self.pending = vector;
                return true;
            }
        }
        false
    }

    /// One of the instructions that work something out, `to` being its register.
    fn work(&mut self, what: u8, to: usize, from: Extended, exceptions: u32) {
        let done = self.work_out(what, self.r[to & 7], from, self.precision(), exceptions);
        self.status = self.status & !0x0F00_0000 | done.conditions;
        self.raise(done.exceptions);
        // The program that wants to hear of these finds the register as it was.
        if done.exceptions & self.control & (SNAN | OPERR | DZ) != 0 {
            return;
        }
        if let Some(second) = done.second {
            self.r[usize::from(what & 7)] = second;
        }
        if let Some(answer) = done.answer {
            self.r[to & 7] = answer;
        }
    }

    /// `held` is what's in the register the answer goes to, for those that take two.
    pub(super) fn work_out(&mut self, what: u8, held: Extended, from: Extended, precision: Precision, mut exceptions: u32) -> Worked {
        let mode = self.mode();
        let with_two = matches!(what, 0x20..=0x28 | 0x38);
        if from.is_signaling() || with_two && held.is_signaling() {
            exceptions |= SNAN;
        }
        let mut second = None;
        let answer = if from.is_nan() || with_two && held.is_nan() {
            let nan = if with_two && held.is_nan() { held } else { from }.quiet();
            if what & 0x78 == 0x30 {
                second = Some(nan);
            }
            if what == 0x38 { Answer::Conditions(nan.conditions()) } else { Answer::Ready(nan) }
        } else if with_two {
            self.of_two(what, held, from, mode, &mut exceptions)
        } else {
            if what & 0x78 == 0x30 {
                second = Some(match from.value() {
                    Value::Finite(angle) => sine_and_cosine(angle).1.round(precision, mode, &mut exceptions),
                    _ => Extended::NAN,
                });
            }
            of_one(what, from, mode, &mut exceptions)
        };
        let mut whole = None;
        let (answer, conditions) = match answer {
            Answer::Number(number, limit) => {
                let limit = if limit == EXTENDED { precision } else { limit };
                whole = Some(number);
                let fits = number.round(limit, mode, &mut exceptions);
                (Some(fits), fits.conditions())
            }
            Answer::Ready(number) => (Some(number), number.conditions()),
            Answer::Conditions(conditions) => (None, conditions),
        };
        Worked { answer, second, conditions, exceptions, whole }
    }

    fn of_two(&mut self, what: u8, held: Extended, from: Extended, mode: Mode, exceptions: &mut u32) -> Answer {
        use Value::{Finite, Infinite};
        let number = |wide| Answer::Number(wide, EXTENDED);
        let mut wrong = |exception| {
            *exceptions |= exception;
            Answer::Ready(Extended::NAN)
        };
        let minus = held.minus() != from.minus();
        // FSUB is FADD with the other sign.
        let from = if what == 0x28 { Extended { head: from.head ^ 0x8000, ..from } } else { from };
        match (what, held.value(), from.value()) {
            (0x20 | 0x24, Infinite(_), Infinite(_)) => wrong(OPERR),
            (0x20 | 0x24, Infinite(_), _) => Answer::Ready(Extended::infinity(minus)),
            (0x20 | 0x24, _, Infinite(_)) => Answer::Ready(Extended::zero(minus)),
            (0x20 | 0x24, Finite(a), Finite(b)) if b.is_zero() => {
                if a.is_zero() {
                    return wrong(OPERR);
                }
                *exceptions |= DZ;
                Answer::Ready(Extended::infinity(minus))
            }
            (0x20, Finite(a), Finite(b)) => number(a.over(b)),
            (0x24, Finite(a), Finite(b)) => Answer::Number(a.over(b), SHORT),
            (0x21 | 0x25, Infinite(_), _) => wrong(OPERR),
            (0x21 | 0x25, Finite(a), Infinite(_)) => {
                self.set_quotient(0, minus);
                number(a)
            }
            (0x21 | 0x25, Finite(a), Finite(b)) => {
                if b.is_zero() {
                    return wrong(OPERR);
                }
                let (left, quotient) = remainder(a, b, what == 0x25);
                self.set_quotient(quotient, minus);
                number(left)
            }
            (0x22 | 0x28, Infinite(a), Infinite(b)) if a != b => wrong(OPERR),
            (0x22 | 0x28, Infinite(_), _) => Answer::Ready(held),
            (0x22 | 0x28, _, Infinite(_)) => Answer::Ready(from),
            (0x22 | 0x28, Finite(a), Finite(b)) => number(a.plus_with(b, mode)),
            (0x23 | 0x27, Finite(a), Infinite(_)) | (0x23 | 0x27, Infinite(_), Finite(a)) if a.is_zero() => wrong(OPERR),
            (0x23, Finite(a), Finite(b)) => number(a.times(b)),
            (0x27, Finite(a), Finite(b)) => Answer::Number(a.times(b), SHORT),
            (0x23 | 0x27, ..) => Answer::Ready(Extended::infinity(minus)),
            (0x26, _, Infinite(_)) => wrong(OPERR),
            (0x26, Infinite(_), _) => Answer::Ready(held),
            (0x26, Finite(a), Finite(b)) => {
                let (by, _) = b.to_whole(Mode::ToZero);
                let by = if by.is_zero() { 0 } else { (by.bits >> (127 - by.exp.min(20))) as i32 };
                number(if a.is_zero() { a } else { Wide { exp: a.exp + if b.minus { -by } else { by }, ..a } })
            }
            // FCMP: as if it had subtracted, though never with an infinity for its answer.
            (_, a, b) => {
                let order = match (a, b) {
                    (Finite(a), Finite(b)) => a.compare(b),
                    (Infinite(minus), Infinite(other)) if minus == other => std::cmp::Ordering::Equal,
                    (Infinite(true), _) | (_, Infinite(false)) => std::cmp::Ordering::Less,
                    _ => std::cmp::Ordering::Greater,
                };
                Answer::Conditions(match order {
                    std::cmp::Ordering::Less => 8 << 24,
                    std::cmp::Ordering::Equal => (4 | u32::from(held.minus()) << 3) << 24,
                    std::cmp::Ordering::Greater => 0,
                })
            }
        }
    }

    fn set_quotient(&mut self, quotient: u8, minus: bool) {
        self.status = self.status & !0xFF_0000 | u32::from(quotient & 0x7F | u8::from(minus) << 7) << 16;
    }

    /// Whether a condition's so, and whether asking about it is an exception, since something wasn't a number.
    fn condition(&self, which: u16) -> (bool, bool) {
        let (minus, zero, nan) = (self.status >> 27 & 1 != 0, self.status >> 26 & 1 != 0, self.status >> 24 & 1 != 0);
        let so = match which & 15 {
            0 => false,
            1 => zero,
            2 => !(nan || zero || minus),
            3 => zero || !(nan || minus),
            4 => minus && !(nan || zero),
            5 => zero || minus && !nan,
            6 => !(nan || zero),
            7 => !nan,
            8 => nan,
            9 => nan || zero,
            10 => nan || !(minus || zero),
            11 => nan || zero || !minus,
            12 => nan || minus && !zero,
            13 => nan || zero || minus,
            14 => !zero,
            _ => true,
        };
        (so, which & 16 != 0 && nan)
    }
}

/// The instructions with one operand. It isn't a NAN.
fn of_one(what: u8, from: Extended, mode: Mode, exceptions: &mut u32) -> Answer {
    let number = |wide| Answer::Number(wide, EXTENDED);
    let one = |minus| Wide { minus, ..Wide::from_i32(1) };
    let mut wrong = |exception, answer| {
        *exceptions |= exception;
        Answer::Ready(answer)
    };
    match from.value() {
        Value::Infinite(minus) => match what {
            0x09 => number(one(minus)),
            0x0A => number(inverse_tangent(Wide { minus, exp: 200, ..one(false) })),
            0x08 if minus => number(one(true)),
            0x10..=0x12 if minus => Answer::Ready(Extended::zero(false)),
            0x18 | 0x19 => Answer::Ready(Extended::infinity(false)),
            0x1A => Answer::Ready(Extended::infinity(!minus)),
            0x3A => Answer::Conditions(from.conditions()),
            0x04 | 0x06 | 0x14..=0x16 if minus => wrong(OPERR, Extended::NAN),
            0x0C..=0x0F | 0x1C..=0x1F | 0x30..=0x37 => wrong(OPERR, Extended::NAN),
            _ => Answer::Ready(from),
        },
        Value::Nan => Answer::Ready(from),
        Value::Finite(x) => match what {
            0x01 | 0x03 => {
                let (whole, more) = x.to_whole(if what == 1 { mode } else { Mode::ToZero });
                if more {
                    *exceptions |= INEX2;
                }
                number(whole)
            }
            0x02 => number(hyperbolic_sine(x)),
            0x04 if x.minus && !x.is_zero() => wrong(OPERR, Extended::NAN),
            0x04 => number(x.root()),
            0x06 | 0x14..=0x16 => {
                let edge = if what == 6 { one(true) } else { Wide::ZERO };
                match x.compare(edge) {
                    std::cmp::Ordering::Less => wrong(OPERR, Extended::NAN),
                    std::cmp::Ordering::Equal => wrong(DZ, Extended::infinity(true)),
                    std::cmp::Ordering::Greater => number(match what {
                        0x06 => logarithm_of_one_more(x),
                        0x14 => logarithm(x),
                        0x15 => logarithm_ten(x),
                        _ => logarithm_two(x),
                    }),
                }
            }
            0x08 => number(exponential_less_one(x)),
            0x09 => number(hyperbolic_tangent(x)),
            0x0A => number(inverse_tangent(x)),
            0x0C | 0x0D | 0x1C => match x.abs().compare(one(false)) {
                std::cmp::Ordering::Greater => wrong(OPERR, Extended::NAN),
                std::cmp::Ordering::Equal if what == 0x0D => wrong(DZ, Extended::infinity(x.minus)),
                _ => number(match what {
                    0x0C => inverse_sine(x),
                    0x0D => inverse_hyperbolic_tangent(x),
                    _ => inverse_cosine(x),
                }),
            },
            0x0E | 0x30..=0x37 => number(sine_and_cosine(x).0),
            0x0F => number(tangent(x)),
            0x10 => number(exponential(x)),
            0x11 => number(two_to(x)),
            0x12 => number(ten_to(x)),
            0x18 => number(x.abs()),
            0x19 => number(hyperbolic_cosine(x)),
            0x1A => number(x.negate()),
            0x1D => number(sine_and_cosine(x).1),
            0x1E | 0x1F if x.is_zero() => number(x),
            0x1E => number(Wide::from_i32(x.exp)),
            0x1F => number(Wide { exp: 0, ..x }),
            0x3A => Answer::Conditions(from.conditions()),
            _ => number(x),
        },
    }
}

/// About how long each takes, in clocks.
fn clocks(what: u8) -> u32 {
    match what {
        0x00 | 0x18 | 0x1A | 0x3A | 0x38 => 30,
        0x01 | 0x03 | 0x1E | 0x1F => 45,
        0x04 => 105,
        0x20 | 0x24 => 100,
        0x21 | 0x25 => 90,
        0x22 | 0x26 | 0x28 => 50,
        0x23 | 0x27 => 65,
        0x02 | 0x09 | 0x0D | 0x19 => 650,
        0x30..=0x37 => 450,
        0x14..=0x16 | 0x10..=0x12 | 0x06 | 0x08 => 540,
        _ => 420,
    }
}

/// The formats an operand in memory can be in.
pub(super) const LONG_WORD: u16 = 0;
pub(super) const SINGLE_REAL: u16 = 1;
pub(super) const EXTENDED_REAL: u16 = 2;
pub(super) const PACKED: u16 = 3;
pub(super) const WORD: u16 = 4;
pub(super) const DOUBLE_REAL: u16 = 5;
pub(super) const BYTE: u16 = 6;
pub(super) const PACKED_BY_REGISTER: u16 = 7;

impl Cpu {
    pub(super) fn fpu(&mut self) -> &mut Fpu {
        self.state.fpu.get_or_insert_default()
    }

    pub(super) fn float<B: Bus>(&mut self, bus: &mut B) -> Done {
        if B::SIXTY {
            return self.sixty_float(bus);
        }
        if B::FORTY {
            if self.state.fpu.is_none() {
                return self.no_float(bus);
            }
            if self.float_waits(bus)? {
                return Ok(());
            }
        }
        if self.state.fpu.is_none() {
            return self.refuse(bus, 11);
        }
        match self.opcode >> 6 & 7 {
            0 => {
                let word = self.fetch(bus)?;
                match word >> 13 {
                    0 | 2 => {
                        if self.waiting() {
                            return self.waited(bus);
                        }
                        if B::FORTY { self.forty_float_work(bus, word) } else { self.float_work(bus, word) }
                    }
                    3 => {
                        if self.waiting() {
                            return self.waited(bus);
                        }
                        if B::FORTY { self.forty_float_store(bus, word) } else { self.float_store(bus, word) }
                    }
                    4 => self.load_controls(bus, word),
                    5 => self.store_controls(bus, word),
                    6 | 7 => self.move_floats(bus, word),
                    _ => self.refuse(bus, 11),
                }
            }
            1 => self.float_condition(bus),
            2 | 3 => self.float_branch(bus),
            4 => self.save_float(bus),
            5 => self.restore_float(bus),
            _ => self.refuse(bus, 11),
        }
    }

    fn waiting(&mut self) -> bool {
        let fpu = self.fpu();
        fpu.used = true;
        fpu.pending != 0
    }

    /// The exception an earlier instruction left, with this one to be run after it.
    #[cold]
    fn waited<B: Bus>(&mut self, bus: &mut B) -> Done {
        let vector = std::mem::take(&mut self.fpu().pending);
        self.refuse(bus, vector)
    }

    /// The longs of an operand in memory, an odd one out being right-justified.
    pub(super) fn float_operand<B: Bus>(&mut self, bus: &mut B, format: u16) -> Done<Option<[u32; 3]>> {
        let (mode, register) = place(self.opcode);
        let longs = match format {
            EXTENDED_REAL | PACKED => 3,
            DOUBLE_REAL => 2,
            _ => 1,
        };
        let mut words = [0; 3];
        if mode == 1 || mode == 0 && longs > 1 {
            return Ok(None);
        }
        if longs == 1 {
            words[0] = match format {
                WORD => self.source::<B, 2>(bus)?,
                BYTE => self.source::<B, 1>(bus)?,
                _ => self.source::<B, 4>(bus)?,
            };
            return Ok(Some(words));
        }
        if mode == 11 {
            for word in &mut words[..longs] {
                *word = self.fetch_long(bus)?;
            }
            return Ok(Some(words));
        }
        let at = if longs == 3 { self.stepped::<B, 12>(bus, mode, register)? } else { self.stepped::<B, 8>(bus, mode, register)? };
        let space = self.space(mode);
        for (n, word) in words[..longs].iter_mut().enumerate() {
            *word = self.read::<B, 4>(bus, at.wrapping_add(n as u32 * 4), space)?;
        }
        Ok(Some(words))
    }

    fn float_work<B: Bus>(&mut self, bus: &mut B, word: u16) -> Done {
        let (from, to, mut what) = (word >> 10 & 7, usize::from(word >> 7 & 7), (word & 0x7F) as u8);
        let mode = self.fpu().mode();
        let mut exceptions = 0;
        let number = if word & 0x4000 == 0 {
            if self.opcode & 0x3F != 0 {
                return self.refuse(bus, 11);
            }
            self.fpu().r[usize::from(from)]
        } else if from == 7 {
            // FMOVECR.
            what = 0;
            let fpu = self.fpu();
            constant(word).round(fpu.precision(), mode, &mut exceptions)
        } else {
            let Some(words) = self.float_operand(bus, from)? else {
                return self.refuse(bus, 11);
            };
            self.idle::<B>(20);
            match from {
                LONG_WORD => Wide::from_i32(words[0] as i32).round(EXTENDED, mode, &mut exceptions),
                WORD => Wide::from_i32(i32::from(words[0] as i16)).round(EXTENDED, mode, &mut exceptions),
                BYTE => Wide::from_i32(i32::from(words[0] as i8)).round(EXTENDED, mode, &mut exceptions),
                SINGLE_REAL => Extended::from_single(words[0]),
                DOUBLE_REAL => Extended::from_double(u64::from(words[0]) << 32 | u64::from(words[1])),
                EXTENDED_REAL => Extended { head: (words[0] >> 16) as u16, bits: u64::from(words[1]) << 32 | u64::from(words[2]) },
                _ => {
                    self.idle::<B>(850);
                    from_packed(words, mode, &mut exceptions)
                }
            }
        };
        if !matches!(what, 0..=4 | 6 | 8..=0x0A | 0x0C..=0x12 | 0x14..=0x16 | 0x18..=0x1A | 0x1C..=0x28 | 0x30..=0x38 | 0x3A) {
            return self.refuse(bus, 11);
        }
        self.idle::<B>(clocks(what));
        let start = self.start;
        let fpu = self.fpu();
        fpu.address = start;
        fpu.work(what, to, number, exceptions);
        Ok(())
    }

    fn float_store<B: Bus>(&mut self, bus: &mut B, word: u16) -> Done {
        let (format, from) = (word >> 10 & 7, usize::from(word >> 7 & 7));
        let places = if format == PACKED_BY_REGISTER { self.d(usize::from(word >> 4 & 7)) as u16 } else { word };
        // Seven bits, with a sign.
        let places = i32::from((places as i8) << 1 >> 1);
        let (mode, register) = place(self.opcode);
        let fpu = *self.fpu();
        let (number, rounding) = (fpu.r[from], fpu.mode());
        let mut exceptions = if number.is_signaling() { SNAN } else { 0 };
        let quiet = if number.is_nan() { number.quiet() } else { number };
        let (words, longs) = match format {
            LONG_WORD => ([number.to_integer(4, rounding, &mut exceptions) as u32, 0, 0], 0),
            WORD => ([number.to_integer(2, rounding, &mut exceptions) as u32, 0, 0], 0),
            BYTE => ([number.to_integer(1, rounding, &mut exceptions) as u32, 0, 0], 0),
            SINGLE_REAL => ([number.to_single(rounding, &mut exceptions), 0, 0], 0),
            DOUBLE_REAL => {
                let long = number.to_double(rounding, &mut exceptions);
                ([(long >> 32) as u32, long as u32, 0], 2)
            }
            EXTENDED_REAL => ([u32::from(quiet.head) << 16, (quiet.bits >> 32) as u32, quiet.bits as u32], 3),
            _ => {
                self.idle::<B>(1900);
                (to_packed(number, places, rounding, &mut exceptions), 3)
            }
        };
        if mode == 1 || mode >= 9 || mode == 0 && longs != 0 {
            return self.refuse(bus, 11);
        }
        self.idle::<B>(60);
        if mode == 0 {
            match format {
                WORD => self.set_d::<2>(register, words[0]),
                BYTE => self.set_d::<1>(register, words[0]),
                _ => self.set_d::<4>(register, words[0]),
            }
        } else {
            let space = self.data();
            match (longs, format) {
                (0, WORD) => {
                    let at = self.stepped::<B, 2>(bus, mode, register)?;
                    self.write::<B, 2>(bus, at, words[0], space)?;
                }
                (0, BYTE) => {
                    let at = self.stepped::<B, 1>(bus, mode, register)?;
                    self.write::<B, 1>(bus, at, words[0], space)?;
                }
                _ => {
                    let at = match longs {
                        0 => self.stepped::<B, 4>(bus, mode, register)?,
                        2 => self.stepped::<B, 8>(bus, mode, register)?,
                        _ => self.stepped::<B, 12>(bus, mode, register)?,
                    };
                    for (n, word) in words[..longs.max(1)].iter().enumerate() {
                        self.write::<B, 4>(bus, at.wrapping_add(n as u32 * 4), *word, space)?;
                    }
                }
            }
        }
        let start = self.start;
        let fpu = self.fpu();
        fpu.address = start;
        fpu.raise(exceptions);
        Ok(())
    }

    pub(super) fn load_controls<B: Bus>(&mut self, bus: &mut B, word: u16) -> Done {
        let (mode, register) = place(self.opcode);
        let count = u32::from(word >> 10 & 7).count_ones();
        if mode < 2 && count != 1 || mode == 1 && word >> 10 & 7 != 1 {
            return self.refuse(bus, 11);
        }
        let mut values = [0; 3];
        match mode {
            0 => values[0] = self.d(register),
            1 => values[0] = self.a(register),
            11 => {
                for value in &mut values[..count as usize] {
                    *value = self.fetch_long(bus)?;
                }
            }
            _ => {
                let at = self.several::<B>(bus, count * 4)?;
                let space = self.space(mode);
                for (n, value) in values[..count as usize].iter_mut().enumerate() {
                    *value = self.read::<B, 4>(bus, at.wrapping_add(n as u32 * 4), space)?;
                }
            }
        }
        self.idle::<B>(25);
        let mut values = values.into_iter();
        let fpu = self.fpu();
        fpu.used = true;
        for (bit, to, kept) in [(12, &mut fpu.control, CONTROL_BITS), (11, &mut fpu.status, STATUS_BITS), (10, &mut fpu.address, !0)] {
            if word >> bit & 1 != 0 {
                *to = values.next().unwrap_or(0) & kept;
            }
        }
        Ok(())
    }

    pub(super) fn store_controls<B: Bus>(&mut self, bus: &mut B, word: u16) -> Done {
        let (mode, register) = place(self.opcode);
        let fpu = *self.fpu();
        let values: Vec<u32> = [(12, fpu.control), (11, fpu.status), (10, fpu.address)].into_iter().filter(|(bit, _)| word >> bit & 1 != 0).map(|(_, value)| value).collect();
        if mode >= 9 || mode < 2 && values.len() != 1 || mode == 1 && word >> 10 & 7 != 1 {
            return self.refuse(bus, 11);
        }
        self.idle::<B>(25);
        match mode {
            0 => self.set_d::<4>(register, values[0]),
            1 => self.set_a(register, values[0]),
            _ => {
                self.doing.whole = true;
                let at = self.several::<B>(bus, values.len() as u32 * 4)?;
                for (n, value) in values.into_iter().enumerate() {
                    self.write::<B, 4>(bus, at.wrapping_add(n as u32 * 4), value, self.data())?;
                }
            }
        }
        self.fpu().used = true;
        Ok(())
    }

    /// The address of an operand of any length, (An)+ and -(An) stepping by all of it.
    pub(super) fn several<B: Bus>(&mut self, bus: &mut B, bytes: u32) -> Done<u32> {
        let (mode, register) = place(self.opcode);
        let at = self.a(register);
        match mode {
            3 => {
                self.step_a(register, at.wrapping_add(bytes));
                Ok(at)
            }
            4 => {
                self.step_a(register, at.wrapping_sub(bytes));
                Ok(at.wrapping_sub(bytes))
            }
            _ => self.stepped::<B, 4>(bus, mode, register),
        }
    }

    /// FMOVEM of the numbers, which are never changed on the way, nor looked at.
    pub(super) fn move_floats<B: Bus>(&mut self, bus: &mut B, word: u16) -> Done {
        let (mode, _) = place(self.opcode);
        let store = word & 0x2000 != 0;
        let allowed = if store { matches!(mode, 2 | 4..=8) } else { matches!(mode, 2 | 3 | 5..=10) };
        if !allowed {
            return self.refuse(bus, 11);
        }
        let list = if word & 0x800 != 0 { self.d(usize::from(word >> 4 & 7)) as u8 } else { word as u8 };
        // FP0 is the last bit for -(An), and the first for the rest. In memory it's always the first.
        let list = if word & 0x1000 == 0 { list } else { list.reverse_bits() };
        let at = self.several::<B>(bus, list.count_ones() * 12)?;
        let which = (0..8).filter(|n| list >> n & 1 != 0);
        self.idle::<B>(35);
        if B::FORTY {
            self.doing.whole = true;
            self.wait(3 * list.count_ones());
        }
        if store {
            let space = self.data();
            for (n, from) in which.enumerate() {
                let at = at.wrapping_add(n as u32 * 12);
                let number = self.fpu().r[from];
                self.write::<B, 4>(bus, at, u32::from(number.head) << 16, space)?;
                self.write::<B, 4>(bus, at.wrapping_add(4), (number.bits >> 32) as u32, space)?;
                self.write::<B, 4>(bus, at.wrapping_add(8), number.bits as u32, space)?;
            }
        } else {
            let space = self.space(mode);
            let mut registers = self.fpu().r;
            for (n, to) in which.enumerate() {
                let at = at.wrapping_add(n as u32 * 12);
                let head = (self.read::<B, 4>(bus, at, space)? >> 16) as u16;
                let high = self.read::<B, 4>(bus, at.wrapping_add(4), space)?;
                let low = self.read::<B, 4>(bus, at.wrapping_add(8), space)?;
                registers[to] = Extended { head, bits: u64::from(high) << 32 | u64::from(low) };
            }
            self.fpu().r = registers;
        }
        self.fpu().used = true;
        Ok(())
    }

    /// Whether a condition's so; or nothing, with an exception taken in the instruction's place.
    fn float_holds<B: Bus>(&mut self, bus: &mut B, which: u16) -> Done<Option<bool>> {
        if which & 0x20 != 0 {
            self.refuse(bus, 11)?;
            return Ok(None);
        }
        if self.waiting() {
            self.waited(bus)?;
            return Ok(None);
        }
        let fpu = self.fpu();
        let (so, unordered) = fpu.condition(which);
        if unordered {
            fpu.status |= BSUN | 1 << 7;
            if fpu.control & BSUN != 0 {
                self.refuse(bus, 48)?;
                return Ok(None);
            }
        }
        Ok(Some(so))
    }

    /// FScc, FDBcc and FTRAPcc.
    fn float_condition<B: Bus>(&mut self, bus: &mut B) -> Done {
        let which = self.fetch(bus)? & 0x3F;
        let (mode, register) = place(self.opcode);
        let from = self.state.pc;
        // FTRAPcc's own number isn't for the processor.
        let extra = match mode {
            1 | 9 => 2,
            10 => 4,
            _ => 0,
        };
        if mode > 11 {
            return self.refuse(bus, 11);
        }
        let Some(so) = self.float_holds(bus, which)? else { return Ok(()) };
        self.idle::<B>(16);
        match mode {
            1 => {
                let by = self.fetch(bus)?;
                if so {
                    return Ok(());
                }
                let count = self.d(register).wrapping_sub(1);
                self.set_d::<2>(register, count);
                if count & 0xFFFF != 0xFFFF {
                    self.jump(from.wrapping_add(alu::extend::<2>(u32::from(by))));
                }
                Ok(())
            }
            9..=11 => {
                self.state.pc = from.wrapping_add(extra);
                if so { self.trap(bus, 7) } else { Ok(()) }
            }
            0 => {
                self.set_d::<1>(register, if so { 0xFF } else { 0 });
                Ok(())
            }
            _ => {
                let at = self.stepped::<B, 1>(bus, mode, register)?;
                self.write::<B, 1>(bus, at, if so { 0xFF } else { 0 }, self.data())
            }
        }
    }

    pub(super) fn float_branch<B: Bus>(&mut self, bus: &mut B) -> Done {
        let from = self.state.pc;
        let by = if self.opcode & 0x40 != 0 { self.fetch_long(bus)? } else { alu::extend::<2>(u32::from(self.fetch(bus)?)) };
        let Some(so) = self.float_holds(bus, self.opcode & 0x3F)? else { return Ok(()) };
        self.idle::<B>(16);
        if B::SIXTY {
            self.branch_clocks(sixty::FLOAT_BRANCH, so, by >> 31 != 0);
        }
        if so {
            self.jump(from.wrapping_add(by));
        }
        Ok(())
    }

    pub(super) fn save_float<B: Bus>(&mut self, bus: &mut B) -> Done {
        if !self.supervisor() {
            return self.refuse(bus, 8);
        }
        let (mode, _) = place(self.opcode);
        if !matches!(mode, 2 | 4..=8) {
            return self.refuse(bus, 11);
        }
        if B::SIXTY {
            return self.sixty_save(bus);
        }
        if B::FORTY {
            return self.forty_save(bus);
        }
        let (used, pending) = (self.fpu().used, self.fpu().pending);
        self.idle::<B>(20);
        let space = self.data();
        if !used {
            let at = self.several::<B>(bus, 4)?;
            return self.write::<B, 4>(bus, at, 0, space);
        }
        let at = self.several::<B>(bus, 60)?;
        for n in (0..15).rev() {
            let long = match n {
                0 => IDLE,
                // Which exception it is goes in a place that's the chip's own business.
                1 => u32::from(pending),
                14 => 0x7000_0000 | if pending == 0 { NOT_WAITING } else { 0 },
                _ => 0,
            };
            self.write::<B, 4>(bus, at.wrapping_add(n * 4), long, space)?;
        }
        self.fpu().pending = 0;
        Ok(())
    }

    pub(super) fn restore_float<B: Bus>(&mut self, bus: &mut B) -> Done {
        if !self.supervisor() {
            return self.refuse(bus, 8);
        }
        let (mode, register) = place(self.opcode);
        if !matches!(mode, 2 | 3 | 5..=10) {
            return self.refuse(bus, 11);
        }
        let at = if mode == 3 { self.a(register) } else { self.several::<B>(bus, 0)? };
        let space = self.space(mode);
        let first = self.read::<B, 4>(bus, at, space)?;
        if B::FORTY {
            let done = if B::SIXTY { self.sixty_restore(bus, at, space, first)? } else { self.forty_restore(bus, at, space, first)? };
            let Some(length) = done else {
                return self.refuse(bus, 14);
            };
            if mode == 3 {
                self.set_a(register, at.wrapping_add(length));
            }
            return Ok(());
        }
        self.idle::<B>(20);
        let mut length = 4;
        if first >> 24 == 0 {
            *self.fpu() = Fpu::default();
        } else if first >> 16 == IDLE >> 16 {
            let which = self.read::<B, 4>(bus, at.wrapping_add(4), space)?;
            let last = self.read::<B, 4>(bus, at.wrapping_add(56), space)?;
            let fpu = self.fpu();
            fpu.used = true;
            fpu.pending = if last & NOT_WAITING == 0 && (48..55).contains(&which) { which as u8 } else { 0 };
            length = 60;
        } else {
            // Another chip's.
            return self.refuse(bus, 14);
        }
        if mode == 3 {
            self.set_a(register, at.wrapping_add(length));
        }
        Ok(())
    }
}
