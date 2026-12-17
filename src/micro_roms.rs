//! The ROMs the built-in ZX80, ZX81, Jupiter Ace, Vectrex, VZ200 and VZ300 and Mattel Aquarius need, which Limoniter can't give away: the person chooses each file
//! once, it's checked against the ROMs known by their CRC-32 (as MAME lists them), and where it is is kept in
//! `micro-roms.txt` beside the settings.
//!
//! Why they aren't built in: Amstrad's permission for emulators to carry Sinclair ROMs (Cliff Lawson,
//! comp.sys.sinclair, 31 August 1999) covers only the Spectrums, and says so of the ZX80 and ZX81; the ZX81's ROM
//! belongs to Nine Tiles, who wrote it, and has been licensed to emulators only one by one. Nobody has said who holds
//! the Jupiter Ace's since Jupiter Cantab closed. The Vectrex's BIOS (its "executive" ROM, with Mine Storm) was
//! General Consumer Electronics' and then Milton Bradley's, whose rights passed to Hasbro; it has been said to be free
//! to share for non-commercial use, but nothing from Hasbro saying so has been found, so it's asked for like the
//! others. VTech's VZ200 and VZ300 ROMs (Microsoft's BASIC, as VTech changed it) and the Aquarius's (Microsoft's
//! too, for Mattel; Radofin made the machine) have never been offered to emulators either. A VZ ROM or an Aquarius
//! ROM may be chosen as a MAME set's zip, or as two halves side by side (the VZ200's two 8K chips): the ROM is put
//! together and kept whole. See NOTES.md for the sources.

use std::path::{Path, PathBuf};
use std::sync::RwLock;

/// A machine that needs a ROM chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Needs {
    Zx80,
    Zx81,
    Ace,
    Vectrex,
    /// The VZ200's or VZ300's 16K.
    Vz,
    /// The Aquarius's 8K system ROM, and its 2K character ROM.
    Aquarius,
    AquariusChars,
}

impl Needs {
    /// The endings a ROM file for the machine comes with, for the file picker. Vectrex dumps are often `.vec`, as
    /// its cartridges are.
    pub fn file_endings(self) -> &'static [&'static str] {
        match self {
            Needs::Vectrex => &["rom", "bin", "vec"],
            Needs::Vz => &["rom", "bin", "u09", "u12", "zip"],
            Needs::Aquarius | Needs::AquariusChars => &["rom", "bin", "u2", "u5", "zip"],
            _ => &["rom", "bin"],
        }
    }

    fn id(self) -> &'static str {
        match self {
            Needs::Zx80 => "zx80",
            Needs::Zx81 => "zx81",
            Needs::Ace => "ace",
            Needs::Vectrex => "vectrex",
            Needs::Vz => "vz",
            Needs::Aquarius => "aquarius",
            Needs::AquariusChars => "aquarius-chars",
        }
    }

    /// Every one, in the settings file's order.
    pub const ALL: [Needs; 7] = [Needs::Zx80, Needs::Zx81, Needs::Ace, Needs::Vectrex, Needs::Vz, Needs::Aquarius, Needs::AquariusChars];

    /// The machine's name.
    pub fn machine(self) -> &'static str {
        match self {
            Needs::Zx80 => "ZX80",
            Needs::Zx81 => "ZX81",
            Needs::Ace => "Jupiter Ace",
            Needs::Vectrex => "Vectrex",
            Needs::Vz => "VZ200 or VZ300",
            Needs::Aquarius => "Aquarius",
            Needs::AquariusChars => "Aquarius character",
        }
    }

    /// What to say to someone who hasn't got the ROM: what it is, why it isn't here, and where it's found.
    pub fn where_to_get(self) -> String {
        match self {
            Needs::Zx80 => crate::i18n::tr("The built-in ZX80 needs the ZX80's own 4K ROM, which belongs to Amstrad, whose permission for emulators covers only the Spectrums' ROMs, so it can't come with Limoniter. ZX80 emulators come with it (ZEsarUX, for one, as zx80.rom), or it can be read from a ZX80's ROM chip. Choose the file once, and it's kept.").into(),
            Needs::Zx81 => crate::i18n::tr("The built-in ZX81 needs the ZX81's own 8K ROM, which belongs to Nine Tiles, who wrote it, so it can't come with Limoniter. ZX81 emulators come with it (ZEsarUX, for one, as zx81.rom), or it can be read from a ZX81's ROM chip. Choose the file once, and it's kept.").into(),
            Needs::Ace => crate::i18n::tr("The built-in Jupiter Ace needs the Ace's own 8K ROM, and nobody is known to hold its rights since Jupiter Cantab closed, so it can't come with Limoniter. Jupiter Ace emulators come with it (ZEsarUX, for one, as ace.rom), or it can be read from an Ace's two ROM chips, put one after the other. Choose the file once, and it's kept.").into(),
            Needs::Vz => crate::i18n::tr("The built-in VZ200 and VZ300 need the VZ's own 16K ROM (VTech's BASIC V2.0 or V2.1), which belongs to VTech, so it can't come with Limoniter. MAME's sets have it (vz200.zip has the VZ200's two halves, laser310.zip the VZ300's whole ROM), and Get BIOS files can fetch laser310.zip; VZ emulators come with it too. Choose the zip, the 16K file, or the first of the two halves with the second beside it. Choose it once, and it's kept.").into(),
            Needs::Aquarius => crate::i18n::tr("The built-in Aquarius needs the Aquarius's own 8K system ROM (its BASIC, Microsoft's for Mattel) and its 2K character ROM, which belong to Mattel, so they can't come with Limoniter. MAME's aquarius.zip has both (aq_s2.u2 and aq2.u5), and Get BIOS files can fetch it. Choose the zip, or each ROM in turn. Choose them once, and they're kept.").into(),
            Needs::AquariusChars => crate::i18n::tr("The built-in Aquarius needs the Aquarius's 2K character ROM too, with its letters and block graphics (aq2.u5 in MAME's aquarius.zip). Choose it, or the zip, once, and it's kept.").into(),
            Needs::Vectrex => crate::i18n::tr("The built-in Vectrex needs the Vectrex's own 8K BIOS (its executive ROM, with Mine Storm), which belongs to Hasbro since Milton Bradley, so it can't come with Limoniter. Vectrex emulators are given it (MAME's vectrex set has it as exec_rom.bin), or it can be read from a Vectrex's ROM chip. Choose the file once, and it's kept. A cartridge that drives the hardware itself, calling nothing in the BIOS, runs without it.").into(),
        }
    }
}

/// The ZX80's ROM known, by its CRC-32 (as MAME lists it): the only one Sinclair made, before the ZX81's 8K ROM was
/// offered for the ZX80 too (which is the ZX81's, so isn't a ZX80 ROM here).
const KNOWN_ZX80: &[(u32, &str)] = &[(0x4C7F_C597, "ZX80 ROM")];
/// The ROMs known, by the CRC-32 of their 8K and what each is.
const KNOWN_ZX81: &[(u32, &str)] = &[(0xFCBB_D617, "ZX81 ROM, first edition"), (0x4B1D_D6EB, "ZX81 ROM, second edition"), (0x522C_37B8, "ZX81 ROM, third edition")];
/// The Ace's ROM is two 4K chips; a file of both is checked half by half.
const ACE_HALVES: (u32, u32) = (0xDC84_38A5, 0x4009_F636);
/// The Vectrex's BIOS, by its CRC-32, as MAME lists it (exec_rom.bin, the same in the Spectrum I+ set). Milton
/// Bradley's other editions differ a little, so any 8K whose reset vector is $F000, where the BIOS starts, is taken.
const KNOWN_VECTREX: &[(u32, &str)] = &[(0xBA13_FB57, "Vectrex BIOS")];

/// The VZ's ROMs, by the CRC-32s of their two 8K halves (the VZ200's, and the Laser 110's and 200's, are two chips),
/// as MAME lists them.
const KNOWN_VZ_HALVES: &[((u32, u32), &str)] = &[((0xCC85_4FE9, 0x7060_F91A), "VZ200 BASIC V2.0"), ((0x7034_0B97, 0x7060_F91A), "VZ200 BASIC V1.01"), ((0x9941_2D43, 0xE4C2_4E8B), "Laser 110 and 200 BASIC V1.2")];
/// The VZ300's, one 16K chip.
const KNOWN_VZ: &[(u32, &str)] = &[(0x613D_E12C, "VZ300 BASIC V2.0"), (0xF7DF_980F, "VZ300 BASIC V2.1")];
/// The Aquarius's system ROMs (the second edition, S2, is the usual one) and its character ROM.
const KNOWN_AQUARIUS: &[(u32, &str)] = &[(0x5CFA_5B42, "Aquarius ROM S2"), (0x28D0_FDBD, "Aquarius ROM S1")];
const KNOWN_AQUARIUS_CHARS: &[(u32, &str)] = &[(0xE117_F57C, "Aquarius character ROM")];

/// Which VZ a ROM is for: the two-chip ROMs the VZ200's, the one-chip ROMs the VZ300's.
pub fn vz_model(rom: &[u8]) -> crate::vz200::Model {
    let crc = crate::z80_micro::crc32(rom);
    if KNOWN_VZ.iter().any(|(c, _)| *c == crc) { crate::vz200::Model::Vz300 } else { crate::vz200::Model::Vz200 }
}

/// The ROM a machine needs, from a file chosen for it: the file itself; the right one in a zip (a MAME set), or
/// two halves in one, put together; or, for the VZ's first half, the second beside it.
pub fn assemble(needs: Needs, path: &Path) -> Result<Vec<u8>, String> {
    let bytes = std::fs::read(path).map_err(|e| crate::i18n::tf!("{} can't be read: {e}", path.display()))?;
    if bytes.starts_with(b"PK\x03\x04") {
        let zip = crate::media::zip::Zip::open(std::sync::Arc::new(bytes))?;
        let members: Vec<Vec<u8>> = zip.file_names().iter().filter_map(|name| zip.read_path(name).and_then(Result::ok)).collect();
        return from_pieces(needs, &members).ok_or_else(|| crate::i18n::tf!("There's no {} ROM Limoniter knows in {}.", needs.machine(), path.display()));
    }
    if needs == Needs::Vz && bytes.len() == 0x2000 {
        // The first half: the second is looked for beside it.
        let mut pieces = vec![bytes];
        if let Some(folder) = path.parent()
            && let Ok(entries) = std::fs::read_dir(folder)
        {
            pieces.extend(entries.flatten().filter(|e| e.metadata().is_ok_and(|m| m.len() == 0x2000)).filter_map(|e| std::fs::read(e.path()).ok()));
        }
        return from_pieces(needs, &pieces).ok_or_else(|| crate::i18n::tr("That's half of a VZ ROM, and its other half isn't beside it. Choose MAME's zip, or put the two halves in one folder.").to_string());
    }
    Ok(bytes)
}

/// A machine's ROM from pieces (a zip's files, or a folder's), if they have it whole or in two halves.
fn from_pieces(needs: Needs, pieces: &[Vec<u8>]) -> Option<Vec<u8>> {
    // The second edition of the Aquarius's ROM is taken before the first, where a set has both.
    let mut whole: Vec<&Vec<u8>> = pieces.iter().filter(|p| identify(needs, p).is_ok()).collect();
    whole.sort_by_key(|p| identify(needs, p).is_ok_and(|name| name.ends_with("S1")));
    if let Some(whole) = whole.first() {
        return Some((*whole).clone());
    }
    if needs != Needs::Vz {
        return None;
    }
    let crc = |p: &Vec<u8>| crate::z80_micro::crc32(p);
    for ((first, second), _) in KNOWN_VZ_HALVES {
        if let (Some(a), Some(b)) = (pieces.iter().find(|p| p.len() == 0x2000 && crc(p) == *first), pieces.iter().find(|p| p.len() == 0x2000 && crc(p) == *second)) {
            return Some([a.as_slice(), b.as_slice()].concat());
        }
    }
    None
}

/// What a ROM file is, if it's right for the machine: its name; or why it isn't.
pub fn identify(needs: Needs, bytes: &[u8]) -> Result<&'static str, String> {
    match needs {
        Needs::Vz => {
            if bytes.len() != 0x4000 {
                return Err(crate::i18n::tf!("That file is {} bytes; the VZ's ROM is 16,384.", bytes.len()));
            }
            let crc = crate::z80_micro::crc32(bytes);
            let halves = (crate::z80_micro::crc32(&bytes[..0x2000]), crate::z80_micro::crc32(&bytes[0x2000..]));
            return KNOWN_VZ.iter().find(|(c, _)| *c == crc).map(|(_, n)| *n).or_else(|| KNOWN_VZ_HALVES.iter().find(|(h, _)| *h == halves).map(|(_, n)| *n)).ok_or_else(|| crate::i18n::tf!("That isn't a VZ ROM Limoniter knows (its CRC-32 is {crc:08X})."));
        }
        Needs::Aquarius | Needs::AquariusChars => {
            let (size, known) = if needs == Needs::Aquarius { (0x2000, KNOWN_AQUARIUS) } else { (0x800, KNOWN_AQUARIUS_CHARS) };
            if bytes.len() != size {
                return Err(crate::i18n::tf!("That file is {} bytes; the {} ROM is {size}.", bytes.len(), needs.machine()));
            }
            let crc = crate::z80_micro::crc32(bytes);
            return known.iter().find(|(c, _)| *c == crc).map(|(_, n)| *n).ok_or_else(|| crate::i18n::tf!("That isn't the {} ROM Limoniter knows (its CRC-32 is {crc:08X}).", needs.machine()));
        }
        _ => {}
    }
    if needs == Needs::Vectrex {
        if bytes.len() != 8192 {
            return Err(crate::i18n::tf!("That file is {} bytes; the Vectrex BIOS is 8,192.", bytes.len()));
        }
        let crc = crate::z80_micro::crc32(bytes);
        if let Some((_, name)) = KNOWN_VECTREX.iter().find(|(c, _)| *c == crc) {
            return Ok(name);
        }
        // The 6809's reset vector, in the last two bytes.
        return if bytes[0x1FFE..] == [0xF0, 0x00] { Ok("Vectrex BIOS, another edition") } else { Err(crate::i18n::tr("That isn't a Vectrex BIOS.").into()) };
    }
    if needs == Needs::Zx80 && bytes.len() != 4096 {
        return Err(crate::i18n::tf!("That file is {} bytes; the ZX80 ROM is 4,096.", bytes.len()));
    }
    if needs != Needs::Zx80 && bytes.len() != 8192 {
        return Err(crate::i18n::tf!("That file is {} bytes; the {} ROM is 8,192.", bytes.len(), needs.machine()));
    }
    let crc = crate::z80_micro::crc32(bytes);
    match needs {
        // It starts by filling memory from &7FFF down: LD HL,$7FFF and LD A,$3F.
        Needs::Zx80 => KNOWN_ZX80.iter().find(|(c, _)| *c == crc).map(|(_, name)| *name).ok_or_else(|| {
            if bytes.starts_with(&[0x21, 0xFF, 0x7F, 0x3E, 0x3F]) {
                crate::i18n::tf!("That looks like a ZX80 ROM, but not one Limoniter knows (its CRC-32 is {crc:08X}), so it may be changed or damaged.")
            } else {
                crate::i18n::tr("That isn't a ZX80 ROM.").to_string()
            }
        }),
        Needs::Zx81 => KNOWN_ZX81.iter().find(|(c, _)| *c == crc).map(|(_, name)| *name).ok_or_else(|| {
            if bytes.starts_with(&[0xD3, 0xFD]) {
                crate::i18n::tf!("That looks like a ZX81 ROM, but not one Limoniter knows (its CRC-32 is {crc:08X}), so it may be changed or damaged.")
            } else {
                crate::i18n::tr("That isn't a ZX81 ROM.").to_string()
            }
        }),
        Needs::Vectrex | Needs::Vz | Needs::Aquarius | Needs::AquariusChars => unreachable!("told above"),
        Needs::Ace => {
            if (crate::z80_micro::crc32(&bytes[..4096]), crate::z80_micro::crc32(&bytes[4096..])) == ACE_HALVES {
                Ok("Jupiter Ace ROM")
            } else {
                Err(crate::i18n::tf!("That isn't the Jupiter Ace ROM Limoniter knows (its CRC-32 is {crc:08X})."))
            }
        }
    }
}

/// Where each ROM was chosen from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Chosen {
    pub zx80: Option<PathBuf>,
    pub zx81: Option<PathBuf>,
    pub ace: Option<PathBuf>,
    pub vectrex: Option<PathBuf>,
    pub vz: Option<PathBuf>,
    pub aquarius: Option<PathBuf>,
    pub aquarius_chars: Option<PathBuf>,
}

impl Chosen {
    fn set(&mut self, needs: Needs, path: Option<PathBuf>) {
        match needs {
            Needs::Zx80 => self.zx80 = path,
            Needs::Zx81 => self.zx81 = path,
            Needs::Ace => self.ace = path,
            Needs::Vectrex => self.vectrex = path,
            Needs::Vz => self.vz = path,
            Needs::Aquarius => self.aquarius = path,
            Needs::AquariusChars => self.aquarius_chars = path,
        }
    }

    fn path(&self, needs: Needs) -> Option<&Path> {
        match needs {
            Needs::Zx80 => self.zx80.as_deref(),
            Needs::Zx81 => self.zx81.as_deref(),
            Needs::Ace => self.ace.as_deref(),
            Needs::Vectrex => self.vectrex.as_deref(),
            Needs::Vz => self.vz.as_deref(),
            Needs::Aquarius => self.aquarius.as_deref(),
            Needs::AquariusChars => self.aquarius_chars.as_deref(),
        }
    }

    fn to_text(&self) -> String {
        Needs::ALL.into_iter().filter_map(|needs| self.path(needs).map(|p| format!("{}={}\n", needs.id(), p.display()))).collect()
    }

    fn from_text(text: &str) -> Chosen {
        let mut chosen = Chosen::default();
        for line in text.lines() {
            match line.split_once('=') {
                Some(("zx80", path)) if !path.trim().is_empty() => chosen.zx80 = Some(PathBuf::from(path.trim())),
                Some(("zx81", path)) if !path.trim().is_empty() => chosen.zx81 = Some(PathBuf::from(path.trim())),
                Some(("ace", path)) if !path.trim().is_empty() => chosen.ace = Some(PathBuf::from(path.trim())),
                Some((id, path)) if !path.trim().is_empty() => {
                    if let Some(needs) = Needs::ALL.into_iter().find(|n| n.id() == id) {
                        chosen.set(needs, Some(PathBuf::from(path.trim())));
                    }
                }
                _ => {}
            }
        }
        chosen
    }
}

fn settings_file() -> Option<PathBuf> {
    crate::settings::data_folder().map(|dir| dir.join("micro-roms.txt"))
}

static CHOSEN: RwLock<Option<Chosen>> = RwLock::new(None);

/// The ROMs chosen, read the first time they're asked for (never from the file in tests).
pub fn chosen() -> Chosen {
    if let Some(known) = CHOSEN.read().ok().and_then(|c| c.clone()) {
        return known;
    }
    let read = if cfg!(test) { None } else { settings_file().and_then(|f| std::fs::read_to_string(f).ok()) };
    let mut chosen = read.map(|t| Chosen::from_text(&t)).unwrap_or_default();
    // A ROM chosen before they were copied, still wherever it was chosen from (Downloads, say): copied now.
    let before = chosen.clone();
    for needs in Needs::ALL {
        if let Some(path) = chosen.path(needs).map(Path::to_path_buf) {
            let kept = kept_copy(needs, path);
            chosen.set(needs, Some(kept));
        }
    }
    if chosen != before
        && !cfg!(test)
        && let Some(file) = settings_file()
    {
        let _ = std::fs::write(&file, chosen.to_text());
    }
    if let Ok(mut kept) = CHOSEN.write() {
        *kept = Some(chosen.clone());
    }
    chosen
}

/// A ROM chosen from wherever it was, copied into Limoniter's own ROM folder (see `rom_store`); where it's kept.
fn kept_copy(needs: Needs, path: PathBuf) -> PathBuf {
    crate::rom_store::keep_file(needs.id(), &path)
}

/// Keeps a ROM (a copy of it in Limoniter's own ROM folder), and saves where it is.
pub fn choose(needs: Needs, path: Option<PathBuf>) {
    let mut now = chosen();
    now.set(needs, path.map(|p| kept_copy(needs, p)));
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

/// The machine's ROM, read and checked; or what's wrong, when one was chosen and has gone or changed. None when none
/// has been chosen yet.
pub fn rom(needs: Needs) -> Option<Result<Vec<u8>, String>> {
    // For the tests and for pictures of it: a ROM named in the environment, never kept.
    if let Some(path) = std::env::var_os(match needs {
        Needs::Zx80 => "LIMONITER_ZX80_ROM",
        Needs::Zx81 => "LIMONITER_ZX81_ROM",
        Needs::Ace => "LIMONITER_ACE_ROM",
        Needs::Vectrex => "LIMONITER_VECTREX_ROM",
        Needs::Vz => "LIMONITER_VZ_ROM",
        Needs::Aquarius => "LIMONITER_AQUARIUS_ROM",
        Needs::AquariusChars => "LIMONITER_AQUARIUS_CHARS",
    }) {
        return Some(assemble(needs, Path::new(&path)));
    }
    let chosen = chosen();
    let path = chosen.path(needs)?;
    Some(match std::fs::read(path) {
        Ok(bytes) => identify(needs, &bytes).map(|_| bytes),
        Err(e) => Err(crate::i18n::tf!("The {} ROM chosen before, {}, can't be read: {e}", needs.machine(), path.display())),
    })
}

/// Reads a file chosen as a machine's ROM, and keeps it if it's right. A ROM put together from a zip or two
/// halves is kept whole; a zip chosen for the Aquarius gives its character ROM too, if it has it and none is
/// chosen.
pub fn choose_file(needs: Needs, path: &Path) -> Result<&'static str, String> {
    let bytes = assemble(needs, path)?;
    let name = identify(needs, &bytes)?;
    let whole = std::fs::read(path).is_ok_and(|b| b == bytes);
    if whole {
        choose(needs, Some(path.to_path_buf()));
    } else {
        let kept = crate::rom_store::keep(needs.id(), path, &format!("{}.rom", needs.id()), &bytes);
        choose(needs, Some(kept));
    }
    if needs == Needs::Aquarius
        && !matches!(rom(Needs::AquariusChars), Some(Ok(_)))
        && let Ok(chars) = assemble(Needs::AquariusChars, path)
        && identify(Needs::AquariusChars, &chars).is_ok()
    {
        let kept = crate::rom_store::keep(Needs::AquariusChars.id(), path, "aquarius-chars.rom", &chars);
        choose(Needs::AquariusChars, Some(kept));
    }
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roms_are_told_by_their_size_and_crc() {
        assert!(identify(Needs::Zx81, &[0; 100]).unwrap_err().contains("8,192"));
        assert_eq!(identify(Needs::Zx81, &[0; 8192]).unwrap_err(), "That isn't a ZX81 ROM.");
        let mut like = vec![0u8; 8192];
        like[..2].copy_from_slice(&[0xD3, 0xFD]);
        assert!(identify(Needs::Zx81, &like).unwrap_err().contains("not one Limoniter knows"));
        assert!(identify(Needs::Ace, &[0; 8192]).unwrap_err().contains("isn't the Jupiter Ace ROM"));
        // The ZX80's is half the size.
        assert!(identify(Needs::Zx80, &[0; 8192]).unwrap_err().contains("4,096"));
        assert_eq!(identify(Needs::Zx80, &[0; 4096]).unwrap_err(), "That isn't a ZX80 ROM.");
        let mut like = vec![0u8; 4096];
        like[..5].copy_from_slice(&[0x21, 0xFF, 0x7F, 0x3E, 0x3F]);
        assert!(identify(Needs::Zx80, &like).unwrap_err().contains("not one Limoniter knows"));
        // The Vectrex's BIOS: 8K, starting at $F000.
        assert!(identify(Needs::Vectrex, &[0; 4096]).unwrap_err().contains("8,192"));
        assert_eq!(identify(Needs::Vectrex, &[0; 8192]).unwrap_err(), "That isn't a Vectrex BIOS.");
        assert!(Needs::Vectrex.file_endings().contains(&"vec"), "Vectrex BIOS dumps are often .vec files");
        assert!(!Needs::Zx81.file_endings().contains(&"vec"));
        let mut like = vec![0u8; 8192];
        like[0x1FFE..].copy_from_slice(&[0xF0, 0x00]);
        assert_eq!(identify(Needs::Vectrex, &like), Ok("Vectrex BIOS, another edition"));
        assert!(Needs::Vectrex.where_to_get().contains("exec_rom.bin"));
    }

    #[test]
    fn vz_and_aquarius_roms_are_told_by_their_crcs_and_put_together() {
        assert!(identify(Needs::Vz, &[0; 100]).unwrap_err().contains("16,384"));
        assert!(identify(Needs::Vz, &[0; 0x4000]).unwrap_err().contains("isn't a VZ ROM"));
        assert!(identify(Needs::Aquarius, &[0; 0x2000]).unwrap_err().contains("isn't the Aquarius ROM"));
        assert!(identify(Needs::AquariusChars, &[0; 0x2000]).unwrap_err().contains("2048"));
        // Pieces that aren't a known ROM aren't put together.
        assert!(from_pieces(Needs::Vz, &[vec![0; 0x2000], vec![1; 0x2000]]).is_none());
        assert!(Needs::Vz.where_to_get().contains("laser310.zip") && Needs::Aquarius.where_to_get().contains("aq2.u5"));
        assert!(Needs::Vz.file_endings().contains(&"zip"));
        let chosen = Chosen { vz: Some(PathBuf::from("/roms/vz.rom")), aquarius_chars: Some(PathBuf::from("/roms/aq2.u5")), ..Chosen::default() };
        assert_eq!(chosen.to_text(), "vz=/roms/vz.rom\naquarius-chars=/roms/aq2.u5\n");
        assert_eq!(Chosen::from_text(&chosen.to_text()), chosen);
    }

    #[test]
    fn where_they_are_is_kept_as_text() {
        let chosen = Chosen { zx81: Some(PathBuf::from("/roms/zx81.rom")), ..Chosen::default() };
        assert_eq!(chosen.to_text(), "zx81=/roms/zx81.rom\n");
        let both = Chosen { zx80: Some(PathBuf::from("/roms/zx80.rom")), ..chosen.clone() };
        assert_eq!(both.to_text(), "zx80=/roms/zx80.rom\nzx81=/roms/zx81.rom\n");
        assert_eq!(Chosen::from_text(&both.to_text()), both);
        assert_eq!(Chosen::from_text(&chosen.to_text()), chosen);
        assert_eq!(Chosen::from_text("ace=\nnonsense\n"), Chosen::default());
        let vectrex = Chosen { vectrex: Some(PathBuf::from("/roms/exec_rom.bin")), ..Chosen::default() };
        assert_eq!(vectrex.to_text(), "vectrex=/roms/exec_rom.bin\n");
        assert_eq!(Chosen::from_text(&vectrex.to_text()), vectrex);
    }
}
