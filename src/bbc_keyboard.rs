//! The BBC Micro's keyboard: its matrix of ten columns and eight rows (the keys' internal numbers, row times 16
//! plus column, are the ones INKEY's negative numbers count), the PC's keys laid on it where they sit, and the
//! keys pressed to type each character. The Master's is the same, less its keypad.
//!
//! The matrix is the BBC Micro Advanced User Guide's table of internal key numbers (Appendix J), and the
//! characters each key types its keyboard's legends.

/// A key on the BBC's keyboard: its row (high four bits) and column (low four bits).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Key(pub u8);

pub const SHIFT: Key = Key(0x00);
pub const CTRL: Key = Key(0x01);
#[cfg(test)]
pub const RETURN: Key = Key(0x49);

impl Key {
    pub fn row(self) -> u8 {
        self.0 >> 4
    }

    pub fn column(self) -> u8 {
        self.0 & 0x0F
    }
}

/// Every key: its name and what it types, unshifted and shifted (None for the keys that don't type).
const KEYS: &[(u8, &str, Option<(char, char)>)] = &[
    (0x00, "SHIFT", None),
    (0x01, "CTRL", None),
    (0x10, "Q", Some(('Q', 'q'))),
    (0x11, "3", Some(('3', '#'))),
    (0x12, "4", Some(('4', '$'))),
    (0x13, "5", Some(('5', '%'))),
    (0x14, "f4", None),
    (0x15, "8", Some(('8', '('))),
    (0x16, "f7", None),
    (0x17, "-", Some(('-', '='))),
    (0x18, "^", Some(('^', '~'))),
    (0x19, "LEFT", None),
    (0x20, "f0", None),
    (0x21, "W", Some(('W', 'w'))),
    (0x22, "E", Some(('E', 'e'))),
    (0x23, "T", Some(('T', 't'))),
    (0x24, "7", Some(('7', '\''))),
    (0x25, "I", Some(('I', 'i'))),
    (0x26, "9", Some(('9', ')'))),
    (0x27, "0", Some(('0', '0'))),
    (0x28, "_", Some(('_', '\u{A3}'))),
    (0x29, "DOWN", None),
    (0x30, "1", Some(('1', '!'))),
    (0x31, "2", Some(('2', '"'))),
    (0x32, "D", Some(('D', 'd'))),
    (0x33, "R", Some(('R', 'r'))),
    (0x34, "6", Some(('6', '&'))),
    (0x35, "U", Some(('U', 'u'))),
    (0x36, "O", Some(('O', 'o'))),
    (0x37, "P", Some(('P', 'p'))),
    (0x38, "[", Some(('[', '{'))),
    (0x39, "UP", None),
    (0x40, "CAPS LOCK", None),
    (0x41, "A", Some(('A', 'a'))),
    (0x42, "X", Some(('X', 'x'))),
    (0x43, "F", Some(('F', 'f'))),
    (0x44, "Y", Some(('Y', 'y'))),
    (0x45, "J", Some(('J', 'j'))),
    (0x46, "K", Some(('K', 'k'))),
    (0x47, "@", Some(('@', '@'))),
    (0x48, ":", Some((':', '*'))),
    (0x49, "RETURN", Some(('\n', '\n'))),
    (0x50, "SHIFT LOCK", None),
    (0x51, "S", Some(('S', 's'))),
    (0x52, "C", Some(('C', 'c'))),
    (0x53, "G", Some(('G', 'g'))),
    (0x54, "H", Some(('H', 'h'))),
    (0x55, "N", Some(('N', 'n'))),
    (0x56, "L", Some(('L', 'l'))),
    (0x57, ";", Some((';', '+'))),
    (0x58, "]", Some((']', '}'))),
    (0x59, "DELETE", None),
    (0x60, "TAB", None),
    (0x61, "Z", Some(('Z', 'z'))),
    (0x62, "SPACE", Some((' ', ' '))),
    (0x63, "V", Some(('V', 'v'))),
    (0x64, "B", Some(('B', 'b'))),
    (0x65, "M", Some(('M', 'm'))),
    (0x66, ",", Some((',', '<'))),
    (0x67, ".", Some(('.', '>'))),
    (0x68, "/", Some(('/', '?'))),
    (0x69, "COPY", None),
    (0x70, "ESCAPE", None),
    (0x71, "f1", None),
    (0x72, "f2", None),
    (0x73, "f3", None),
    (0x74, "f5", None),
    (0x75, "f6", None),
    (0x76, "f8", None),
    (0x77, "f9", None),
    (0x78, "\\", Some(('\\', '|'))),
    (0x79, "RIGHT", None),
];

/// A key by its name: a letter or digit, a sign, or SHIFT, RETURN, f0 and the like.
pub fn named(name: &str) -> Option<Key> {
    KEYS.iter().find(|(_, n, _)| n.eq_ignore_ascii_case(name)).map(|(k, ..)| Key(*k))
}

/// The keys to press together to type a character, with CAPS LOCK on or off: letters come out as capitals with
/// it on, and SHIFT gives the other case.
pub fn keys_for(c: char, caps_lock: bool) -> Option<Vec<Key>> {
    if c.is_ascii_alphabetic() {
        let key = named(&c.to_ascii_uppercase().to_string())?;
        let shifted = c.is_ascii_lowercase() == caps_lock;
        return Some(if shifted { vec![SHIFT, key] } else { vec![key] });
    }
    let c = if c == '\r' { '\n' } else { c };
    if c == '\u{1B}' {
        return named("ESCAPE").map(|k| vec![k]);
    }
    if c == '\u{8}' || c == '\u{7F}' {
        return named("DELETE").map(|k| vec![k]);
    }
    // A sign: the key that types it plainly, else the one that types it with SHIFT.
    KEYS.iter().find_map(|(k, _, types)| types.filter(|(plain, _)| *plain == c).map(|_| vec![Key(*k)])).or_else(|| KEYS.iter().find_map(|(k, _, types)| types.filter(|(_, shifted)| *shifted == c).map(|_| vec![SHIFT, Key(*k)])))
}

/// The BBC key in the place a PC key is (by where it sits on a UK or US keyboard, so the keys games use are
/// where they were): the letters and digits, the signs beside them, the arrows as the cursor keys, F1 to F9
/// as f1 to f9 and F10 as f0, End as COPY, Backspace as DELETE.
pub fn for_pc_key(key: eframe::egui::Key) -> Option<Key> {
    use eframe::egui::Key as K;
    let name = match key {
        K::Escape => "ESCAPE",
        K::Tab => "TAB",
        K::Enter => "RETURN",
        K::Space => "SPACE",
        K::Backspace | K::Delete => "DELETE",
        K::End => "COPY",
        K::ArrowLeft => "LEFT",
        K::ArrowRight => "RIGHT",
        K::ArrowUp => "UP",
        K::ArrowDown => "DOWN",
        K::F1 => "f1",
        K::F2 => "f2",
        K::F3 => "f3",
        K::F4 => "f4",
        K::F5 => "f5",
        K::F6 => "f6",
        K::F7 => "f7",
        K::F8 => "f8",
        K::F9 => "f9",
        K::F10 => "f0",
        // The signs, as the BBC's keys lie where the PC's are.
        K::Minus => "-",
        K::Equals | K::Plus => "^",
        K::Backtick => "_",
        K::OpenBracket => "@",
        K::CloseBracket => "[",
        K::Semicolon => ";",
        K::Quote => ":",
        K::Backslash | K::Pipe => "]",
        K::Comma => ",",
        K::Period => ".",
        K::Slash => "/",
        _ => {
            let name = key.name();
            return (name.len() == 1 && name.chars().all(|c| c.is_ascii_alphanumeric())).then(|| named(name)).flatten();
        }
    };
    named(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_where_the_advanced_user_guide_puts_them() {
        // INKEY-1 is SHIFT, INKEY-74 RETURN, INKEY-99 SPACE, INKEY-113 ESCAPE: internal numbers 0, &49, &62, &70.
        assert_eq!(named("SHIFT"), Some(Key(0)));
        assert_eq!(named("RETURN"), Some(RETURN));
        assert_eq!(named("space"), Some(Key(0x62)));
        assert_eq!(named("ESCAPE").map(|k| (k.row(), k.column())), Some((7, 0)));
        assert_eq!(named("Z"), Some(Key(0x61)));
        // Every key's place is in the matrix: rows 0 to 7, columns 0 to 9.
        assert!(KEYS.iter().all(|(k, ..)| k >> 4 < 8 && k & 0x0F < 10));
    }

    #[test]
    fn characters_are_typed_with_the_keys_that_make_them() {
        assert_eq!(keys_for('A', true), Some(vec![named("A").unwrap()]));
        assert_eq!(keys_for('a', true), Some(vec![SHIFT, named("A").unwrap()]), "lower case needs SHIFT with CAPS LOCK on");
        assert_eq!(keys_for('a', false), Some(vec![named("A").unwrap()]));
        assert_eq!(keys_for('"', true), Some(vec![SHIFT, named("2").unwrap()]));
        assert_eq!(keys_for('*', true), Some(vec![SHIFT, named(":").unwrap()]));
        assert_eq!(keys_for('\n', true), Some(vec![RETURN]));
        assert_eq!(keys_for('0', true), Some(vec![named("0").unwrap()]));
        assert_eq!(keys_for('\u{A3}', true), Some(vec![SHIFT, named("_").unwrap()]));
        assert!(keys_for('\u{263A}', true).is_none());
    }

    #[test]
    fn pc_keys_land_where_they_sit() {
        assert_eq!(for_pc_key(eframe::egui::Key::Z), named("Z"));
        assert_eq!(for_pc_key(eframe::egui::Key::Num5), named("5"));
        assert_eq!(for_pc_key(eframe::egui::Key::Quote), named(":"));
        assert_eq!(for_pc_key(eframe::egui::Key::F10), named("f0"));
        assert_eq!(for_pc_key(eframe::egui::Key::Backspace), named("DELETE"));
        assert_eq!(for_pc_key(eframe::egui::Key::Home), None);
    }
}
