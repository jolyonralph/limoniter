//! Rebuild a program on the BBC Micro, the Electron and the Atom: what a program is on each (a file chosen from a
//! disc, a tape or an .atm, with its load and execution addresses), how a disc's !BOOT is followed to it, the
//! 6502 disassembly with the MOS's calls and the hardware named, and the headless run that puts two versions of the
//! file side by side for the screen comparison. The Spectrum's half is in `rebuild`.
//!
//! The run takes the machine to its BASIC prompt (so it needs the person's own ROMs, which are never shipped), puts
//! the file's bytes in RAM at its load address and jumps to its execution address: the same for the original and
//! the rebuild, so the disc filing system isn't needed and nothing is typed. A program that comes back from its
//! start (RTS) returns to where the prompt was waiting, the same for both.
//!
//! The names are the Advanced User Guide's and the machines' own manuals': the MOS's entry points at &FFxx, the
//! BBC's 6845, ULA and 6522s, the Electron's ULA, and the Atom's 8255 and 6522.

use crate::acorn_common::Acorn;
use crate::bbc_disc::{self, DiscFile, Image};
use crate::rebuild::{KeyPress, Machine, Segment};
use std::collections::BTreeMap;

/// What was chosen on the machine: its file, and what was said on the way to it.
pub struct Picked {
    pub file: DiscFile,
    pub says: Vec<String>,
}

/// What is known of a program once it's been chosen, kept with the original.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    pub machine: Machine,
    pub name: String,
    /// Where it starts: its execution address.
    pub exec: u16,
    /// What was said on the way to choosing it.
    pub says: Vec<String>,
}

/// The files of a disc, a tape or an .atm.
pub struct Listing {
    pub files: Vec<DiscFile>,
    /// A disc's boot option (0 to 3); a tape has none.
    pub option: Option<u8>,
    pub notes: Vec<String>,
}

// ---------- The files ----------

/// The cassette filing system's CRC: CCITT's polynomial, from zero, high bit first.
fn crc(bytes: &[u8]) -> u16 {
    bytes.iter().fold(0u16, |crc, b| (0..8).fold(crc ^ (u16::from(*b) << 8), |c, _| if c & 0x8000 != 0 { (c << 1) ^ 0x1021 } else { c << 1 }))
}

/// The files on a BBC tape: each block after its `*` sync byte (name and a zero, the load and execution addresses,
/// block number, length, flag, next address, the header's CRC, the data and its CRC), the blocks of a file put
/// together in order. A block whose header's CRC is wrong is not one. With them, the names of the files that aren't
/// whole (a block missing, or its data's CRC wrong), which are left out: a rebuild would keep the damage.
fn cfs_files(pieces: &[crate::bbc_tape::Piece]) -> (Vec<DiscFile>, Vec<String>) {
    struct Found {
        file: DiscFile,
        next: u16,
        whole: bool,
        ended: bool,
    }
    let bytes: Vec<u8> = pieces.iter().filter_map(|p| if let crate::bbc_tape::Piece::Byte(b, _) = p { Some(*b) } else { None }).collect();
    let mut files: Vec<Found> = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] != b'*' {
            at += 1;
            continue;
        }
        let start = at + 1;
        let Some(name_end) = bytes[start..].iter().take(11).position(|x| *x == 0).map(|p| start + p) else {
            at += 1;
            continue;
        };
        let Some(header) = bytes.get(start..name_end + 1 + 19) else {
            at += 1;
            continue;
        };
        let fields = &header[name_end + 1 - start..];
        if crc(&header[..header.len() - 2]) != u16::from_be_bytes([fields[17], fields[18]]) {
            at += 1;
            continue;
        }
        let long = |i: usize| u32::from_le_bytes([fields[i], fields[i + 1], fields[i + 2], fields[i + 3]]);
        let (load, exec) = (long(0), long(4));
        let number = u16::from_le_bytes([fields[8], fields[9]]);
        let length = usize::from(u16::from_le_bytes([fields[10], fields[11]]));
        let last = fields[12] & 0x80 != 0;
        let data_at = name_end + 1 + 19;
        let data = bytes.get(data_at..data_at + length).unwrap_or_default();
        let good = length == 0 || (data.len() == length && bytes.get(data_at + length..data_at + length + 2).is_some_and(|c| crc(data) == u16::from_be_bytes([c[0], c[1]])));
        // After a block that's damaged, the next is looked for from its data on, as its length can't be trusted.
        at = if good { data_at + length + if length > 0 { 2 } else { 0 } } else { data_at };
        let name: String = bytes[start..name_end].iter().map(|b| char::from(b & 0x7F)).collect();
        match files.last_mut() {
            Some(open) if number > 0 && open.file.name == name && !open.ended => {
                open.whole &= good && number == open.next;
                open.next = number.wrapping_add(1);
                open.ended = last;
                open.file.bytes.extend_from_slice(data);
            }
            _ => files.push(Found { file: DiscFile { name, load, exec, bytes: data.to_vec() }, next: number.wrapping_add(1), whole: good && number == 0, ended: last }),
        }
    }
    let (whole, damaged): (Vec<Found>, Vec<Found>) = files.into_iter().partition(|f| f.whole && f.ended);
    (whole.into_iter().map(|f| f.file).collect(), damaged.into_iter().map(|f| f.file.name).collect())
}

/// What's said of a tape's files that aren't whole.
fn damaged_notes(damaged: &[String]) -> Vec<String> {
    if damaged.is_empty() {
        return Vec::new();
    }
    vec![crate::i18n::tf!("Not whole on the tape (a block is missing or damaged), so left out: {}.", damaged.join(", "))]
}

/// The files in an 8-bit ADFS disc's root directory (the old map: its directory at sector 2, "Hugo", then 26 bytes
/// to an entry: ten of name, load, execution, length, three of start sector, a sequence number).
///
/// ADFS counts the sectors of a two-sided disc along all of the first side and then the second, but an `.adl` has each
/// track's two sides together, so a file is gathered a sector at a time.
fn adfs_files(bytes: &[u8], two_sided: bool) -> Result<Listing, String> {
    const TRACK: usize = 16;
    const TRACKS: usize = 80;
    let sector_at = |sector: usize| -> Option<&[u8]> {
        let (track, within) = (sector / TRACK, sector % TRACK);
        let place = if !two_sided { track } else if track < TRACKS { track * 2 } else { (track - TRACKS) * 2 + 1 };
        let at = (place * TRACK + within) * 256;
        bytes.get(at..bytes.len().min(at + 256)).filter(|b| !b.is_empty())
    };
    if bytes.get(0x201..0x205) != Some(&b"Hugo"[..]) {
        return Err(crate::i18n::tr("This isn't an 8-bit ADFS disc: its root directory isn't where ADFS keeps it.").into());
    }
    let option = bytes.get(0x1FD).copied().unwrap_or(0) & 3;
    let mut files = Vec::new();
    let mut folders = 0;
    for entry in bytes[0x205..].chunks(26).take(47) {
        if entry.len() < 26 || entry[0] == 0 {
            break;
        }
        if entry[3] & 0x80 != 0 {
            folders += 1;
            continue;
        }
        let name: String = entry[..10].iter().map(|b| b & 0x7F).take_while(|b| *b > 0x20).map(char::from).collect();
        let long = |i: usize| u32::from_le_bytes([entry[i], entry[i + 1], entry[i + 2], entry[i + 3]]);
        let (load, exec, length) = (long(10), long(14), long(18) as usize);
        let sector = usize::from(entry[22]) | usize::from(entry[23]) << 8 | usize::from(entry[24]) << 16;
        let mut data = Vec::new();
        for s in sector..sector + length.div_ceil(256) {
            let Some(part) = sector_at(s) else { break };
            data.extend_from_slice(part);
        }
        if data.len() < length {
            return Err(crate::i18n::tf!("{name} runs past the end of the disc."));
        }
        data.truncate(length);
        files.push(DiscFile { name, load, exec, bytes: data });
    }
    let notes = if folders > 0 { vec![crate::i18n::tf!("{} folder(s) on the disc's root were not looked into: only the files in the root are listed.", folders)] } else { Vec::new() };
    Ok(Listing { files, option: Some(option), notes })
}

fn ending_of(file_name: &str) -> String {
    std::path::Path::new(file_name).extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}

/// The files in a program's container, for the machine.
pub fn files_in(machine: Machine, file_name: &str, bytes: &[u8]) -> Result<Listing, String> {
    let ending = ending_of(file_name);
    match (machine, ending.as_str()) {
        (Machine::Bbc | Machine::Electron, "ssd" | "dsd") => {
            let image = Image::new(bytes.to_vec(), ending == "dsd");
            let (option, files) = bbc_disc::catalogue(&image)?;
            let notes = if ending == "dsd" { vec![crate::i18n::tr("Only the first side of the disc was read.").to_string()] } else { Vec::new() };
            Ok(Listing { files, option: Some(option), notes })
        }
        (Machine::Bbc | Machine::Electron, "adf" | "adl") => adfs_files(bytes, ending == "adl"),
        (Machine::Bbc | Machine::Electron, "uef") => {
            let (files, damaged) = cfs_files(&crate::bbc_tape::read_uef(bytes)?);
            let notes = damaged_notes(&damaged);
            if files.is_empty() {
                if let Some(note) = notes.into_iter().next() {
                    return Err(note);
                }
                return Err(crate::i18n::tr("There's no file on this tape: no block starts with the cassette filing system's `*` and a header that checks.").into());
            }
            Ok(Listing { files, option: None, notes })
        }
        (Machine::Atom, "atm") => {
            let (name, load, exec, data) = crate::atom_machine::read_atm(bytes)?;
            Ok(Listing { files: vec![DiscFile { name, load: u32::from(load), exec: u32::from(exec), bytes: data }], option: None, notes: Vec::new() })
        }
        (Machine::Atom, "uef") => {
            let pieces = crate::bbc_tape::read_uef(bytes)?;
            let mut files = Vec::new();
            let (found, damaged) = crate::atom_tape::read_whole_files(&pieces);
            let notes = damaged_notes(&damaged);
            for (name, atm) in found {
                let (_, load, exec, data) = crate::atom_machine::read_atm(&atm)?;
                files.push(DiscFile { name, load: u32::from(load), exec: u32::from(exec), bytes: data });
            }
            if files.is_empty() {
                if let Some(note) = notes.into_iter().next() {
                    return Err(note);
                }
                return Err(crate::i18n::tr("No Atom program is on this tape: its blocks start with four asterisks.").into());
            }
            Ok(Listing { files, option: None, notes })
        }
        _ => Err(crate::i18n::tf!("{} can't be rebuilt on the {}: its ending isn't one the machine's programs come in ({}).", file_name, machine.name(), machine.endings().join(", "))),
    }
}

// ---------- BASIC, said and not guessed at ----------

/// What a tokenised BBC BASIC program shows about machine code: bytes after its end, CALL, USR, DATA.
pub fn basic_findings(bytes: &[u8]) -> Vec<String> {
    let mut found = Vec::new();
    let (mut at, mut end) = (0, None);
    while bytes.get(at) == Some(&0x0D) {
        if bytes.get(at + 1) == Some(&0xFF) {
            end = Some(at + 2);
            break;
        }
        let length = usize::from(bytes.get(at + 3).copied().unwrap_or(0));
        if length < 4 {
            break;
        }
        at += length;
    }
    match end {
        Some(end) if end < bytes.len() => found.push(crate::i18n::tf!("{} bytes follow the program's end, at offset {end}: machine code or data after BASIC, which isn't guessed at.", bytes.len() - end)),
        Some(_) => {}
        None => found.push(crate::i18n::tr("It doesn't end the way a BASIC program does (&0D &FF).").to_string()),
    }
    let program = &bytes[..end.unwrap_or(bytes.len())];
    for (token, word) in [(0xD6u8, "CALL"), (0xBA, "USR"), (0xDC, "DATA")] {
        if program.contains(&token) {
            found.push(crate::i18n::tf!("It has a {word} (or a byte that looks like one): it may start machine code that is made or loaded while it runs. What it starts isn't guessed at."));
        }
    }
    found
}

/// The files a BASIC program names: strings that are a command (`*RUN GAME`, `*GAME`, `*/GAME`), and the string after
/// a CHAIN (token &D7).
fn basic_targets(bytes: &[u8]) -> Vec<String> {
    let mut found = Vec::new();
    // A line that is a star command (`*RUN GAME`) has no quotes.
    let mut line = 0;
    while bytes.get(line) == Some(&0x0D) && bytes.get(line + 1) != Some(&0xFF) {
        let length = usize::from(bytes.get(line + 3).copied().unwrap_or(0));
        if length < 4 || line + length > bytes.len() {
            break;
        }
        let text: String = bytes[line + 4..line + length].iter().map(|b| char::from(*b)).collect();
        let text = text.trim_start();
        if text.starts_with('*')
            && let Some(name) = command_target(text)
            && !found.contains(&name)
        {
            found.push(name);
        }
        line += length;
    }
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'"'
            && let Some(len) = bytes[at + 1..].iter().take(40).position(|b| *b == b'"')
        {
            let text: String = bytes[at + 1..at + 1 + len].iter().map(|b| char::from(*b)).collect();
            let chained = bytes[..at].iter().rev().find(|b| **b != b' ') == Some(&0xD7);
            let name = if chained { Some(text.trim().to_string()) } else { command_target(&text) };
            if let Some(name) = name.filter(|n| !n.is_empty() && !found.contains(n)) {
                found.push(name);
            }
            at += len + 2;
        } else {
            at += 1;
        }
    }
    found
}

/// The file a command line runs, when it's `*RUN name`, `*/name`, `CHAIN "name"` or `*name` that isn't one of the
/// operating system's own commands.
fn command_target(line: &str) -> Option<String> {
    const OTHER: [&str; 36] = [
        "OPT", "TAPE", "DISC", "DISK", "KEY", "FX", "BASIC", "LOAD", "SPOOL", "EXEC", "MOTOR", "TV", "ROM", "SRLOAD", "HELP", "CAT", "INFO", "ACCESS", "TITLE", "DRIVE", "DIR", "LIB", "BUILD", "LIST", "TYPE", "DUMP", "SAVE", "DELETE", "RENAME", "WIPE", "ENABLE", "COMPACT", "DESTROY", "SPOOLON", "SRSAVE", "CODE",
    ];
    let upper = line.trim().to_ascii_uppercase();
    let rest = match upper.strip_prefix("CHAIN").or_else(|| upper.strip_prefix("CH.")).or_else(|| upper.strip_prefix("*RUN").filter(|r| !r.starts_with(|c: char| c.is_ascii_alphanumeric()))).or_else(|| upper.strip_prefix("*/")) {
        Some(r) => r.to_string(),
        None => {
            let r = upper.strip_prefix('*')?;
            let word: String = r.chars().take_while(char::is_ascii_alphabetic).collect();
            if OTHER.contains(&word.as_str()) || r.is_empty() {
                return None;
            }
            r.to_string()
        }
    };
    rest.trim().trim_start_matches('"').split(['"', ' ']).next().map(str::to_string).filter(|n| !n.is_empty())
}

/// The listing's file a name means (`GAME` for `$.GAME`, or `T.GAME`).
fn find_file(files: &[DiscFile], name: &str) -> Option<usize> {
    let name = name.trim().to_ascii_uppercase();
    files.iter().position(|f| {
        let full = f.name.to_ascii_uppercase();
        full == name || full.strip_prefix("$.") == Some(name.as_str())
    })
}

fn is_boot(file: &DiscFile) -> bool {
    file.name.eq_ignore_ascii_case("$.!BOOT") || file.name.eq_ignore_ascii_case("!BOOT")
}

fn looks_like_text(bytes: &[u8]) -> bool {
    !bytes.is_empty() && bytes.iter().all(|b| matches!(*b, 0x0D | 0x0A | 0x20..=0x7E))
}

/// Which file a disc starts, following its !BOOT as far as a file when that's plain; what was found is said.
fn follow_boot(listing: &Listing, says: &mut Vec<String>) -> Option<usize> {
    let files = &listing.files;
    let first = || files.iter().position(|f| f.is_basic() && !is_boot(f)).or_else(|| files.iter().position(|f| !is_boot(f)));
    let Some(boot) = files.iter().position(is_boot) else {
        says.push(crate::i18n::tr("The disc has no !BOOT file, so nothing starts by itself. The first program on it was taken.").to_string());
        return first();
    };
    let option = listing.option.unwrap_or(0);
    let text = looks_like_text(&files[boot].bytes);
    if !text && option == 2 {
        says.push(crate::i18n::tr("!BOOT is machine code and the boot option is *RUN: it is the program.").to_string());
        return Some(boot);
    }
    if !text {
        says.push(crate::i18n::tf!("!BOOT isn't a script and the boot option is {option}, which doesn't run it. The first program on the disc was taken."));
        return first();
    }
    if option == 0 {
        says.push(crate::i18n::tr("The disc's boot option is 0, so its !BOOT isn't started by SHIFT+BREAK. Its lines were followed anyway.").to_string());
    }
    let script = String::from_utf8_lossy(&files[boot].bytes).to_string();
    for line in script.split(['\r', '\n']).map(str::trim).filter(|l| !l.is_empty()) {
        let Some(name) = command_target(line) else { continue };
        match find_file(files, &name) {
            Some(index) => {
                says.push(crate::i18n::tf!("!BOOT's line `{line}` runs {}.", files[index].name));
                return Some(index);
            }
            None => says.push(crate::i18n::tf!("!BOOT's line `{line}` names {name}, which isn't on the disc.")),
        }
    }
    says.push(crate::i18n::tr("!BOOT isn't plain: none of its lines runs a file that is on the disc. The first program on it was taken.").to_string());
    first()
}

/// Chooses the file to rebuild: the one `wanted` names, or the one the disc starts (its !BOOT followed), or a tape's
/// first. A BASIC program that starts one machine code file is followed to it; any other BASIC is said, and refused.
pub fn pick(machine: Machine, file_name: &str, bytes: &[u8], wanted: &str) -> Result<Picked, String> {
    let listing = files_in(machine, file_name, bytes)?;
    let mut says = listing.notes.clone();
    let named = !wanted.trim().is_empty();
    let mut index = if named {
        find_file(&listing.files, wanted).ok_or_else(|| {
            let mut why = vec![crate::i18n::tf!("There's no file called {wanted} here. The files are: {}.", listing.files.iter().map(|f| f.name.as_str()).collect::<Vec<_>>().join(", "))];
            why.extend(listing.notes.iter().cloned());
            why.join("\n")
        })?
    } else if listing.option.is_some() {
        follow_boot(&listing, &mut says).ok_or_else(|| crate::i18n::tr("This disc has no program on it."))?
    } else {
        0
    };
    for _ in 0..3 {
        let file = &listing.files[index];
        if !is_basic_file(machine, file) {
            break;
        }
        let findings = if machine == Machine::Atom { Vec::new() } else { basic_findings(&file.bytes) };
        let targets: Vec<usize> = if machine == Machine::Atom || named { Vec::new() } else { basic_targets(&file.bytes).iter().filter_map(|n| find_file(&listing.files, n)).filter(|i| *i != index && !is_boot(&listing.files[*i])).collect() };
        let mut distinct = targets.clone();
        distinct.sort_unstable();
        distinct.dedup();
        if let [only] = distinct[..] {
            says.push(crate::i18n::tf!("{} is a BASIC program, and the only file it runs is {}: that was taken.", file.name, listing.files[only].name));
            index = only;
            continue;
        }
        let mut message = crate::i18n::tf!("{} is a BASIC program. A BASIC program's lines are its source, and a rebuild is of machine code, so it was not taken apart.", file.name);
        for line in says.iter().chain(findings.iter()) {
            message.push('\n');
            message.push_str(line);
        }
        if distinct.len() > 1 {
            message.push('\n');
            message.push_str(&crate::i18n::tf!("It names several files ({}); choose the machine code file you want.", distinct.iter().map(|i| listing.files[*i].name.as_str()).collect::<Vec<_>>().join(", ")));
        } else {
            message.push('\n');
            message.push_str(&crate::i18n::tf!("The files are: {}. Choose a machine code file.", listing.files.iter().map(|f| f.name.as_str()).collect::<Vec<_>>().join(", ")));
        }
        return Err(message);
    }
    let file = listing.files[index].clone();
    if file.bytes.is_empty() {
        return Err(crate::i18n::tf!("{} has no bytes in it.", file.name));
    }
    let load = (file.load & 0xFFFF) as usize;
    if load + file.bytes.len() > 0x10000 {
        return Err(crate::i18n::tf!("{} loads at &{load:04X} and is {} bytes long, which runs past the end of memory.", file.name, file.bytes.len()));
    }
    says.push(crate::i18n::tf!("{}: loads at &{load:04X}, starts at &{:04X}, {} bytes.", file.name, file.exec & 0xFFFF, file.bytes.len()));
    if !(load..load + file.bytes.len()).contains(&((file.exec & 0xFFFF) as usize)) {
        says.push(crate::i18n::tr("Its start address isn't inside it, so it's a file that something else loads and calls. It can be taken apart, but not run by itself.").to_string());
    }
    Ok(Picked { file, says })
}

/// The names of a container's files, for choosing among them, and what there is to say of it.
pub fn names_in(machine: Machine, file_name: &str, bytes: &[u8]) -> Result<(Vec<String>, Vec<String>), String> {
    let listing = files_in(machine, file_name, bytes)?;
    Ok((listing.files.into_iter().map(|f| f.name).collect(), listing.notes))
}

fn is_basic_file(machine: Machine, file: &DiscFile) -> bool {
    if machine == Machine::Atom {
        crate::atom_machine::is_basic_file((file.load & 0xFFFF) as u16, (file.exec & 0xFFFF) as u16, &file.bytes)
    } else {
        file.is_basic()
    }
}

// ---------- The names ----------

/// The MOS's entry points and the hardware an address means on a machine, as (address, name).
fn names_for(machine: Machine) -> Vec<(u16, String)> {
    let mut names: Vec<(u16, String)> = Vec::new();
    match machine {
        Machine::Bbc | Machine::Electron => {
            let calls: [(u16, &str); 13] = [
                (0xFFCE, "OSFIND"),
                (0xFFD1, "OSGBPB"),
                (0xFFD4, "OSBPUT"),
                (0xFFD7, "OSBGET"),
                (0xFFDA, "OSARGS"),
                (0xFFDD, "OSFILE"),
                (0xFFE0, "OSRDCH"),
                (0xFFE3, "OSASCI"),
                (0xFFE7, "OSNEWL"),
                (0xFFEE, "OSWRCH"),
                (0xFFF1, "OSWORD"),
                (0xFFF4, "OSBYTE"),
                (0xFFF7, "OSCLI"),
            ];
            names.extend(calls.iter().map(|(a, n)| (*a, n.to_string())));
            if machine == Machine::Bbc {
                let hardware: [(u16, &str); 11] = [(0xFE00, "CRTC_ADDRESS"), (0xFE01, "CRTC_DATA"), (0xFE08, "ACIA_CONTROL"), (0xFE09, "ACIA_DATA"), (0xFE10, "SERIAL_ULA"), (0xFE20, "VIDEO_ULA_CONTROL"), (0xFE21, "VIDEO_ULA_PALETTE"), (0xFE30, "ROM_SELECT"), (0xFEC0, "ADC_STATUS"), (0xFEC1, "ADC_HIGH"), (0xFEC2, "ADC_LOW")];
                names.extend(hardware.iter().map(|(a, n)| (*a, n.to_string())));
                for (base, prefix) in [(0xFE40u16, "SYSVIA"), (0xFE60, "USERVIA")] {
                    for (i, register) in ["ORB", "ORA", "DDRB", "DDRA", "T1CL", "T1CH", "T1LL", "T1LH", "T2CL", "T2CH", "SR", "ACR", "PCR", "IFR", "IER", "ORA_NH"].iter().enumerate() {
                        names.push((base + i as u16, format!("{prefix}_{register}")));
                    }
                }
            } else {
                let ula: [(u16, &str); 7] = [(0xFE00, "ULA_STATUS"), (0xFE02, "ULA_SCREEN_LOW"), (0xFE03, "ULA_SCREEN_HIGH"), (0xFE04, "ULA_CASSETTE"), (0xFE05, "ULA_INTERRUPT_ROM"), (0xFE06, "ULA_COUNTER"), (0xFE07, "ULA_CONTROL")];
                names.extend(ula.iter().map(|(a, n)| (*a, n.to_string())));
            }
        }
        Machine::Atom => {
            let atom: [(u16, &str); 10] = [(0xFFE3, "OSRDCH"), (0xFFE9, "OSASCI"), (0xFFED, "OSNEWL"), (0xFFEF, "OSECHO"), (0xFFF4, "OSWRCH"), (0xFFF7, "OSCLI"), (0xB000, "PPI_A"), (0xB001, "PPI_B"), (0xB002, "PPI_C"), (0xB003, "PPI_CONTROL")];
            names.extend(atom.iter().map(|(a, n)| (*a, n.to_string())));
            for (i, register) in ["ORB", "ORA", "DDRB", "DDRA", "T1CL", "T1CH", "T1LL", "T1LH", "T2CL", "T2CH", "SR", "ACR", "PCR", "IFR", "IER", "ORA_NH"].iter().enumerate() {
                names.push((0xB800 + i as u16, format!("VIA_{register}")));
            }
        }
        Machine::Spectrum => {}
    }
    names
}

/// The listing with the addresses of calls and hardware named, and the names defined at its top; with each line still
/// assembling to what it did (the caller proves it, and falls back to the plain listing if it doesn't).
fn named(machine: Machine, listing: &str) -> String {
    let table: BTreeMap<u16, String> = names_for(machine).into_iter().collect();
    let mut used: BTreeMap<u16, String> = BTreeMap::new();
    let mut out = String::new();
    for line in listing.lines() {
        out.push_str(&name_line(line, &table, &mut used));
        out.push('\n');
    }
    if used.is_empty() {
        return out;
    }
    let mut head = String::from("; The MOS's calls and the hardware, by name.\n");
    for (address, name) in &used {
        head.push_str(&format!("{name} = ${address:04X}\n"));
    }
    head.push('\n');
    head + out.as_str()
}

/// One line with its operand's `$xxxx` replaced by a name, if it's an instruction with an absolute operand.
fn name_line(line: &str, table: &BTreeMap<u16, String>, used: &mut BTreeMap<u16, String>) -> String {
    let (code, comment) = line.split_once(';').map_or((line, ""), |(c, m)| (c, m));
    let words: Vec<&str> = code.split_whitespace().collect();
    // A label may come first (`L1900:` or `L1900`), then the mnemonic, then the operand.
    let Some(mnemonic_at) = words.iter().position(|w| w.len() == 3 && w.chars().all(|c| c.is_ascii_alphabetic())) else { return line.to_string() };
    if mnemonic_at > 1 || code.trim_start().starts_with('!') {
        return line.to_string();
    }
    let Some(operand) = words.get(mnemonic_at + 1) else { return line.to_string() };
    let inner = operand.trim_start_matches('(');
    let Some(hex) = inner.strip_prefix('$').filter(|h| h.len() >= 4 && h[..4].chars().all(|c| c.is_ascii_hexdigit())) else { return line.to_string() };
    let Some(address) = u16::from_str_radix(&hex[..4], 16).ok() else { return line.to_string() };
    let after = &hex[4..];
    if !(after.is_empty() || after.starts_with([',', ')'])) {
        return line.to_string();
    }
    let Some(name) = table.get(&address) else { return line.to_string() };
    used.insert(address, name.clone());
    let from = code.find(operand).unwrap_or(0);
    let lead = operand.len() - inner.len();
    let mut text = format!("{}{}{}{}", &code[..from], &operand[..lead], name, after);
    text.push_str(&code[from + operand.len()..]);
    if !comment.is_empty() {
        text.push(';');
        text.push_str(comment);
    }
    text
}

/// The source of a program: a 6502 disassembly in the dialect Limoniter assembles, with what was found on the way to
/// the file as comments and the MOS and the hardware named.
pub fn source(machine: Machine, name: &str, segment: &Segment, program: &Program, starts: &[u16]) -> String {
    let mut text = format!("; {name}, taken apart by Limoniter. It assembles to exactly the bytes of the original; the work now is to make\n; it readable (names, comments, tables) while it still does. REBUILD.md says how.\n");
    for line in &program.says {
        for part in line.lines() {
            text.push_str(&format!("; {part}\n"));
        }
    }
    text.push('\n');
    let inside: Vec<u16> = starts.iter().copied().filter(|s| (segment.address..segment.end()).contains(&usize::from(*s))).collect();
    let inside = if inside.is_empty() { vec![segment.address as u16] } else { inside };
    let plain = crate::disasm::disassemble_checked_for(crate::assemblers::Cpu::M6502, &segment.bytes, segment.address as u16, &inside, false);
    let with_names = named(machine, &plain);
    // The names are only kept if the source still gives the same bytes.
    let chosen = if gives_same(machine, &with_names, segment) { with_names } else { plain };
    text.push_str(&chosen);
    if !text.ends_with('\n') {
        text.push('\n');
    }
    text
}

fn gives_same(machine: Machine, source: &str, segment: &Segment) -> bool {
    let assembly = crate::rebuild::assemble_for(machine, std::path::Path::new(crate::rebuild::SOURCE), source);
    if !assembly.ok() {
        return false;
    }
    let memory = crate::rebuild::assembled_memory(&assembly);
    (segment.address..segment.end()).all(|a| memory[a] == Some(segment.bytes[a - segment.address]))
}

// ---------- The run ----------

enum Rig {
    Bbc(Box<crate::bbc_machine::Bbc>),
    Electron(Box<crate::electron_machine::Electron>),
    Atom(Box<crate::atom_machine::Atom>),
}

impl Rig {
    fn acorn(&mut self) -> &mut dyn Acorn {
        match self {
            Rig::Bbc(m) => &mut **m,
            Rig::Electron(m) => &mut **m,
            Rig::Atom(m) => &mut **m,
        }
    }

    /// Whether BASIC has asked for a line, and the machine isn't typing.
    fn at_prompt(&self) -> bool {
        match self {
            Rig::Bbc(m) => m.at_prompt && !m.typing(),
            Rig::Electron(m) => m.at_prompt && !m.typing(),
            Rig::Atom(m) => m.at_prompt && !m.typing(),
        }
    }

    /// Starts the program, once any interrupt the machine is in the middle of is done: to jump out of one would leave
    /// interrupts off, and the wrong ROM paged in.
    fn jump(&mut self, pc: u16) -> Result<(), String> {
        for _ in 0..20_000 {
            if !self.acorn().cpu().i {
                break;
            }
            self.acorn().step()?;
        }
        let debug = self.acorn().debug();
        debug.paused = false;
        debug.stopped = None;
        debug.stop_reason = None;
        match self {
            Rig::Bbc(m) => m.cpu.pc = pc,
            Rig::Electron(m) => m.cpu.pc = pc,
            Rig::Atom(m) => m.cpu.pc = pc,
        }
        Ok(())
    }
}

#[cfg(test)]
thread_local! {
    pub(crate) static TEST_MAKER: std::cell::Cell<Option<fn(Machine) -> Option<Rig2>>> = const { std::cell::Cell::new(None) };
}

/// A machine made by a test, in the shape the run takes.
#[cfg(test)]
#[allow(clippy::large_enum_variant)]
pub(crate) enum Rig2 {
    Bbc(crate::bbc_machine::Bbc),
    Electron(crate::electron_machine::Electron),
    Atom(crate::atom_machine::Atom),
}

fn set_of(machine: Machine) -> crate::acorn_roms::Set {
    match machine {
        Machine::Electron => crate::acorn_roms::Set::Electron,
        Machine::Atom => crate::acorn_roms::Set::Atom,
        _ => crate::acorn_roms::Set::Bbc,
    }
}

/// What to say when the machine can't be run for want of the person's ROMs; None if it can.
pub fn cannot_run(machine: Machine) -> Option<String> {
    #[cfg(test)]
    if TEST_MAKER.with(|m| m.get()).is_some() {
        return None;
    }
    let missing = crate::acorn_roms::missing(set_of(machine));
    if missing.is_empty() {
        return None;
    }
    Some(crate::i18n::tf!("The built-in {} can't run here: its ROMs are the person's own, and they haven't been chosen. So the original and the rebuild were not run and their screens not compared. Their bytes were compared instead.", machine.name()))
}

fn start(machine: Machine) -> Result<Rig, String> {
    #[cfg(test)]
    if let Some(make) = TEST_MAKER.with(|m| m.get())
        && let Some(rig) = make(machine)
    {
        return Ok(match rig {
            Rig2::Bbc(m) => Rig::Bbc(Box::new(m)),
            Rig2::Electron(m) => Rig::Electron(Box::new(m)),
            Rig2::Atom(m) => Rig::Atom(Box::new(m)),
        });
    }
    use crate::acorn_roms::{Part, rom};
    let get = |part: Part| rom(part).and_then(Result::ok);
    Ok(match machine {
        Machine::Bbc => {
            let roms = crate::bbc_machine::Roms::bbc(get(Part::BbcMos).unwrap_or_default(), get(Part::Basic).unwrap_or_default(), get(Part::BbcDfs));
            Rig::Bbc(Box::new(crate::bbc_machine::Bbc::new(crate::bbc_machine::Model::B, &roms, None)))
        }
        Machine::Electron => {
            let os = get(Part::ElectronMos).unwrap_or_default();
            let basic = if os.len() == 32768 { None } else { get(Part::Basic) };
            Rig::Electron(Box::new(crate::electron_machine::Electron::new(os, basic, None)))
        }
        Machine::Atom => Rig::Atom(Box::new(crate::atom_machine::Atom::new(get(Part::AtomBasic).unwrap_or_default(), get(Part::AtomKernel), get(Part::AtomFloat), None))),
        Machine::Spectrum => return Err("The Spectrum isn't run here.".into()),
    })
}

/// A key as the computer's keyboard has it, from the character a check names: a letter, a digit, Enter or Space.
pub fn egui_key(c: char) -> Option<eframe::egui::Key> {
    let name = match c {
        '\n' => "Enter".to_string(),
        ' ' => "Space".to_string(),
        other => other.to_ascii_uppercase().to_string(),
    };
    eframe::egui::Key::from_name(&name)
}

/// The most frames given to reach BASIC's prompt (30 seconds of the machine's time).
const MOST_TO_PROMPT: usize = 1500;

/// Runs a program (its bytes put at `load` and started at `exec`) for `frames` frames, with keys pressed as asked,
/// and gives its picture: width, height and RGBA.
pub fn picture(machine: Machine, load: u16, exec: u16, bytes: &[u8], frames: usize, keys: &[KeyPress]) -> Result<(usize, usize, Vec<u8>), String> {
    let mut rig = start(machine)?;
    let mut waited = 0;
    while !rig.at_prompt() {
        if waited >= MOST_TO_PROMPT {
            return Err(crate::i18n::tf!("The {} never reached its prompt, so the program couldn't be started.", machine.name()));
        }
        rig.acorn().frame()?;
        waited += 1;
    }
    let machine_name = machine.name();
    rig.acorn().poke(load, bytes);
    let now = rig.acorn().memory();
    if now.get(usize::from(load)..usize::from(load) + bytes.len()) != Some(bytes) {
        return Err(crate::i18n::tf!("The program couldn't be put in the {machine_name}'s RAM at &{load:04X}: it isn't all RAM there."));
    }
    rig.jump(exec)?;
    for frame in 0..frames {
        for press in keys {
            let Some(key) = egui_key(press.key) else { continue };
            if press.frame == frame {
                rig.acorn().pc_key(key, true);
            } else if press.frame + press.hold == frame {
                rig.acorn().pc_key(key, false);
            }
        }
        rig.acorn().frame()?;
    }
    let (width, height, pixels) = rig.acorn().picture();
    Ok((width, height, pixels.to_vec()))
}

#[cfg(test)]
#[path = "rebuild_acorn_tests.rs"]
mod tests;
