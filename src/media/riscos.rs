//! How RISC OS says what a file is: not by its name's ending but by a type, three hexadecimal digits kept with the
//! file, and the date beside it. Both live in the load and execution addresses an older Acorn kept: when the load
//! address's top twelve bits are all set, the next twelve are the type and the last eight, with the execution
//! address, are the date in hundredths of a second since the start of 1900.
//!
//! On a disk that can't keep those, Acorn's emulators and archivers put them on the end of the name: `Prog,ffb` for
//! a typed file, or `Code,00008000-00008000` for one with plain addresses. Zip archives made on RISC OS keep them
//! in a field of their own beside each file.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The seconds from the start of 1900 to the start of 1970, which is where a PC's dates are counted from.
const TO_1970: u64 = 25_567 * 86_400;

/// A RISC OS file's load and execution addresses, which hold its type and date if it has them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Filed {
    pub load: u32,
    pub exec: u32,
}

impl Filed {
    /// The addresses that say a type and a date.
    pub fn typed(kind: u32, when: SystemTime) -> Self {
        let centiseconds = when.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64 / 10) + TO_1970 * 100;
        Self { load: 0xFFF0_0000 | (kind & 0xFFF) << 8 | (centiseconds >> 32) as u32 & 0xFF, exec: centiseconds as u32 }
    }

    /// The file's type, or None if these are plain addresses.
    pub fn kind(self) -> Option<u32> {
        (self.load >> 20 == 0xFFF).then_some(self.load >> 8 & 0xFFF)
    }

    /// The file's date as RISC OS counts it, if it has one.
    fn stamp(self) -> Option<u64> {
        self.kind().map(|_| u64::from(self.load & 0xFF) << 32 | u64::from(self.exec))
    }

    /// The file's date as the PC counts it. None for a file with no date, or one from before 1970.
    pub fn when(self) -> Option<SystemTime> {
        let centiseconds = self.stamp()?.checked_sub(TO_1970 * 100)?;
        Some(UNIX_EPOCH + Duration::from_millis(centiseconds * 10))
    }

    /// The same date with another type.
    pub fn with_kind(self, kind: u32) -> Self {
        Self { load: 0xFFF0_0000 | (kind & 0xFFF) << 8 | self.load & 0xFF, exec: self.exec }
    }

    /// What goes on the end of a name to keep this on a disk that has no place for it.
    pub fn suffix(self) -> String {
        match self.kind() {
            Some(kind) => format!(",{kind:03x}"),
            None => format!(",{:08x}-{:08x}", self.load, self.exec),
        }
    }
}

/// What the end of a name says a file is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Suffix {
    Type(u32),
    Addresses(Filed),
}

/// A name without what RISC OS's emulators put on its end, and what that said.
pub fn split_name(name: &str) -> Option<(&str, Suffix)> {
    let (stem, end) = name.rsplit_once(',')?;
    if stem.is_empty() || !end.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
        return None;
    }
    let hex = |text: &str| u32::from_str_radix(text, 16).ok();
    match end.len() {
        3 => Some((stem, Suffix::Type(hex(end)?))),
        _ => {
            let (load, exec) = end.split_once('-')?;
            ((1..=8).contains(&load.len()) && (1..=8).contains(&exec.len())).then_some(())?;
            Some((stem, Suffix::Addresses(Filed { load: hex(load)?, exec: hex(exec)? })))
        }
    }
}

/// The civil date of a RISC OS time stamp: centiseconds since the start of 1900.
pub fn date(centiseconds: u64) -> String {
    let seconds = centiseconds / 100;
    let days = (seconds / 86_400) as i64 - 25_567;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    let time = seconds % 86_400;
    format!("{year}-{month:02}-{day:02} {:02}:{:02}:{:02}", time / 3600, time / 60 % 60, time % 60)
}

/// The file types Limoniter knows: their names, as the Filer shows them, and an ending where it has a use for one.
const TYPES: &[(u32, &str, Option<&str>)] = &[
    (0xFFF, "Text", Some("txt")),
    (0xFFE, "Command", Some("txt")),
    (0xFFD, "Data", None),
    (0xFFC, "Utility", None),
    (0xFFB, "BASIC", Some("bbc")),
    (0xFFA, "Module", None),
    (0xFF9, "Sprite", Some("ff9")),
    (0xFF8, "Absolute", None),
    (0xFF7, "BBC font", None),
    (0xFF6, "Font", None),
    (0xFF5, "PostScript", Some("ps")),
    (0xFF4, "Printout", None),
    (0xFF2, "Config", None),
    (0xFF0, "TIFF", Some("tif")),
    (0xFED, "Palette", None),
    (0xFEC, "Template", None),
    (0xFEB, "Obey", Some("obey")),
    (0xFE6, "UNIX executable", None),
    (0xFE4, "DOS", None),
    (0xFDC, "Soft link", None),
    (0xFD7, "TaskObey", Some("obey")),
    (0xFCA, "Squash", None),
    (0xFAF, "HTML", Some("html")),
    (0xF89, "GZip", None),
    (0xDFE, "CSV", Some("csv")),
    (0xDDC, "Archive (Spark)", None),
    (0xC85, "JPEG", Some("jpg")),
    (0xB60, "PNG", Some("png")),
    (0xAFF, "DrawFile", None),
    (0xA91, "Zip", Some("zip")),
    (0x69C, "BMP", Some("bmp")),
    (0x695, "GIF", Some("gif")),
    (0x3FB, "ArcFS", None),
];

/// The kind a directory whose name starts with `!` is listed as.
pub const APPLICATION: &str = "Application";

/// A type's name, and the ending a file of it is opened under, if any.
pub fn file_type(kind: u32) -> (String, Option<&'static str>) {
    match TYPES.iter().find(|(number, ..)| *number == kind) {
        Some((_, name, ending)) => (name.to_string(), *ending),
        None => (format!("Type &{kind:03X}"), None),
    }
}

/// The type a name from `file_type` stands for.
pub fn type_named(name: &str) -> Option<u32> {
    match name.strip_prefix("Type &") {
        Some(number) => u32::from_str_radix(number, 16).ok().filter(|n| *n <= 0xFFF),
        None => TYPES.iter().find(|(_, known, _)| *known == name).map(|(number, ..)| *number),
    }
}

/// The name to open a file under that was kept as `Prog,ffb`: its type's ending is put after it, so it's read as
/// what it is. None for a name with no type on its end, or a type Limoniter has no ending for.
pub fn open_name(name: &str) -> Option<String> {
    let (stem, Suffix::Type(kind)) = split_name(name)? else {
        return None;
    };
    file_type(kind).1.map(|ending| format!("{stem}.{ending}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn types_and_dates_go_in_the_addresses_and_come_out_again() {
        let when = UNIX_EPOCH + Duration::from_secs(760_000_000);
        let filed = Filed::typed(0xFFB, when);
        assert_eq!((filed.kind(), filed.when()), (Some(0xFFB), Some(when)));
        assert_eq!(date(filed.stamp().unwrap()), "1994-01-31 07:06:40");
        assert_eq!(filed.with_kind(0xFFF).suffix(), ",fff");
        assert_eq!(Filed { load: 0x8000, exec: 0x8004 }.suffix(), ",00008000-00008004");
        assert_eq!(Filed { load: 0x8000, exec: 0x8004 }.when(), None);
    }

    #[test]
    fn names_give_up_the_type_on_their_end() {
        assert_eq!(split_name("!Run,feb"), Some(("!Run", Suffix::Type(0xFEB))));
        assert_eq!(split_name("Code,8000-8000"), Some(("Code", Suffix::Addresses(Filed { load: 0x8000, exec: 0x8000 }))));
        for plain in ["Letter", "Smith,Bob", "a,b", ",ffb", "one,12345", "x,-8000", "x,123456789-0"] {
            assert_eq!(split_name(plain), None, "{plain}");
        }
        assert_eq!(open_name("Prog,ffb").as_deref(), Some("Prog.bbc"));
        assert_eq!(open_name("Prog,ff8"), None);
        assert!(TYPES.iter().all(|(number, name, _)| type_named(name) == Some(*number)));
        assert_eq!(type_named("Type &ABC"), Some(0xABC));
    }
}
