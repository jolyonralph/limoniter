//! A machine's state as bytes, and back again. Each struct and enum of a machine's has `#[derive(Kept)]`, which keeps its
//! fields in their order; a field marked `#[kept(skip)]` isn't kept, and stays as it is in the machine the state's put
//! back into (a ROM, a hard disk's file, what a debugger's looking at).
//!
//! The bytes say nothing of what they are. `Kept::SHAPE` does: a number made of every field's name and type, which is
//! another as soon as any of them changes, so a state is only ever put back by a program that has the same ones.

pub use limoniter_macros::Kept;
// The derive names this library, which it's used in too.
extern crate self as limoniter_kept;
use std::collections::{BTreeMap, VecDeque};

pub trait Kept: Sized {
    const SHAPE: u64;
    fn keep(&self, to: &mut Vec<u8>);
    /// One made of the bytes, which are left after it. None if there aren't enough or they make no sense, and always for
    /// one with a field that isn't kept.
    fn read(from: &mut &[u8]) -> Option<Self>;
    /// This one made what was kept. If it fails, it may be part of each.
    fn back(&mut self, from: &mut &[u8]) -> Option<()> {
        *self = Self::read(from)?;
        Some(())
    }
}

/// Two numbers made one, for `SHAPE`.
pub const fn mix(a: u64, b: u64) -> u64 {
    (a.rotate_left(5) ^ b).wrapping_mul(0x517C_C1B7_2722_0A95)
}

/// A name's number.
pub const fn name(text: &str) -> u64 {
    let bytes = text.as_bytes();
    let (mut all, mut n) = (0xCBF2_9CE4_8422_2325, 0);
    while n < bytes.len() {
        all = mix(all, bytes[n] as u64);
        n += 1;
    }
    all
}

/// The next so many bytes.
fn take<const N: usize>(from: &mut &[u8]) -> Option<[u8; N]> {
    let (first, rest) = from.split_first_chunk()?;
    *from = rest;
    Some(*first)
}

/// A count of things that each take a byte or more: one there can't be room for is wrong.
fn count(from: &mut &[u8]) -> Option<usize> {
    let count = usize::try_from(u64::read(from)?).ok()?;
    (count <= from.len()).then_some(count)
}

macro_rules! numbers {
    ($($kind:ident)*) => {$(
        impl Kept for $kind {
            const SHAPE: u64 = name(stringify!($kind));
            #[inline]
            fn keep(&self, to: &mut Vec<u8>) {
                to.extend_from_slice(&self.to_le_bytes());
            }
            #[inline]
            fn read(from: &mut &[u8]) -> Option<$kind> {
                take(from).map($kind::from_le_bytes)
            }
        }
    )*};
}
numbers!(u8 u16 u32 u64 u128 i8 i16 i32 i64 i128 f32 f64);

impl Kept for usize {
    const SHAPE: u64 = name("usize");
    fn keep(&self, to: &mut Vec<u8>) {
        (*self as u64).keep(to);
    }
    fn read(from: &mut &[u8]) -> Option<usize> {
        u64::read(from)?.try_into().ok()
    }
}

impl Kept for bool {
    const SHAPE: u64 = name("bool");
    fn keep(&self, to: &mut Vec<u8>) {
        to.push(u8::from(*self));
    }
    fn read(from: &mut &[u8]) -> Option<bool> {
        match take(from)? {
            [0] => Some(false),
            [1] => Some(true),
            _ => None,
        }
    }
}

impl Kept for String {
    const SHAPE: u64 = name("String");
    fn keep(&self, to: &mut Vec<u8>) {
        self.len().keep(to);
        to.extend_from_slice(self.as_bytes());
    }
    fn read(from: &mut &[u8]) -> Option<String> {
        String::from_utf8(Vec::read(from)?).ok()
    }
}

impl Kept for () {
    const SHAPE: u64 = 1;
    fn keep(&self, _: &mut Vec<u8>) {}
    fn read(_: &mut &[u8]) -> Option<()> {
        Some(())
    }
}

impl<T: Kept, const N: usize> Kept for [T; N] {
    const SHAPE: u64 = mix(T::SHAPE, N as u64);
    fn keep(&self, to: &mut Vec<u8>) {
        self.iter().for_each(|one| one.keep(to));
    }
    fn read(from: &mut &[u8]) -> Option<[T; N]> {
        (0..N).map(|_| T::read(from)).collect::<Option<Vec<T>>>()?.try_into().ok()
    }
    fn back(&mut self, from: &mut &[u8]) -> Option<()> {
        self.iter_mut().try_for_each(|one| one.back(from))
    }
}

impl<T: Kept> Kept for Vec<T> {
    const SHAPE: u64 = mix(T::SHAPE, name("Vec"));
    fn keep(&self, to: &mut Vec<u8>) {
        self.len().keep(to);
        to.reserve(self.len() * size_of::<T>());
        self.iter().for_each(|one| one.keep(to));
    }
    fn read(from: &mut &[u8]) -> Option<Vec<T>> {
        (0..count(from)?).map(|_| T::read(from)).collect()
    }
    fn back(&mut self, from: &mut &[u8]) -> Option<()> {
        let count = count(from)?;
        if count != self.len() {
            *self = (0..count).map(|_| T::read(from)).collect::<Option<_>>()?;
            return Some(());
        }
        self.iter_mut().try_for_each(|one| one.back(from))
    }
}

impl<T: Kept> Kept for VecDeque<T> {
    const SHAPE: u64 = mix(T::SHAPE, name("VecDeque"));
    fn keep(&self, to: &mut Vec<u8>) {
        self.len().keep(to);
        self.iter().for_each(|one| one.keep(to));
    }
    fn read(from: &mut &[u8]) -> Option<VecDeque<T>> {
        Vec::read(from).map(VecDeque::from)
    }
}

impl<K: Kept + Ord, V: Kept> Kept for BTreeMap<K, V> {
    const SHAPE: u64 = mix(K::SHAPE, mix(V::SHAPE, name("BTreeMap")));
    fn keep(&self, to: &mut Vec<u8>) {
        self.len().keep(to);
        for (key, value) in self {
            key.keep(to);
            value.keep(to);
        }
    }
    fn read(from: &mut &[u8]) -> Option<BTreeMap<K, V>> {
        (0..count(from)?).map(|_| Some((K::read(from)?, V::read(from)?))).collect()
    }
}

/// What's there in both is put back in place, so that it may have fields that aren't kept.
impl<T: Kept> Kept for Option<T> {
    const SHAPE: u64 = mix(T::SHAPE, name("Option"));
    fn keep(&self, to: &mut Vec<u8>) {
        self.is_some().keep(to);
        self.iter().for_each(|one| one.keep(to));
    }
    fn read(from: &mut &[u8]) -> Option<Option<T>> {
        Some(if bool::read(from)? { Some(T::read(from)?) } else { None })
    }
    fn back(&mut self, from: &mut &[u8]) -> Option<()> {
        match (bool::read(from)?, &mut *self) {
            (true, Some(one)) => one.back(from),
            (true, None) => {
                *self = Some(T::read(from)?);
                Some(())
            }
            (false, _) => {
                *self = None;
                Some(())
            }
        }
    }
}

impl<T: Kept> Kept for Box<T> {
    const SHAPE: u64 = T::SHAPE;
    fn keep(&self, to: &mut Vec<u8>) {
        (**self).keep(to);
    }
    fn read(from: &mut &[u8]) -> Option<Box<T>> {
        T::read(from).map(Box::new)
    }
    fn back(&mut self, from: &mut &[u8]) -> Option<()> {
        (**self).back(from)
    }
}

impl<T: Kept> Kept for std::ops::Range<T> {
    const SHAPE: u64 = mix(T::SHAPE, name("Range"));
    fn keep(&self, to: &mut Vec<u8>) {
        self.start.keep(to);
        self.end.keep(to);
    }
    fn read(from: &mut &[u8]) -> Option<Self> {
        Some(T::read(from)?..T::read(from)?)
    }
}

macro_rules! tuples {
    ($(($($part:ident $at:tt)*))*) => {$(
        impl<$($part: Kept),*> Kept for ($($part,)*) {
            const SHAPE: u64 = {
                let all = name("tuple");
                $(let all = mix(all, $part::SHAPE);)*
                all
            };
            fn keep(&self, to: &mut Vec<u8>) {
                $(self.$at.keep(to);)*
            }
            fn read(from: &mut &[u8]) -> Option<Self> {
                Some(($($part::read(from)?,)*))
            }
            fn back(&mut self, from: &mut &[u8]) -> Option<()> {
                $(self.$at.back(from)?;)*
                Some(())
            }
        }
    )*};
}
tuples!((A 0) (A 0 B 1) (A 0 B 1 C 2) (A 0 B 1 C 2 D 3) (A 0 B 1 C 2 D 3 E 4) (A 0 B 1 C 2 D 3 E 4 F 5));

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Kept, Clone, Debug, PartialEq)]
    enum Doing {
        Nothing,
        Moving(u16, Option<(u8, bool)>),
        Waiting { until: u64, what: [i8; 3] },
    }

    #[derive(Kept, Clone, Debug, PartialEq)]
    struct Chip {
        doing: Doing,
        memory: Vec<u16>,
        tracks: BTreeMap<usize, Vec<u16>>,
        rate: f64,
    }

    #[derive(Kept)]
    struct Machine {
        chips: [Chip; 2],
        #[kept(skip)]
        file: Box<dyn Fn() -> u8>,
        card: Option<Card>,
    }

    #[derive(Kept)]
    struct Card(u8, #[kept(skip)] &'static str);

    #[test]
    fn a_state_goes_back_and_leaves_what_isnt_kept() {
        let chip = |doing| Chip { doing, memory: vec![1, 2, 3], tracks: BTreeMap::from([(4, vec![5]), (6, vec![])]), rate: 0.1 };
        let chips = [chip(Doing::Moving(7, Some((8, true)))), chip(Doing::Waiting { until: 9, what: [-1, 0, 1] })];
        let was = Machine { chips: chips.clone(), file: Box::new(|| 1), card: Some(Card(3, "was")) };
        let mut bytes = Vec::new();
        was.keep(&mut bytes);
        let mut now = Machine { chips: [chip(Doing::Nothing), chip(Doing::Nothing)], file: Box::new(|| 2), card: Some(Card(0, "now")) };
        now.chips[0].memory.clear();
        let mut from = &bytes[..];
        now.back(&mut from).unwrap();
        assert!(from.is_empty() && now.chips == chips && (now.file)() == 2);
        assert!(now.card.as_ref().is_some_and(|card| card.0 == 3 && card.1 == "now"));
        // Cut short anywhere, it's refused.
        for length in 0..bytes.len() {
            assert!(now.back(&mut &bytes[..length]).is_none(), "{length}");
        }
        assert_ne!(Chip::SHAPE, Doing::SHAPE);
    }
}
