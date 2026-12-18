//! Starting BBC Micro, Electron and Atom programs in the outside emulators that take them: MAME's `bbcb`, `bbcm`,
//! `electron` and `atom`, BeebEm (Windows) and Elkulator. Each command line is what the emulator's own source says:
//!
//! - MAME (`mame bbcb -listmedia`, version 0.242): `-flop1` is the disc, `-cass` the tape, `-rom1` a sideways ROM in
//!   the B's first socket; the Master (`bbcm`) reads ADFS discs; the Electron takes a disc in the Plus 3 (`-exp plus3`
//!   `-flop`) and a ROM in the Plus 1's cartridge slot (`-exp plus1 -cart1`); the Atom's `-quik` loads a `.atm`.
//!   Nothing can press Shift and Break from the command line, so what Shift-Break would do is typed: `-autoboot_command`
//!   (MAME's own option, `\n` is RETURN) once the MOS has started, `*EXEC !BOOT` for a disc and CHAIN "" for a tape.
//! - BeebEm (Src/BeebWin.cpp, ParseCommandLine and HandleCommandLineFile): a bare file name is a disc or tape, by its
//!   ending; a disc in drive 0 boots as Shift and Break would, unless -NoAutoBoot is given. Its sideways ROMs are
//!   those its Roms.cfg names, which the command line can't change (-Roms names another configuration file).
//! - Elkulator (src/main.c, its --help): `-disc FILE`, `-tape FILE`, and `-rom N FILE` for a ROM in socket N. It
//!   starts nothing by itself.

use crate::i18n::{tf, tr};
use crate::running::{Format, Machine};
use std::path::Path;

/// The socket Elkulator is given a sideways ROM in: one of those the Electron's MOS looks in beside BASIC's.
pub const ELKULATOR_SOCKET: &str = "2";

fn typed(text: &str) -> [String; 4] {
    ["-autoboot_delay".into(), "3".into(), "-autoboot_command".into(), text.into()]
}

/// MAME's arguments for a program on one of the Acorn machines.
pub fn mame_arguments(machine: Machine, format: Format, file: &Path) -> Vec<String> {
    let file = file.display().to_string();
    let mut args: Vec<String> = Vec::new();
    match machine {
        Machine::Atom => args.extend(["atom".into(), "-quik".into(), file]),
        Machine::Electron => {
            args.push("electron".into());
            match format {
                Format::Uef => {
                    args.extend(["-cass".into(), file]);
                    args.extend(typed("CHAIN \"\"\\n"));
                }
                Format::Rom => args.extend(["-exp".into(), "plus1".into(), "-cart1".into(), file]),
                _ => {
                    args.extend(["-exp".into(), "plus3".into(), "-flop".into(), file]);
                    args.extend(typed("*DISC\\n*EXEC !BOOT\\n"));
                }
            }
        }
        _ => {
            // The Master for an ADFS disc, which the B's DFS can't read.
            args.push(if matches!(format, Format::Adf | Format::Adl) { "bbcm" } else { "bbcb" }.into());
            match format {
                Format::Uef => {
                    args.extend(["-cass".into(), file]);
                    args.extend(typed("*TAPE\\nCHAIN \"\"\\n"));
                }
                Format::Rom => args.extend(["-rom1".into(), file]),
                Format::Adf | Format::Adl => {
                    args.extend(["-flop1".into(), file]);
                    args.extend(typed("*ADFS\\n*EXEC !BOOT\\n"));
                }
                _ => {
                    args.extend(["-flop1".into(), file]);
                    args.extend(typed("*EXEC !BOOT\\n"));
                }
            }
        }
    }
    args.push("-skip_gameinfo".into());
    args
}

/// Elkulator's arguments: it can be given a disc, a tape or a ROM, and starts none of them.
pub fn elkulator_arguments(format: Format, file: &Path) -> Vec<String> {
    let file = file.display().to_string();
    match format {
        Format::Uef => vec!["-tape".into(), file],
        Format::Rom => vec!["-rom".into(), ELKULATOR_SOCKET.into(), file],
        _ => vec!["-disc".into(), file],
    }
}

/// What the person has to do by hand in an emulator that can't be told to start the program, or None if it starts it.
pub fn note(emulator: &str, machine: Machine, format: Format, bytes: &[u8], file: &Path) -> Option<String> {
    let file = file.display();
    match (emulator, format) {
        ("elkulator", Format::Rom) => Some(tf!("Elkulator has the ROM in socket {ELKULATOR_SOCKET}. Press Ctrl and Break, then type *HELP to see it listed.")),
        ("elkulator", Format::Uef) => Some(tr("Elkulator doesn't start a tape by itself: type CHAIN \"\" and press RETURN, then its Play key if it asks.").to_string()),
        ("elkulator", _) => {
            let command = crate::bbc_disc::what_to_run(&crate::bbc_disc::Image::new(bytes.to_vec(), format == Format::Dsd)).map_or_else(
                |_| tr("*CAT").to_string(),
                |found| if found.is_basic() { format!("CHAIN \"{}\"", found.name) } else { format!("*RUN {}", found.name) },
            );
            Some(tf!("Elkulator doesn't start a disc by itself: at its prompt type *DISC (if the Plus 3 has ADFS) and then {command}."))
        }
        ("beebem", Format::Uef) => Some(tr("BeebEm has the tape loaded: type CHAIN \"\" and press RETURN.").to_string()),
        ("beebem", Format::Adf | Format::Adl) => Some(tr("BeebEm boots an ADFS disc only as a Master (its Hardware options, Model): choose one, then press Break.").to_string()),
        // The ROM can't be given on BeebEm's command line, so it is kept where it can be added.
        ("beebem", Format::Rom) => Some(tf!("BeebEm reads its sideways ROMs from its ROM configuration, which can't be changed from the command line. Add {file} to a free slot in Options, then press Ctrl and Break.")),
        ("mame", _) if machine == Machine::Atom => Some(tr("MAME's Atom needs its ROMs (atom.zip). The program is loaded: type RUN or LINK if it doesn't start.").to_string()),
        ("mame", Format::Rom) => Some(tr("MAME has the ROM in a socket. Press Ctrl and Break, then type *HELP to see it listed.").to_string()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mame(machine: Machine, format: Format) -> String {
        mame_arguments(machine, format, Path::new("/tmp/p.x")).join(" ")
    }

    #[test]
    fn mame_is_given_each_kind_of_file_as_its_media_list_says() {
        assert_eq!(mame(Machine::Bbc, Format::Ssd), "bbcb -flop1 /tmp/p.x -autoboot_delay 3 -autoboot_command *EXEC !BOOT\\n -skip_gameinfo");
        assert!(mame(Machine::Bbc, Format::Uef).starts_with("bbcb -cass /tmp/p.x"));
        assert!(mame(Machine::Bbc, Format::Adl).starts_with("bbcm -flop1 /tmp/p.x"));
        assert_eq!(mame(Machine::Bbc, Format::Rom), "bbcb -rom1 /tmp/p.x -skip_gameinfo");
        assert!(mame(Machine::Electron, Format::Ssd).starts_with("electron -exp plus3 -flop /tmp/p.x"));
        assert!(mame(Machine::Electron, Format::Uef).starts_with("electron -cass /tmp/p.x -autoboot_delay 3"));
        assert_eq!(mame(Machine::Electron, Format::Rom), "electron -exp plus1 -cart1 /tmp/p.x -skip_gameinfo");
        assert_eq!(mame(Machine::Atom, Format::Atm), "atom -quik /tmp/p.x -skip_gameinfo");
    }

    #[test]
    fn elkulator_is_given_discs_tapes_and_roms() {
        let file = Path::new("/tmp/p.x");
        assert_eq!(elkulator_arguments(Format::Ssd, file), ["-disc", "/tmp/p.x"]);
        assert_eq!(elkulator_arguments(Format::Uef, file), ["-tape", "/tmp/p.x"]);
        assert_eq!(elkulator_arguments(Format::Rom, file), ["-rom", ELKULATOR_SOCKET, "/tmp/p.x"]);
    }

    #[test]
    fn what_cant_be_started_by_the_command_line_is_explained() {
        let file = Path::new("/tmp/p.rom");
        assert!(note("beebem", Machine::Bbc, Format::Rom, &[], file).unwrap().contains("/tmp/p.rom"));
        assert!(note("elkulator", Machine::Electron, Format::Uef, &[], file).unwrap().contains("CHAIN"));
        assert!(note("beebem", Machine::Bbc, Format::Ssd, &[], file).is_none(), "BeebEm boots a disc itself");
    }
}
