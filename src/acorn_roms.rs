//! The ROMs the built-in BBC Micro, BBC Master, Electron and Atom need, which Limoniter can't give away: the person
//! chooses each file once (or a folder, which is searched for all of them, ZIP archives such as MAME's sets too),
//! it's checked against the ROMs known by their CRC-32 (as MAME lists them), and where it is is kept in
//! `acorn-roms.txt` beside the settings, as `micro_roms` keeps the Sinclair machines'.
//!
//! Why they aren't built in: Acorn's 8-bit ROMs (the MOS, BBC BASIC, the DFS, the Electron's and the Atom's) are
//! still under copyright. Acorn's rights passed to Element 14 and then Pace Micro Technology; no statement from any
//! of them allowing the ROMs to be given away with emulators has been found. The emulators that ship them do so on
//! the understanding that nobody minds (the BBC Lives FAQ says as much), Clock Signal leaves the Electron's out
//! because their status is uncertain, and MAME asks for them. A fan site that hosts them says it's "for emulation
//! users only", which is not a holder's permission. See NOTES.md for the sources.

use std::path::{Path, PathBuf};
use std::sync::RwLock;

/// One ROM a machine needs, by the part it plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Part {
    /// The BBC Micro's MOS, 16K at &C000.
    BbcMos,
    /// BBC BASIC, 16K, for the BBC Micro and the Electron.
    Basic,
    /// The disc filing system's ROM for the BBC Micro (optional: without it, Limoniter loads files from a disc).
    BbcDfs,
    /// The Master 128's MOS: its 128K ROM with BASIC 4 and the DFS in it, or the MOS's own 16K.
    MasterMos,
    /// BASIC 4, the DFS and the TERMINAL ROM (bank 15, which holds part of the MOS too), when the Master's MOS
    /// is the 16K one.
    MasterBasic,
    MasterDfs,
    MasterTerminal,
    /// The Master's ADFS and VIEW, for its sideways banks 13 and 14 when its MOS is the 16K one (the 128K ROM has
    /// them already): optional.
    MasterAdfs,
    MasterView,
    /// The Electron's MOS, 16K, or its 32K ROM with BASIC.
    ElectronMos,
    /// The Atom's BASIC (with its operating system, the 8K ROM MAME has; or 4K by itself), its kernel when BASIC
    /// came alone, and the floating-point ROM (optional).
    AtomBasic,
    AtomKernel,
    AtomFloat,
    /// The 6502 second processor's Tube ROM, 2K (or a 4K file with it in the upper half): optional, and only for
    /// the BBC Micro and Master, when the second processor is switched on.
    TubeClient,
}

/// What a disc filing system ROM drives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Controller {
    /// Intel's 8271, the BBC Micro's first disc controller (Acorn DFS 0.90 to 1.20, Watford DFS).
    I8271,
    /// The WD1770 on Acorn's 1770 board (DFS 2.26), as the B+ and the Master have.
    Wd1770,
}

/// A ROM known by its CRC-32: the part it plays, its name, and for a DFS, the controller it drives.
struct Known {
    crc: u32,
    part: Part,
    name: &'static str,
    size: usize,
    controller: Option<Controller>,
}

const fn known(crc: u32, part: Part, name: &'static str, size: usize) -> Known {
    Known { crc, part, name, size, controller: None }
}

const fn dfs(crc: u32, name: &'static str, size: usize, controller: Controller) -> Known {
    Known { crc, part: Part::BbcDfs, name, size, controller: Some(controller) }
}

/// The ROMs known, with their CRC-32s as MAME's bbca, bbcb, bbcm, electron and atom sets list them (and the
/// Master's ADFS 1.50 and VIEW B3.0 as MAME's bbc_rom software list does). The Electron's
/// MOS by itself is the second half of MAME's 32K ROM (the first is BASIC II, as MAME's electron64 set loads them);
/// its CRC-32 is worked out from the two. The Master's 16K MOS, BASIC 4 and DFS 2.24 are the 128K ROM's parts.
const KNOWN: &[Known] = &[
    known(0x3C14_FC70, Part::BbcMos, "MOS 1.20", 16384),
    known(0x9679_B8F8, Part::BbcMos, "MOS 1.00", 16384),
    known(0x7943_4781, Part::Basic, "BASIC II", 16384),
    known(0xB336_4108, Part::Basic, "BASIC I", 16384),
    dfs(0x3CE6_09CF, "Acorn DFS 0.90", 8192, Controller::I8271),
    dfs(0x9085_2E7D, "Acorn DFS 0.98", 8192, Controller::I8271),
    dfs(0x7E36_7E8C, "Acorn DNFS 1.00", 16384, Controller::I8271),
    dfs(0x8CCD_2157, "Acorn DNFS 1.20", 16384, Controller::I8271),
    dfs(0x153E_DF1F, "Watford DFS 1.30", 16384, Controller::I8271),
    dfs(0xFDA3_F58D, "Watford DFS 1.41", 16384, Controller::I8271),
    dfs(0xAEF8_38DE, "Watford DFS 1.42", 16384, Controller::I8271),
    dfs(0x3755_EE18, "Watford DFS 1.43", 16384, Controller::I8271),
    dfs(0x9FB8_D13F, "Watford DFS 1.44", 16384, Controller::I8271),
    dfs(0x5AE3_3E94, "Acorn 1770 DFS 2.26", 16384, Controller::Wd1770),
    known(0x0F74_7EBE, Part::MasterMos, "MOS 3.20 (128K, with BASIC 4 and DFS 2.24)", 131072),
    known(0x1410_27B9, Part::MasterMos, "MOS 3.50 (128K, with BASIC 4 and DFS 2.45)", 131072),
    known(0xAA31_7EF5, Part::MasterMos, "MOS 3.20", 16384),
    known(0x8055_29C7, Part::MasterBasic, "BASIC 4", 16384),
    known(0x5E5D_82CA, Part::MasterDfs, "DFS 2.24", 16384),
    known(0x353B_46B0, Part::MasterTerminal, "TERMINAL 1.20, with the MOS's own code", 16384),
    known(0x1058_3DFE, Part::MasterAdfs, "ADFS 1.50", 16384),
    known(0xBDC9_B5DF, Part::MasterView, "VIEW B3.0", 16384),
    known(0xB997_F9CB, Part::ElectronMos, "Electron MOS 1.00 with BASIC II", 32768),
    known(0x406A_42CE, Part::ElectronMos, "Electron MOS 1.00", 16384),
    known(0x289B_7791, Part::AtomBasic, "Atom BASIC and operating system", 8192),
    known(0x81D8_6AF7, Part::AtomFloat, "Atom floating-point ROM", 4096),
];

impl Part {
    pub const ALL: [Part; 14] = [Part::BbcMos, Part::Basic, Part::BbcDfs, Part::MasterMos, Part::MasterBasic, Part::MasterDfs, Part::MasterTerminal, Part::MasterAdfs, Part::MasterView, Part::ElectronMos, Part::AtomBasic, Part::AtomKernel, Part::AtomFloat, Part::TubeClient];

    fn id(self) -> &'static str {
        match self {
            Part::BbcMos => "bbc_mos",
            Part::Basic => "basic",
            Part::BbcDfs => "bbc_dfs",
            Part::MasterMos => "master_mos",
            Part::MasterBasic => "master_basic",
            Part::MasterDfs => "master_dfs",
            Part::MasterTerminal => "master_terminal",
            Part::MasterAdfs => "master_adfs",
            Part::MasterView => "master_view",
            Part::ElectronMos => "electron_mos",
            Part::AtomBasic => "atom_basic",
            Part::AtomKernel => "atom_kernel",
            Part::AtomFloat => "atom_float",
            Part::TubeClient => "tube_client",
        }
    }

    /// What it's called where it's asked for.
    pub fn name(self) -> &'static str {
        match self {
            Part::BbcMos => crate::i18n::tr("The BBC Micro's MOS (os12.rom)"),
            Part::Basic => crate::i18n::tr("BBC BASIC II (basic2.rom)"),
            Part::BbcDfs => crate::i18n::tr("A disc filing system ROM (DFS)"),
            Part::MasterMos => crate::i18n::tr("The Master's MOS 3.20 (mos320.ic24, or mos.rom)"),
            Part::MasterBasic => crate::i18n::tr("The Master's BASIC 4 (basic4.rom)"),
            Part::MasterDfs => crate::i18n::tr("The Master's DFS 2.24 (dfs.rom)"),
            Part::MasterTerminal => crate::i18n::tr("The Master's TERMINAL ROM (terminal.rom), which has part of its MOS"),
            Part::MasterAdfs => crate::i18n::tr("The Master's ADFS 1.50 (adfs.rom), for ADFS discs"),
            Part::MasterView => crate::i18n::tr("The Master's VIEW B3.0 (view.rom), its word processor"),
            Part::ElectronMos => crate::i18n::tr("The Electron's MOS (os_basic.ic2, or os.rom)"),
            Part::AtomBasic => crate::i18n::tr("The Atom's BASIC (abasic.ic20, or abasic.rom)"),
            Part::AtomKernel => crate::i18n::tr("The Atom's kernel (akernel.rom)"),
            Part::AtomFloat => crate::i18n::tr("The Atom's floating-point ROM (afloat.ic21)"),
            Part::TubeClient => crate::i18n::tr("The 6502 second processor's Tube ROM (6502Tube.rom)"),
        }
    }

    /// The sizes a file for it can be.
    fn sizes(self) -> &'static [usize] {
        match self {
            Part::BbcMos | Part::Basic | Part::MasterBasic | Part::MasterDfs | Part::MasterTerminal | Part::MasterAdfs | Part::MasterView => &[16384],
            Part::BbcDfs => &[8192, 16384],
            Part::MasterMos => &[16384, 131072],
            Part::ElectronMos => &[16384, 32768],
            Part::AtomBasic => &[4096, 8192],
            Part::AtomKernel | Part::AtomFloat => &[4096],
            Part::TubeClient => &[2048, 4096],
        }
    }
}

/// Which machine is asking: its parts, the ones it can't start without, and what to say about them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Set {
    Bbc,
    Master,
    Electron,
    Atom,
}

impl Set {
    #[cfg(test)]
    pub fn machine(self) -> &'static str {
        match self {
            Set::Bbc => "BBC Micro",
            Set::Master => "BBC Master",
            Set::Electron => "Acorn Electron",
            Set::Atom => "Acorn Atom",
        }
    }

    /// The parts it can use, in the order they're asked for.
    pub fn parts(self) -> &'static [Part] {
        match self {
            Set::Bbc => &[Part::BbcMos, Part::Basic, Part::BbcDfs, Part::TubeClient],
            Set::Master => &[Part::MasterMos, Part::MasterBasic, Part::MasterTerminal, Part::MasterDfs, Part::MasterAdfs, Part::MasterView, Part::TubeClient],
            Set::Electron => &[Part::ElectronMos, Part::Basic],
            Set::Atom => &[Part::AtomBasic, Part::AtomKernel, Part::AtomFloat],
        }
    }

    /// Whether it can't start without this part, given what's been chosen: the Master's BASIC and DFS only when its
    /// MOS is the 16K one, the Electron's BASIC only when its MOS came without, the Atom's kernel only when its
    /// BASIC came alone. The BBC Micro's DFS, the Master's ADFS and VIEW and the Atom's floating point are never
    /// needed.
    pub fn needs(self, part: Part, chosen: &Chosen) -> bool {
        let size = |p: Part| chosen.paths.get(&p).and_then(|path| read_path(path).ok()).map(|b| b.len());
        match (self, part) {
            (Set::Bbc, Part::BbcMos | Part::Basic) => true,
            (Set::Master, Part::MasterMos) => true,
            (Set::Master, Part::MasterBasic | Part::MasterTerminal) => size(Part::MasterMos) == Some(16384),
            (Set::Electron, Part::ElectronMos) => true,
            (Set::Electron, Part::Basic) => size(Part::ElectronMos) != Some(32768),
            (Set::Atom, Part::AtomBasic) => true,
            (Set::Atom, Part::AtomKernel) => size(Part::AtomBasic) == Some(4096),
            _ => false,
        }
    }

    /// What to say to someone who hasn't got the ROMs: what they are, why they aren't here, and where they're found.
    pub fn where_to_get(self) -> String {
        match self {
            Set::Bbc => crate::i18n::tr("The built-in BBC Micro needs Acorn's MOS and BBC BASIC ROMs, which are still Acorn's successors' and haven't been allowed to be given away, so they can't come with Limoniter. BBC Micro emulators come with them (b2 and BeebEm, for two, as os12.rom and basic2.rom), MAME's bbcb set has them, or they can be read from a BBC Micro's chips. A DFS ROM is needed too for discs to work as they did; without one, Limoniter loads a disc's program itself. Choose the files once, or a folder they're in, and they're kept.").into(),
            Set::Master => crate::i18n::tr("The built-in BBC Master needs the Master's MOS 3.20, which is still Acorn's successors' and hasn't been allowed to be given away, so it can't come with Limoniter. MAME's bbcm set has it as one 128K ROM (mos320.ic24) with BASIC 4, the DFS, ADFS and VIEW in it; b2 has it as separate files (mos.rom, basic4.rom, terminal.rom and dfs.rom), and the Master's ADFS 1.50 and VIEW B3.0 can be added beside them for ADFS discs and the word processor. Choose the files once, or a folder they're in, and they're kept.").into(),
            Set::Electron => crate::i18n::tr("The built-in Electron needs the Electron's MOS and BBC BASIC II, which are still Acorn's successors' and haven't been allowed to be given away, so they can't come with Limoniter. MAME's electron set has both in one 32K ROM (os_basic.ic2); Electron emulators have them as os.rom and basic.rom. BBC BASIC II from a BBC Micro is the same ROM. Choose the files once, or a folder they're in, and they're kept.").into(),
            Set::Atom => crate::i18n::tr("The built-in Atom needs the Atom's BASIC and operating system ROMs, which are still Acorn's successors' and haven't been allowed to be given away, so they can't come with Limoniter. MAME's atom set has them (abasic.ic20, with afloat.ic21 for floating point); Atomulator has them as abasic.rom, akernel.rom and afloat.rom. Choose the files once, or a folder they're in, and they're kept.").into(),
        }
    }
}

/// What a ROM file is, if it's right for the part: its name; or why it isn't.
pub fn identify(part: Part, bytes: &[u8]) -> Result<&'static str, String> {
    if !part.sizes().contains(&bytes.len()) {
        let sizes = part.sizes().iter().map(|s| format!("{s}")).collect::<Vec<_>>().join(" or ");
        return Err(crate::i18n::tf!("That file is {} bytes; this ROM is {sizes}.", bytes.len()));
    }
    let crc = crate::z80_micro::crc32(bytes);
    if let Some(found) = KNOWN.iter().find(|k| k.crc == crc && k.part == part) {
        return Ok(found.name);
    }
    if let Some(other) = KNOWN.iter().find(|k| k.crc == crc) {
        return Err(crate::i18n::tf!("That's {}, which isn't the ROM asked for here.", other.name));
    }
    // A ROM that looks right but isn't one of those known: another edition, or one changed. Taken, with a note, as
    // the Vectrex's BIOS is, for the parts whose editions vary most.
    let vector = |at: usize| bytes.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
    // A paged ROM's header points at its copyright string, which starts with a zero and "(C)".
    let paged = |b: &[u8]| b.len() >= 9 && b.get(usize::from(b[7])..usize::from(b[7]) + 4) == Some(&b"\0(C)"[..]);
    let looks = match part {
        Part::BbcMos | Part::MasterMos if bytes.len() == 16384 => vector(0x3FFC).is_some_and(|v| v >= 0xC000),
        Part::Basic | Part::MasterBasic => paged(bytes) && bytes.windows(5).take(64).any(|w| w == b"BASIC"),
        Part::BbcDfs | Part::MasterDfs => paged(bytes) && bytes.windows(3).take(64).any(|w| w == b"DFS" || w == b"DDF"),
        Part::MasterAdfs => paged(bytes) && bytes.windows(4).take(64).any(|w| w == b"ADFS"),
        Part::MasterView => paged(bytes) && bytes.windows(4).take(64).any(|w| w.eq_ignore_ascii_case(b"VIEW")),
        Part::ElectronMos => vector(bytes.len() - 4).is_some_and(|v| v >= 0xC000) && bytes.windows(8).any(|w| w == b"Electron"),
        Part::AtomKernel => vector(0xFFC).is_some_and(|v| v >= 0xF000),
        // The Tube ROM's reset vector is in the 2K that sits at &F800.
        Part::TubeClient => vector(bytes.len() - 4).is_some_and(|v| v >= 0xF800),
        Part::AtomBasic if bytes.len() == 8192 => vector(0x1FFC).is_some_and(|v| v >= 0xF000),
        _ => false,
    };
    if looks {
        return Ok("another edition");
    }
    Err(crate::i18n::tf!("That isn't a ROM Limoniter knows for this (its CRC-32 is {crc:08X})."))
}

static TUBE_ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static TUBE_READ: std::sync::Once = std::sync::Once::new();

fn options_file() -> Option<PathBuf> {
    crate::settings::data_folder().map(|dir| dir.join("acorn-options.txt"))
}

/// Whether the 6502 second processor is switched on for the BBC Micro Model B and the Master, as it was left
/// (kept in `acorn-options.txt` beside the ROMs' file, never read in tests).
pub fn tube_wanted() -> bool {
    TUBE_READ.call_once(|| {
        let text = if cfg!(test) { None } else { options_file().and_then(|f| std::fs::read_to_string(f).ok()) };
        let on = text.is_some_and(|t| t.lines().any(|l| l.trim() == "tube=on"));
        TUBE_ON.store(on, std::sync::atomic::Ordering::Relaxed);
    });
    TUBE_ON.load(std::sync::atomic::Ordering::Relaxed)
}

/// Switches the second processor on or off, and remembers it (not in tests).
pub fn set_tube_wanted(on: bool) {
    tube_wanted();
    TUBE_ON.store(on, std::sync::atomic::Ordering::Relaxed);
    if !cfg!(test)
        && let Some(file) = options_file()
    {
        let _ = std::fs::write(file, if on { "tube=on\n" } else { "tube=off\n" });
    }
}

/// The controller a DFS ROM drives: known ones by their CRC-32; others are taken to drive the 8271 unless they
/// name the 1770.
pub fn controller(dfs: &[u8]) -> Controller {
    let crc = crate::z80_micro::crc32(dfs);
    if let Some(found) = KNOWN.iter().find(|k| k.crc == crc) {
        return found.controller.unwrap_or(Controller::I8271);
    }
    if dfs.windows(4).take(256).any(|w| w == b"1770") { Controller::Wd1770 } else { Controller::I8271 }
}

/// Where each ROM was chosen from. A path may name a file inside a ZIP archive, as `archive.zip#member`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Chosen {
    pub paths: std::collections::BTreeMap<Part, PathBuf>,
}

impl Chosen {
    fn to_text(&self) -> String {
        self.paths.iter().map(|(part, path)| format!("{}={}\n", part.id(), path.display())).collect()
    }

    fn from_text(text: &str) -> Chosen {
        let mut chosen = Chosen::default();
        for line in text.lines() {
            if let Some((id, path)) = line.split_once('=')
                && let Some(part) = Part::ALL.into_iter().find(|p| p.id() == id)
                && !path.trim().is_empty()
            {
                chosen.paths.insert(part, PathBuf::from(path.trim()));
            }
        }
        chosen
    }
}

fn settings_file() -> Option<PathBuf> {
    crate::settings::data_folder().map(|dir| dir.join("acorn-roms.txt"))
}

static CHOSEN: RwLock<Option<Chosen>> = RwLock::new(None);

/// The ROMs chosen, read the first time they're asked for (never from the file in tests), with any in the folder
/// `LIMONITER_ACORN_ROMS` names (for the tests and for pictures) found there and not kept.
pub fn chosen() -> Chosen {
    if let Some(known) = CHOSEN.read().ok().and_then(|c| c.clone()) {
        return known;
    }
    let read = if cfg!(test) { None } else { settings_file().and_then(|f| std::fs::read_to_string(f).ok()) };
    let mut chosen = read.map(|t| Chosen::from_text(&t)).unwrap_or_default();
    // A ROM chosen before they were copied, still wherever it was chosen from (Downloads, say): copied now.
    let before = chosen.clone();
    for path in chosen.paths.values_mut() {
        *path = kept_copy(path);
    }
    if chosen != before
        && !cfg!(test)
        && let Some(file) = settings_file()
    {
        let _ = std::fs::write(&file, chosen.to_text());
    }
    if let Some(folder) = std::env::var_os("LIMONITER_ACORN_ROMS") {
        for (part, path, _) in find_in_folder(Path::new(&folder)) {
            chosen.paths.entry(part).or_insert(path);
        }
    }
    // A part's file named on its own (LIMONITER_ACORN_ROM_ELECTRON_MOS, say), for pictures of it.
    for part in Part::ALL {
        if let Some(path) = std::env::var_os(format!("LIMONITER_ACORN_ROM_{}", part.id().to_ascii_uppercase())) {
            chosen.paths.insert(part, PathBuf::from(path));
        }
    }
    if let Ok(mut kept) = CHOSEN.write() {
        *kept = Some(chosen.clone());
    }
    chosen
}

/// A ROM chosen from wherever it was, a file or a member of a zip, copied into Limoniter's own ROM folder (see
/// `rom_store`); where it's kept. One that can't be read stays where it is.
fn kept_copy(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    let name = text.rsplit_once(".zip#").map_or_else(|| path.file_name().map_or_else(|| "rom.bin".to_string(), |n| n.to_string_lossy().into_owned()), |(_, member)| member.to_string());
    match read_path(path) {
        Ok(bytes) => crate::rom_store::keep("acorn", path, &name, &bytes),
        Err(_) => path.to_path_buf(),
    }
}

/// Keeps a ROM's place (a copy of it in Limoniter's own ROM folder), or forgets it, and saves where they all are.
pub fn choose(part: Part, path: Option<PathBuf>) {
    let mut now = chosen();
    let path = path.map(|p| kept_copy(&p));
    match path {
        Some(path) => now.paths.insert(part, path),
        None => now.paths.remove(&part),
    };
    if !cfg!(test)
        && let Some(file) = settings_file()
    {
        let _ = std::fs::create_dir_all(file.parent().expect("in a folder"));
        let _ = std::fs::write(&file, now.to_text());
    }
    if let Ok(mut kept) = CHOSEN.write() {
        *kept = Some(now);
    }
}

/// A file's bytes, from inside a ZIP archive if the path says `archive.zip#member`.
fn read_path(path: &Path) -> Result<Vec<u8>, String> {
    let text = path.to_string_lossy();
    if let Some((archive, member)) = text.split_once(".zip#") {
        let archive = PathBuf::from(format!("{archive}.zip"));
        let bytes = std::fs::read(&archive).map_err(|e| e.to_string())?;
        let zip = crate::media::zip::Zip::open(std::sync::Arc::new(bytes))?;
        return zip.read_path(member).unwrap_or_else(|| Err(crate::i18n::tf!("{member} isn't in {}.", archive.display())));
    }
    std::fs::read(path).map_err(|e| e.to_string())
}

/// A part's ROM, read and checked; or what's wrong, when one was chosen and has gone or changed. None when none has
/// been chosen.
pub fn rom(part: Part) -> Option<Result<Vec<u8>, String>> {
    let chosen = chosen();
    let path = chosen.paths.get(&part)?;
    Some(match read_path(path) {
        Ok(bytes) => identify(part, &bytes).map(|_| bytes),
        Err(e) => Err(crate::i18n::tf!("The ROM chosen before, {}, can't be read: {e}", path.display())),
    })
}

/// Reads a file chosen for a part, and keeps it if it's right.
pub fn choose_file(part: Part, path: &Path) -> Result<&'static str, String> {
    let bytes = read_path(path).map_err(|e| crate::i18n::tf!("{} can't be read: {e}", path.display()))?;
    let name = identify(part, &bytes)?;
    choose(part, Some(path.to_path_buf()));
    Ok(name)
}

/// Every known ROM in a folder and the folders in it (four deep), ZIP archives included: its part, where it is,
/// and its name. Where a part is found twice, the first is kept.
pub fn find_in_folder(folder: &Path) -> Vec<(Part, PathBuf, &'static str)> {
    let mut found: Vec<(Part, PathBuf, &'static str)> = Vec::new();
    let note = |bytes: &[u8], path: PathBuf, found: &mut Vec<(Part, PathBuf, &'static str)>| {
        let crc = crate::z80_micro::crc32(bytes);
        if let Some(rom) = KNOWN.iter().find(|k| k.crc == crc && k.size == bytes.len())
            && !found.iter().any(|(p, ..)| *p == rom.part)
        {
            found.push((rom.part, path, rom.name));
        }
    };
    let mut folders = vec![(folder.to_path_buf(), 0)];
    while let Some((dir, depth)) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        let mut entries: Vec<_> = entries.flatten().map(|e| e.path()).collect();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                if depth < 4 {
                    folders.push((path, depth + 1));
                }
                continue;
            }
            let size = std::fs::metadata(&path).map_or(0, |m| m.len());
            let zip = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"));
            if zip && size < 64 * 1024 * 1024 {
                let Ok(bytes) = std::fs::read(&path) else { continue };
                let Ok(archive) = crate::media::zip::Zip::open(std::sync::Arc::new(bytes)) else { continue };
                for member in archive.file_names() {
                    if let Some(Ok(bytes)) = archive.read_path(&member)
                        && KNOWN.iter().any(|k| k.size == bytes.len())
                    {
                        note(&bytes, PathBuf::from(format!("{}#{member}", path.display())), &mut found);
                    }
                }
            } else if KNOWN.iter().any(|k| k.size as u64 == size)
                && let Ok(bytes) = std::fs::read(&path)
            {
                note(&bytes, path, &mut found);
            }
        }
    }
    found
}

/// Keeps every known ROM found in a folder; what was found, by name.
pub fn choose_folder(folder: &Path) -> Vec<&'static str> {
    let found = find_in_folder(folder);
    for (part, path, _) in &found {
        choose(*part, Some(path.clone()));
    }
    found.into_iter().map(|(_, _, name)| name).collect()
}

/// The parts a machine still needs: not chosen, or chosen and gone or changed (with why).
pub fn missing(set: Set) -> Vec<(Part, Option<String>)> {
    let chosen = chosen();
    set.parts()
        .iter()
        .filter(|part| set.needs(**part, &chosen))
        .filter_map(|part| match rom(*part) {
            Some(Ok(_)) => None,
            Some(Err(problem)) => Some((*part, Some(problem))),
            None => Some((*part, None)),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roms_are_told_by_their_size_and_crc() {
        assert!(identify(Part::BbcMos, &[0; 100]).unwrap_err().contains("16384"));
        assert!(identify(Part::BbcMos, &[0; 16384]).unwrap_err().contains("CRC-32"));
        // A MOS-like ROM: its reset vector in the top 16K.
        let mut mos = vec![0u8; 16384];
        mos[0x3FFC..0x3FFE].copy_from_slice(&[0x00, 0xD9]);
        assert_eq!(identify(Part::BbcMos, &mos), Ok("another edition"));
        // A paged ROM named BASIC.
        let mut basic = vec![0u8; 16384];
        basic[6] = 0x60;
        basic[7] = 14;
        basic[9..14].copy_from_slice(b"BASIC");
        basic[14..18].copy_from_slice(b"\0(C)");
        assert_eq!(identify(Part::Basic, &basic), Ok("another edition"));
        assert!(identify(Part::BbcDfs, &basic).is_err(), "BASIC isn't a DFS");
        // ADFS and VIEW by their titles, when they aren't the dumps known.
        let mut adfs = basic.clone();
        adfs[9..14].copy_from_slice(b"ADFS ");
        assert_eq!(identify(Part::MasterAdfs, &adfs), Ok("another edition"));
        assert!(identify(Part::MasterView, &adfs).is_err());
        let mut view = basic.clone();
        view[9..14].copy_from_slice(b"VIEW ");
        assert_eq!(identify(Part::MasterView, &view), Ok("another edition"));
        assert!(identify(Part::MasterAdfs, &[0; 8192]).unwrap_err().contains("16384"));
        assert!(identify(Part::MasterMos, &[0; 131072]).is_err());
        assert!(identify(Part::AtomFloat, &[0; 8192]).unwrap_err().contains("4096"));
        assert_eq!(controller(&basic), Controller::I8271);
        let mut dfs = basic.clone();
        dfs[9..14].copy_from_slice(b"1770 ");
        assert_eq!(controller(&dfs), Controller::Wd1770);
    }

    #[test]
    fn where_they_are_is_kept_as_text() {
        let mut chosen = Chosen::default();
        chosen.paths.insert(Part::BbcMos, PathBuf::from("/roms/os12.rom"));
        chosen.paths.insert(Part::AtomBasic, PathBuf::from("/roms/atom.zip#abasic.ic20"));
        assert_eq!(chosen.to_text(), "bbc_mos=/roms/os12.rom\natom_basic=/roms/atom.zip#abasic.ic20\n");
        assert_eq!(Chosen::from_text(&chosen.to_text()), chosen);
        assert_eq!(Chosen::from_text("nonsense=1\nbasic=\n"), Chosen::default());
    }

    #[test]
    fn a_folder_is_searched_for_known_roms_zips_too() {
        let dir = std::env::temp_dir().join(format!("limoniter-acorn-roms-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("deeper")).unwrap();
        // Nothing known in plain files of the right sizes, so nothing is found...
        std::fs::write(dir.join("deeper/os12.rom"), vec![0u8; 16384]).unwrap();
        assert!(find_in_folder(&dir).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn what_each_machine_needs() {
        let none = Chosen::default();
        assert!(Set::Bbc.needs(Part::BbcMos, &none) && Set::Bbc.needs(Part::Basic, &none));
        assert!(!Set::Bbc.needs(Part::BbcDfs, &none), "the DFS is optional");
        assert!(!Set::Master.needs(Part::MasterBasic, &none), "BASIC 4 is in the 128K ROM");
        assert!(Set::Master.parts().contains(&Part::MasterAdfs) && !Set::Master.needs(Part::MasterAdfs, &none) && !Set::Master.needs(Part::MasterView, &none), "ADFS and VIEW are asked for, but optional");
        assert!(Set::Electron.needs(Part::Basic, &none), "until a 32K ROM with BASIC is chosen");
        assert!(!Set::Atom.needs(Part::AtomFloat, &none));
        for set in [Set::Bbc, Set::Master, Set::Electron, Set::Atom] {
            assert!(set.where_to_get().contains(set.machine().split(' ').next_back().unwrap()), "{set:?}");
        }
    }

    #[test]
    fn a_tube_rom_is_two_or_four_kilobytes_with_its_reset_vector_in_the_top_two() {
        let mut rom = vec![0xEA; 2048];
        rom[2044] = 0x00;
        rom[2045] = 0xF8;
        assert_eq!(identify(Part::TubeClient, &rom), Ok("another edition"));
        let mut four = vec![0xEA; 4096];
        four[4092] = 0x00;
        four[4093] = 0xF8;
        assert!(identify(Part::TubeClient, &four).is_ok());
        assert!(identify(Part::TubeClient, &[0; 2048]).is_err(), "a vector into zero page isn't a Tube ROM");
        assert!(identify(Part::TubeClient, &[0; 3000]).unwrap_err().contains("2048 or 4096"));
        // It's asked for beside the BBC Micro's and the Master's ROMs, and is never needed to start them.
        assert!(Set::Bbc.parts().contains(&Part::TubeClient) && Set::Master.parts().contains(&Part::TubeClient));
        assert!(!Set::Electron.parts().contains(&Part::TubeClient));
        assert!(!Set::Bbc.needs(Part::TubeClient, &Chosen::default()));
        let text = Chosen { paths: [(Part::TubeClient, PathBuf::from("/x/6502Tube.rom"))].into() }.to_text();
        assert_eq!(Chosen::from_text(&text).paths.get(&Part::TubeClient), Some(&PathBuf::from("/x/6502Tube.rom")));
    }
}
