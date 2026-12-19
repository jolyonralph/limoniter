//! Rebuild a program: a project whose aim is source that builds the same program as one that exists only as a
//! file, worked on by an agent in rounds of study, build and check (the idea is Craft Anything's).
//!
//! This part has no windows. It makes the project (`original/`, the disassembly in `src/`, `REBUILD.md`), and
//! holds the two checks the agent is given as tools on Limoniter's own server: `check_rebuild`, which assembles
//! the source as F9 does and compares it with the original byte by byte, and `compare_screens`, which runs the
//! original and the rebuild side by side in the built-in machine and compares what they draw. Each call is a
//! round: it is written in `REBUILD.md` and in `.limoniter/rebuild/rounds.json`, which the window reads.
//!
//! The original is never trusted to stay as it was. Its SHA-1 is kept in `.limoniter/rebuild.json` in the
//! project itself (not in the agent's own copy), and the checks refuse to run if the file there has changed.
//!
//! The Spectrum: a tape (`.tap`) with machine code blocks, or a 48K snapshot (`.sna`). They are the programs
//! Limoniter's own Spectrum runs with no ROM or other file to find. The BBC Micro, the Electron and the Atom:
//! a file chosen from a disc, a tape or an .atm (see `rebuild_acorn`), run on the built-in machine with the
//! person's own ROMs.

use crate::asm::Assembly;
use crate::assemblers::Cpu;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The project's settings, in the project's own folder.
pub const SETTINGS_FILE: &str = ".limoniter/rebuild.json";
/// The rounds so far, in the folder the agent works in.
pub const ROUNDS_FILE: &str = ".limoniter/rebuild/rounds.json";
/// The pictures the screen comparison makes.
pub const PICTURES: &str = ".limoniter/rebuild";
pub const LOG_FILE: &str = "REBUILD.md";
pub const SOURCE: &str = "src/main.asm";
/// Where the log of rounds starts in REBUILD.md.
const LOG_HEADING: &str = "## Rounds";
/// Frames a screen comparison runs for if it isn't told.
pub const DEFAULT_FRAMES: usize = 250;
const MOST_FRAMES: usize = 6000;
/// The most differing bytes a check lists.
const MOST_LISTED: usize = 8;

/// The machines a rebuild can be done for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Machine {
    Spectrum,
    Bbc,
    Electron,
    Atom,
}

impl Machine {
    pub const ALL: [Machine; 4] = [Machine::Spectrum, Machine::Bbc, Machine::Electron, Machine::Atom];

    pub fn id(self) -> &'static str {
        match self {
            Machine::Spectrum => "spectrum",
            Machine::Bbc => "bbc",
            Machine::Electron => "electron",
            Machine::Atom => "atom",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Machine::Spectrum => "ZX Spectrum 48K",
            Machine::Bbc => "BBC Micro",
            Machine::Electron => "Acorn Electron",
            Machine::Atom => "Acorn Atom",
        }
    }

    /// The endings of the files its programs can be taken from.
    pub fn endings(self) -> &'static [&'static str] {
        match self {
            Machine::Spectrum => &["tap", "sna"],
            Machine::Bbc | Machine::Electron => &["ssd", "dsd", "adf", "adl", "uef"],
            Machine::Atom => &["atm", "uef"],
        }
    }

    /// The machine a file's ending suggests, if it's only one machine's.
    pub fn for_ending(ending: &str) -> Option<Machine> {
        match ending.to_ascii_lowercase().as_str() {
            "tap" | "sna" => Some(Machine::Spectrum),
            "ssd" | "dsd" | "adf" | "adl" => Some(Machine::Bbc),
            "atm" => Some(Machine::Atom),
            _ => None,
        }
    }

    pub fn is_acorn(self) -> bool {
        self != Machine::Spectrum
    }

    /// The processor's assembler.
    pub fn cpu(self) -> Cpu {
        if self.is_acorn() { Cpu::M6502 } else { Cpu::Z80 }
    }

    pub fn from_id(id: &str) -> Option<Machine> {
        Machine::ALL.into_iter().find(|m| m.id() == id)
    }
}

/// What a project says about itself (`.limoniter/rebuild.json`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// The original's file name, in `original/`.
    pub program: String,
    /// Its SHA-1, as it was when the project was made.
    pub sha1: String,
    pub machine: Machine,
    /// The file chosen from a disc or a tape (empty when the machine's file is the program itself).
    pub file: String,
    /// The agent's tool, as chosen when the project was made ("Claude Code" or "Codex").
    pub agent: String,
}

impl Settings {
    pub fn to_text(&self) -> String {
        serde_json::to_string_pretty(&json!({ "program": self.program, "sha1": self.sha1, "machine": self.machine.id(), "file": self.file, "agent": self.agent })).unwrap_or_default() + "\n"
    }

    pub fn from_text(text: &str) -> Option<Settings> {
        let value: Value = serde_json::from_str(text).ok()?;
        let get = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_string);
        Some(Settings { program: get("program")?, sha1: get("sha1")?, machine: Machine::from_id(&get("machine")?)?, file: get("file").unwrap_or_default(), agent: get("agent").unwrap_or_default() })
    }

    /// The settings of the project in `root`, if it is a rebuild project.
    pub fn read(root: &Path) -> Option<Settings> {
        Settings::from_text(&std::fs::read_to_string(root.join(SETTINGS_FILE)).ok()?)
    }
}

pub fn sha1_hex(bytes: &[u8]) -> String {
    use sha1::{Digest, Sha1};
    Sha1::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// Whether a folder is a rebuild project.
pub fn is_project(root: &Path) -> bool {
    root.join(SETTINGS_FILE).is_file()
}

// ---------- The original ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Tap,
    Sna,
    /// A file from a BBC, Electron or Atom disc, tape or .atm.
    Acorn,
}

/// A run of the original's bytes at an address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Segment {
    pub address: usize,
    pub bytes: Vec<u8>,
    pub name: String,
}

impl Segment {
    pub fn end(&self) -> usize {
        self.address + self.bytes.len()
    }
}

/// What is in the original program: the bytes that are code and data, and where the code is known to start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Original {
    pub kind: Kind,
    pub segments: Vec<Segment>,
    pub starts: Vec<u16>,
    /// For a BBC, Electron or Atom program: which file, where it starts, and what was said on the way to it.
    pub acorn: Option<crate::rebuild_acorn::Program>,
}

/// A tape's blocks: the flag byte and the bytes after it, without the checksum.
fn tape_blocks(tap: &[u8]) -> Result<Vec<Vec<u8>>, String> {
    let mut blocks = Vec::new();
    let mut at = 0;
    while at < tap.len() {
        let length = tap.get(at..at + 2).map(|b| usize::from(u16::from_le_bytes([b[0], b[1]]))).ok_or_else(|| crate::i18n::tr("The tape ends in the middle of a block's length.").to_string())?;
        let block = tap.get(at + 2..at + 2 + length).ok_or_else(|| crate::i18n::tr("The tape ends in the middle of a block.").to_string())?;
        if length >= 2 {
            blocks.push(block[..length - 1].to_vec());
        }
        at += 2 + length;
    }
    Ok(blocks)
}

/// The numbers a BASIC program gives USR (`RANDOMIZE USR 32768`, or `USR VAL "32768"`): where it starts the code.
pub fn usr_targets(basic: &[u8]) -> Vec<u16> {
    let mut found = Vec::new();
    let mut at = 0;
    while at < basic.len() {
        if basic[at] == 0xC0 {
            let mut i = at + 1;
            let skip = |i: &mut usize, byte: u8| {
                while basic.get(*i) == Some(&byte) {
                    *i += 1;
                }
            };
            skip(&mut i, b' ');
            if basic.get(i) == Some(&0xB0) {
                i += 1;
                skip(&mut i, b' ');
                if basic.get(i) == Some(&b'"') {
                    i += 1;
                }
            }
            let digits: String = basic[i.min(basic.len())..].iter().take_while(|b| b.is_ascii_digit()).map(|b| char::from(*b)).collect();
            if let Ok(number) = digits.parse::<u32>()
                && number <= 0xFFFF
                && !found.contains(&(number as u16))
            {
                found.push(number as u16);
            }
        }
        at += 1;
    }
    found
}

impl Original {
    /// Reads the program in a file, by its ending.
    pub fn read(file_name: &str, bytes: &[u8]) -> Result<Original, String> {
        let ending = Path::new(file_name).extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        match ending.as_str() {
            "tap" => Original::from_tap(bytes),
            "sna" => Original::from_sna(bytes),
            _ => Err(crate::i18n::tf!("A rebuild starts from a Spectrum tape (.tap) or a 48K snapshot (.sna), and {} is neither. Limoniter's tape tools can turn a .tzx or .z80 into one of them first.", file_name)),
        }
    }

    /// Reads the program of a machine from its file; for the BBC, the Electron and the Atom, `choice` names the file on
    /// the disc or tape (the one the disc starts, if it's empty).
    pub fn read_for(machine: Machine, file_name: &str, bytes: &[u8], choice: &str) -> Result<Original, String> {
        if !machine.is_acorn() {
            return Original::read(file_name, bytes);
        }
        let picked = crate::rebuild_acorn::pick(machine, file_name, bytes, choice)?;
        let address = (picked.file.load & 0xFFFF) as usize;
        let exec = (picked.file.exec & 0xFFFF) as u16;
        let start = if (address..address + picked.file.bytes.len()).contains(&usize::from(exec)) { exec } else { address as u16 };
        let name = picked.file.name.clone();
        Ok(Original { kind: Kind::Acorn, segments: vec![Segment { address, bytes: picked.file.bytes, name: name.clone() }], starts: vec![start], acorn: Some(crate::rebuild_acorn::Program { machine, name, exec, says: picked.says }) })
    }

    fn from_tap(tap: &[u8]) -> Result<Original, String> {
        let blocks = tape_blocks(tap)?;
        let mut segments: Vec<Segment> = Vec::new();
        let mut starts = Vec::new();
        let mut i = 0;
        while i < blocks.len() {
            let block = &blocks[i];
            // A header: 0 is a BASIC program (which may start the code), 3 is a block of bytes.
            if block.first() == Some(&0) && block.len() == 18 {
                let name = String::from_utf8_lossy(&block[2..12]).trim().to_string();
                let length = usize::from(u16::from_le_bytes([block[12], block[13]]));
                let param1 = usize::from(u16::from_le_bytes([block[14], block[15]]));
                if let Some(data) = blocks.get(i + 1).filter(|d| d.first() == Some(&0xFF) && d.len() == length + 1) {
                    match block[1] {
                        0 => {
                            for target in usr_targets(&data[1..]) {
                                if !starts.contains(&target) {
                                    starts.push(target);
                                }
                            }
                        }
                        // The loading screen is a block of bytes too, but it's a picture, left on the tape as it is.
                        3 if !(param1 == 0x4000 && length == 6912) && param1 + length <= 0x10000 => {
                            segments.push(Segment { address: param1, bytes: data[1..].to_vec(), name: if name.is_empty() { format!("{param1:04X}") } else { name } });
                        }
                        _ => {}
                    }
                    i += 1;
                }
            }
            i += 1;
        }
        if segments.is_empty() {
            return Err(crate::i18n::tr("There's no block of machine code on this tape (a CODE block with a header). Programs that load themselves with a loader of their own aren't taken apart yet.").into());
        }
        Ok(Original { kind: Kind::Tap, segments, starts, acorn: None })
    }

    fn from_sna(sna: &[u8]) -> Result<Original, String> {
        if sna.len() != 49179 {
            return Err(crate::i18n::tr("Only a 48K snapshot (49,179 bytes) can be rebuilt.").into());
        }
        let ram = sna[27..].to_vec();
        let sp = usize::from(u16::from_le_bytes([sna[23], sna[24]]));
        // The snapshot starts by returning, so the address it carries on from is on the stack.
        let start = sp.checked_sub(0x4000).and_then(|at| ram.get(at..at + 2)).map(|b| u16::from_le_bytes([b[0], b[1]]));
        Ok(Original { kind: Kind::Sna, segments: vec![Segment { address: 0x4000, bytes: ram, name: "RAM".into() }], starts: start.into_iter().collect(), acorn: None })
    }

    /// The program as the machine runs it with `assembled` in place of the original's code: a tape with each block
    /// of code made again, or the snapshot with its memory.
    pub fn with_code_of(&self, original: &[u8], assembled: &[Option<u8>]) -> Result<Vec<u8>, String> {
        let part = |segment: &Segment| -> Vec<u8> { (segment.address..segment.end()).map(|a| assembled.get(a).copied().flatten().unwrap_or(0)).collect() };
        match self.kind {
            // The program's own file, made again: the file is what is run.
            Kind::Acorn => Ok(part(&self.segments[0])),
            Kind::Sna => {
                let mut sna = original.to_vec();
                let segment = &self.segments[0];
                sna.splice(27.., part(segment));
                Ok(sna)
            }
            Kind::Tap => {
                let mut out = Vec::new();
                let blocks = tape_blocks(original)?;
                let mut i = 0;
                while i < blocks.len() {
                    let block = &blocks[i];
                    out.extend(crate::basic::tap_block(block[0], &block[1..]));
                    if block.first() == Some(&0) && block.len() == 18 && block[1] == 3 {
                        let address = usize::from(u16::from_le_bytes([block[14], block[15]]));
                        let length = usize::from(u16::from_le_bytes([block[12], block[13]]));
                        if let (Some(data), Some(segment)) = (blocks.get(i + 1), self.segments.iter().find(|s| s.address == address && s.bytes.len() == length)) {
                            out.extend(crate::basic::tap_block(data[0], &part(segment)));
                            i += 1;
                        }
                    }
                    i += 1;
                }
                Ok(out)
            }
        }
    }

    /// Limoniter's disassembly of it, as source that assembles to the same bytes.
    pub fn source(&self, name: &str) -> Result<String, String> {
        if let (Some(program), Some(segment)) = (&self.acorn, self.segments.first()) {
            return Ok(crate::rebuild_acorn::source(program.machine, name, segment, program, &self.starts));
        }
        let mut text = format!("; {name}, taken apart by Limoniter. It assembles to exactly the bytes of the original; the work now is to make\n; it readable (names, comments, tables) while it still does. REBUILD.md says how.\n");
        for segment in &self.segments {
            let inside: Vec<u16> = self.starts.iter().copied().filter(|s| (segment.address..segment.end()).contains(&usize::from(*s))).collect();
            // Code with no known start is traced from its first byte.
            let inside = if inside.is_empty() { vec![segment.address as u16] } else { inside };
            let listing = crate::disasm::disassemble_checked_for(Cpu::Z80, &segment.bytes, segment.address as u16, &inside, false);
            text.push_str(&format!("\n; ---- {} at ${:04X}, {} bytes ----\n", segment.name, segment.address, segment.bytes.len()));
            if !listing.lines().take(6).any(|l| l.trim_start().to_ascii_lowercase().starts_with("org")) {
                text.push_str(&format!("        ORG ${:04X}\n", segment.address));
            }
            text.push_str(&listing);
            if !text.ends_with('\n') {
                text.push('\n');
            }
        }
        // F9 starts the program where the source says: the BASIC loader's USR, if the tape had one.
        if let Some(first) = self.starts.first().filter(|s| usize::from(**s) != self.segments[0].address)
            && let Some(label) = text.lines().find_map(|l| label_at(l, *first))
        {
            text.push_str(&format!("\n        END {label}\n"));
        }
        Ok(text)
    }
}

/// The label a disassembly line gives an address, when the line is the label's own (`L8000:` or `L8000 ld a,0`).
fn label_at(line: &str, address: u16) -> Option<String> {
    let word = line.split(|c: char| c.is_whitespace() || c == ':' || c == ';').next()?;
    if word.is_empty() || !line.starts_with(word) {
        return None;
    }
    let digits = format!("{address:04X}");
    let upper = word.to_ascii_uppercase();
    (upper.ends_with(&digits) && word.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')).then(|| word.to_string())
}

// ---------- Assembling as F9 does ----------

/// The source assembled with Limoniter's own assembler, as the editor does for F9.
pub fn assemble(path: &Path, text: &str) -> Assembly {
    assemble_for(Machine::Spectrum, path, text)
}

/// The same for a machine's own processor.
pub fn assemble_for(machine: Machine, path: &Path, text: &str) -> Assembly {
    crate::assemblers::assemble_own(machine.cpu(), path, text).assembly
}

/// Each address's byte as assembled, or nothing where the source puts none.
pub fn assembled_memory(assembly: &Assembly) -> Vec<Option<u8>> {
    let mut memory = vec![None; 0x10000];
    for chunk in &assembly.chunks {
        for (i, byte) in chunk.bytes.iter().enumerate() {
            if let Some(slot) = usize::try_from(chunk.address).ok().and_then(|a| memory.get_mut(a + i)) {
                *slot = Some(*byte);
            }
        }
    }
    memory
}

/// The problems of an assembly that failed, as lines for the agent.
fn problem_lines(assembly: &Assembly, source: &str) -> Vec<String> {
    let lines: Vec<&str> = source.lines().collect();
    assembly
        .problems
        .iter()
        .take(10)
        .map(|p| {
            let text = if p.file == 0 { lines.get(p.line).map(|l| l.trim().to_string()).unwrap_or_default() } else { String::new() };
            let file = assembly.files.get(p.file).map(|f| f.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned())).unwrap_or_default();
            format!("{file} line {}: {}  `{text}`", p.line + 1, p.message)
        })
        .collect()
}

/// Whether the source gives back every byte of the original: what making the project checks of the disassembly.
fn gives_back(machine: Machine, original: &Original, source: &str) -> Result<(), String> {
    let assembly = assemble_for(machine, Path::new(SOURCE), source);
    if !assembly.ok() {
        return Err(problem_lines(&assembly, source).join("\n"));
    }
    let memory = assembled_memory(&assembly);
    for segment in &original.segments {
        if let Some(at) = (segment.address..segment.end()).find(|a| memory[*a] != Some(segment.bytes[*a - segment.address])) {
            return Err(crate::i18n::tf!("The disassembly doesn't assemble to the same bytes: the first difference is at ${:04X}.", at));
        }
    }
    Ok(())
}

// ---------- Making the project ----------

/// The log's heading and the explanation of the rounds, which the checks add to.
fn rebuild_md(name: &str, settings: &Settings, original: &Original) -> String {
    let parts = original.segments.iter().map(|s| format!("{} at ${:04X}, {} bytes", s.name, s.address, s.bytes.len())).collect::<Vec<_>>().join("; ");
    let extra = match &original.acorn {
        Some(program) => {
            let says = program.says.iter().map(|l| format!("- {}", l.replace('\n', " "))).collect::<Vec<_>>().join("\n");
            format!("The program is the file {} (started at ${:04X}) taken from `original/{}`. The source is 6502 in Limoniter's assembler's dialect, with the MOS's calls and the hardware named. The screen comparison needs the person's own ROMs; it puts the file in RAM at its load address and jumps to its start once the machine is at BASIC's prompt, the same for both versions. The disc or tape isn't in the machine, so a program that loads more files can't find them, and the screens then only say how it is up to there. What was found on the way:\n\n{says}\n\n", program.name, program.exec, settings.program)
        }
        None => String::new(),
    };
    format!(
        "# Rebuilding {name}\n\n\
         The aim: source in `{SOURCE}` that a person can read, with names and comments, and that builds exactly the same program as the one in `original/{program}` ({machine}; {parts}).\n\n\
         The source starts as Limoniter's disassembly, which already assembles to the same bytes. Keep it that way while you improve it.\n\n\
         {extra}\
         ## How the rounds go\n\n\
         1. **Study.** Read the disassembly. Record what you find out, what you guess and what you can't tell with `record_note` (findings, guesses and unknowns, at addresses).\n\
         2. **Build.** Name labels, split routines, write comments, turn data into tables (DB, DW, DS, EQU). Edit only `src/`.\n\
         3. **Check.** `check_rebuild` assembles the source and compares it with the original byte by byte. `compare_screens` runs both in the built-in machine and compares the pictures.\n\
         4. Next round. Settle notes you have answered; ask the person with `ask_the_person` when a choice is theirs.\n\n\
         `original/` is never changed: its SHA-1 is kept by Limoniter, and the checks refuse to run if it differs.\n\n\
         {LOG_HEADING}\n\n\
         | Round | When | Check | Result |\n| --- | --- | --- | --- |\n",
        program = settings.program,
        machine = settings.machine.name(),
    )
}

/// Makes the rebuild project in `root` (a new or empty folder) from the program at `program`.
pub fn make(root: &Path, program: &Path, machine: Machine, agent: &str) -> Result<Settings, String> {
    make_choosing(root, program, machine, agent, "")
}

/// The same, for a program that is one file among those on a disc or tape: `choice` names it (the one the disc starts,
/// if it's empty).
pub fn make_choosing(root: &Path, program: &Path, machine: Machine, agent: &str, choice: &str) -> Result<Settings, String> {
    let file_name = program.file_name().map(|n| n.to_string_lossy().into_owned()).ok_or_else(|| crate::i18n::tr("Choose the program to rebuild.").to_string())?;
    let bytes = std::fs::read(program).map_err(|e| crate::i18n::tf!("{} couldn't be read: {e}", program.display()))?;
    let original = Original::read_for(machine, &file_name, &bytes, choice)?;
    if root.exists() && std::fs::read_dir(root).map_err(|e| e.to_string())?.next().is_some() {
        return Err(crate::i18n::tf!("{} already has files in it. Choose a folder that's new or empty.", root.display()));
    }
    let name = Path::new(&file_name).file_stem().map_or_else(|| file_name.clone(), |s| s.to_string_lossy().into_owned());
    let source = original.source(&name)?;
    gives_back(machine, &original, &source)?;
    let file = original.acorn.as_ref().map(|a| a.name.clone()).unwrap_or_default();
    let settings = Settings { program: file_name.clone(), sha1: sha1_hex(&bytes), machine, file, agent: agent.to_string() };
    let write = |relative: &str, bytes: &[u8]| -> Result<(), String> {
        let path = root.join(relative);
        std::fs::create_dir_all(path.parent().unwrap_or(root)).map_err(|e| crate::i18n::tf!("{} couldn't be made: {e}", root.display()))?;
        crate::codec::write_file(&path, bytes).map_err(|e| crate::i18n::tf!("{} couldn't be written: {e}", path.display()))
    };
    write(&format!("original/{file_name}"), &bytes)?;
    write(SOURCE, source.as_bytes())?;
    write(LOG_FILE, rebuild_md(&name, &settings, &original).as_bytes())?;
    write(SETTINGS_FILE, settings.to_text().as_bytes())?;
    Ok(settings)
}

// ---------- The rounds ----------

/// One call of a check.
#[derive(Clone, Debug, PartialEq)]
pub struct Round {
    pub number: usize,
    pub when: String,
    /// "check_rebuild" or "compare_screens".
    pub check: String,
    /// Bytes matching, out of the original's.
    pub bytes: Option<(usize, usize)>,
    /// Pixels matching, out of the screen's.
    pub screens: Option<(usize, usize)>,
    pub summary: String,
    /// Pictures made, relative to the folder.
    pub pictures: Vec<String>,
}

impl Round {
    fn to_json(&self) -> Value {
        json!({ "number": self.number, "when": self.when, "check": self.check, "bytes": self.bytes.map(|(a, b)| [a, b]), "screens": self.screens.map(|(a, b)| [a, b]), "summary": self.summary, "pictures": self.pictures })
    }

    fn from_json(value: &Value) -> Option<Round> {
        let pair = |key: &str| value.get(key).and_then(Value::as_array).and_then(|a| Some((a.first()?.as_u64()? as usize, a.get(1)?.as_u64()? as usize)));
        Some(Round {
            number: value.get("number")?.as_u64()? as usize,
            when: value.get("when")?.as_str()?.to_string(),
            check: value.get("check")?.as_str()?.to_string(),
            bytes: pair("bytes"),
            screens: pair("screens"),
            summary: value.get("summary").and_then(Value::as_str).unwrap_or_default().to_string(),
            pictures: value.get("pictures").and_then(Value::as_array).map(|a| a.iter().filter_map(|p| p.as_str().map(str::to_string)).collect()).unwrap_or_default(),
        })
    }
}

/// One thing at a time writes the log.
static LOG_LOCK: Mutex<()> = Mutex::new(());

/// The rounds so far in a folder the agent works in.
pub fn rounds(work: &Path) -> Vec<Round> {
    let Ok(text) = std::fs::read_to_string(work.join(ROUNDS_FILE)) else { return Vec::new() };
    serde_json::from_str::<Value>(&text).ok().and_then(|v| v.as_array().map(|a| a.iter().filter_map(Round::from_json).collect())).unwrap_or_default()
}

/// Adds a round to the log: its file, and a row in REBUILD.md. The round gets its number here.
fn log_round(work: &Path, mut round: Round) -> Result<Round, String> {
    let _held = LOG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = rounds(work);
    round.number = all.last().map_or(1, |r| r.number + 1);
    round.when = chrono::Local::now().format("%Y-%m-%d %H:%M").to_string();
    all.push(round.clone());
    let file = work.join(ROUNDS_FILE);
    std::fs::create_dir_all(file.parent().unwrap_or(work)).map_err(|e| e.to_string())?;
    let text = serde_json::to_string_pretty(&Value::Array(all.iter().map(Round::to_json).collect())).map_err(|e| e.to_string())?;
    crate::codec::write_file(&file, text.as_bytes()).map_err(|e| e.to_string())?;
    // The same row goes in REBUILD.md, after the heading, even if the agent has written other things there.
    let md = work.join(LOG_FILE);
    let mut log = std::fs::read_to_string(&md).unwrap_or_default();
    if !log.contains(LOG_HEADING) {
        log.push_str(&format!("\n{LOG_HEADING}\n\n| Round | When | Check | Result |\n| --- | --- | --- | --- |\n"));
    }
    if !log.ends_with('\n') {
        log.push('\n');
    }
    log.push_str(&format!("| {} | {} | {} | {} |\n", round.number, round.when, round.check, round.summary.replace('|', "/").replace('\n', " ")));
    crate::codec::write_file(&md, log.as_bytes()).map_err(|e| e.to_string())?;
    Ok(round)
}

// ---------- The original, checked ----------

/// The project's settings and the original's bytes, refused if the file isn't the one the project was made from.
fn trusted_original(project: &Path) -> Result<(Settings, Vec<u8>, Original), String> {
    let settings = Settings::read(project).ok_or_else(|| "This isn't a rebuild project: there's no .limoniter/rebuild.json.".to_string())?;
    let file = project.join("original").join(&settings.program);
    let bytes = std::fs::read(&file).map_err(|e| format!("The original {} couldn't be read: {e}", file.display()))?;
    let now = sha1_hex(&bytes);
    if now != settings.sha1 {
        return Err(format!("The original has been changed: {} is {now}, and the project was made from {}. Nothing was checked. Restore original/{} (git checkout, or the person's own copy) and ask again.", settings.program, settings.sha1, settings.program));
    }
    let original = Original::read_for(settings.machine, &settings.program, &bytes, &settings.file)?;
    Ok((settings, bytes, original))
}

/// The source in the folder the agent works in, assembled as F9 does.
fn assembled_source(work: &Path, machine: Machine) -> Result<(Assembly, String), String> {
    let path = work.join(SOURCE);
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{} couldn't be read: {e}", path.display()))?;
    let path = std::path::absolute(&path).unwrap_or(path);
    Ok((assemble_for(machine, &path, &text), text))
}

// ---------- check_rebuild ----------

/// A byte that differs, and the line that made it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Differ {
    pub address: usize,
    pub original: u8,
    /// What the source made there, or nothing if it makes no byte there.
    pub rebuilt: Option<u8>,
    /// The line that made it, as "file line N: text".
    pub line: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ByteReport {
    /// The source didn't assemble; these are its problems.
    pub problems: Vec<String>,
    pub total: usize,
    pub matching: usize,
    pub first: Vec<Differ>,
    /// Bytes the source makes outside the original's.
    pub extra: usize,
}

impl ByteReport {
    pub fn same(&self) -> bool {
        self.problems.is_empty() && self.matching == self.total && self.extra == 0
    }

    pub fn text(&self) -> String {
        if !self.problems.is_empty() {
            return format!("The source doesn't assemble, so nothing could be compared. Problems:\n{}", self.problems.join("\n"));
        }
        if self.same() {
            return format!("The same, every byte: all {} bytes of the original are assembled from the source, and nothing else.", self.total);
        }
        let mut text = format!("{} of {} bytes match ({} differ", self.matching, self.total, self.total - self.matching);
        if self.extra > 0 {
            text.push_str(&format!("; the source also makes {} bytes outside the original's", self.extra));
        }
        text.push_str(").");
        for d in &self.first {
            text.push_str(&format!("\n${:04X}: original ${:02X}, rebuilt {}, {}", d.address, d.original, d.rebuilt.map_or_else(|| "nothing".to_string(), |b| format!("${b:02X}")), d.line));
        }
        if self.total - self.matching > self.first.len() {
            text.push_str(&format!("\n...and {} more.", self.total - self.matching - self.first.len()));
        }
        text
    }

    /// A line for the log.
    pub fn summary(&self) -> String {
        if !self.problems.is_empty() {
            return format!("doesn't assemble ({} problems)", self.problems.len());
        }
        if self.same() { format!("the same, every byte ({})", self.total) } else { format!("{} of {} bytes match", self.matching, self.total) }
    }
}

/// The source line that made the byte at `address`.
fn line_for(assembly: &Assembly, source: &str, address: usize) -> String {
    let lines: Vec<&str> = source.lines().collect();
    let placed = assembly.lines.iter().find(|p| !p.bytes.is_empty() && usize::try_from(p.address).is_ok_and(|a| a <= address && address < a + p.bytes.len()));
    match placed {
        Some(p) => {
            let file = assembly.files.get(p.file).and_then(|f| f.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let text = if p.file == 0 { lines.get(p.line).map(|l| l.trim().to_string()).unwrap_or_default() } else { String::new() };
            format!("from {file} line {}: `{text}`", p.line + 1)
        }
        None => "no line of the source makes a byte there".to_string(),
    }
}

/// Compares the source with the original. `project` holds `original/` and the settings; `work` is the folder the
/// agent works in (the same folder when it doesn't have a copy of its own).
pub fn check_bytes(project: &Path, work: &Path) -> Result<ByteReport, String> {
    let (settings, _, original) = trusted_original(project)?;
    let (assembly, source) = assembled_source(work, settings.machine)?;
    if !assembly.ok() {
        return Ok(ByteReport { problems: problem_lines(&assembly, &source), total: original.segments.iter().map(|s| s.bytes.len()).sum(), matching: 0, first: Vec::new(), extra: 0 });
    }
    let memory = assembled_memory(&assembly);
    let mut matching = 0;
    let mut first = Vec::new();
    let mut total = 0;
    let mut inside = vec![false; 0x10000];
    for segment in &original.segments {
        for (i, byte) in segment.bytes.iter().enumerate() {
            let address = segment.address + i;
            inside[address] = true;
            total += 1;
            if memory[address] == Some(*byte) {
                matching += 1;
            } else if first.len() < MOST_LISTED {
                first.push(Differ { address, original: *byte, rebuilt: memory[address], line: line_for(&assembly, &source, address) });
            }
        }
    }
    let extra = memory.iter().enumerate().filter(|(a, b)| b.is_some() && !inside[*a]).count();
    Ok(ByteReport { problems: Vec::new(), total, matching, first, extra })
}

// ---------- compare_screens ----------

/// A key pressed during a screen comparison.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyPress {
    pub frame: usize,
    pub key: char,
    /// How many frames it's held.
    pub hold: usize,
}

/// The keys named in a tool's arguments: `[{"frame": 100, "key": "Enter", "frames": 5}]`; "key" is a character, or
/// Enter or Space.
#[cfg(test)]
pub fn keys_from(args: &Value) -> Result<Vec<KeyPress>, String> {
    keys_from_for(Machine::Spectrum, args)
}

/// The same, for a machine's own keys.
pub fn keys_from_for(machine: Machine, args: &Value) -> Result<Vec<KeyPress>, String> {
    let Some(list) = args.get("keys").filter(|k| !k.is_null()) else { return Ok(Vec::new()) };
    let list = list.as_array().ok_or("keys is a list of {frame, key, frames}.")?;
    list.iter()
        .map(|k| {
            let frame = k.get("frame").and_then(Value::as_u64).ok_or("Each key needs the frame it's pressed at.")? as usize;
            let name = k.get("key").and_then(Value::as_str).ok_or("Each key needs a key: a character, Enter or Space.")?;
            let key = match name.to_ascii_lowercase().as_str() {
                "enter" | "return" => '\n',
                "space" => ' ',
                other if other.chars().count() == 1 => other.chars().next().unwrap_or(' '),
                _ => return Err(format!("The key {name:?} isn't one: give a single character, Enter or Space.")),
            };
            let known = if machine.is_acorn() { crate::rebuild_acorn::egui_key(key).is_some() } else { crate::zx_machine::keys_for(key).is_some() };
            if !known {
                return Err(format!("The {} has no key for {name:?}.", machine.name()));
            }
            Ok(KeyPress { frame, key, hold: k.get("frames").and_then(Value::as_u64).map_or(4, |f| f.clamp(1, 600) as usize) })
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct ScreenReport {
    pub frames: usize,
    pub total: usize,
    pub matching: usize,
    /// The pictures made, relative to the folder the agent works in: the original's, the rebuild's, the differences.
    pub pictures: Vec<String>,
    /// Why the machine couldn't be run (its ROMs aren't chosen), with what was compared instead, and its summary.
    pub cannot_run: Option<(String, String)>,
}

impl ScreenReport {
    pub fn percent(&self) -> f64 {
        if self.total == 0 { 100.0 } else { self.matching as f64 * 100.0 / self.total as f64 }
    }

    pub fn text(&self) -> String {
        if let Some((text, _)) = &self.cannot_run {
            return text.clone();
        }
        let how = if self.matching == self.total { "The same picture".to_string() } else { format!("{:.2}% of the picture matches ({} of {} pixels)", self.percent(), self.matching, self.total) };
        format!("{how} after {} frames. Pictures, in the project folder: {}.", self.frames, self.pictures.join(", "))
    }

    pub fn summary(&self) -> String {
        if let Some((_, summary)) = &self.cannot_run {
            return summary.clone();
        }
        if self.matching == self.total { format!("the same picture after {} frames", self.frames) } else { format!("{:.2}% of the picture matches after {} frames", self.percent(), self.frames) }
    }
}

/// Runs a program in the built-in machine for `frames` frames and gives its picture, keys pressed as asked.
fn run_picture(run: &crate::running::Runnable, frames: usize, keys: &[KeyPress]) -> Result<Vec<u8>, String> {
    let mut machine = crate::zx_machine::BuiltIn::start_with(run, None)?;
    for frame in 0..frames {
        for press in keys {
            let Some(pressed) = crate::zx_machine::keys_for(press.key) else { continue };
            if press.frame == frame {
                for key in pressed {
                    machine.key(key, true);
                }
            } else if press.frame + press.hold == frame {
                for key in pressed {
                    machine.key(key, false);
                }
            }
        }
        machine.frame()?;
    }
    Ok(machine.picture().to_vec())
}

fn save_picture(work: &Path, name: &str, size: (usize, usize), rgba: &[u8]) -> Result<String, String> {
    let relative = format!("{PICTURES}/{name}");
    let png = crate::agent_prompt::encode_png(size.0, size.1, rgba)?;
    let path = work.join(&relative);
    std::fs::create_dir_all(path.parent().unwrap_or(work)).map_err(|e| e.to_string())?;
    crate::codec::write_file(&path, &png).map_err(|e| e.to_string())?;
    Ok(relative)
}

/// How two pictures differ: the picture, with each pixel that differs in red and the rest faded.
pub fn difference_picture(a: &[u8], b: &[u8]) -> (Vec<u8>, usize, usize) {
    let mut out = Vec::with_capacity(a.len());
    let mut matching = 0;
    let mut total = 0;
    for (pa, pb) in a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0.iter()) {
        total += 1;
        if pa == pb {
            matching += 1;
            let grey = ((u16::from(pa[0]) + u16::from(pa[1]) + u16::from(pa[2])) / 3 / 3 + 60) as u8;
            out.extend([grey, grey, grey, 255]);
        } else {
            out.extend([255, 0, 0, 255]);
        }
    }
    (out, matching, total)
}

/// Runs the original and the rebuild for `frames` frames and compares what they draw. The pictures are saved in the
/// folder the agent works in; `round` names them.
pub fn compare_screens(project: &Path, work: &Path, frames: usize, keys: &[KeyPress], round: usize) -> Result<ScreenReport, String> {
    let (settings, bytes, original) = trusted_original(project)?;
    let frames = frames.clamp(1, MOST_FRAMES);
    let (assembly, source) = assembled_source(work, settings.machine)?;
    if !assembly.ok() {
        return Err(format!("The source doesn't assemble, so there's no rebuild to run:\n{}", problem_lines(&assembly, &source).join("\n")));
    }
    let rebuilt = original.with_code_of(&bytes, &assembled_memory(&assembly))?;
    if let (Some(program), Some(segment)) = (&original.acorn, original.segments.first()) {
        let outside = (!(segment.address..segment.end()).contains(&usize::from(program.exec))).then(|| crate::i18n::tr("This file's start address isn't inside it, so it can't be run by itself, and no screens were compared. Its bytes were compared instead.").to_string());
        let reason = if outside.is_some() { "it starts outside itself" } else { "no ROMs" };
        if let Some(why) = outside.or_else(|| crate::rebuild_acorn::cannot_run(settings.machine)) {
            let report = check_bytes(project, work)?;
            return Ok(ScreenReport { frames, total: 0, matching: 0, pictures: Vec::new(), cannot_run: Some((format!("{why}\n{}", report.text()), format!("couldn't run ({reason}); bytes: {}", report.summary()))) });
        }
        let run = |code: &[u8]| crate::rebuild_acorn::picture(settings.machine, segment.address as u16, program.exec, code, frames, keys);
        let ((width, height, picture_a), (_, _, picture_b)) = (run(&segment.bytes)?, run(&rebuilt)?);
        let (different, matching, total) = difference_picture(&picture_a, &picture_b);
        let size = (width, height);
        let pictures = vec![save_picture(work, &format!("round-{round}-original.png"), size, &picture_a)?, save_picture(work, &format!("round-{round}-rebuild.png"), size, &picture_b)?, save_picture(work, &format!("round-{round}-different.png"), size, &different)?];
        return Ok(ScreenReport { frames, total, matching, pictures, cannot_run: None });
    }
    let run_of = |name: &str, bytes: Vec<u8>| crate::running::Runnable::from_file(name, bytes).ok_or_else(|| format!("{name} isn't a program the built-in Spectrum knows how to run."));
    let (a, b) = (run_of(&settings.program, bytes)?, run_of(&settings.program, rebuilt)?);
    let (picture_a, picture_b) = (run_picture(&a, frames, keys)?, run_picture(&b, frames, keys)?);
    let (different, matching, total) = difference_picture(&picture_a, &picture_b);
    let size = (crate::zx_machine::WIDTH, crate::zx_machine::HEIGHT);
    let pictures = vec![save_picture(work, &format!("round-{round}-original.png"), size, &picture_a)?, save_picture(work, &format!("round-{round}-rebuild.png"), size, &picture_b)?, save_picture(work, &format!("round-{round}-different.png"), size, &different)?];
    Ok(ScreenReport { frames, total, matching, pictures, cannot_run: None })
}

// ---------- The tools ----------

/// The tools, as `tools/list` gives them.
pub fn tools() -> Value {
    json!([
        {
            "name": "check_rebuild",
            "description": "Rebuild projects only. Assembles src/main.asm as Limoniter's F9 does and compares the bytes with the original program, which is checked against its recorded SHA-1 first. Says 'the same, every byte', or lists the first differing addresses with both bytes and the source line that made each. Each call is a round, written in REBUILD.md.",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "openWorldHint": false }
        },
        {
            "name": "compare_screens",
            "description": "Rebuild projects only. Runs the original and the rebuild (the original with its code replaced by what src/main.asm assembles to) in Limoniter's built-in machine for a number of frames, 50 to a second, with keys pressed at given frames, and compares the pictures. Says how much matches and saves pictures of both and of the differences (red) under .limoniter/rebuild/, which you can look at. Each call is a round, written in REBUILD.md.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "frames": { "type": "integer", "minimum": 1, "maximum": MOST_FRAMES, "description": "How many frames to run (250 if not said)" },
                    "keys": {
                        "type": "array",
                        "description": "Keys to press, the same in both runs",
                        "items": { "type": "object", "properties": { "frame": { "type": "integer" }, "key": { "type": "string", "description": "A character, Enter or Space" }, "frames": { "type": "integer", "description": "How long it's held (4 if not said)" } }, "required": ["frame", "key"] }
                    }
                },
                "additionalProperties": false
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "openWorldHint": false }
        }
    ])
}

pub fn is_tool(name: &str) -> bool {
    matches!(name, "check_rebuild" | "compare_screens")
}

/// The project each session was started for (the folder with `original/`), by the session's name.
static PROJECTS: Mutex<Option<HashMap<String, PathBuf>>> = Mutex::new(None);

/// Says which project a session is rebuilding: its own folder may be a copy of it.
pub fn bind(who: &str, project: &Path) {
    PROJECTS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(who.to_string(), project.to_path_buf());
}

/// Answers a tool for the session `who`: the text, and whether it failed.
pub fn call(who: Option<&str>, tool: &str, args: &Value) -> (String, bool) {
    let Some(work) = crate::agent_notes::root_for(who) else { return ("There's no project open in Limoniter to check.".to_string(), true) };
    let project = who.and_then(|w| PROJECTS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(w).cloned())).unwrap_or_else(|| work.clone());
    match call_in(&project, &work, tool, args) {
        Ok(text) => (text, false),
        Err(text) => (text, true),
    }
}

/// The same for given folders: the project's, and the one the agent works in.
pub fn call_in(project: &Path, work: &Path, tool: &str, args: &Value) -> Result<String, String> {
    match tool {
        "check_rebuild" => {
            let report = check_bytes(project, work)?;
            let round = log_round(work, Round { number: 0, when: String::new(), check: tool.to_string(), bytes: Some((report.matching, report.total)), screens: None, summary: report.summary(), pictures: Vec::new() })?;
            Ok(format!("Round {}. {}", round.number, report.text()))
        }
        "compare_screens" => {
            let frames = args.get("frames").and_then(Value::as_u64).map_or(DEFAULT_FRAMES, |f| f as usize);
            let machine = Settings::read(project).map_or(Machine::Spectrum, |s| s.machine);
            let keys = keys_from_for(machine, args)?;
            let number = rounds(work).last().map_or(1, |r| r.number + 1);
            let report = compare_screens(project, work, frames, &keys, number)?;
            let round = log_round(work, Round { number: 0, when: String::new(), check: tool.to_string(), bytes: None, screens: report.cannot_run.is_none().then_some((report.matching, report.total)), summary: report.summary(), pictures: report.pictures.clone() })?;
            Ok(format!("Round {}. {}", round.number, report.text()))
        }
        _ => Err(format!("{tool} isn't a rebuild tool.")),
    }
}

#[cfg(test)]
#[path = "rebuild_tests.rs"]
mod tests;
