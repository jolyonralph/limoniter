//! The DSP3210's instructions back in AT&T's syntax, as `asm` takes them.

use crate::asm::{self, CONDITIONS, FUNCTIONS};

/// An instruction as it's written, at an address. None if it isn't one, or there's no way to write it that makes the
/// same again: that's checked, so whatever this gives assembles to the same word.
pub fn decode(word: u32, address: u32) -> Option<String> {
    let same = |text: &String| asm::word(text, address) == Some(word);
    written(word, address).into_iter().find(same)
}

/// A program's words, one to a line: labels where it jumps to, and `.word` for what isn't an instruction. It assembles
/// to the same again.
pub fn program(bytes: &[u8], origin: u32) -> String {
    let words: Vec<u32> = bytes.as_chunks::<4>().0.iter().map(|word| u32::from_be_bytes(*word)).collect();
    let inside = |to: u32| to.wrapping_sub(origin) / 4 < words.len() as u32 && to.wrapping_sub(origin).is_multiple_of(4);
    let places = || (origin..).step_by(4).zip(&words);
    let near = |word: u32, at: u32| crate::rules::Facts::of(word, at).target.filter(|to| inside(*to) && is_near(word));
    let mut labels: Vec<u32> = places().filter_map(|(at, word)| near(*word, at)).collect();
    labels.sort_unstable();
    labels.dedup();
    // What's written may itself be against the rules, and is what it is.
    let mut text = format!("    .late\n    .org {origin:#x}\n");
    for (at, word) in places() {
        if labels.binary_search(&at).is_ok() {
            text += &format!("L{at:X}:\n");
        }
        let line = decode(*word, at).unwrap_or_else(|| format!(".word {word:#010x}"));
        let line = match near(*word, at) {
            Some(to) => line.replace(&format!("{to:#x}"), &format!("L{to:X}")),
            None => line,
        };
        text += &format!("    {line}\n");
    }
    for byte in bytes.as_chunks::<4>().1 {
        text += &format!("    .byte {byte:#04x}\n");
    }
    text
}

fn is_near(word: u32) -> bool {
    matches!(word >> 26, 0x20 | 0x21 | 0x03 | 0x04) && word >> 16 & 31 == 15
}

pub(crate) fn register(code: u32) -> Option<String> {
    Some(match code {
        0..15 => format!("r{code}"),
        15 => "pc".into(),
        17..22 => format!("r{}", code - 2),
        24 => "r20".into(),
        25 => "sp".into(),
        26 => "evtp".into(),
        30 => "pcsh".into(),
        _ => return None,
    })
}
fn control(code: u32) -> Option<&'static str> {
    Some(match code {
        0 => "ps",
        8 => "emr",
        10 => "spc",
        12 => "pcw",
        14 => "dauc",
        15 => "ctr",
        _ => return None,
    })
}
fn condition(code: u32) -> Option<&'static str> {
    CONDITIONS.iter().find(|(_, c)| *c == code).map(|(name, _)| *name)
}
fn signed(n: u32) -> i32 {
    n as i16 as i32
}
/// Plus or minus a number, or nothing for 0.
fn more(n: u32) -> String {
    match signed(n) {
        0 => String::new(),
        n if n < 0 => format!(" - {:#x}", -n),
        n => format!(" + {n:#x}"),
    }
}
fn number(n: i32) -> String {
    if n < 0 { format!("-{:#x}", -(n as i64)) } else { format!("{n:#x}") }
}

/// The ways an instruction might be written, the likeliest first.
fn written(word: u32, address: u32) -> Vec<String> {
    let mut ways = Vec::new();
    let _ = ways_of(word, address, &mut ways);
    ways
}

fn ways_of(word: u32, address: u32, ways: &mut Vec<String>) -> Option<()> {
    let field = |low: u32| word >> low & 31;
    let low = word & 0xFFFF;
    let far = (word >> 21 & 0xFF) << 16 | low;
    let width = if word >> 31 != 0 { "" } else { "(short) " };
    let goes = |what: &str| -> Option<String> {
        Some(match field(16) {
            15 => format!("pc{what} {:#x}", address.wrapping_add(8).wrapping_add(signed(low) as u32)),
            0 => format!("{what} {}", number(signed(low))),
            b => format!("{what} {}{}", register(b)?, more(low)),
        })
    };
    match word >> 26 {
        0x20 if low == 0 && word >> 16 & 0x3FF == 0 => ways.push("nop".into()),
        // A jump that's never taken is more likely a number.
        0x20 if word >> 21 & 63 == 0 => return None,
        0x20 | 0x21 => {
            if word >> 21 & 63 == 1 {
                match field(16) {
                    30 => ways.push("ireturn".into()),
                    15 => ways.push(goes("goto")?),
                    b => {
                        if low == 0 && (17..22).contains(&b) {
                            ways.push(format!("return ({})", register(b)?));
                        }
                        ways.push(goes("goto")?);
                    }
                }
            }
            ways.push(format!("if({}) {}", condition(word >> 21 & 63)?, goes("goto")?));
        }
        0x03 => ways.push(format!("if({}-- >= 0) {}", register(field(21))?, goes("goto")?)),
        0x23 => {
            let count = if word >> 25 & 1 != 0 { register(field(0))? } else { (word & 0x7FF).to_string() };
            let k = word >> 11 & 127;
            ways.push(match word >> 23 & 3 {
                0 => format!("do {k}, {count}"),
                1 => format!("doblock {count}"),
                _ => format!("dolock {k}, {count}"),
            });
        }
        0x04 => ways.push(format!("{} ({})", goes("call")?, register(field(21))?)),
        0x24 => ways.push(format!("{} = {} <<| {low:#x}", register(field(21))?, register(field(16))?)),
        0x05 | 0x25 => {
            let (d, a, n) = (register(field(21))?, register(field(16))?, signed(low));
            if field(16) == 0 {
                ways.push(format!("{d} = {width}{}", number(n)));
            }
            if n == 0 {
                ways.push(format!("{d} = {width}{a}"));
            }
            ways.push(format!("{d} = {width}{a}{}", more(low)));
            ways.push(format!("{d} = {width}{a} + {}", number(n)));
        }
        0x06 | 0x26 => arithmetic(word, width, ways)?,
        0x07 | 0x27 => ways.push(data_move(word)?),
        0x28..0x30 if field(16) == 0 => ways.push(format!("goto {far:#x}")),
        0x30..0x38 => ways.push(format!("{} = (ushort24) {far:#x}", register(field(16))?)),
        0x38..0x40 => ways.push(format!("call {far:#x} ({})", register(field(16))?)),
        0x1E | 0x1F => {
            let name = FUNCTIONS.get(word as usize >> 23 & 15).filter(|name| !name.is_empty())?;
            ways.push(format!("{}{name}({})", into(word)?, dau(word >> 7 & 127)?));
        }
        0x08..=0x0E | 0x10..=0x15 | 0x18..=0x1D => {
            let (form, m) = (word >> 29, word >> 26 & 7);
            let (x, y) = (dau(word >> 14 & 127)?, dau(word >> 7 & 127)?);
            let (less, minus) = (if word >> 24 & 1 != 0 { "-" } else { "" }, word >> 23 & 1 != 0);
            let by = if minus { "-" } else { "+" };
            let tapped = form == 2 || form == 1 && m == 6;
            let y = if tapped { format!("({} = {y})", dau(word & 127)?) } else { y };
            let to = if tapped { format!("a{} = ", word >> 21 & 3) } else { into(word)? };
            let less_product = if minus { "-" } else { "" };
            ways.push(match (form, m) {
                (1, 0..4) => format!("{to}{less}{y} {by} a{m} * {x}"),
                (1, 4) => format!("{to}{less}{y}"),
                (1, _) => format!("{to}{less}{y} {by} {x}"),
                (_, 0..4) => format!("{to}{less}a{m} {by} {y} * {x}"),
                (_, 4) => format!("{to}{less_product}{y} * {x}"),
                _ => return None,
            });
        }
        _ => return None,
    }
    Some(())
}

/// What a DAU instruction gives its answer to.
fn into(word: u32) -> Option<String> {
    let n = word >> 21 & 3;
    Some(if word & 127 == 7 { format!("a{n} = ") } else { format!("{} = a{n} = ", dau(word & 127).filter(|z| z.starts_with('*'))?) })
}
fn dau(field: u32) -> Option<String> {
    let (p, i) = (field >> 3, field & 7);
    Some(match (p, i) {
        (0, 0..4) => format!("a{i}"),
        (0, _) | (15, _) => return None,
        (_, 0) => format!("*r{p}"),
        (_, 6) => format!("*r{p}--"),
        (_, 7) => format!("*r{p}++"),
        _ => format!("*r{p}++r{}", 14 + i),
    })
}

fn arithmetic(word: u32, width: &str, ways: &mut Vec<String>) -> Option<()> {
    let sign = ["+", "<<", "", "#", "-", "", "&~", "-", "^", ">>>", "|", "<<<", ">>", "$>>", "&", "&"][word as usize >> 21 & 15];
    let (f, d) = (word >> 21 & 15, word >> 16 & 31);
    if word >> 25 & 1 != 0 {
        let (d, n) = (register(d)?, signed(word & 0xFFFF));
        let n = if matches!(f, 6 | 8 | 10 | 14 | 15) && n >= 0 { format!("{n:#x}") } else { number(n) };
        ways.push(match f {
            7 | 15 => format!("{width}{d} {sign} {n}"),
            2 => format!("{d} = {width}{n} - {d}"),
            _ => format!("{d} = {width}{d} {sign} {n}"),
        });
        return Some(());
    }
    let (a, b) = (word >> 11 & 31, word & 31);
    let when = match word >> 5 & 63 {
        1 => String::new(),
        code => format!("if({}) ", condition(code)?),
    };
    let first = register(a)?;
    if f == 7 || f == 15 {
        ways.push(format!("{when}{width}{first} {sign} {}", register(b)?));
        return Some(());
    }
    let to = format!("{when}{} = {width}", register(d)?);
    match (f, b) {
        (0, 0) => ways.push(format!("{to}{first}")),
        (0, 23) => ways.extend([format!("{to}{first}++"), format!("{to}{first} + 1")]),
        (0, 22) => ways.push(format!("{to}{first}--")),
        (13, 23) => ways.push(format!("{to}{first} / 2")),
        (_, 23) => ways.push(format!("{to}{first} {sign} 1")),
        (0, b) if a == b => ways.push(format!("{to}{first} * 2")),
        (9 | 11, b) if a == b => ways.push(format!("{to}{first} {sign} 1")),
        (4, _) if a == 0 => ways.push(format!("{to}-{}", register(b)?)),
        _ => {}
    }
    ways.push(format!("{to}{first} {sign} {}", register(b)?));
    Some(())
}

fn data_move(word: u32) -> Option<String> {
    let (w, out, h) = (word >> 21 & 7, word >> 24 & 1 != 0, word >> 16 & 31);
    let long = word >> 31 != 0;
    let chip = long && word >> 25 & 1 != 0;
    let size = match (w, out) {
        (0, _) => "(byte) ",
        (1, _) => "(char) ",
        (2, false) => "(ushort) ",
        (2, true) | (3, false) => "(short) ",
        (4, _) => "(hbyte) ",
        (7, _) => "",
        _ => return None,
    };
    let with = if chip { control(h)?.to_string() } else { register(h)? };
    // The chip's own registers have a size of theirs unless it's said.
    let own = |code: u32| if w == 7 { "(long) " } else if w == 0 && code >= 14 { "" } else { size };
    if long && !chip && word >> 10 & 1 != 0 {
        let code = word & 31;
        return Some(match (code, out, w, h) {
            (10, true, 7, 0) => "waiti".into(),
            (10, true, 0, 0) => "sftrst".into(),
            (_, true, ..) => format!("{} = {}{with}", control(code)?, own(code)),
            _ => format!("{with} = {}{}", own(code), control(code)?),
        });
    }
    let place = if long {
        let p = register(word >> 11 & 31)?;
        match word & 31 {
            0 => format!("*{p}"),
            22 => format!("*{p}--"),
            23 => format!("*{p}++"),
            i => format!("*{p}++{}", register(i)?),
        }
    } else {
        format!("*{:#x}", word & 0xFFFF)
    };
    let size = if chip { own(h) } else { size };
    Some(if out { format!("{place} = {size}{with}") } else { format!("{with} = {size}{place}") })
}
