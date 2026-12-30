//! The 68000's arithmetic on numbers alone: each answer with the flags it leaves, and the clocks a multiply or a
//! divide takes. `SIZE` is an operand's bytes: 1, 2 or 4; operands come with nothing above their size.

use super::{C, N, V, X, Z};

pub const fn mask<const SIZE: u32>() -> u32 {
    match SIZE {
        1 => 0xFF,
        2 => 0xFFFF,
        _ => 0xFFFF_FFFF,
    }
}

/// The sign bit.
pub const fn top<const SIZE: u32>() -> u32 {
    1 << (SIZE * 8 - 1)
}

/// With its sign carried up to 32 bits.
#[inline(always)]
pub fn extend<const SIZE: u32>(value: u32) -> u32 {
    match SIZE {
        1 => value as i8 as u32,
        2 => value as i16 as u32,
        _ => value,
    }
}

/// N and Z for an answer.
#[inline(always)]
pub fn nz<const SIZE: u32>(value: u32) -> u16 {
    let negative = if value & top::<SIZE>() != 0 { N } else { 0 };
    let zero = if value & mask::<SIZE>() == 0 { Z } else { 0 };
    negative | zero
}

#[inline(always)]
fn flag(on: bool, bit: u16) -> u16 {
    if on { bit } else { 0 }
}

/// a + b + carry, with all five flags.
#[inline(always)]
pub fn add<const SIZE: u32>(a: u32, b: u32, carry: bool) -> (u32, u16) {
    let sum = a.wrapping_add(b).wrapping_add(u32::from(carry)) & mask::<SIZE>();
    let carried = (a & b | (a | b) & !sum) & top::<SIZE>() != 0;
    let overflow = (a ^ sum) & (b ^ sum) & top::<SIZE>() != 0;
    (sum, nz::<SIZE>(sum) | flag(carried, X | C) | flag(overflow, V))
}

/// a - b - borrow, with all five flags.
#[inline(always)]
pub fn sub<const SIZE: u32>(a: u32, b: u32, borrow: bool) -> (u32, u16) {
    let left = a.wrapping_sub(b).wrapping_sub(u32::from(borrow)) & mask::<SIZE>();
    let borrowed = (!a & b | (!a | b) & left) & top::<SIZE>() != 0;
    let overflow = (a ^ b) & (a ^ left) & top::<SIZE>() != 0;
    (left, nz::<SIZE>(left) | flag(borrowed, X | C) | flag(overflow, V))
}

/// Two decimal bytes and X added. The chip adds them in binary, then adds 6 to each digit that went past 9, and
/// its flags come from that: C from either step, N and V from the second, which is how digits past 9 behave too. Z
/// is as the byte is; the instruction only ever clears it.
pub fn add_decimal(a: u8, b: u8, x: bool) -> (u8, u16) {
    let (a, b) = (u32::from(a), u32::from(b));
    let binary = a + b + u32::from(x);
    // Digits that carried in binary, and digits that are past 9 without it.
    let carried = (a & b | (a | b) & !binary) & 0x88;
    let past_nine = ((binary + 0x66) ^ binary) >> 1 & 0x88;
    let fix = carried | past_nine;
    let sum = binary + (fix - (fix >> 2));
    let carry = (carried | binary & !sum) & 0x80 != 0;
    let overflow = !binary & sum & 0x80 != 0;
    (sum as u8, nz::<1>(sum) | flag(carry, X | C) | flag(overflow, V))
}

/// b and X taken from a, as decimal bytes: in binary, then 6 from each digit that borrowed.
pub fn sub_decimal(a: u8, b: u8, x: bool) -> (u8, u16) {
    let (a, b) = (u32::from(a), u32::from(b));
    let binary = a.wrapping_sub(b).wrapping_sub(u32::from(x));
    let borrowed = (!a & b | (!a | b) & binary) & 0x88;
    let left = binary.wrapping_sub(borrowed - (borrowed >> 2));
    let borrow = (borrowed | !binary & left) & 0x80 != 0;
    let overflow = binary & !left & 0x80 != 0;
    (left as u8, nz::<1>(left) | flag(borrow, X | C) | flag(overflow, V))
}

/// What a shift or rotate does, in the order the opcodes have them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shift {
    Arithmetic,
    Logical,
    ThroughX,
    Around,
}

/// A shift or rotate by 0 to 63 places, with all five flags; `x` is X before it.
pub fn shift<const SIZE: u32>(kind: Shift, left: bool, value: u32, count: u32, x: bool) -> (u32, u16) {
    let bits = SIZE * 8;
    let same_x = flag(x, X);
    if count == 0 {
        // Nothing moves and X stays; C is cleared, but by a rotate through X it's X.
        let c = if kind == Shift::ThroughX { flag(x, C) } else { 0 };
        return (value, nz::<SIZE>(value) | same_x | c);
    }
    // In 64 bits there's room to see the last bit out: below the answer going right, above it going left. No
    // count but a long word's comes near the end of them.
    let wide = u64::from(value);
    let all = u64::from(mask::<SIZE>());
    let (answer, out, overflow, sets_x) = match (kind, left) {
        (Shift::Arithmetic | Shift::Logical, true) => {
            let moved = if count <= bits { wide << count } else { 0 };
            // ASL's V says the sign changed at any step: the bits that pass through it aren't all the same.
            let overflow = kind == Shift::Arithmetic
                && if count < bits {
                    let through = all >> (bits - 1 - count) << (bits - 1 - count);
                    let seen = wide & through;
                    seen != 0 && seen != through
                } else {
                    wide != 0
                };
            (moved & all, moved >> bits & 1 != 0, overflow, true)
        }
        (Shift::Logical, false) => {
            let moved = if count <= bits { wide << 1 >> count } else { 0 };
            (moved >> 1, moved & 1 != 0, false, true)
        }
        (Shift::Arithmetic, false) => {
            let signed = i64::from(extend::<SIZE>(value) as i32) << 1 >> count.min(bits);
            ((signed >> 1) as u64 & all, signed & 1 != 0, false, true)
        }
        (Shift::Around, _) => {
            let places = count % bits;
            let places = if left { places } else { (bits - places) % bits };
            let turned = (wide << places | wide << places >> bits) & all;
            let out = if left { turned & 1 != 0 } else { turned >> (bits - 1) != 0 };
            (turned, out, false, false)
        }
        (Shift::ThroughX, _) => {
            // X is one more bit at the top of the value.
            let size = bits + 1;
            let ring = wide | u64::from(x) << bits;
            let places = count % size;
            let places = if left { places } else { (size - places) % size };
            let turned = ring << places | ring >> (size - places);
            (turned & all, turned >> bits & 1 != 0, false, true)
        }
    };
    let carry = match (out, sets_x) {
        (true, true) => X | C,
        (true, false) => same_x | C,
        (false, true) => 0,
        (false, false) => same_x,
    };
    (answer as u32, nz::<SIZE>(answer as u32) | carry | flag(overflow, V))
}

/// MULU's clocks, its prefetch included: 38, and two for each 1 in the source.
pub fn multiply_unsigned_clocks(source: u16) -> u32 {
    38 + 2 * source.count_ones()
}

/// MULS's: 38, and two for each place where a bit differs from the one below it, with a 0 below the lowest.
pub fn multiply_signed_clocks(source: u16) -> u32 {
    38 + 2 * (source ^ source << 1).count_ones()
}

/// How a divide ends: the quotient and remainder (None if the quotient doesn't fit) and its clocks, its prefetch
/// included.
pub type Divided = (Option<(u16, u16)>, u32);

/// DIVU by a divisor that isn't 0. The chip works out a bit of the quotient at a time, and what each takes depends
/// on how it comes out: least when the bit shifted out of the remainder already says the divisor goes in, two
/// clocks more when it has to subtract to find out that it does, and four more when it finds that it doesn't. The
/// last bit takes the same whichever it is, so the most is 136 (Motorola's 140 is a bound).
pub fn divide_unsigned(dividend: u32, divisor: u16) -> Divided {
    let by = u32::from(divisor);
    if dividend >> 16 >= by {
        return (None, 10);
    }
    let mut remainder = dividend >> 16;
    let mut clocks = 76;
    for bit in (0..16).rev() {
        let doubled = remainder << 1 | dividend >> bit & 1;
        let (after, took) = if doubled > 0xFFFF {
            (doubled - by, 0)
        } else if doubled >= by {
            (doubled - by, 2)
        } else {
            (doubled, 4)
        };
        remainder = after;
        if bit > 0 {
            clocks += took;
        }
    }
    (Some(((dividend / by) as u16, remainder as u16)), clocks)
}

/// DIVS by a divisor that isn't 0: the two made positive, divided, and the signs put right, each with its clocks,
/// and two more for each 0 in the quotient but its lowest bit.
pub fn divide_signed(dividend: u32, divisor: u16) -> Divided {
    let (a, b) = (dividend as i32, i32::from(divisor as i16));
    let negative = u32::from(a < 0) * 2;
    let quotient = a.unsigned_abs() / b.unsigned_abs();
    // This is seen before dividing; a quotient that only its sign makes too big is found at the end.
    if quotient > 0xFFFF {
        return (None, 16 + negative);
    }
    let signs = match (a < 0, b < 0) {
        (_, true) => 0,
        (false, false) => -2i32,
        (true, false) => 2,
    };
    let zeros = 15 - (quotient >> 1).count_ones();
    let clocks = (122 + negative + 2 * zeros).wrapping_add_signed(signs);
    let fits = i64::from(a) / i64::from(b);
    let answer = i16::try_from(fits).ok().map(|q| (q as u16, (i64::from(a) % i64::from(b)) as u16));
    (answer, clocks)
}
