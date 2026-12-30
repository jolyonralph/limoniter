//! Assemblers: Limoniter's own, and the ones people already use (sjasmplus and pasmo for the Z80), found the way
//! emulators are. Whichever assembles a program, what comes back is the same: the bytes at their addresses, which
//! source line made which, and the problems, so running, the debugger and the problems' marks work alike.

use crate::asm::{self, Assembly, Problem};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// A processor Limoniter assembles for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cpu {
    Z80,
    M6502,
    M6809,
    M68k,
    /// The x86, from the 8086 to the 386 and on, in NASM's syntax.
    X86,
    /// The Archimedes' ARM (ARM2 and ARM3), in Acorn's syntax.
    Arm,
    /// The Game Boy's Sharp SM83, in RGBDS's syntax.
    Sm83,
    /// Sony's SPC700, the SNES's sound processor, in Sony's syntax.
    Spc700,
    /// AT&T's DSP3210, the signal processor of the Amiga 5000, in AT&T's syntax.
    Dsp3210,
}

impl Cpu {
    pub const ALL: [Cpu; 9] = [Cpu::Z80, Cpu::M6502, Cpu::M6809, Cpu::M68k, Cpu::X86, Cpu::Arm, Cpu::Sm83, Cpu::Spc700, Cpu::Dsp3210];

    pub fn name(self) -> &'static str {
        match self {
            Cpu::Z80 => "Z80",
            Cpu::M6502 => "6502",
            Cpu::M6809 => "6809",
            Cpu::M68k => "68000",
            Cpu::X86 => "x86",
            Cpu::Arm => "ARM",
            Cpu::Sm83 => "SM83 (Game Boy)",
            Cpu::Spc700 => "SPC700 (SNES sound)",
            Cpu::Dsp3210 => "DSP3210 (Amiga 5000)",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Cpu::Z80 => "z80",
            Cpu::M6502 => "6502",
            Cpu::M6809 => "6809",
            Cpu::M68k => "68000",
            Cpu::X86 => "x86",
            Cpu::Arm => "arm",
            Cpu::Sm83 => "sm83",
            Cpu::Spc700 => "spc700",
            Cpu::Dsp3210 => "dsp3210",
        }
    }

    /// The processor whose source a highlighting language is.
    pub fn for_language(language: &str) -> Option<Cpu> {
        match language {
            "Assembly Z80" => Some(Cpu::Z80),
            "Assembly 6502" | crate::highlight::ASM_BEEBASM => Some(Cpu::M6502),
            "Assembly 6809" => Some(Cpu::M6809),
            "Assembly 680x0" | crate::highlight::ASM_680X0_GNU => Some(Cpu::M68k),
            "Assembly 80x86" => Some(Cpu::X86),
            "Assembly ARM (ARM2 and ARM3)" => Some(Cpu::Arm),
            crate::highlight::ASM_SM83 => Some(Cpu::Sm83),
            crate::highlight::ASM_SPC700 => Some(Cpu::Spc700),
            crate::highlight::ASM_DSP3210 => Some(Cpu::Dsp3210),
            _ => None,
        }
    }

    pub fn isa(self) -> &'static dyn asm::Isa {
        match self {
            Cpu::Z80 => &asm::z80::Z80,
            Cpu::M6502 => &asm::m6502::M6502,
            Cpu::M6809 => &asm::m6809::M6809,
            Cpu::M68k => &asm::m68k::M68k,
            Cpu::X86 => &asm::x86::X86,
            Cpu::Arm => &asm::arm::Arm,
            Cpu::Sm83 => &asm::sm83::Sm83,
            Cpu::Spc700 => &asm::spc700::Spc700,
            Cpu::Dsp3210 => &asm::dsp3210::Dsp3210,
        }
    }
}

/// How an assembler is run and its output read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    /// sjasmplus: a listing gives every line's address and bytes, and SAVEBIN the memory.
    Sjasmplus,
    /// pasmo: makes a tape with a BASIC loader itself.
    Pasmo,
    /// ACME: makes a Commodore program, and a report of each line's address and bytes.
    Acme,
    /// lwasm: makes a Color Computer binary, and a listing of each line's address and bytes.
    Lwasm,
    /// vasm (Motorola syntax): makes a plain binary, and a listing.
    Vasm,
    /// KickAssembler, a Java program: makes a Commodore program, and a debug file of each line's address.
    KickAss,
    /// 64tass: makes a Commodore program, and a listing of each line's address and bytes.
    Tass64,
    /// BeebAsm: makes the disc image its SAVEs and PUTFILEs describe, for the BBC Micro.
    Beebasm,
    /// GNU as for the Amiga (m68k-amigaos-as): makes an object file and a listing; its linker beside it makes the
    /// Amiga program. It reads GNU as's own way of writing 68000 source, not Motorola's.
    GnuAs,
}

/// An assembler of someone else's.
pub struct External {
    pub id: &'static str,
    pub name: &'static str,
    pub cpu: Cpu,
    pub programs: &'static [&'static str],
    pub folder_hints: &'static [&'static str],
    pub style: Style,
    pub website: &'static str,
}

pub const KNOWN: [External; 9] = [
    External { id: "sjasmplus", name: "sjasmplus", cpu: Cpu::Z80, programs: &["sjasmplus"], folder_hints: &["sjasmplus"], style: Style::Sjasmplus, website: "https://github.com/z00m128/sjasmplus" },
    External { id: "pasmo", name: "Pasmo", cpu: Cpu::Z80, programs: &["pasmo"], folder_hints: &["pasmo"], style: Style::Pasmo, website: "https://pasmo.speccy.org" },
    External { id: "lwasm", name: "lwasm (LWTOOLS)", cpu: Cpu::M6809, programs: &["lwasm"], folder_hints: &["lwtools", "lwasm"], style: Style::Lwasm, website: "http://www.lwtools.ca" },
    External { id: "vasm", name: "vasm", cpu: Cpu::M68k, programs: &["vasmm68k_mot"], folder_hints: &["vasm"], style: Style::Vasm, website: "http://sun.hasenbraten.de/vasm/" },
    External { id: GNU_AS, name: "GNU as (m68k-amigaos-as)", cpu: Cpu::M68k, programs: &["m68k-amigaos-as"], folder_hints: &["amiga-gcc", "amiga"], style: Style::GnuAs, website: "https://codeberg.org/bebbo/amiga-gcc" },
    External { id: "acme", name: "ACME", cpu: Cpu::M6502, programs: &["acme"], folder_hints: &["acme"], style: Style::Acme, website: "https://sourceforge.net/projects/acme-crossass/" },
    External { id: "kickass", name: "KickAssembler", cpu: Cpu::M6502, programs: &["kickass"], folder_hints: &["kickass"], style: Style::KickAss, website: "http://theweb.dk/KickAssembler/" },
    External { id: "beebasm", name: "BeebAsm", cpu: Cpu::M6502, programs: &["beebasm"], folder_hints: &["beebasm"], style: Style::Beebasm, website: "https://github.com/stardot/beebasm" },
    External { id: "64tass", name: "64tass", cpu: Cpu::M6502, programs: &["64tass"], folder_hints: &["64tass", "tass64"], style: Style::Tass64, website: "https://sourceforge.net/projects/tass64/" },
];

/// Limoniter's own assembler's name in the settings.
pub const OWN: &str = "limoniter";
/// GNU as's id, for the 68000 source written in its own way.
pub const GNU_AS: &str = "gnu-as";

/// Whether source in a highlighting language is 68000 source written as GNU as reads it, rather than as Motorola
/// wrote it (as vasm, Devpac and Limoniter's own assembler read it).
pub fn is_gnu_source(language: &str) -> bool {
    language == crate::highlight::ASM_680X0_GNU
}

/// Why an assembler can't build source, when it reads the other way of writing 68000 source: GNU as reads only
/// its own, and the others only Motorola's.
pub fn wrong_dialect(choice: &Choice, gnu_source: bool) -> Option<String> {
    let gnu_assembler = matches!(choice, Choice::Program { id, .. } if *id == GNU_AS);
    match (gnu_source, gnu_assembler) {
        (true, false) => Some(crate::i18n::tf!("This is 68000 source written for GNU as (m68k-amigaos-as), which {} can't read: it reads Motorola's way of writing (vasm's and Devpac's). Choose GNU as for 68000 source in Retro, Set up, Assemblers, or choose Assembly 680x0 as the language if it's really Motorola's.", choice.name())),
        (false, true) => Some(crate::i18n::tr("This is 68000 source written Motorola's way (vasm's and Devpac's), which GNU as can't read. Choose another assembler for 68000 source in Retro, Set up, Assemblers, or choose Assembly 680x0 (GNU as) as the language if it's really GNU as's.").into()),
        _ => None,
    }
}

/// Which assembler a processor's source is assembled with: Limoniter's own, or a program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    Own,
    Program { id: &'static str, path: PathBuf },
}

impl Choice {
    pub fn name(&self) -> String {
        match self {
            Choice::Own => crate::i18n::tr("Limoniter's own").into(),
            Choice::Program { id, path } => format!("{} ({})", external(id).map_or(*id, |e| e.name), path.display()),
        }
    }

    /// As kept in the settings.
    pub fn setting(&self) -> String {
        match self {
            Choice::Own => OWN.into(),
            Choice::Program { id, path } => format!("{id}\u{2}{}", path.display()),
        }
    }

    pub fn from_setting(value: &str) -> Choice {
        match value.split_once('\u{2}') {
            Some((id, path)) => match KNOWN.iter().find(|e| e.id == id) {
                Some(found) => Choice::Program { id: found.id, path: PathBuf::from(path) },
                None => Choice::Own,
            },
            None => Choice::Own,
        }
    }
}

pub fn external(id: &str) -> Option<&'static External> {
    KNOWN.iter().find(|e| e.id == id)
}

/// The assemblers installed for a processor, where they are.
pub fn installed(cpu: Cpu) -> Vec<(&'static External, PathBuf)> {
    KNOWN
        .iter()
        .filter(|e| e.cpu == cpu)
        .filter_map(|e| match e.style {
            // KickAssembler is a .jar, run by Java.
            Style::KickAss => crate::c64_assemblers::find_kickass().map(|path| (e, path)),
            // Bebbo's amiga-gcc is installed in /opt/amiga unless asked otherwise, which isn't on the path.
            Style::GnuAs => crate::emulators::find_program(e.programs, e.folder_hints).or_else(crate::gnu_as::usual_place).map(|path| (e, path)),
            _ => crate::emulators::find_program(e.programs, e.folder_hints).map(|path| (e, path)),
        })
        .collect()
}

/// Which known assembler for a processor a program is, from its name: a renamed copy, such as sjasmplus-1.24.exe,
/// still counts. With only one known for the processor, a program of any name is taken to be that one.
pub fn recognise(cpu: Cpu, path: &Path) -> Option<&'static str> {
    let name = path.file_stem()?.to_string_lossy().to_ascii_lowercase();
    let mine: Vec<&External> = KNOWN.iter().filter(|e| e.cpu == cpu).collect();
    let by_name = mine.iter().find(|e| e.programs.iter().any(|p| name.contains(p)) || name.contains(e.id));
    by_name.or_else(|| if mine.len() == 1 { mine.first() } else { None }).map(|e| e.id)
}

/// What assembling gave: the program, and, from another assembler, the file it made ready to run.
pub struct Assembled {
    pub assembly: Assembly,
    /// The source as it was assembled, for Limoniter's own assembler: to assemble it again elsewhere.
    pub source: Option<String>,
    pub tape: Option<(crate::running::Format, Vec<u8>)>,
    /// What the assembler printed, for the Output panel.
    pub printed: Vec<String>,
}

/// What Limoniter's own assembler starts with for a processor: for 680x0 source, the processor chosen in the
/// settings (MACHINE in the source wins over it).
fn own_settings(cpu: Cpu) -> Vec<(&'static str, i64)> {
    match cpu {
        Cpu::M68k => {
            let mut settings = vec![(asm::m68k::SETTING, asm::m68k::chosen().id())];
            // The maths coprocessor chosen beside it, as vasm's -m68881 chooses one.
            if asm::m68k::chosen_fpu() != asm::m68k::Fpu::None {
                settings.push((asm::m68k::FPU_SETTING, asm::m68k::chosen_fpu().id()));
            }
            // And the 68851 MMU, as vasm's -m68851 chooses it.
            if asm::m68k::chosen_mmu() != asm::m68k::Mmu::None {
                settings.push((asm::m68k::MMU_SETTING, asm::m68k::chosen_mmu().id()));
            }
            settings
        }
        _ => Vec::new(),
    }
}

/// Assembles with Limoniter's own assembler. `text` is the source as it is in the editor.
pub fn assemble_own(cpu: Cpu, path: &Path, text: &str) -> Assembled {
    let assembly = assemble_own_at(cpu, path, text, 0);
    Assembled { assembly, source: Some(text.to_string()), tape: None, printed: Vec::new() }
}

/// Assembles with Limoniter's own assembler to run: the same, except that 68000 source for the Amiga is made into
/// an Amiga executable, its sections as hunks, with its labels in it for debuggers.
pub fn assemble_own_to_run(cpu: Cpu, path: &Path, text: &str) -> Assembled {
    if cpu == Cpu::M68k && asm::hunk::is_amiga_source(text) {
        let files: std::cell::RefCell<std::collections::HashMap<PathBuf, Result<Vec<u8>, String>>> = Default::default();
        let read = |p: &Path| files.borrow_mut().entry(p.to_path_buf()).or_insert_with(|| std::fs::read(p).map_err(|e| e.to_string())).clone();
        // The NDK's headers and _LVO offsets, as for any 68000 source.
        let ndk = crate::amiga_ndk::current();
        let lvo = |name: &str| ndk.as_ref().and_then(|n| n.lvo(name));
        let options = asm::Options { folders: ndk.as_ref().and_then(|n| n.include_folder()).into_iter().collect(), values: ndk.as_ref().map(|_| &lvo as &dyn Fn(&str) -> Option<i64>), settings: own_settings(cpu) };
        let (assembly, file) = asm::hunk::assemble_executable(path, text, &read, true, &options);
        return Assembled { assembly, source: Some(text.to_string()), tape: file.map(|bytes| (crate::running::Format::Hunk, bytes)), printed: Vec::new() };
    }
    assemble_own(cpu, path, text)
}

/// The same, as if it were `base` further on. 68000 source, which may be for the Amiga, can draw on the NDK when
/// there's one: INCLUDE finds its headers, and an _LVO name the source doesn't define is the function's offset.
pub fn assemble_own_at(cpu: Cpu, path: &Path, text: &str, base: i64) -> Assembly {
    // Each file is read once, not on every pass.
    let files: std::cell::RefCell<std::collections::HashMap<PathBuf, Result<Vec<u8>, String>>> = Default::default();
    let read = |p: &Path| files.borrow_mut().entry(p.to_path_buf()).or_insert_with(|| std::fs::read(p).map_err(|e| e.to_string())).clone();
    let ndk = if cpu == Cpu::M68k { crate::amiga_ndk::current() } else { None };
    let lvo = |name: &str| ndk.as_ref().and_then(|n| n.lvo(name));
    let options = asm::Options { folders: ndk.as_ref().and_then(|n| n.include_folder()).into_iter().collect(), values: ndk.as_ref().map(|_| &lvo as &dyn Fn(&str) -> Option<i64>), settings: own_settings(cpu) };
    asm::assemble_with(cpu.isa(), path, text, &read, base, &options)
}

/// Assembles a saved file with someone else's assembler.
pub fn assemble_external(found: &External, program: &Path, source: &Path) -> Result<Assembled, String> {
    let work = std::env::temp_dir().join(format!("limoniter-asm-{}-{}", std::process::id(), found.id));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| crate::i18n::tf!("A folder to assemble in couldn't be made: {e}"))?;
    let result = match found.style {
        Style::Sjasmplus => sjasmplus(program, source, &work),
        Style::Pasmo => pasmo(program, source, &work),
        Style::Acme => acme(program, source, &work),
        Style::Lwasm => lwasm(program, source, &work),
        Style::Vasm => vasm(program, source, &work),
        Style::KickAss => crate::c64_assemblers::kickass(program, source, &work),
        Style::Tass64 => crate::c64_assemblers::tass64(program, source, &work),
        Style::Beebasm => beebasm(program, source, &work),
        Style::GnuAs => crate::gnu_as::assemble(program, source, &work),
    };
    let _ = std::fs::remove_dir_all(&work);
    result
}

/// Runs a program in a folder, giving up after a while; what it printed, and whether it succeeded.
pub(crate) fn run(program: &Path, args: &[String], folder: &Path) -> Result<(bool, Vec<String>), String> {
    let mut command = crate::platform::command(program);
    command.args(args).current_dir(folder).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    let mut child = command.spawn().map_err(|e| crate::i18n::tf!("{} couldn't be started: {e}", program.display()))?;
    let started = std::time::Instant::now();
    loop {
        if child.try_wait().map_err(|e| e.to_string())?.is_some() {
            break;
        }
        if started.elapsed() > Duration::from_secs(60) {
            let _ = child.kill();
            return Err(crate::i18n::tf!("{} took over a minute, so it was stopped.", program.display()));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    let mut printed: Vec<String> = String::from_utf8_lossy(&output.stdout).lines().map(str::to_string).collect();
    printed.extend(String::from_utf8_lossy(&output.stderr).lines().map(str::to_string));
    Ok((output.status.success(), printed))
}

fn sjasmplus(program: &Path, source: &Path, work: &Path) -> Result<Assembled, String> {
    let text = std::fs::read_to_string(source).unwrap_or_default();
    // A wrapper includes the program and saves the memory it made, as the device sees it.
    let has_device = text.lines().any(|line| asm::strip_comment(line).split_whitespace().take(2).any(|w| w.eq_ignore_ascii_case("device")));
    let mut wrapper = String::new();
    if !has_device {
        wrapper.push_str(" DEVICE ZXSPECTRUM48\n");
    }
    wrapper.push_str(&format!(" INCLUDE \"{}\"\n SAVEBIN \"{}\",0,65536\n", source.display(), work.join("memory.bin").display()));
    std::fs::write(work.join("wrapper.asm"), wrapper).map_err(|e| e.to_string())?;
    let folder = source.parent().unwrap_or(Path::new("."));
    let args = vec!["--nologo".to_string(), "--zxnext".into(), "--fullpath".into(), format!("--lst={}", work.join("out.lst").display()), format!("--sym={}", work.join("out.sym").display()), work.join("wrapper.asm").display().to_string()];
    let (_, printed) = run(program, &args, folder)?;
    let mut assembly = Assembly { files: vec![source.to_path_buf()], ..Assembly::default() };
    for line in &printed {
        if let Some((file, number, message)) = problem_line(line) {
            let file = file_index(&mut assembly, &file, source);
            assembly.problems.push(Problem { file, line: number.saturating_sub(1), message });
        }
    }
    let mut reached = None;
    if let Ok(listing) = std::fs::read_to_string(work.join("out.lst")) {
        reached = read_listing(&listing, &mut assembly, source);
    }
    if let Ok(symbols) = std::fs::read_to_string(work.join("out.sym")) {
        for line in symbols.lines() {
            if let Some((name, value)) = line.split_once(": EQU ")
                && let Ok(value) = i64::from_str_radix(value.trim().trim_start_matches("0x"), 16)
            {
                assembly.symbols.insert(name.trim().to_string(), value);
            }
        }
    }
    // The memory as the program left it, for the lines' bytes; the listing only shows the first few of a line's.
    if let Ok(memory) = std::fs::read(work.join("memory.bin")) {
        for placed in &mut assembly.lines {
            let from = placed.address as usize;
            let length = placed.bytes.len();
            if let Some(bytes) = memory.get(from..from + length) {
                placed.bytes = bytes.to_vec();
            }
        }
        // The memory from the first byte made to the last: lines like DS show no bytes in the listing, but filled
        // the memory all the same.
        let low = assembly.lines.iter().filter(|p| !p.bytes.is_empty()).map(|p| p.address).min();
        let high = assembly.lines.iter().map(|p| p.address + p.bytes.len() as i64).chain(reached).max();
        if let (Some(low), Some(high)) = (low, high)
            && let Some(bytes) = memory.get(low as usize..(high as usize).min(memory.len()))
        {
            assembly.chunks = vec![asm::Chunk { address: low, bytes: bytes.to_vec() }];
        }
    } else if assembly.problems.is_empty() {
        assembly.problems.push(Problem { file: 0, line: 0, message: crate::i18n::tr("sjasmplus didn't save the memory it assembled").into() });
    }
    assembly.entry = ["start", "main", "begin", "entry"].iter().find_map(|name| assembly.symbols.iter().find(|(label, _)| label.eq_ignore_ascii_case(name)).map(|(_, v)| *v));
    assembly.device = text.lines().find_map(|line| {
        let words: Vec<&str> = asm::strip_comment(line).split_whitespace().collect();
        let at = words.iter().position(|w| w.eq_ignore_ascii_case("device"))?;
        words.get(at + 1).map(|w| w.trim_end_matches(',').to_ascii_uppercase())
    });
    Ok(Assembled { assembly, source: None, tape: None, printed })
}

/// sjasmplus's listing: each line's number, address and first bytes, under the file it's in. The bytes are only
/// counted here; the memory saved gives them all.
fn read_listing(listing: &str, assembly: &mut Assembly, source: &Path) -> Option<i64> {
    let mut files: Vec<usize> = Vec::new();
    // The furthest address a line of the program's own was at, after the last code: where a DS at the end ends.
    let mut furthest: Option<i64> = None;
    let first_code = |a: &Assembly| a.lines.first().map(|p| p.address);
    let mut last: Option<(usize, usize, i64)> = None;
    for line in listing.lines() {
        if let Some(name) = line.strip_prefix("# file opened: ") {
            let name = name.trim();
            // The wrapper isn't the user's.
            let index = if name.ends_with("wrapper.asm") { usize::MAX } else { file_index(assembly, name, source) };
            files.push(index);
            continue;
        }
        if line.starts_with("# file closed") {
            files.pop();
            continue;
        }
        let Some(&file) = files.last() else {
            continue;
        };
        if file == usize::MAX {
            continue;
        }
        let number_end = line.find(|c: char| !c.is_ascii_digit()).unwrap_or(0);
        let Ok(number) = line[..number_end].parse::<usize>() else {
            continue;
        };
        let rest = line[number_end..].trim_start_matches(['+', '~']);
        let mut words = rest.split_whitespace();
        let Some(address) = words.next().and_then(|a| i64::from_str_radix(a, 16).ok()) else {
            continue;
        };
        // The bytes are the two-digit hex words before the source starts, at a fixed column.
        let columns = &rest[rest.find(|c: char| !c.is_whitespace()).unwrap_or(0)..];
        let after_address = columns.get(4..).unwrap_or("");
        let field: String = after_address.chars().take(13).collect();
        let count = field.split_whitespace().take_while(|w| w.len() == 2 && w.chars().all(|c| c.is_ascii_hexdigit())).count();
        if count == 0 {
            if first_code(assembly).is_some_and(|first| address > first) {
                furthest = Some(furthest.map_or(address, |f: i64| f.max(address)));
            }
            continue;
        }
        let line_index = number - 1;
        match &mut last {
            Some((f, l, end)) if *f == file && *l == line_index && *end == address => {
                *end += count as i64;
                if let Some(placed) = assembly.lines.last_mut() {
                    placed.bytes.extend(std::iter::repeat_n(0, count));
                }
            }
            _ => {
                assembly.lines.push(asm::Placed { file, line: line_index, address, bytes: vec![0; count] });
                last = Some((file, line_index, address + count as i64));
            }
        }
    }
    furthest
}

pub(crate) fn file_index(assembly: &mut Assembly, name: &str, source: &Path) -> usize {
    let path = if Path::new(name).is_absolute() { PathBuf::from(name) } else { source.parent().unwrap_or(Path::new(".")).join(name) };
    let same = |a: &Path, b: &Path| a == b || a.file_name() == b.file_name() && (a.parent() == b.parent() || !a.is_absolute() || !b.is_absolute());
    if let Some(index) = assembly.files.iter().position(|f| same(f, &path)) {
        return index;
    }
    assembly.files.push(path);
    assembly.files.len() - 1
}

/// A problem as assemblers print it: "file.asm(12): error: what", "file.asm:12: what", or pasmo's
/// "ERROR on line 12 of file file.asm".
pub fn problem_line(line: &str) -> Option<(String, usize, String)> {
    // GNU as: "prog.s:12: Error: unknown operator", and its warnings, which aren't problems.
    if let Some((file, number, message, warning)) = crate::gnu_as::problem(line) {
        return (!warning).then_some((file, number, message));
    }
    // KickAssembler's and 64tass's ways.
    if let Some(found) = crate::c64_assemblers::problem_line(line) {
        return found;
    }
    // ACME: "Error - File prog.asm, line 5 (Zone <untitled>): Syntax error."
    if let Some(rest) = line.strip_prefix("Error - File ").or_else(|| line.strip_prefix("Serious error - File ")) {
        let (file, rest) = rest.split_once(", line ")?;
        let number_end = rest.find(|c: char| !c.is_ascii_digit())?;
        let message = rest.split_once("): ").map_or("", |(_, m)| m).trim_end_matches('.');
        return Some((file.to_string(), rest[..number_end].parse().ok()?, message.to_string()));
    }
    if let Some(rest) = line.strip_prefix("ERROR on line ") {
        let (number, file) = rest.split_once(" of file ")?;
        return Some((file.trim().to_string(), number.trim().parse().ok()?, String::new()));
    }
    let open = line.find('(')?;
    let close = open + line[open..].find(')')?;
    let after = line[close + 1..].trim_start().strip_prefix(':')?;
    let number: usize = line[open + 1..close].split(',').next()?.trim().parse().ok()?;
    let message = after.trim();
    // lwasm: "prog.asm(3) : ERROR : Bad opcode".
    let message = message.strip_prefix("error:").or_else(|| message.strip_prefix("ERROR :")).unwrap_or(message).trim();
    if message.starts_with("WARNING") {
        return None;
    }
    if message.starts_with("warning") {
        return None;
    }
    Some((line[..open].trim().to_string(), number, message.to_string()))
}

fn pasmo(program: &Path, source: &Path, work: &Path) -> Result<Assembled, String> {
    let tape = work.join("out.tap");
    let folder = source.parent().unwrap_or(Path::new("."));
    let args = vec!["--tapbas".to_string(), source.display().to_string(), tape.display().to_string()];
    let (ok, printed) = run(program, &args, folder)?;
    let mut assembly = Assembly { files: vec![source.to_path_buf()], ..Assembly::default() };
    // pasmo stops at its first problem: where on one line, what on the next.
    let mut lines = printed.iter().peekable();
    while let Some(line) = lines.next() {
        if let Some((file, number, _)) = problem_line(line) {
            let message = lines.peek().and_then(|next| next.strip_prefix("ERROR:")).map(|m| m.trim().to_string()).unwrap_or_else(|| crate::i18n::tr("pasmo found a problem here").into());
            let file = file_index(&mut assembly, &file, source);
            assembly.problems.push(Problem { file, line: number.saturating_sub(1), message });
        }
    }
    if !ok && assembly.problems.is_empty() {
        assembly.problems.push(Problem { file: 0, line: 0, message: printed.join(" ") });
    }
    let tape = if ok { std::fs::read(&tape).ok().map(|t| (crate::running::Format::Tap, t)) } else { None };
    Ok(Assembled { assembly, source: None, tape, printed })
}

fn vasm(program: &Path, source: &Path, work: &Path) -> Result<Assembled, String> {
    let out = work.join("out.bin");
    let listing = work.join("out.lst");
    let folder = source.parent().unwrap_or(Path::new("."));
    // Source for the Amiga is made into an Amiga executable by vasm itself, with only the hunks Kickstart 1.3 knows.
    let amiga = std::fs::read_to_string(source).is_ok_and(|text| asm::hunk::is_amiga_source(&text));
    let format: &[&str] = if amiga { &["-Fhunkexe", "-kick1hunks"] } else { &["-Fbin"] };
    let mut args: Vec<String> = format.iter().map(|f| f.to_string()).collect();
    args.extend(["-no-opt".to_string(), "-quiet".into(), "-o".into(), out.display().to_string(), "-L".into(), listing.display().to_string()]);
    // The processor chosen in the settings, as Limoniter's own assembler takes it (MACHINE in the source wins).
    let chosen = asm::m68k::chosen();
    if chosen != asm::m68k::Processor::M68000 {
        args.push(format!("-m{}", chosen.name().to_ascii_lowercase()));
    }
    if asm::m68k::chosen_fpu() != asm::m68k::Fpu::None {
        args.push(format!("-m{}", asm::m68k::chosen_fpu().name()));
    }
    if asm::m68k::chosen_mmu() != asm::m68k::Mmu::None {
        args.push(format!("-m{}", asm::m68k::chosen_mmu().name()));
    }
    // The NDK's headers, when there's one, for an Amiga program's INCLUDEs.
    if let Some(headers) = crate::amiga_ndk::current().and_then(|n| n.include_folder()) {
        args.push(format!("-I{}", headers.display()));
    }
    args.push(source.display().to_string());
    let (ok, printed) = run(program, &args, folder)?;
    let mut assembly = Assembly { files: vec![source.to_path_buf()], ..Assembly::default() };
    // "error 2030 in line 83 of \"prog.s\": displacement out of range"
    for line in &printed {
        let Some(rest) = line.strip_prefix("error ").or_else(|| line.strip_prefix("fatal error ")) else { continue };
        let Some((_, rest)) = rest.split_once(" in line ") else { continue };
        let Some((number, rest)) = rest.split_once(" of \"") else { continue };
        let Some((file, message)) = rest.split_once("\": ") else { continue };
        let file = file_index(&mut assembly, file, source);
        assembly.problems.push(Problem { file, line: number.trim().parse::<usize>().unwrap_or(1).saturating_sub(1), message: message.to_string() });
    }
    if !ok && assembly.problems.is_empty() {
        assembly.problems.push(Problem { file: 0, line: 0, message: printed.join(" ") });
    }
    // "00:00001000 60FE            \t     2: start: bra.s start", under "Source: \"prog.s\"".
    if let Ok(text) = std::fs::read_to_string(&listing) {
        let mut file = 0;
        for line in text.lines() {
            if let Some(name) = line.strip_prefix("Source: \"").and_then(|n| n.strip_suffix('"')) {
                file = file_index(&mut assembly, name, source);
                continue;
            }
            let Some((head, rest)) = line.split_once('\t') else { continue };
            let mut words = head.split_whitespace();
            let (Some(place), Some(bytes)) = (words.next(), words.next()) else { continue };
            let Some(address) = place.split_once(':').and_then(|(_, a)| i64::from_str_radix(a, 16).ok()) else { continue };
            if bytes.len() % 2 != 0 || !bytes.chars().all(|c| c.is_ascii_hexdigit()) {
                continue;
            }
            let number: usize = rest.trim_start().split(':').next().and_then(|n| n.trim().parse().ok()).unwrap_or(0);
            let bytes: Vec<u8> = (0..bytes.len()).step_by(2).filter_map(|i| u8::from_str_radix(&bytes[i..i + 2], 16).ok()).collect();
            assembly.lines.push(asm::Placed { file, line: number.saturating_sub(1), address, bytes });
        }
    }
    if amiga {
        let tape = if ok { std::fs::read(&out).ok().map(|bytes| (crate::running::Format::Hunk, bytes)) } else { None };
        return Ok(Assembled { assembly, source: None, tape, printed });
    }
    if let (true, Ok(binary)) = (ok, std::fs::read(&out))
        && let Some(low) = assembly.lines.iter().map(|p| p.address).min()
    {
        assembly.chunks = vec![asm::Chunk { address: low, bytes: binary }];
        assembly.entry = Some(low);
    }
    Ok(Assembled { assembly, source: None, tape: None, printed })
}

fn lwasm(program: &Path, source: &Path, work: &Path) -> Result<Assembled, String> {
    let out = work.join("out.bin");
    let listing = work.join("out.lst");
    let folder = source.parent().unwrap_or(Path::new("."));
    let args = vec!["--format=decb".to_string(), "-o".into(), out.display().to_string(), format!("--list={}", listing.display()), source.display().to_string()];
    let (ok, printed) = run(program, &args, folder)?;
    let mut assembly = Assembly { files: vec![source.to_path_buf()], ..Assembly::default() };
    for line in &printed {
        if let Some((file, number, message)) = problem_line(line) {
            let file = file_index(&mut assembly, &file, source);
            assembly.problems.push(Problem { file, line: number.saturating_sub(1), message });
        }
    }
    if !ok && assembly.problems.is_empty() {
        assembly.problems.push(Problem { file: 0, line: 0, message: printed.join(" ") });
    }
    // "3002 B70400           (            d.asm):00003  sta $400"
    if let Ok(text) = std::fs::read_to_string(&listing) {
        for line in text.lines() {
            let Some(open) = line.find('(') else { continue };
            let Some(close) = line[open..].find("):").map(|c| open + c) else { continue };
            let mut words = line[..open].split_whitespace();
            let (Some(address), Some(bytes)) = (words.next(), words.next()) else { continue };
            let (Ok(address), true) = (i64::from_str_radix(address, 16), address.len() == 4 && bytes.len() % 2 == 0 && bytes.chars().all(|c| c.is_ascii_hexdigit())) else { continue };
            let number: usize = line[close + 2..].split_whitespace().next().and_then(|n| n.parse().ok()).unwrap_or(0);
            let name = line[open + 1..close].trim();
            let file = file_index(&mut assembly, name, source);
            let bytes: Vec<u8> = (0..bytes.len()).step_by(2).filter_map(|i| u8::from_str_radix(&bytes[i..i + 2], 16).ok()).collect();
            assembly.lines.push(asm::Placed { file, line: number.saturating_sub(1), address, bytes });
        }
    }
    let binary = if ok { std::fs::read(&out).ok() } else { None };
    // The binary's blocks are the program's bytes; its last says where it starts.
    if let Some(bin) = &binary {
        let mut at = 0;
        while at + 5 <= bin.len() {
            let length = u16::from_be_bytes([bin[at + 1], bin[at + 2]]) as usize;
            let address = u16::from_be_bytes([bin[at + 3], bin[at + 4]]) as i64;
            if bin[at] == 0xFF {
                assembly.entry = Some(address);
                break;
            }
            assembly.chunks.push(asm::Chunk { address, bytes: bin.get(at + 5..at + 5 + length).unwrap_or_default().to_vec() });
            at += 5 + length;
        }
    }
    Ok(Assembled { assembly, source: None, tape: None, printed })
}

fn acme(program: &Path, source: &Path, work: &Path) -> Result<Assembled, String> {
    let out = work.join("out.prg");
    let report = work.join("out.lst");
    let folder = source.parent().unwrap_or(Path::new("."));
    let args = vec!["-f".to_string(), "cbm".into(), "-o".into(), out.display().to_string(), "-r".into(), report.display().to_string(), source.display().to_string()];
    let (ok, printed) = run(program, &args, folder)?;
    let mut assembly = Assembly { files: vec![source.to_path_buf()], ..Assembly::default() };
    for line in &printed {
        if let Some((file, number, message)) = problem_line(line) {
            let file = file_index(&mut assembly, &file, source);
            assembly.problems.push(Problem { file, line: number.saturating_sub(1), message });
        }
    }
    if !ok && assembly.problems.is_empty() {
        assembly.problems.push(Problem { file: 0, line: 0, message: printed.join(" ") });
    }
    // The report: "     2  c000 a901    lda #1", under the file it's from.
    if let Ok(listing) = std::fs::read_to_string(&report) {
        let mut file = 0;
        for line in listing.lines() {
            if let Some(name) = line.strip_prefix("; ******** Source: ") {
                file = file_index(&mut assembly, name.trim(), source);
                continue;
            }
            let mut words = line.split_whitespace();
            let (Some(number), Some(address), Some(bytes)) = (words.next().and_then(|n| n.parse::<usize>().ok()), words.next(), words.next()) else {
                continue;
            };
            let (Ok(address), true) = (i64::from_str_radix(address, 16), address.len() == 4 && bytes.len() % 2 == 0 && bytes.chars().all(|c| c.is_ascii_hexdigit())) else {
                continue;
            };
            let bytes: Vec<u8> = (0..bytes.len()).step_by(2).filter_map(|i| u8::from_str_radix(&bytes[i..i + 2], 16).ok()).collect();
            assembly.lines.push(asm::Placed { file, line: number - 1, address, bytes });
        }
    }
    let program = if ok { std::fs::read(&out).ok() } else { None };
    if let Some(prg) = program.as_ref().filter(|p| p.len() > 2) {
        assembly.chunks = vec![asm::Chunk { address: u16::from_le_bytes([prg[0], prg[1]]) as i64, bytes: prg[2..].to_vec() }];
    }
    let label = assembly.lines.first().map(|p| p.address);
    assembly.entry = label;
    Ok(Assembled { assembly, source: None, tape: program.map(|p| (crate::running::Format::Prg, p)), printed })
}

/// BeebAsm makes the disc its SAVE and PUTFILE lines describe, with the first SAVE's file booted by *RUN (-boot) and
/// boot option 3 (-opt 3), so F9 runs the disc as it is.
fn beebasm(program: &Path, source: &Path, work: &Path) -> Result<Assembled, String> {
    let disc = work.join("out.ssd");
    let folder = source.parent().unwrap_or(Path::new("."));
    let text = std::fs::read_to_string(source).unwrap_or_default();
    // The first SAVE's name, which the disc's !BOOT runs.
    let first = text.lines().find_map(|line| {
        let code = asm::beeb::strip_comment(line).trim();
        if !code.get(..4).is_some_and(|w| w.eq_ignore_ascii_case("save")) {
            return None;
        }
        let name = code[4..].trim_start().strip_prefix('"')?;
        name.split('"').next().map(str::to_string)
    });
    let mut args = vec!["-i".to_string(), source.display().to_string(), "-do".into(), disc.display().to_string()];
    if let Some(name) = first {
        args.extend(["-boot".to_string(), name, "-opt".into(), "3".into()]);
    }
    let (ok, printed) = run(program, &args, folder)?;
    let mut assembly = Assembly { files: vec![source.to_path_buf()], ..Assembly::default() };
    for line in &printed {
        if let Some((file, number, message)) = problem_line(line) {
            let file = file_index(&mut assembly, &file, source);
            assembly.problems.push(Problem { file, line: number.saturating_sub(1), message });
        }
    }
    if !ok && assembly.problems.is_empty() {
        assembly.problems.push(Problem { file: 0, line: 0, message: printed.join(" ") });
    }
    let image = if ok { std::fs::read(&disc).ok() } else { None };
    // One file on the disc is named in the report: its catalogue is what the Output panel shows, and the machine
    // is plainly the BBC Micro's.
    assembly.device = Some("bbc".to_string());
    Ok(Assembled { assembly, source: None, tape: image.map(|bytes| (crate::running::Format::Ssd, bytes)), printed })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn problems_are_read_as_each_assembler_prints_them() {
        assert_eq!(problem_line("prog.asm(5): error: Label not found: nowhere"), Some(("prog.asm".into(), 5, "Label not found: nowhere".into())));
        assert_eq!(problem_line("C:\\src\\prog.asm(12): error: [JR] Target out of range"), Some(("C:\\src\\prog.asm".into(), 12, "[JR] Target out of range".into())));
        assert_eq!(problem_line("ERROR on line 6 of file prog.asm").map(|p| (p.0, p.1)), Some(("prog.asm".into(), 6)));
        assert_eq!(problem_line("prog.asm(790): warning[out0]: unstable"), None);
        assert_eq!(problem_line("Pass 3 complete"), None);
        assert_eq!(problem_line("c.asm(3) : ERROR : Bad opcode"), Some(("c.asm".into(), 3, "Bad opcode".into())));
        assert_eq!(problem_line("Error - File a.asm, line 5 (Zone <untitled>): Syntax error."), Some(("a.asm".into(), 5, "Syntax error".into())));
        assert_eq!(problem_line("Warning - File a.asm, line 5 (Zone <untitled>): Label name not in leftmost column."), None);
        assert_eq!(problem_line("demo.s:7: Error: unknown operand mode `(a0'"), Some(("demo.s".into(), 7, "unknown operand mode `(a0'".into())));
        assert_eq!(problem_line("demo.s:9: Warning: value 0x1ff truncated to 0xff"), None);
    }

    #[test]
    fn choices_are_kept_in_the_settings() {
        let choice = Choice::Program { id: "sjasmplus", path: PathBuf::from("/usr/bin/sjasmplus") };
        assert_eq!(Choice::from_setting(&choice.setting()), choice);
        assert_eq!(Choice::from_setting(OWN), Choice::Own);
        assert_eq!(Choice::from_setting("nothing\u{2}/x"), Choice::Own);
    }

    #[test]
    fn a_program_pointed_to_is_known_by_its_name_for_its_processor() {
        assert_eq!(recognise(Cpu::Z80, Path::new("C:/tools/sjasmplus-1.24.exe")), Some("sjasmplus"));
        assert_eq!(recognise(Cpu::Z80, Path::new("/usr/bin/pasmo")), Some("pasmo"));
        assert_eq!(recognise(Cpu::Z80, Path::new("/usr/bin/z80asm")), None, "two are known for the Z80, so a name that's neither isn't guessed");
        assert_eq!(recognise(Cpu::M6502, Path::new("/opt/acme/acme.exe")), Some("acme"));
        assert_eq!(recognise(Cpu::M6502, Path::new("/opt/acme/my-acme-build")), Some("acme"));
        assert_eq!(recognise(Cpu::M6502, Path::new("/opt/bin/assembler")), None, "three are known for the 6502");
        assert_eq!(recognise(Cpu::M6502, Path::new("/opt/KickAssembler/KickAss.jar")), Some("kickass"));
        assert_eq!(recognise(Cpu::M6502, Path::new("C:/c64/64tass-1.60/64tass.exe")), Some("64tass"));
        assert_eq!(recognise(Cpu::M6809, Path::new("lwasm.exe")), Some("lwasm"));
        assert_eq!(recognise(Cpu::M68k, Path::new("vasmm68k_mot_win32.exe")), Some("vasm"));
        assert_eq!(recognise(Cpu::M68k, Path::new("/opt/amiga/bin/m68k-amigaos-as")), Some(GNU_AS));
        assert_eq!(recognise(Cpu::M68k, Path::new("C:/amiga-gcc/bin/m68k-amigaos-as.exe")), Some(GNU_AS));
        assert_eq!(recognise(Cpu::M68k, Path::new("/usr/bin/as68")), None, "two are known for the 68000 now");
    }

    #[test]
    fn source_is_only_built_by_an_assembler_that_reads_its_way_of_writing() {
        let gnu = Choice::Program { id: GNU_AS, path: PathBuf::from("/opt/amiga/bin/m68k-amigaos-as") };
        let vasm = Choice::Program { id: "vasm", path: PathBuf::from("/usr/bin/vasmm68k_mot") };
        assert!(is_gnu_source(crate::highlight::ASM_680X0_GNU));
        assert!(!is_gnu_source("Assembly 680x0"));
        assert_eq!(Cpu::for_language(crate::highlight::ASM_680X0_GNU), Some(Cpu::M68k), "still 68000 source, for its hints");
        assert_eq!(wrong_dialect(&gnu, true), None);
        assert_eq!(wrong_dialect(&vasm, false), None);
        assert_eq!(wrong_dialect(&Choice::Own, false), None);
        assert!(wrong_dialect(&Choice::Own, true).is_some_and(|w| w.contains("Limoniter's own")));
        assert!(wrong_dialect(&vasm, true).is_some_and(|w| w.contains("vasm")));
        assert!(wrong_dialect(&gnu, false).is_some());
    }

    /// With LIMONITER_SJASMPLUS and LIMONITER_PASMO naming the programs: both assemble a program and report
    /// problems, and sjasmplus's bytes and lines are those of Limoniter's own assembler.
    #[test]
    #[ignore]
    fn real_assemblers_give_the_same_program() {
        let folder = std::env::temp_dir().join(format!("limoniter-ext-asm-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let source = folder.join("prog.asm");
        let text = "  org $8000\nstart: ld a,2\n  out ($fe),a\n  db \"hello world, a longer line\",0\n  ld hl,start\n  ret\n";
        std::fs::write(&source, text).unwrap();
        let own = assemble_own(Cpu::Z80, &source, text).assembly;
        if let Ok(program) = std::env::var("LIMONITER_SJASMPLUS") {
            let theirs = assemble_external(external("sjasmplus").unwrap(), Path::new(&program), &source).unwrap().assembly;
            assert!(theirs.ok(), "{:?}", theirs.problems);
            assert_eq!(theirs.chunks, own.chunks);
            assert_eq!(theirs.lines.iter().map(|p| (p.line, p.address, p.bytes.clone())).collect::<Vec<_>>(), own.lines.iter().map(|p| (p.line, p.address, p.bytes.clone())).collect::<Vec<_>>());
            assert_eq!(theirs.entry, Some(0x8000));
            std::fs::write(&source, "  org $8000\n  jr nowhere\n  ld q,1\n").unwrap();
            let wrong = assemble_external(external("sjasmplus").unwrap(), Path::new(&program), &source).unwrap().assembly;
            let lines: Vec<usize> = wrong.problems.iter().map(|p| p.line).collect();
            assert!(lines.contains(&1) && lines.contains(&2), "{:?}", wrong.problems);
            std::fs::write(&source, text).unwrap();
        }
        if let Ok(program) = std::env::var("LIMONITER_PASMO") {
            let theirs = assemble_external(external("pasmo").unwrap(), Path::new(&program), &source).unwrap();
            assert!(theirs.assembly.ok(), "{:?}", theirs.assembly.problems);
            let tape = theirs.tape.unwrap();
            assert!(tape.1.windows(5).any(|w| w == [0x3E, 2, 0xD3, 0xFE, 0x68]), "the code is on the tape");
            std::fs::write(&source, "  org $8000\n  nop\n  ld q,1\n").unwrap();
            let wrong = assemble_external(external("pasmo").unwrap(), Path::new(&program), &source).unwrap().assembly;
            assert_eq!(wrong.problems.first().map(|p| p.line), Some(2), "{:?}", wrong.problems);
        }
        if let Ok(program) = std::env::var("LIMONITER_LWASM") {
            let text = " org $3000\nstart lda #1\n sta $400\n ldx #msg\nloop bra loop\nmsg fcc /hi/\n end start\n";
            std::fs::write(&source, text).unwrap();
            let theirs = assemble_external(external("lwasm").unwrap(), Path::new(&program), &source).unwrap().assembly;
            assert!(theirs.ok(), "{:?}", theirs.problems);
            let own = assemble_own(Cpu::M6809, &source, text).assembly;
            assert_eq!(theirs.chunks, own.chunks);
            assert_eq!((theirs.entry, own.entry), (Some(0x3000), Some(0x3000)));
            assert_eq!(theirs.lines.iter().map(|p| (p.line, p.address, p.bytes.clone())).collect::<Vec<_>>(), own.lines.iter().map(|p| (p.line, p.address, p.bytes.clone())).collect::<Vec<_>>());
            std::fs::write(&source, " org $3000\n lda #1\n frob #2\n").unwrap();
            let wrong = assemble_external(external("lwasm").unwrap(), Path::new(&program), &source).unwrap().assembly;
            assert_eq!(wrong.problems.first().map(|p| p.line), Some(2), "{:?}", wrong.problems);
        }
        if let Ok(program) = std::env::var("LIMONITER_VASM") {
            let text = "\torg $1000\nstart:\tmove.l #$12345678,d0\n\tlea start(pc),a0\nloop:\tdbra d0,loop\n\trts\n";
            std::fs::write(&source, text).unwrap();
            let theirs = assemble_external(external("vasm").unwrap(), Path::new(&program), &source).unwrap().assembly;
            assert!(theirs.ok(), "{:?}", theirs.problems);
            let own = assemble_own(Cpu::M68k, &source, text).assembly;
            assert_eq!(theirs.chunks, own.chunks);
            assert_eq!(theirs.lines.iter().map(|p| (p.line, p.address, p.bytes.clone())).collect::<Vec<_>>(), own.lines.iter().map(|p| (p.line, p.address, p.bytes.clone())).collect::<Vec<_>>());
            std::fs::write(&source, "\torg $1000\n\tmove.l d0,d1\n\tfrob d2\n").unwrap();
            let wrong = assemble_external(external("vasm").unwrap(), Path::new(&program), &source).unwrap().assembly;
            assert_eq!(wrong.problems.first().map(|p| p.line), Some(2), "{:?}", wrong.problems);
            // Amiga source: vasm makes the executable, as Limoniter's own assembler does.
            let text = include_str!("asm/testdata/amiga_demo.s");
            std::fs::write(&source, text).unwrap();
            let theirs = assemble_external(external("vasm").unwrap(), Path::new(&program), &source).unwrap();
            assert!(theirs.assembly.ok(), "{:?}", theirs.assembly.problems);
            let own = assemble_own_to_run(Cpu::M68k, &source, text);
            assert_eq!(theirs.tape.map(|t| t.1), own.tape.map(|t| t.1));
        }
        if let Ok(program) = std::env::var("LIMONITER_ACME") {
            let text = "  *=$c000\nstart lda #1\n  sta $d020\n- inx\n  bne -\n  rts\n";
            std::fs::write(&source, text).unwrap();
            let theirs = assemble_external(external("acme").unwrap(), Path::new(&program), &source).unwrap();
            assert!(theirs.assembly.ok(), "{:?}", theirs.assembly.problems);
            let own = assemble_own(Cpu::M6502, &source, text).assembly;
            assert_eq!(theirs.assembly.chunks, own.chunks);
            assert_eq!(theirs.assembly.lines.iter().map(|p| (p.line, p.address, p.bytes.clone())).collect::<Vec<_>>(), own.lines.iter().map(|p| (p.line, p.address, p.bytes.clone())).collect::<Vec<_>>());
            std::fs::write(&source, "  *=$c000\n  lda #1\n  ldq #2\n").unwrap();
            let wrong = assemble_external(external("acme").unwrap(), Path::new(&program), &source).unwrap().assembly;
            assert_eq!(wrong.problems.first().map(|p| p.line), Some(2), "{:?}", wrong.problems);
        }
        let _ = std::fs::remove_dir_all(&folder);
    }
}

/// With LIMONITER_SJASMPLUS and LIMONITER_ASM_SOURCES (a folder of programs): every program sjasmplus assembles
/// cleanly, Limoniter's own assembler makes the same bytes of. Prints how each went.
#[cfg(test)]
#[test]
#[ignore]
fn real_programs_assemble_as_sjasmplus_does() {
    let (Ok(program), Ok(folder)) = (std::env::var("LIMONITER_SJASMPLUS"), std::env::var("LIMONITER_ASM_SOURCES")) else {
        return;
    };
    let mut files = Vec::new();
    let mut folders = vec![PathBuf::from(folder)];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("asm") || e.eq_ignore_ascii_case("a80") || e.eq_ignore_ascii_case("z80")) {
                files.push(path);
            }
        }
    }
    files.sort();
    let (mut same, mut differ, mut ours_failed, mut skipped) = (0, 0, 0, 0);
    for path in files {
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        let theirs = match assemble_external(external("sjasmplus").unwrap(), Path::new(&program), &path) {
            Ok(t) if t.assembly.ok() && !t.assembly.chunks.is_empty() => t.assembly,
            _ => {
                skipped += 1;
                continue;
            }
        };
        let ours = assemble_own(Cpu::Z80, &path, &text).assembly;
        if !ours.ok() {
            ours_failed += 1;
            let p = &ours.problems[0];
            println!("OURS FAILED {}: {}({}): {} [{} problems]", path.display(), ours.files.get(p.file).map(|f| f.display().to_string()).unwrap_or_default(), p.line + 1, p.message, ours.problems.len());
            continue;
        }
        // Only where Limoniter's assembler put bytes: sjasmplus's memory also holds the system variables and so on.
        let mut a = Vec::new();
        let mut b = Vec::new();
        let mut low = 0;
        for chunk in &ours.chunks {
            if a.is_empty() {
                low = chunk.address;
            }
            // The memory as it ends up: a later ORG can write over an earlier run.
            a.extend(ours.image(chunk.address, chunk.address + chunk.bytes.len() as i64));
            b.extend(theirs.image(chunk.address, chunk.address + chunk.bytes.len() as i64));
        }
        if a == b {
            same += 1;
        } else {
            differ += 1;
            let at = (0..a.len()).find(|i| a[*i] != b[*i]).unwrap_or(0);
            let line = theirs.line_at(low + at as i64);
            println!("DIFFER {} at ${:04X} {:?}: ours {:02X?} theirs {:02X?}", path.display(), low + at as i64, line, &a[at..(at + 6).min(a.len())], &b[at..(at + 6).min(b.len())]);
        }
    }
    println!("same {same}, differ {differ}, ours failed {ours_failed}, sjasmplus didn't {skipped}");
}

/// With LIMONITER_ACME and LIMONITER_ACME_SOURCES (a folder of ACME programs): every program ACME assembles,
/// Limoniter's own assembler makes the same bytes of. Prints how each went.
#[cfg(test)]
#[test]
#[ignore]
fn real_programs_assemble_as_acme_does() {
    let (Ok(program), Ok(folder)) = (std::env::var("LIMONITER_ACME"), std::env::var("LIMONITER_ACME_SOURCES")) else {
        return;
    };
    let mut files: Vec<PathBuf> = std::fs::read_dir(&folder).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "a" || e == "asm")).collect();
    files.sort();
    let (mut same, mut differ, mut failed) = (0, 0, 0);
    for path in files {
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        let Ok(theirs) = assemble_external(external("acme").unwrap(), Path::new(&program), &path) else { continue };
        if !theirs.assembly.ok() || theirs.assembly.chunks.is_empty() {
            println!("ACME couldn't: {}", path.display());
            continue;
        }
        let ours = assemble_own(Cpu::M6502, &path, &text).assembly;
        if !ours.ok() {
            failed += 1;
            for p in ours.problems.iter().take(3) {
                println!("OURS FAILED {}: {}({}): {}", path.display(), ours.files.get(p.file).map(|f| f.display().to_string()).unwrap_or_default(), p.line + 1, p.message);
            }
            continue;
        }
        let chunk = &theirs.assembly.chunks[0];
        let mine = ours.image(chunk.address, chunk.address + chunk.bytes.len() as i64);
        if mine == chunk.bytes {
            same += 1;
        } else {
            differ += 1;
            let at = (0..mine.len()).find(|i| mine[*i] != chunk.bytes[*i]).unwrap_or(0);
            println!("DIFFER {} at ${:04X} {:?}: ours {:02X?} theirs {:02X?}", path.display(), chunk.address + at as i64, theirs.assembly.line_at(chunk.address + at as i64), &mine[at..(at + 6).min(mine.len())], &chunk.bytes[at..(at + 6).min(chunk.bytes.len())]);
        }
    }
    println!("same {same}, differ {differ}, ours failed {failed}");
}
