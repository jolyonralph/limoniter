//! The DSP3210's floating point: a 24-bit two's complement mantissa between 1 and 2 (or -2 and -1) with its leading bit
//! left out, and an exponent less 128, in 32 bits; or in an accumulator's 40, with eight guard bits between the two.
//! AT&T's Information Manual says what's kept of a product and a sum, but not what becomes of the bits shifted out of the
//! smaller of two numbers added. Here they're dropped, as everywhere else in the chip (chosen).

/// Forty bits: sign, 23 of fraction, eight of guard, eight of exponent.
pub type Raw = u64;

/// N, Z, U and V as `ps` has them from bit 4.
pub const N: u8 = 1;
pub const Z: u8 = 2;
pub const U: u8 = 4;
pub const V: u8 = 8;

const HIGHEST: Raw = 0x7F_FFFF_FFFF;
const LOWEST: Raw = 0x80_0000_00FF;

/// From 32 bits of memory.
#[inline]
pub fn widen(word: u32) -> Raw {
    (word as u64 & 0xFFFF_FF00) << 8 | word as u64 & 0xFF
}
/// To 32 bits, without the guard bits. A dirty zero is a zero.
#[inline]
pub fn narrow(raw: Raw) -> u32 {
    if raw & 0xFF == 0 { 0 } else { (raw >> 8) as u32 & 0xFFFF_FF00 | raw as u32 & 0xFF }
}

/// The mantissa with 31 bits of fraction, and the exponent; 0 and 0 for a zero.
#[inline]
fn open(raw: Raw) -> (i64, i32) {
    let exponent = (raw & 0xFF) as i32;
    if exponent == 0 {
        return (0, 0);
    }
    let fraction = (raw >> 8 & 0x7FFF_FFFF) as i64;
    (if raw >> 39 & 1 == 0 { (1 << 31) + fraction } else { fraction - (1 << 32) }, exponent)
}

/// A number of any size with 32 bits of fraction, made to fit an accumulator, and its flags.
#[inline]
fn close(value: i64, exponent: i32) -> (Raw, u8) {
    if value == 0 {
        return (0, Z);
    }
    let top = 63 - (if value < 0 { !value } else { value } | 1).leading_zeros() as i32;
    // -1 is -2 with a lower exponent, and !(-1) is 0: `top` is 0 for it either way, one more than it has.
    let top = if value == -1 { -1 } else { top };
    let shift = top - 32;
    let value = if shift >= 0 { value >> shift } else { value << -shift };
    let exponent = exponent + shift;
    let sign = if value < 0 { N } else { 0 };
    if exponent > 255 {
        return (if value < 0 { LOWEST } else { HIGHEST }, V | sign);
    }
    if exponent < 1 {
        return (0, U | Z);
    }
    let mantissa = value >> 1;
    ((sign as u64) << 39 | (mantissa as u64 & 0x7FFF_FFFF) << 8 | exponent as u64, sign)
}

/// `sum`, or less it, and the product of two 32-bit numbers, or less that.
#[inline]
pub fn multiply_add(sum: Raw, less_sum: bool, x: u32, y: u32, less_product: bool) -> (Raw, u8) {
    let ((mx, ex), (my, ey), (ms, es)) = (open(widen(x)), open(widen(y)), open(sum));
    // 46 bits of fraction, of which the multiplier hands on 32.
    let product = ((mx >> 8) * (my >> 8)) >> 14;
    let product = if less_product { -product } else { product };
    let sum = if less_sum { -ms * 2 } else { ms * 2 };
    let ep = ex + ey - 128;
    let (value, exponent) = if product == 0 {
        (sum, es)
    } else if sum == 0 {
        (product, ep)
    } else if ep >= es {
        (product + lower(sum, ep - es), ep)
    } else {
        (sum + lower(product, es - ep), es)
    };
    close(value, exponent)
}
#[inline]
fn lower(value: i64, by: i32) -> i64 {
    if by > 40 { 0 } else { value >> by }
}

/// To the nearest 32-bit number, up if it's halfway.
pub fn round(raw: Raw) -> (Raw, u8) {
    let (m, e) = open(raw);
    let (rounded, flags) = close(((m + 0x80) & !0xFF) * 2, e);
    (rounded & !0xFF00, flags)
}

/// How `dauc` has fractions dealt with: 0 to the nearest, 1 down, 3 towards zero.
fn whole(raw: Raw, mode: u8) -> i64 {
    let (m, e) = open(raw);
    let shift = 159 - e;
    if m == 0 {
        0
    } else if shift <= 0 {
        m << (-shift).min(28)
    } else {
        let shift = shift.min(62);
        match mode & 3 {
            1 => m >> shift,
            3 => (m + if m < 0 { (1 << shift) - 1 } else { 0 }) >> shift,
            _ => (m + (1 << (shift - 1))) >> shift,
        }
    }
}
/// The integers are the top of an accumulator, so that they can go on to memory.
pub fn to_int16(raw: Raw, mode: u8) -> Raw {
    (whole(raw, mode).clamp(-0x8000, 0x7FFF) as u64 & 0xFFFF) << 24
}
pub fn to_int32(raw: Raw, mode: u8) -> Raw {
    (whole(raw, mode).clamp(i32::MIN as i64, i32::MAX as i64) as u64 & 0xFFFF_FFFF) << 8
}
pub fn to_byte(raw: Raw, mode: u8) -> Raw {
    (whole(raw, mode).clamp(0, 255) as u64) << 32
}
pub fn from_integer(value: i32) -> (Raw, u8) {
    close((value as i64) << 32, 128)
}

/// IEEE single precision to the chip's, the flags, and whether it's not a number.
pub fn from_ieee(word: u32) -> (Raw, u8, bool) {
    let (negative, exponent, fraction) = (word >> 31 != 0, (word >> 23 & 0xFF) as i32, (word & 0x7F_FFFF) as i64);
    match exponent {
        0 => (0, if fraction == 0 { Z } else { Z | U }, false),
        255 => (if negative { LOWEST } else { HIGHEST }, V | negative as u8, fraction != 0),
        _ => {
            let m = (1 << 23 | fraction) << 9;
            let (raw, flags) = close(if negative { -m } else { m }, exponent + 1);
            (raw, flags, false)
        }
    }
}
/// The chip's to IEEE, at the top of the accumulator. (Chosen: what IEEE would have as a denormal is 0.)
pub fn to_ieee(raw: Raw) -> Raw {
    let (m, e) = open(widen(narrow(raw)));
    let (size, e) = if m == -(1 << 32) { (1 << 31, e + 1) } else { (m.abs(), e) };
    let word = match e - 1 {
        ..=0 => 0,
        255.. => ((m < 0) as u32 * 0x8000_0000) | 0x7F80_0000,
        e => ((m < 0) as u32 * 0x8000_0000) | ((e as u32) << 23) | (size >> 8) as u32 & 0x7F_FFFF,
    };
    (word as u64) << 8
}

/// A first guess at a number's reciprocal: every bit but the sign turned over.
pub fn seed(raw: Raw) -> (Raw, u8) {
    let word = narrow(raw) ^ 0x7FFF_FFFF;
    let sign = (word >> 31) as u8;
    if word & 0xFF == 0 { (0, U | Z) } else { (widen(word), sign) }
}

/// G.711's µ-law and A-law, as the chip scales them: µ-law to ±4015.5 and A-law to ±4032.
pub fn from_law(byte: u8, a_law: bool) -> (Raw, u8) {
    let b = byte ^ if a_law { 0x55 } else { 0x7F };
    let (m, n) = ((b & 15) as i64, b >> 4 & 7);
    // In halves.
    let size = if !a_law {
        ((33 + 2 * m) << n) - 33
    } else if n == 0 {
        (1 + 2 * m) * 2
    } else {
        (33 + 2 * m) << n
    };
    close((if byte & 0x80 == 0 { -size } else { size }) << 31, 128)
}
/// The nearest of its 256 to a number, as the byte at the top of an accumulator.
pub fn to_law(raw: Raw, a_law: bool) -> Raw {
    let (m, e) = open(raw);
    // In 1024ths of one, as large as anything here needs to be.
    let size = (m.unsigned_abs() as u128) << 20 >> (169 - e.min(148)).clamp(0, 127);
    let size = (size as i64).min(4096 << 10);
    let (n, step) = if a_law {
        let n = (0..8).rev().find(|n| size >= 16 << 10 << n).unwrap_or(0);
        (n, if n == 0 { size >> 11 } else { (size >> (n + 10)) - 16 })
    } else {
        let size = size + (16896);
        let n = (0..8).rev().find(|n| size >= 16 << 10 << n).unwrap_or(0);
        (n, (size >> (n + 10)) - 16)
    };
    let b = (n as u8) << 4 | step.clamp(0, 15) as u8;
    let b = b ^ if a_law { 0x55 } else { 0x7F };
    ((if m < 0 { b & 0x7F } else { b | 0x80 }) as u64) << 32
}

/// For tests, and for looking at.
pub fn to_f64(raw: Raw) -> f64 {
    let (m, e) = open(raw);
    m as f64 * 2f64.powi(e - 159)
}
pub fn from_f64(value: f64) -> u32 {
    if value == 0.0 || !value.is_finite() {
        return 0;
    }
    let e = value.abs().log2().floor() as i32;
    let (raw, _) = close((value * 2f64.powi(32 - e)) as i64, e + 128);
    narrow(round(raw).0)
}
