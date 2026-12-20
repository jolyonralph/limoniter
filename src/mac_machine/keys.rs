//! The Mac's keys by its "virtual" codes, which every keyboard it has had gives the same key (Inside Macintosh volume V), and the
//! ones that type each character on an American keyboard.

pub const RETURN: u8 = 0x24;
pub const TAB: u8 = 0x30;
pub const SPACE: u8 = 0x31;
pub const BACKSPACE: u8 = 0x33;
pub const COMMAND: u8 = 0x37;
pub const SHIFT: u8 = 0x38;
pub const CAPS_LOCK: u8 = 0x39;
pub const OPTION: u8 = 0x3A;
pub const CLEAR: u8 = 0x47;
pub const ENTER: u8 = 0x4C;
pub const LEFT: u8 = 0x46;
pub const RIGHT: u8 = 0x42;
pub const DOWN: u8 = 0x48;
pub const UP: u8 = 0x4D;

/// The plain characters and the shifted ones, in the order of the codes; a space where the code types neither.
const PLAIN: &str = "asdfhgzxcv bqweryt123465=97-80]ou[ip lj'k;\\,/nm. ";
const SHIFTED: &str = "ASDFHGZXCV BQWERYT!@#$^%+(&_*)}OU{IP LJ\"K:|<?NM> ";

/// The key that types a character, and whether Shift goes with it.
pub fn key_for(c: char) -> Option<(u8, bool)> {
    match c {
        ' ' => return Some((SPACE, false)),
        '\n' | '\r' => return Some((RETURN, false)),
        '\t' => return Some((TAB, false)),
        '`' => return Some((0x32, false)),
        '~' => return Some((0x32, true)),
        _ => {}
    }
    let at = |row: &str| row.chars().position(|k| k == c).map(|n| n as u8);
    at(PLAIN).map(|key| (key, false)).or_else(|| at(SHIFTED).map(|key| (key, true)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn characters_are_on_their_keys() {
        for (c, key) in [('a', 0x00), ('b', 0x0B), ('q', 0x0C), ('1', 0x12), ('=', 0x18), ('-', 0x1B), ('0', 0x1D), ('[', 0x21), ('p', 0x23), ('l', 0x25), ('\'', 0x27), (';', 0x29), ('\\', 0x2A), ('/', 0x2C), ('.', 0x2F)] {
            assert_eq!(key_for(c), Some((key, false)), "{c}");
        }
        assert_eq!((key_for('?'), key_for('"'), key_for('\u{20AC}')), (Some((0x2C, true)), Some((0x27, true)), None));
        assert_eq!(PLAIN.len(), SHIFTED.len());
    }
}
