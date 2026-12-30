//! AT&T's DSP3210, the signal processor of the Amiga 5000 and 3000+. Its source looks like C (`*r3++ = a0 = a1 + *r1++ *
//! *r2++`), nothing like the others' here, so its own assembler (the crate `dsp3210`) reads the whole of it, and what that
//! has to say is put as an `Assembly`, which the editor, the listing and everything else go by.

use super::{Assembly, Chunk, Isa, Line, Place, Placed, Problem};
use limoniter_dsp3210::asm::{Fault, Listing};
use std::path::Path;

pub struct Dsp3210;

/// Its words: what begins an instruction, what the DAU does to a number, and the directives.
pub const WORDS: &[&str] = &[
    "goto", "pcgoto", "call", "pccall", "return", "ireturn", "if", "do", "dolock", "doblock", "nop", "waiti", "sftrst", "ic", "oc", "float16", "int16", "float32", "int32", "round",
    "ifalt", "ifaeq", "ifagt", "ieee", "dsp", "seed",
];
pub const DIRECTIVES: &[&str] = &[".org", ".word", ".half", ".byte", ".float", ".space", ".align", ".include", ".incbin", ".late"];
/// What the reference calls the instructions that have no word of their own.
pub const KINDS: &[&str] = &["accumulators", "registers", "memory"];

impl Isa for Dsp3210 {
    fn name(&self) -> &'static str {
        "DSP3210"
    }
    fn big_endian(&self) -> bool {
        true
    }
    fn is_instruction(&self, word: &str) -> bool {
        WORDS.contains(&word) || KINDS.contains(&word)
    }
    fn is_directive(&self, word: &str) -> bool {
        DIRECTIVES.contains(&word)
    }
    fn encode(&self, mnemonic: &str, operands: &str, _line: &mut Line) -> Result<Vec<u8>, String> {
        limoniter_dsp3210::asm::assemble(&format!("{mnemonic} {operands}"), 0).map(|program| program.bytes)
    }
    fn whole(&self, path: &Path, text: &str, read: &dyn Fn(&Path) -> Result<Vec<u8>, String>, base: i64) -> Option<Assembly> {
        Some(assembly(limoniter_dsp3210::asm::assemble_files(path, text, base as u32, read)))
    }
}

pub fn problem(fault: &Fault, files_before: usize) -> Problem {
    Problem { file: files_before + fault.file, line: fault.line, message: fault.message.clone() }
}

fn assembly(made: Listing) -> Assembly {
    let place = |p: &limoniter_dsp3210::asm::Place| Place { name: p.name.clone(), written: p.name.clone(), file: p.file, line: p.line };
    Assembly {
        chunks: vec![Chunk { address: made.origin.into(), bytes: made.bytes }],
        lines: made.made.into_iter().map(|m| Placed { file: m.file, line: m.line, address: m.address.into(), bytes: m.bytes }).collect(),
        symbols: made.symbols.into_iter().collect(),
        problems: made.problems.iter().map(|f| problem(f, 0)).collect(),
        warnings: made.warnings.iter().map(|f| problem(f, 0)).collect(),
        definitions: made.definitions.iter().map(place).collect(),
        uses: made.uses.iter().map(place).collect(),
        files: made.files,
        absolute: true,
        ..Assembly::default()
    }
}

/// Whether 68000 source takes in a DSP program of a name, by INCDSP.
pub fn takes_in(source: &str, name: &str) -> bool {
    source.lines().map(super::strip_comment).any(|line| {
        let mut words = line.split_whitespace().skip_while(|w| !w.eq_ignore_ascii_case("incdsp"));
        words.next().is_some() && {
            let rest = line.to_ascii_lowercase();
            let named = rest.split(['"', '\'']).nth(1).unwrap_or_default().rsplit(['/', '\\', ':']).next().unwrap_or_default().to_string();
            named == name.to_ascii_lowercase()
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assemblers::Cpu;

    const RINGS: &str = "    .org 0x5003F220\nstart:\n    r1 = 5\nround:\n    if(r1-- >= 0) pcgoto round\n    nop\n";

    fn with(source: &str, dsp: &'static str) -> Assembly {
        super::super::assemble(Cpu::M68k.isa(), Path::new("/x/main.s"), source, &|path| if path.ends_with("rings.dsp") { Ok(dsp.as_bytes().to_vec()) } else { Err("not there".into()) })
    }

    #[test]
    fn a_dsp_program_goes_into_68000_source() {
        let made = with("\torg\t$1000\n\tnop\nRings:\tINCDSP\t\"rings.dsp\"\nEnd:\tdc.l\tRings_round,End-Rings\n", RINGS);
        assert!(made.ok(), "{:?}", made.problems);
        assert_eq!(made.symbols["Rings"], 0x1002);
        assert_eq!(made.symbols["Rings_round"], 0x5003_F224);
        let own = limoniter_dsp3210::asm::assemble(RINGS, 0).unwrap();
        assert_eq!(made.image(0x1002, 0x100E), own.bytes);
        assert_eq!(made.image(0x100E, 0x1016), [0x50, 0x03, 0xF2, 0x24, 0, 0, 0, 12]);
        // Or where the 68000's source says.
        let made = with("Rings:\tINCDSP\t\"rings.dsp\",$5003E000\n\tdc.l\tRings_start\n", "start:\n    r1 = (ushort24) lo(start)\n");
        assert_eq!(made.image(0, 8), [0xC0, 1, 0xE0, 0, 0x50, 0x03, 0xE0, 0], "{:?}", made.problems);
    }

    #[test]
    fn its_mistakes_are_shown_in_its_own_file() {
        let made = with("\tnop\n\tINCDSP\t\"rings.dsp\"\n", "    r1 = *r2\n    r3 = r1\n    r1 = nowhere\n");
        assert_eq!(made.files.len(), 2);
        let said: Vec<_> = made.problems.iter().map(|p| (p.file, p.line)).collect();
        assert_eq!(said, [(1, 1), (1, 2)]);
        let made = with("\tnop\n\tINCDSP\t\"rings.dsp\"\n\tINCDSP \"none.dsp\"\n", "    r1 = *r2\n    r3 = r1\n");
        let said: Vec<_> = made.problems.iter().map(|p| (p.file, p.line)).collect();
        assert_eq!(said, [(1, 1), (0, 2)]);
    }

    #[test]
    fn a_dsp_file_is_assembled_by_itself() {
        let made = crate::assemblers::assemble_own(Cpu::Dsp3210, Path::new("rings.dsp"), RINGS).assembly;
        assert!(made.ok());
        assert_eq!((made.lowest(), made.address_of(0, 4)), (Some(0x5003_F220), Some(0x5003_F224)));
        assert_eq!(made.definitions.iter().map(|d| (d.name.as_str(), d.line)).collect::<Vec<_>>(), [("start", 1), ("round", 3)]);
        assert_eq!(made.uses.iter().map(|d| (d.name.as_str(), d.line)).collect::<Vec<_>>(), [("round", 4)]);
        assert!(takes_in("Dsp:\tincdsp \"sub/Rings.dsp\" ; the picture", "rings.dsp"));
        assert!(!takes_in("; incdsp \"rings.dsp\"", "rings.dsp"));
        // And taken apart, it's the same.
        let bytes = made.image(0x5003_F220, 0x5003_F22C);
        let text = limoniter_dsp3210::disasm::program(&bytes, 0x5003_F220);
        assert_eq!(limoniter_dsp3210::asm::assemble(&text, 0).unwrap().bytes, bytes, "{text}");
    }
}
