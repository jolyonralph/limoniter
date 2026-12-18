//! Sideways ROMs for the BBC Micro, the Master and the Electron: the header the MOS looks for, a check of it that
//! says what is wrong, the 16K (or 8K) image F9 makes from source, and what File properties says about a `.rom`.
//!
//! The header is Acorn's (the BBC Microcomputer User Guide, "Sideways ROMs", and the Advanced User Guide): a
//! language entry (JMP, or three zeros) at 0, a service entry (JMP) at 3, the type byte at 6 (bit 7 service entry,
//! bit 6 language, bit 5 wants relocating, bit 4 a second processor's, bits 0 to 3 the language's kind), the offset
//! of the copyright string at 7 (it points at the zero before "(C)"), the binary version at 8, then the title, a zero,
//! a version text if there is one, and a zero and "(C)" and the copyright.

use crate::i18n::{tf, tr};

/// A slot holds 16K; an 8K ROM is read twice over, as the real machines map it.
pub const SLOT: usize = 16384;
/// The address a sideways ROM is assembled at.
pub const ADDRESS: i64 = 0x8000;

/// What a ROM's header says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    pub title: String,
    /// The text after the title's zero, if there is one ("1.00").
    pub version_text: String,
    pub version: u8,
    pub copyright: String,
    pub rom_type: u8,
    pub language_entry: Option<u16>,
    pub service_entry: Option<u16>,
}

impl Header {
    /// The kind of ROM the type byte says, in words.
    pub fn kind(&self) -> String {
        let mut kinds = Vec::new();
        if self.rom_type & 0x80 != 0 {
            kinds.push(tr("service ROM"));
        }
        if self.rom_type & 0x40 != 0 {
            kinds.push(tr("language ROM"));
        }
        if self.rom_type & 0x20 != 0 {
            kinds.push(tr("wants its code relocated"));
        }
        if self.rom_type & 0x10 != 0 {
            kinds.push(tr("for a second processor"));
        }
        kinds.join(", ")
    }
}

fn text_at(bytes: &[u8], at: usize) -> String {
    bytes.get(at..).unwrap_or_default().iter().take_while(|b| **b != 0).map(|b| if (32..127).contains(b) { char::from(*b) } else { '?' }).collect()
}

fn entry(bytes: &[u8], at: usize) -> Option<u16> {
    (bytes.get(at) == Some(&0x4C)).then(|| u16::from_le_bytes([bytes.get(at + 1).copied().unwrap_or(0), bytes.get(at + 2).copied().unwrap_or(0)]))
}

/// Everything wrong with a ROM's header or size, in words; empty if it is a ROM the MOS will take.
pub fn problems(bytes: &[u8]) -> Vec<String> {
    let mut found = Vec::new();
    if bytes.len() > SLOT {
        found.push(tf!("A sideways ROM holds 16K (16,384 bytes), and this is {} bytes.", bytes.len()));
    }
    if bytes.len() < 16 {
        found.push(tr("A sideways ROM starts with its header: the language entry, service entry, type byte, copyright offset, version and title.").into());
        return found;
    }
    let kind = bytes[6];
    if kind & 0xC0 == 0 {
        found.push(tf!("The type byte (the seventh byte, &{kind:02X}) has neither bit 7 (a service entry) nor bit 6 (a language) set, so the MOS leaves the ROM alone."));
    }
    if kind & 0x40 != 0 && entry(bytes, 0).is_none() {
        found.push(tr("The type byte says this is a language ROM, so the first three bytes have to be a JMP (&4C) to its language entry.").into());
    }
    if kind & 0x40 == 0 && bytes[..3] != [0, 0, 0] && entry(bytes, 0).is_none() {
        found.push(tr("The first three bytes are the language entry: a JMP (&4C), or three zeros for a ROM that has none.").into());
    }
    if kind & 0x80 != 0 && entry(bytes, 3).is_none() {
        found.push(tr("The type byte says there is a service entry, so bytes 3 to 5 have to be a JMP (&4C) to it.").into());
    }
    let copyright = usize::from(bytes[7]);
    if bytes.get(copyright..copyright + 4) != Some(&[0, b'(', b'C', b')'][..]) {
        found.push(tf!("The copyright offset (the eighth byte, &{copyright:02X}) has to point at the zero before \"(C)\": the MOS only takes a ROM with a copyright string."));
    }
    if !(32..127).contains(&bytes[9]) {
        found.push(tr("The title starts at the tenth byte, and should be text.").into());
    }
    found
}

/// The header of a ROM that has a right one.
pub fn read(bytes: &[u8]) -> Option<Header> {
    if !problems(bytes).is_empty() {
        return None;
    }
    let title = text_at(bytes, 9);
    let after = 9 + title.len() + 1;
    let copyright_at = usize::from(bytes[7]);
    let version_text = if after < copyright_at { text_at(bytes, after) } else { String::new() };
    Some(Header {
        title,
        version_text,
        version: bytes[8],
        copyright: text_at(bytes, copyright_at + 1),
        rom_type: bytes[6],
        language_entry: entry(bytes, 0),
        service_entry: entry(bytes, 3),
    })
}

/// Whether this is a sideways ROM, from its header.
pub fn is_rom(bytes: &[u8]) -> bool {
    read(bytes).is_some()
}

/// The image to put in a slot: the ROM, checked, padded with &FF (an erased chip) to 8K if it fits, else to 16K.
pub fn image(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let found = problems(bytes);
    if !found.is_empty() {
        return Err(found.join(" "));
    }
    let mut image = bytes.to_vec();
    image.resize(if bytes.len() <= SLOT / 2 { SLOT / 2 } else { SLOT }, 0xFF);
    Ok(image)
}

/// What File properties shows for a sideways ROM.
pub fn report(path: &std::path::Path, name: &str) -> Option<crate::image_meta::Report> {
    if !name.to_ascii_lowercase().ends_with(".rom") || std::fs::metadata(path).ok()?.len() > SLOT as u64 {
        return None;
    }
    report_for(&std::fs::read(path).ok()?)
}

fn report_for(bytes: &[u8]) -> Option<crate::image_meta::Report> {
    let header = read(bytes)?;
    let address = |entry: Option<u16>| entry.map_or_else(|| tr("none").to_string(), |a| format!("&{a:04X}"));
    let mut summary = vec![
        (tr("Format").to_string(), tr("BBC Micro, Master and Electron sideways ROM").to_string()),
        (tr("Title").to_string(), header.title.clone()),
        (tr("Version").to_string(), if header.version_text.is_empty() { format!("{}", header.version) } else { format!("{} ({})", header.version_text, header.version) }),
        (tr("Copyright").to_string(), header.copyright.clone()),
        (tr("Size").to_string(), tf!("{} bytes", bytes.len())),
    ];
    let mut rows = summary.clone();
    rows.push((tr("Type byte").to_string(), format!("&{:02X}: {}", header.rom_type, header.kind())));
    rows.push((tr("Language entry").to_string(), address(header.language_entry)));
    rows.push((tr("Service entry").to_string(), address(header.service_entry)));
    summary.truncate(4);
    Some(crate::image_meta::Report { summary, sections: vec![crate::image_meta::Section { title: tr("Sideways ROM").to_string(), rows, tables: Vec::new() }], ..Default::default() })
}

/// A starter: a service ROM with a *HELLO command and a line in *HELP, in BeebAsm's dialect.
pub const STARTER: &str = "; A sideways ROM for the BBC Micro, the Master and the Electron (6502).
; Press F9: Limoniter makes the 16K image, checks its header, plugs it into a free slot of the built-in machine
; and types *HELP, so you can then try *HELLO at the prompt.
; machine: bbc

OSASCI = &FFE3

ORG &8000
GUARD &C000

.language_entry
  EQUB 0, 0, 0                         ; no language: this ROM only adds commands
.service_entry_jump
  JMP service                          ; the MOS calls here with a service number in A
  EQUB &82                             ; type: bit 7 a service entry, bits 0 to 3 for 6502 code
  EQUB copyright - &8000               ; where the copyright string's zero is
  EQUB 1                               ; binary version
.title
  EQUS \"Hello ROM\" : EQUB 0
  EQUS \"1.00\"
.copyright
  EQUB 0 : EQUS \"(C)2026 Your Name\" : EQUB 0

.service
  PHA : TXA : PHA : TYA : PHA          ; keep A, X and Y for the ROMs after this one
  TSX : LDA &0103,X                    ; the service number, as it was
  CMP #4 : BEQ command                 ; 4: a * command nobody has taken
  CMP #9 : BEQ help                    ; 9: *HELP
.pass_on
  PLA : TAY : PLA : TAX : PLA
  RTS

.help
  LDX #0
.help_loop
  LDA help_text,X : BEQ pass_on
  JSR OSASCI : INX : BNE help_loop
  BEQ pass_on

.command
  LDX #0
.compare
  LDA (&F2),Y                          ; the command line, from the letter Y points at
  AND #&DF                             ; upper case
  CMP name,X : BNE pass_on
  INY : INX : CPX #5 : BNE compare
  LDA (&F2),Y : AND #&DF               ; HELLO and no more letters after it
  CMP #&41 : BCC found
  CMP #&5B : BCC pass_on
.found
  LDX #0
.say
  LDA message,X : BEQ done
  JSR OSASCI : INX : BNE say
.done
  PLA : TAY : PLA : TAX : PLA
  LDA #0                               ; A = 0 tells the MOS the command was ours
  RTS

.name
  EQUS \"HELLO\"
.message
  EQUS \"Hello from a sideways ROM!\", 13, 0
.help_text
  EQUS 13, \"Hello ROM 1.00\", 13, \"  HELLO\", 13, 0
";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assemblers::assemble_own;
    use crate::assemblers::Cpu;
    use std::path::Path;

    fn starter_image() -> Vec<u8> {
        let assembled = assemble_own(Cpu::M6502, Path::new("hello.asm"), STARTER);
        assert!(assembled.assembly.problems.is_empty(), "{:?}", assembled.assembly.problems);
        let (low, high) = (assembled.assembly.lowest().unwrap(), assembled.assembly.highest().unwrap());
        assert_eq!(low, ADDRESS);
        assembled.assembly.image(low, high)
    }

    #[test]
    fn the_starter_makes_a_rom_with_a_right_header() {
        let rom = starter_image();
        assert_eq!(problems(&rom), Vec::<String>::new());
        let header = read(&rom).unwrap();
        assert_eq!((header.title.as_str(), header.version_text.as_str(), header.version), ("Hello ROM", "1.00", 1));
        assert_eq!(header.copyright, "(C)2026 Your Name");
    }

    #[test]
    fn the_image_is_padded_to_a_slot() {
        let rom = starter_image();
        let made = image(&rom).unwrap();
        assert_eq!(made.len(), SLOT / 2);
        assert_eq!(made[..rom.len()], rom[..]);
        assert!(made[rom.len()..].iter().all(|b| *b == 0xFF));
        let mut big = rom.clone();
        big.resize(9000, 0);
        assert_eq!(image(&big).unwrap().len(), SLOT);
        big.resize(SLOT + 1, 0);
        assert!(image(&big).is_err());
    }

    #[test]
    fn each_fault_in_the_header_is_named() {
        let rom = starter_image();
        let says = |edit: &dyn Fn(&mut Vec<u8>), word: &str| {
            let mut bad = rom.clone();
            edit(&mut bad);
            let found = problems(&bad).join(" ");
            assert!(found.contains(word), "{word}: {found}");
            assert!(!is_rom(&bad));
        };
        says(&|b| b[6] = 0x02, "neither bit 7");
        says(&|b| b[3] = 0xEA, "service entry");
        says(&|b| b[7] = 0x20, "copyright offset");
        says(&|b| b[9] = 0, "title");
        says(&|b| b.truncate(8), "starts with its header");
    }

    #[test]
    fn other_roms_are_not_taken_for_sideways_ones() {
        let mut msx = vec![0xFF; 16384];
        msx[..2].copy_from_slice(b"AB");
        assert!(!is_rom(&msx));
        assert!(!is_rom(&[0; 16384]));
        assert!(!is_rom(b""));
    }

    #[test]
    fn the_report_says_title_version_and_copyright() {
        let report = report_for(&starter_image()).unwrap();
        let text = format!("{:?}", report.summary);
        assert!(text.contains("Hello ROM") && text.contains("1.00") && text.contains("Your Name"), "{text}");
    }
}
