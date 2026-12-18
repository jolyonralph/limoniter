//! The machines Limoniter must run, and a test that keeps each of them runnable from F9.

use crate::running::{Format, Machine};

/// The machines the person set as targets on 13 December 2026: the Atari 400/800, the BBC Micro series (with the
/// Electron and Atom), the ZX series, the Sinclair QL, the Amiga series, the Atari ST series, the Oric-1/Atmos, the
/// Commodore PET, VIC-20, C64, C128 and Plus/4, the Apple II, the classic Mac, the Amstrad CPC and MSX. For the 16-
/// and 32-bit ones, "in the window is fine for now": a libretro core in Limoniter's panel.
///
/// The Acorn Archimedes joined them on 18 December 2026, and the SAM Coupé, suggested with them on
/// 13 December, was added for 0.25.
///
/// Each machine comes with the kinds of file it is usually given.
#[allow(dead_code)]
pub const TARGETS: &[(Machine, &[Format])] = &[
    (Machine::Atari8, &[Format::Xex, Format::Atr, Format::Car]),
    (Machine::Bbc, &[Format::Ssd, Format::Dsd, Format::Uef]),
    (Machine::Electron, &[Format::Uef, Format::Ssd]),
    (Machine::Atom, &[Format::Atm]),
    (Machine::Archimedes, &[Format::Adf, Format::Absolute, Format::RiscBasic]),
    (Machine::SamCoupe, &[Format::Mgt, Format::Sad]),
    (Machine::Spectrum48, &[Format::Tap, Format::Tzx, Format::Z80, Format::Sna]),
    (Machine::Spectrum128, &[Format::Tap, Format::Tzx, Format::Z80, Format::Sna]),
    (Machine::SpectrumPlus3, &[Format::Dsk, Format::Tap]),
    (Machine::Zx80, &[Format::O]),
    (Machine::Zx81, &[Format::P]),
    (Machine::Ql, &[Format::QdosExe, Format::Mdv]),
    (Machine::Amiga, &[Format::Adf, Format::Hunk]),
    (Machine::AtariSt, &[Format::St, Format::Msa]),
    (Machine::Oric, &[Format::Tap, Format::Dsk]),
    (Machine::Pet, &[Format::Prg, Format::D64]),
    (Machine::Vic20, &[Format::Prg, Format::D64]),
    (Machine::C64, &[Format::Prg, Format::D64, Format::T64, Format::Crt]),
    (Machine::C128, &[Format::Prg, Format::D64, Format::D71]),
    (Machine::Plus4, &[Format::Prg, Format::D64]),
    (Machine::Apple2, &[Format::Dsk, Format::Po, Format::Woz]),
    (Machine::Mac, &[Format::Dsk, Format::Img]),
    (Machine::Cpc, &[Format::Dsk, Format::Cdt]),
    (Machine::Msx, &[Format::Rom, Format::Cas]),
];

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether a built-in machine, a libretro core or an outside emulator takes this kind of file for the machine.
    fn has_a_way(machine: Machine, format: Format) -> bool {
        crate::app::acorn_built_in_takes(machine, format)
            || crate::retro::cores_for(machine).any(|core| core.formats.contains(&format))
            || crate::emulators::KNOWN.iter().any(|e| e.runs(machine, format))
    }

    #[test]
    fn every_target_machine_runs_its_usual_files() {
        for (machine, formats) in TARGETS {
            for format in *formats {
                assert!(has_a_way(*machine, *format), "{} has no way to run .{} files", machine.name(), format.ending());
            }
        }
    }

    #[test]
    fn the_targets_are_each_listed_once() {
        for (i, (machine, _)) in TARGETS.iter().enumerate() {
            assert!(TARGETS[i + 1..].iter().all(|(other, _)| other != machine), "{} is listed twice", machine.name());
        }
    }
}
