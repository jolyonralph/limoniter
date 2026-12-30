//! The FPU's arithmetic: extended precision numbers, how they're rounded, and the functions. Nothing here is the host's own floating
//! point but for first guesses, so the answers are the same on every computer.
//!
//! Work's done with 128 bits, twice what's kept, so the functions come out right to the last bit but for the rarest cases. The
//! 68882's own are a few of the last bits out; which ones Motorola never said.

use std::cmp::Ordering;

/// A number as the FPU's registers have it: the sign and the exponent, and the 64 bits with the point after the first.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[derive(limoniter_kept::Kept)]
pub struct Extended {
    pub head: u16,
    pub bits: u64,
}

/// The FPSR's exceptions.
pub const BSUN: u32 = 1 << 15;
pub const SNAN: u32 = 1 << 14;
pub const OPERR: u32 = 1 << 13;
pub const OVFL: u32 = 1 << 12;
pub const UNFL: u32 = 1 << 11;
pub const DZ: u32 = 1 << 10;
pub const INEX2: u32 = 1 << 9;
pub const INEX1: u32 = 1 << 8;

/// How an answer that doesn't fit is rounded, as the FPCR has it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Nearest,
    ToZero,
    Down,
    Up,
}

/// What an answer has to fit: the bits of its mantissa and the exponents it can have.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Precision {
    width: i32,
    least: i32,
    most: i32,
}

pub const EXTENDED: Precision = Precision { width: 64, least: -16383, most: 16383 };
pub const SINGLE: Precision = Precision { width: 24, least: -126, most: 127 };
pub const DOUBLE: Precision = Precision { width: 53, least: -1022, most: 1023 };
/// FSGLMUL's and FSGLDIV's: a single's mantissa with any exponent.
pub const SHORT: Precision = Precision { width: 24, ..EXTENDED };

/// A number being worked on: `bits` with the point after the first, which is always set but for 0, times 2 to the `exp`. The last bit
/// is set if anything at all was lost below it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Wide {
    pub minus: bool,
    pub exp: i32,
    pub bits: u128,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Value {
    Nan,
    Infinite(bool),
    /// Zero among them, its sign kept.
    Finite(Wide),
}

const TOP: u128 = 1 << 127;
const QUIET: u64 = 1 << 62;
const ONE: Wide = Wide { minus: false, exp: 0, bits: TOP };
/// Beyond every exponent there is, for what's sure to be too large or too small.
const BEYOND: i32 = 60_000;

/// π
const PI: Wide = Wide { minus: false, exp: 1, bits: 0xC90F_DAA2_2168_C234_C4C6_628B_80DC_1CD1 };
/// π/2
const HALF_PI: Wide = Wide { minus: false, exp: 0, bits: 0xC90F_DAA2_2168_C234_C4C6_628B_80DC_1CD1 };
/// 2/π
const TWO_OVER_PI: Wide = Wide { minus: false, exp: -1, bits: 0xA2F9_836E_4E44_1529_FC27_57D1_F534_DDC1 };
/// The natural logarithm of 2
const LN2: Wide = Wide { minus: false, exp: -1, bits: 0xB172_17F7_D1CF_79AB_C9E3_B398_03F2_F6AF };
/// And of 10
const LN10: Wide = Wide { minus: false, exp: 1, bits: 0x935D_8DDD_AAA8_AC16_EA56_D62B_82D3_0A29 };
/// e
const E: Wide = Wide { minus: false, exp: 1, bits: 0xADF8_5458_A2BB_4A9A_AFDC_5620_273D_3CF2 };
/// The logarithm of 2 to the base 10
const LOG10_2: Wide = Wide { minus: false, exp: -2, bits: 0x9A20_9A84_FBCF_F798_8F89_59AC_0B7C_9178 };
/// Those of e, to the bases 2 and 10
const LOG2_E: Wide = Wide { minus: false, exp: 0, bits: 0xB8AA_3B29_5C17_F0BB_BE87_FED0_691D_3E89 };
const LOG10_E: Wide = Wide { minus: false, exp: -2, bits: 0xDE5B_D8A9_3728_7195_355B_AAAF_AD33_DC32 };
/// π/2 in pieces of 64 bits, each 2^-64 of the one before, for taking many times it away exactly.
const HALF_PI_PIECES: [u64; 4] = [0xC90F_DAA2_2168_C234, 0xC4C6_628B_80DC_1CD1, 0x2902_4E08_8A67_CC74, 0x020B_BEA6_3B13_9B22];

/// Shifted down, the last bit set if anything's lost.
fn jam(bits: u128, by: u32) -> u128 {
    match by {
        0 => bits,
        1..=127 => bits >> by | u128::from(bits << (128 - by) != 0),
        _ => u128::from(bits != 0),
    }
}

/// Both halves of a product.
fn product(a: u128, b: u128) -> (u128, u128) {
    let low = |v: u128| v & u128::from(u64::MAX);
    let (ah, al, bh, bl) = (a >> 64, low(a), b >> 64, low(b));
    let (hh, hl, lh, ll) = (ah * bh, ah * bl, al * bh, al * bl);
    let middle = (ll >> 64) + low(hl) + low(lh);
    (hh + (hl >> 64) + (lh >> 64) + (middle >> 64), middle << 64 | low(ll))
}

impl Wide {
    pub const ZERO: Wide = Wide { minus: false, exp: 0, bits: 0 };

    /// A whole number times 2 to the `exp`.
    fn whole(minus: bool, number: u128, exp: i32) -> Wide {
        if number == 0 {
            return Wide { minus, ..Wide::ZERO };
        }
        let up = number.leading_zeros();
        Wide { minus, exp: exp + 127 - up as i32, bits: number << up }
    }

    pub fn from_i32(number: i32) -> Wide {
        Wide::whole(number < 0, u128::from(number.unsigned_abs()), 0)
    }

    pub fn is_zero(self) -> bool {
        self.bits == 0
    }

    pub fn negate(self) -> Wide {
        Wide { minus: !self.minus, ..self }
    }

    pub fn abs(self) -> Wide {
        Wide { minus: false, ..self }
    }

    /// Times 2 to the `by`.
    fn times_two(self, by: i32) -> Wide {
        Wide { exp: self.exp + by, ..self }
    }

    /// The two compared without their signs.
    fn size(self, other: Wide) -> Ordering {
        match (self.is_zero(), other.is_zero()) {
            (true, true) => Ordering::Equal,
            (true, false) => Ordering::Less,
            (false, true) => Ordering::Greater,
            _ => self.exp.cmp(&other.exp).then(self.bits.cmp(&other.bits)),
        }
    }

    pub fn compare(self, other: Wide) -> Ordering {
        match (self.is_zero() && other.is_zero(), self.minus, other.minus) {
            (true, ..) => Ordering::Equal,
            (_, false, true) => Ordering::Greater,
            (_, true, false) => Ordering::Less,
            (_, false, false) => self.size(other),
            (_, true, true) => other.size(self),
        }
    }

    /// The sum. One that comes to nothing is +0: `plus_with` knows of the mode where it's -0.
    pub fn plus(self, other: Wide) -> Wide {
        if other.is_zero() {
            return if self.is_zero() { Wide { minus: self.minus && other.minus, ..self } } else { self };
        }
        if self.is_zero() {
            return other;
        }
        let (large, small) = if self.size(other) == Ordering::Less { (other, self) } else { (self, other) };
        let by = (large.exp - small.exp) as u32;
        // A bit's made free at the top for a carry.
        let (a, b) = (jam(large.bits, 1), jam(small.bits, by.saturating_add(1)));
        let sum = if large.minus == small.minus { a + b } else { a - b };
        if sum == 0 {
            return Wide::ZERO;
        }
        Wide::whole(large.minus, sum, large.exp - 126)
    }

    pub fn minus(self, other: Wide) -> Wide {
        self.plus(other.negate())
    }

    pub fn plus_with(self, other: Wide, mode: Mode) -> Wide {
        let sum = self.plus(other);
        if sum.is_zero() && self.minus != other.minus { Wide { minus: mode == Mode::Down, ..sum } } else { sum }
    }

    pub fn times(self, other: Wide) -> Wide {
        let minus = self.minus != other.minus;
        if self.is_zero() || other.is_zero() {
            return Wide { minus, ..Wide::ZERO };
        }
        let (high, low) = product(self.bits, other.bits);
        if high >= TOP {
            return Wide { minus, exp: self.exp + other.exp + 1, bits: high | u128::from(low != 0) };
        }
        Wide { minus, exp: self.exp + other.exp, bits: high << 1 | low >> 127 | u128::from(low << 1 != 0) }
    }

    /// Divided by something that isn't 0.
    pub fn over(self, other: Wide) -> Wide {
        let minus = self.minus != other.minus;
        if self.is_zero() {
            return Wide { minus, ..Wide::ZERO };
        }
        let (mut left, by) = (self.bits, other.bits);
        let (mut answer, mut exp) = (0u128, self.exp - other.exp);
        let first = left >= by;
        if first {
            left -= by;
        } else {
            exp -= 1;
        }
        let steps = if first { 127 } else { 128 };
        answer |= u128::from(first);
        for _ in 0..steps {
            let over = left >= TOP;
            left <<= 1;
            answer <<= 1;
            if over || left >= by {
                left = left.wrapping_sub(by);
                answer |= 1;
            }
        }
        Wide { minus, exp, bits: answer | u128::from(left != 0) }
    }

    /// Divided by a small whole number.
    fn over_small(self, by: u32) -> Wide {
        if self.is_zero() {
            return self;
        }
        let by = u128::from(by);
        let (answer, left) = (self.bits / by, self.bits % by);
        let up = answer.leading_zeros();
        let rest = left << up;
        Wide { bits: answer << up | (rest / by) | u128::from(rest % by != 0), exp: self.exp - up as i32, ..self }
    }

    /// The square root, exactly as far as it goes: 70 bits, and whether there's more. For a number of 64 bits.
    pub fn root(self) -> Wide {
        if self.is_zero() {
            return self;
        }
        // Between 1 and 4, two bits before the point.
        let mut from = if self.exp & 1 == 0 { self.bits >> 1 } else { self.bits };
        let (mut left, mut root) = (0u128, 0u128);
        for _ in 0..70 {
            left = left << 2 | from >> 126;
            from <<= 2;
            let try_this = root << 2 | 1;
            root <<= 1;
            if left >= try_this {
                left -= try_this;
                root |= 1;
            }
        }
        Wide { minus: self.minus, exp: self.exp >> 1, bits: root << 58 | u128::from(left != 0) }
    }

    /// The square root of anything not below 0, to nearly all of its bits.
    fn full_root(self) -> Wide {
        if self.is_zero() {
            return self;
        }
        let odd = self.exp & 1;
        let inside = Wide { exp: odd, ..self };
        let root = inside.root();
        // Which doubles the bits that are right.
        root.plus(inside.over(root)).times_two((self.exp >> 1) - 1)
    }

    /// Roughly, for choosing how to go on. Only for exponents a double has.
    fn rough(self) -> f64 {
        if self.is_zero() || self.exp < -1000 {
            return 0.0;
        }
        let size = (self.bits >> 64) as u64 as f64 / (1u64 << 63) as f64 * 2f64.powi(self.exp.min(1000));
        if self.minus { -size } else { size }
    }

    /// Cut to a whole number, by a mode, and whether it wasn't one.
    pub fn to_whole(self, mode: Mode) -> (Wide, bool) {
        if self.is_zero() || self.exp >= 127 {
            return (self, false);
        }
        let (kept, more) = self.cut(127 - self.exp, mode);
        (Wide::whole(self.minus, kept, 0), more)
    }

    /// The bits above the last `drop`, rounded, and whether there was anything in those.
    fn cut(self, drop: i32, mode: Mode) -> (u128, bool) {
        let (kept, rest, half) = match drop {
            ..=0 => return (self.bits, false),
            1..=127 => (self.bits >> drop, self.bits << (128 - drop), TOP),
            128 => (0, self.bits, TOP),
            _ => (0, 1, TOP),
        };
        let up = match mode {
            Mode::Nearest => rest > half || rest == half && kept & 1 != 0,
            Mode::ToZero => false,
            Mode::Down => rest != 0 && self.minus,
            Mode::Up => rest != 0 && !self.minus,
        };
        (kept + u128::from(up), rest != 0)
    }

    /// The number as a register can have it, with the exceptions that come of making it fit.
    pub fn round(self, precision: Precision, mode: Mode, exceptions: &mut u32) -> Extended {
        if self.is_zero() {
            return Extended { head: u16::from(self.minus) << 15, bits: 0 };
        }
        let below = (precision.least - self.exp).max(0);
        if below > 0 {
            *exceptions |= UNFL;
        }
        let drop = (128 - precision.width).saturating_add(below);
        let (kept, more) = self.cut(drop, mode);
        if more {
            *exceptions |= INEX2;
        }
        let fits = Wide::whole(self.minus, kept, (self.exp - 127).saturating_add(drop));
        if !fits.is_zero() && fits.exp > precision.most {
            *exceptions |= OVFL | INEX2;
            let finite = match mode {
                Mode::Nearest => false,
                Mode::ToZero => true,
                Mode::Down => !self.minus,
                Mode::Up => self.minus,
            };
            if !finite {
                return Extended::infinity(self.minus);
            }
            return Wide { minus: self.minus, exp: precision.most, bits: !0 << (128 - precision.width) }.exact();
        }
        fits.exact()
    }

    /// The intermediate answer as the 68040 saves it: the exponent with the registers' bias and nothing done about one
    /// that's out of range, 64 bits, and three more: the next two and whether there was anything after them.
    pub fn intermediate(self) -> (u16, u64, u8) {
        if self.is_zero() {
            return (u16::from(self.minus) << 15, 0, 0);
        }
        let head = u16::from(self.minus) << 15 | (self.exp + 16383) as u16 & 0x7FFF;
        let rest = self.bits as u64;
        (head, (self.bits >> 64) as u64, ((rest >> 62) as u8) << 1 | u8::from(rest << 2 != 0))
    }

    /// One that's known to fit.
    fn exact(self) -> Extended {
        let sign = u16::from(self.minus) << 15;
        let bits = (self.bits >> 64) as u64;
        if self.is_zero() {
            return Extended { head: sign, bits: 0 };
        }
        match self.exp + 16383 {
            exp @ 0.. => Extended { head: sign | exp as u16, bits },
            under => Extended { head: sign, bits: bits.checked_shr(under.unsigned_abs()).unwrap_or(0) },
        }
    }
}

impl Extended {
    /// What the registers have after a reset.
    pub const NAN: Extended = Extended { head: 0x7FFF, bits: !0 };

    pub fn infinity(minus: bool) -> Extended {
        Extended { head: u16::from(minus) << 15 | 0x7FFF, bits: 0 }
    }

    pub fn zero(minus: bool) -> Extended {
        Extended { head: u16::from(minus) << 15, bits: 0 }
    }

    pub fn minus(self) -> bool {
        self.head & 0x8000 != 0
    }

    pub fn is_nan(self) -> bool {
        // The bit before the point means nothing here.
        self.head & 0x7FFF == 0x7FFF && self.bits << 1 != 0
    }

    pub fn is_signaling(self) -> bool {
        self.is_nan() && self.bits & QUIET == 0
    }

    pub fn quiet(self) -> Extended {
        Extended { bits: self.bits | QUIET, ..self }
    }

    pub fn value(self) -> Value {
        if self.is_nan() {
            return Value::Nan;
        }
        let exp = i32::from(self.head & 0x7FFF);
        if exp == 0x7FFF {
            return Value::Infinite(self.minus());
        }
        Value::Finite(Wide::whole(self.minus(), u128::from(self.bits), exp - 16383 - 63))
    }

    /// The FPSR's condition codes for it: N, Z, I and NAN.
    pub fn conditions(self) -> u32 {
        let what = match self.value() {
            Value::Nan => 1,
            Value::Infinite(_) => 2,
            Value::Finite(number) if number.is_zero() => 4,
            Value::Finite(_) => 0,
        };
        (what | u32::from(self.minus()) << 3) << 24
    }

    pub fn from_single(word: u32) -> Extended {
        Extended::from_smaller(word >> 31 != 0, (word >> 23 & 0xFF) as i32, 0xFF, u64::from(word & 0x7F_FFFF) << 40, 127)
    }

    pub fn from_double(long: u64) -> Extended {
        Extended::from_smaller(long >> 63 != 0, (long >> 52 & 0x7FF) as i32, 0x7FF, (long & 0xF_FFFF_FFFF_FFFF) << 11, 1023)
    }

    /// `rest` is the mantissa after its first bit, which isn't written down.
    fn from_smaller(minus: bool, exp: i32, last: i32, rest: u64, bias: i32) -> Extended {
        if exp == last {
            return Extended { bits: rest, ..Extended::infinity(minus) };
        }
        let (bits, exp) = if exp == 0 { (rest, 1) } else { (rest | 1 << 63, exp) };
        Wide::whole(minus, u128::from(bits), exp - bias - 63).exact()
    }

    pub fn to_single(self, mode: Mode, exceptions: &mut u32) -> u32 {
        let sign = u32::from(self.minus()) << 31;
        match self.value() {
            Value::Nan => sign | 0x7F80_0000 | (self.quiet().bits >> 40) as u32 & 0x7F_FFFF,
            Value::Infinite(_) => sign | 0x7F80_0000,
            Value::Finite(number) => {
                let (exp, bits) = number.round(SINGLE, mode, exceptions).smaller(SINGLE, 40);
                sign | exp << 23 | bits as u32 & 0x7F_FFFF
            }
        }
    }

    pub fn to_double(self, mode: Mode, exceptions: &mut u32) -> u64 {
        let sign = u64::from(self.minus()) << 63;
        match self.value() {
            Value::Nan => sign | 0x7FF0_0000_0000_0000 | self.quiet().bits >> 11 & 0xF_FFFF_FFFF_FFFF,
            Value::Infinite(_) => sign | 0x7FF0_0000_0000_0000,
            Value::Finite(number) => {
                let (exp, bits) = number.round(DOUBLE, mode, exceptions).smaller(DOUBLE, 11);
                sign | u64::from(exp) << 52 | bits & 0xF_FFFF_FFFF_FFFF
            }
        }
    }

    /// The exponent and the bits of one that's been rounded for a smaller format.
    fn smaller(self, precision: Precision, down: u32) -> (u32, u64) {
        match self.value() {
            Value::Finite(number) if number.is_zero() => (0, 0),
            Value::Finite(number) => {
                let bits = (number.bits >> 64) as u64;
                match number.exp - precision.least {
                    above @ 0.. => (above as u32 + 1, bits >> down),
                    under => (0, bits >> (down + under.unsigned_abs())),
                }
            }
            _ => ((precision.most * 2 + 1) as u32, 0),
        }
    }

    /// As a whole number of 1, 2 or 4 bytes. One that's too large is as near as there is, with an operand error.
    pub fn to_integer(self, bytes: u32, mode: Mode, exceptions: &mut u32) -> i32 {
        let most = (1i64 << (bytes * 8 - 1)) - 1;
        let number = match self.value() {
            Value::Nan => {
                *exceptions |= OPERR;
                return ((self.quiet().bits >> 32) as u32 >> (32 - bytes * 8)) as i32;
            }
            Value::Infinite(minus) => Wide { minus, exp: BEYOND, bits: TOP },
            Value::Finite(number) => number,
        };
        let (whole, more) = number.to_whole(mode);
        let size = if whole.is_zero() || whole.exp < 0 {
            0
        } else if whole.exp > 40 {
            i64::MAX
        } else {
            (whole.bits >> (127 - whole.exp)) as i64
        };
        let signed = if whole.minus { -size } else { size };
        if signed > most || signed < -most - 1 {
            *exceptions |= OPERR;
            return if whole.minus { -most - 1 } else { most } as i32;
        }
        if more {
            *exceptions |= INEX2;
        }
        signed as i32
    }
}

/// What's left when a number's divided by another, exactly, with the quotient cut (FMOD) or the nearest one (FREM), and the last seven
/// bits of that.
pub fn remainder(number: Wide, by: Wide, nearest: bool) -> (Wide, u8) {
    if number.is_zero() {
        return (number, 0);
    }
    let (mut left, divisor) = (number.bits >> 63, by.bits >> 63);
    let (mut quotient, mut exp) = (0u8, by.exp);
    let steps = number.exp - by.exp;
    if steps < -1 {
        return (number, 0);
    }
    if steps == -1 {
        // Less than the divisor, though perhaps more than half of it.
        exp -= 1;
    }
    for step in 0..=steps {
        if step > 0 {
            left <<= 1;
        }
        quotient <<= 1;
        if left >= divisor {
            left -= divisor;
            quotient |= 1;
        }
    }
    // `left` is in units of the divisor's last bit, or half of it.
    let whole = if steps == -1 { divisor << 1 } else { divisor };
    let mut minus = number.minus;
    if nearest && (left << 1).cmp(&whole).then(if quotient & 1 != 0 { Ordering::Greater } else { Ordering::Less }) == Ordering::Greater {
        left = whole - left;
        minus = !minus;
        quotient = quotient.wrapping_add(1);
    }
    let rest = if left == 0 { Wide { minus: number.minus, ..Wide::ZERO } } else { Wide::whole(minus, left, exp - 64) };
    (rest, quotient & 0x7F)
}

// ---- The functions ----

/// e to a small power, times 2 to the `exp`.
fn small_power(power: Wide, exp: i32) -> Wide {
    ONE.plus(small_power_less_one(power)).times_two(exp)
}

/// The same less 1, which for a very small power is nearly the power itself.
fn small_power_less_one(power: Wide) -> Wide {
    let mut sum = ONE;
    for n in (2..=32).rev() {
        sum = ONE.plus(power.times(sum).over_small(n));
    }
    power.times(sum)
}

/// 2 to the `exp` for what's far too large or too small.
fn far(minus: bool) -> Wide {
    Wide { exp: if minus { -BEYOND } else { BEYOND }, bits: TOP | 1, minus: false }
}

pub fn exponential(power: Wide) -> Wide {
    if power.exp >= 15 {
        return far(power.minus);
    }
    let twos = (power.rough() * std::f64::consts::LOG2_E).round() as i32;
    small_power(power.minus(LN2.times(Wide::from_i32(twos))), twos)
}

pub fn exponential_less_one(power: Wide) -> Wide {
    if power.is_zero() || power.exp < -2 { small_power_less_one(power) } else { exponential(power).minus(ONE) }
}

pub fn two_to(power: Wide) -> Wide {
    if power.exp >= 15 {
        return far(power.minus);
    }
    let twos = power.rough().round() as i32;
    let rest = power.minus(Wide::from_i32(twos));
    if rest.is_zero() { ONE.times_two(twos) } else { small_power(rest.times(LN2), twos) }
}

pub fn ten_to(power: Wide) -> Wide {
    if power.exp >= 13 {
        return far(power.minus);
    }
    if let (whole, false) = power.to_whole(Mode::ToZero)
        && !whole.minus
        && whole.exp < 5
    {
        return power_of_ten(whole.rough() as u32);
    }
    let twos = (power.rough() * std::f64::consts::LOG2_10).round() as i32;
    small_power(power.times(LN10).minus(LN2.times(Wide::from_i32(twos))), twos)
}

/// Exact up to the 55th.
pub fn power_of_ten(power: u32) -> Wide {
    let (mut answer, mut square, mut left) = (ONE, Wide::from_i32(10), power);
    while left != 0 {
        if left & 1 != 0 {
            answer = answer.times(square);
        }
        square = square.times(square);
        left >>= 1;
    }
    answer
}

/// The number whose hyperbolic tangent this is, for one below a fifth.
fn small_inverse_tanh(tangent: Wide) -> Wide {
    series(tangent, tangent.times(tangent))
}

/// x + x·z/3 + x·z²/5 and so on.
fn series(first: Wide, by: Wide) -> Wide {
    let mut sum = Wide::ZERO;
    for n in (0..32).rev() {
        sum = ONE.over_small(2 * n + 1).plus(by.times(sum));
    }
    first.times(sum)
}

/// A logarithm in two parts: the whole power of 2, and the natural logarithm of what's left, between the roots of a half and of 2.
fn parts_of_logarithm(number: Wide) -> (Wide, Wide) {
    // The root of 2, near enough.
    let above = number.bits >> 96 > 0xB504_F333;
    let (left, twos) = (Wide { exp: if above { -1 } else { 0 }, ..number }, number.exp + i32::from(above));
    let rest = if left == ONE { Wide::ZERO } else { small_inverse_tanh(left.minus(ONE).over(left.plus(ONE))).times_two(1) };
    (Wide::from_i32(twos), rest)
}

pub fn logarithm(number: Wide) -> Wide {
    let (twos, rest) = parts_of_logarithm(number);
    twos.times(LN2).plus(rest)
}

pub fn logarithm_of_one_more(number: Wide) -> Wide {
    if number.is_zero() {
        return number;
    }
    if number.exp < -2 {
        return small_inverse_tanh(number.over(number.plus(Wide::from_i32(2)))).times_two(1);
    }
    logarithm(ONE.plus(number))
}

pub fn logarithm_two(number: Wide) -> Wide {
    let (twos, rest) = parts_of_logarithm(number);
    twos.plus(rest.times(LOG2_E))
}

pub fn logarithm_ten(number: Wide) -> Wide {
    let (twos, rest) = parts_of_logarithm(number);
    twos.times(LOG10_2).plus(rest.times(LOG10_E))
}

/// An angle less the nearest whole number of right angles, and the last two bits of how many those were.
fn within_an_eighth(angle: Wide) -> (Wide, u8) {
    if angle.is_zero() || angle.exp < -1 {
        return (angle, 0);
    }
    if angle.exp >= 63 {
        // An angle this large says nothing any more, its last bit being worth a whole radian or more, so π to 128 bits will do.
        let (rest, quarters) = remainder(angle, HALF_PI, true);
        return (rest, if angle.minus { quarters.wrapping_neg() } else { quarters } & 3);
    }
    let (turns, _) = angle.abs().times(TWO_OVER_PI).to_whole(Mode::Nearest);
    let count = if turns.is_zero() { 0 } else { turns.bits >> (127 - turns.exp) };
    let mut rest = angle.abs();
    for (n, piece) in HALF_PI_PIECES.into_iter().enumerate() {
        rest = rest.minus(Wide::whole(false, count * u128::from(piece), -63 - 64 * n as i32));
    }
    let quarter = (count & 3) as u8;
    if angle.minus { (rest.negate(), quarter.wrapping_neg() & 3) } else { (rest, quarter) }
}

fn small_sine(angle: Wide) -> Wide {
    let square = angle.times(angle).negate();
    let mut sum = ONE;
    for n in (1..=18u32).rev() {
        sum = ONE.plus(square.times(sum).over_small(2 * n * (2 * n + 1)));
    }
    angle.times(sum)
}

fn small_cosine(angle: Wide) -> Wide {
    let square = angle.times(angle).negate();
    let mut sum = ONE;
    for n in (1..=18u32).rev() {
        sum = ONE.plus(square.times(sum).over_small(2 * n * (2 * n - 1)));
    }
    sum
}

pub fn sine_and_cosine(angle: Wide) -> (Wide, Wide) {
    let (rest, quarter) = within_an_eighth(angle);
    let (sine, cosine) = (small_sine(rest), small_cosine(rest));
    match quarter {
        0 => (sine, cosine),
        1 => (cosine, sine.negate()),
        2 => (sine.negate(), cosine.negate()),
        _ => (cosine.negate(), sine),
    }
}

pub fn tangent(angle: Wide) -> Wide {
    if angle.is_zero() {
        return angle;
    }
    let (sine, cosine) = sine_and_cosine(angle);
    sine.over(cosine)
}

pub fn inverse_tangent(tangent: Wide) -> Wide {
    let size = tangent.abs();
    let angle = if size.size(ONE) == Ordering::Greater { HALF_PI.minus(up_to_one(ONE.over(size))) } else { up_to_one(size) };
    Wide { minus: tangent.minus, ..angle }
}

/// Halves the angle until the series is a short one.
fn up_to_one(mut tangent: Wide) -> Wide {
    let mut doubled = 0;
    while !tangent.is_zero() && tangent.exp >= -3 {
        tangent = tangent.over(ONE.plus(ONE.plus(tangent.times(tangent)).full_root()));
        doubled += 1;
    }
    series(tangent, tangent.times(tangent).negate()).times_two(doubled)
}

/// Of a sine from -1 to 1.
pub fn inverse_sine(sine: Wide) -> Wide {
    if sine.exp >= 0 && !sine.is_zero() {
        return Wide { minus: sine.minus, ..HALF_PI };
    }
    inverse_tangent(sine.over(ONE.minus(sine).times(ONE.plus(sine)).full_root()))
}

pub fn inverse_cosine(cosine: Wide) -> Wide {
    let below = ONE.plus(cosine);
    if below.is_zero() {
        return PI;
    }
    let above = ONE.minus(cosine);
    if above.is_zero() { Wide::ZERO } else { inverse_tangent(above.over(below).full_root()).times_two(1) }
}

pub fn hyperbolic_sine(number: Wide) -> Wide {
    if number.is_zero() {
        return number;
    }
    if number.exp >= 15 {
        return Wide { minus: number.minus, ..far(false) };
    }
    let more = exponential_less_one(number.abs());
    let sine = more.plus(more.over(more.plus(ONE))).times_two(-1);
    Wide { minus: number.minus, ..sine }
}

pub fn hyperbolic_cosine(number: Wide) -> Wide {
    if number.exp >= 15 {
        return far(false);
    }
    let power = exponential(number.abs());
    power.plus(ONE.over(power)).times_two(-1)
}

pub fn hyperbolic_tangent(number: Wide) -> Wide {
    if number.is_zero() {
        return number;
    }
    let tangent = if number.exp >= 7 {
        // Just less than 1.
        Wide { minus: false, exp: -1, bits: !0 }
    } else {
        let more = exponential_less_one(number.abs().times_two(1));
        more.over(more.plus(Wide::from_i32(2)))
    };
    Wide { minus: number.minus, ..tangent }
}

/// Of a number between -1 and 1.
pub fn inverse_hyperbolic_tangent(tangent: Wide) -> Wide {
    if tangent.is_zero() {
        return tangent;
    }
    let size = tangent.abs();
    let half = logarithm_of_one_more(size.times_two(1).over(ONE.minus(size))).times_two(-1);
    Wide { minus: tangent.minus, ..half }
}

/// The constants FMOVECR has, by their places in the chip's ROM. The other places hold what only the chip itself used, and are 0 here.
pub fn constant(place: u16) -> Wide {
    match place & 0x7F {
        0x00 => PI,
        // Three aren't quite what they should be in the chip: these two are only a little over what 64 bits hold,
        // which rounds down, and the third stops there.
        0x0B => Wide { bits: LOG10_2.bits >> 64 << 64 | 1 << 62, ..LOG10_2 },
        0x0C => Wide { bits: E.bits >> 64 << 64 | 1 << 62, ..E },
        0x0D => LOG2_E,
        0x0E => Wide { bits: LOG10_E.bits >> 64 << 64, ..LOG10_E },
        0x30 => LN2,
        0x31 => LN10,
        0x32 => ONE,
        place @ 0x33..=0x3F => power_of_ten(1 << (place - 0x33)),
        _ => Wide::ZERO,
    }
}

// ---- Packed decimal ----

/// A number of seventeen decimal digits and an exponent, three long words of them.
pub fn from_packed(words: [u32; 3], mode: Mode, exceptions: &mut u32) -> Extended {
    let minus = words[0] >> 31 != 0;
    let digits = u64::from(words[1]) << 32 | u64::from(words[2]);
    if words[0] >> 16 & 0x7FFF == 0x7FFF {
        return Extended { bits: digits, ..Extended::infinity(minus) };
    }
    let mut number = u64::from(words[0] & 15);
    for n in (0..16).rev() {
        number = number * 10 + (digits >> (4 * n) & 15);
    }
    let power = [24, 20, 16].iter().fold(0, |power, up| power * 10 + (words[0] >> up & 15) as i32);
    let power = if words[0] >> 30 & 1 != 0 { -power } else { power } - 16;
    let number = Wide::whole(minus, u128::from(number), 0);
    let by = power_of_ten(power.unsigned_abs());
    let mut lost = 0;
    let answer = if power < 0 { number.over(by) } else { number.times(by) }.round(EXTENDED, mode, &mut lost);
    if lost & INEX2 != 0 {
        *exceptions |= INEX1;
    }
    answer
}

/// The other way. `places` is how many digits there are to be, or if it's not above 0, how many after the decimal point.
pub fn to_packed(from: Extended, places: i32, mode: Mode, exceptions: &mut u32) -> [u32; 3] {
    let sign = u32::from(from.minus()) << 31;
    let number = match from.value() {
        Value::Nan => return [sign | 0x7FFF_0000, (from.quiet().bits >> 32) as u32, from.bits as u32],
        Value::Infinite(_) => return [sign | 0x7FFF_0000, 0, 0],
        Value::Finite(number) if number.is_zero() => return [sign, 0, 0],
        Value::Finite(number) => number,
    };
    if places > 17 {
        *exceptions |= OPERR;
    }
    // The power of ten of its first digit, which may be out by one.
    let mantissa = Wide { exp: 0, ..number }.abs().rough();
    let mut power = (f64::from(number.exp) * std::f64::consts::LOG10_2 + mantissa.log10()).floor() as i32;
    let (digits, more) = loop {
        let count = if places > 0 { places.min(17) } else { (power + 1 - places).clamp(1, 17) } as u32;
        let up = count as i32 - 1 - power;
        let by = power_of_ten(up.unsigned_abs());
        let scaled = if up < 0 { number.over(by) } else { number.times(by) };
        if scaled.abs().compare(power_of_ten(count - 1)) == Ordering::Less {
            power -= 1;
            continue;
        }
        let (whole, more) = scaled.to_whole(mode);
        if whole.abs().compare(power_of_ten(count)) != Ordering::Less {
            power += 1;
            // Rounded up to the next power of ten, or the first guess was out: either way it's right this time.
            if scaled.abs().compare(power_of_ten(count)) == Ordering::Less {
                break (10u64.pow(16), more);
            }
            continue;
        }
        break ((whole.bits >> (127 - whole.exp)) as u64 * 10u64.pow(17 - count), more);
    };
    if more {
        *exceptions |= INEX2;
    }
    let mut size = power.unsigned_abs();
    let mut head = 0;
    for up in [16, 20, 24, 12] {
        head |= (size % 10) << up;
        size /= 10;
    }
    if power.unsigned_abs() > 999 {
        *exceptions |= OPERR;
    }
    let (mut left, mut rest) = (digits, 0u64);
    for n in 0..16 {
        rest |= (left % 10) << (4 * n);
        left /= 10;
    }
    [sign | u32::from(power < 0) << 30 | head | left as u32, (rest >> 32) as u32, rest as u32]
}
