//! The person's own ROMs for the built-in PC, which Limoniter can't give away: IBM's PC and XT BIOSes, IBM's
//! cassette BASIC (so BASICA runs), the Compaq Portable's BIOS and the Amstrad PC1512's. Each is known by what's in
//! it and by its own checksum: IBM's and Compaq's 8K ROMs add up to zero, as their power-on test checks, and have the
//! model byte and a far jump where the processor starts; the PC1512's 16K has Amstrad's name; BASIC has its banner.
//! The PC1512's ROM comes as two chips, even and odd bytes, and either way is taken. Kept in Limoniter's ROM folder,
//! and what was chosen in `pc.txt` beside the settings, with the DOS disk F9 puts programs on.

use crate::pc::machine::{Model, Roms};
use std::path::{Path, PathBuf};
use std::sync::Arc;
#[cfg(not(test))]
use std::sync::RwLock;

/// What a ROM is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Ibm5150,
    Ibm5160,
    Compaq,
    Pc1512,
    Basic,
}

impl Kind {
    pub const ALL: [Kind; 5] = [Kind::Ibm5150, Kind::Ibm5160, Kind::Compaq, Kind::Pc1512, Kind::Basic];

    pub fn id(self) -> &'static str {
        match self {
            Kind::Ibm5150 => "ibm5150",
            Kind::Ibm5160 => "ibm5160",
            Kind::Compaq => "compaq",
            Kind::Pc1512 => "pc1512",
            Kind::Basic => "basic",
        }
    }

    /// Its name, which isn't translated.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Ibm5150 => "IBM PC 5150 BIOS",
            Kind::Ibm5160 => "IBM PC XT 5160 BIOS",
            Kind::Compaq => "Compaq Portable BIOS",
            Kind::Pc1512 => "Amstrad PC1512 BIOS",
            Kind::Basic => "IBM Cassette BASIC",
        }
    }

    /// The BIOS a model runs with, for those whose own can be used. The PCjr's and the Tandy's work their keyboards and
    /// disks in ways the built-in ones don't, and the PC1640's isn't told from the PC1512's yet: they run Limoniter's.
    pub fn bios_for(model: Model) -> Option<Kind> {
        Some(match model {
            Model::Ibm5150 => Kind::Ibm5150,
            Model::Ibm5160 => Kind::Ibm5160,
            Model::CompaqPortable => Kind::Compaq,
            Model::Pc1512 => Kind::Pc1512,
            Model::Pc1640 | Model::Pcjr | Model::Tandy1000 => return None,
        })
    }
}

/// A ROM found: what it is, a line about it (its date, where it has one), and its bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub kind: Kind,
    pub about: String,
    pub bytes: Vec<u8>,
}

fn contains(bytes: &[u8], what: &[u8]) -> bool {
    bytes.windows(what.len()).any(|w| w == what)
}

fn sums_to_zero(bytes: &[u8]) -> bool {
    bytes.iter().fold(0u8, |a, b| a.wrapping_add(*b)) == 0
}

/// The date a PC BIOS keeps at F000:FFF5, if it has one there.
fn date(bios: &[u8]) -> String {
    let at = bios.len().saturating_sub(11);
    let text: String = bios.get(at..at + 8).map(|d| d.iter().map(|b| *b as char).collect()).unwrap_or_default();
    if text.chars().all(|c| c.is_ascii_digit() || c == '/') { text } else { String::new() }
}

/// What a file is, if it's a ROM that's known.
pub fn identify(bytes: &[u8]) -> Option<Found> {
    let n = bytes.len();
    let found = |kind: Kind, bytes: Vec<u8>| {
        let d = if kind == Kind::Basic { String::new() } else { date(&bytes) };
        Some(Found { kind, about: d, bytes })
    };
    // The cassette BASIC, whole (32K).
    if n == 0x8000 && contains(bytes, b"The IBM Personal Computer Basic") {
        return found(Kind::Basic, bytes.to_vec());
    }
    // A BIOS: the far jump the processor starts at, 16 bytes from the end.
    if !matches!(n, 0x2000 | 0x4000 | 0x8000 | 0x10000) || bytes[n - 16] != 0xEA {
        return None;
    }
    if contains(bytes, b"Amstrad") || contains(bytes, b"AMSTRAD") {
        return (n == 0x4000).then(|| found(Kind::Pc1512, bytes.to_vec())).flatten();
    }
    if contains(bytes, b"COMPAQ") {
        return found(Kind::Compaq, bytes.to_vec());
    }
    // IBM's: the last 8K adds up to zero, and it has the model byte and IBM's name.
    let last = &bytes[n - 0x2000..];
    if sums_to_zero(last) && contains(bytes, b"IBM") {
        let kind = match bytes[n - 2] {
            0xFF => Kind::Ibm5150,
            0xFE | 0xFB => Kind::Ibm5160,
            _ => return None,
        };
        return found(kind, bytes.to_vec());
    }
    None
}

/// Two halves of a 16-bit machine's ROM put together, even bytes from the first.
fn interleave(even: &[u8], odd: &[u8]) -> Vec<u8> {
    even.iter().zip(odd).flat_map(|(e, o)| [*e, *o]).collect()
}

/// How much is read of what was chosen.
const MOST_FILES: usize = 1000;

/// Every ROM that's known among files or folders (four deep), ZIP archives too; the PC1512's two chips are found
/// as a pair, and the cassette BASIC's four 8K chips (in the order of their names) too.
pub fn find(paths: &[PathBuf]) -> Vec<Found> {
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    let mut left: Vec<(PathBuf, usize)> = paths.iter().map(|p| (p.clone(), 0)).collect();
    while let Some((path, depth)) = left.pop() {
        if files.len() >= MOST_FILES {
            break;
        }
        if path.is_dir() {
            if depth <= 4
                && let Ok(entries) = std::fs::read_dir(&path)
            {
                left.extend(entries.flatten().map(|e| (e.path(), depth + 1)));
            }
            continue;
        }
        let size = std::fs::metadata(&path).map_or(0, |m| m.len());
        let name = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        if name.ends_with(".zip") && size < 64 * 1024 * 1024 {
            let Ok(bytes) = std::fs::read(&path) else { continue };
            let Ok(archive) = crate::media::zip::Zip::open(Arc::new(bytes)) else { continue };
            for member in archive.file_names().into_iter().take(MOST_FILES) {
                if let Some(Ok(bytes)) = archive.read_path(&member)
                    && bytes.len() <= 0x10000
                {
                    files.push((member.to_lowercase(), bytes));
                }
            }
        } else if (0x2000..=0x10000).contains(&size)
            && let Ok(bytes) = std::fs::read(&path)
        {
            files.push((name, bytes));
        }
    }
    from_files(files)
}

/// The ROMs among files already read, by name.
pub fn from_files(mut files: Vec<(String, Vec<u8>)>) -> Vec<Found> {
    files.sort_by(|a, b| a.0.cmp(&b.0));
    let mut found: Vec<Found> = Vec::new();
    let take = |f: Found, found: &mut Vec<Found>| {
        if !found.iter().any(|had| had.kind == f.kind) {
            found.push(f);
        }
    };
    for (_, bytes) in &files {
        if let Some(f) = identify(bytes) {
            take(f, &mut found);
        }
    }
    let eights: Vec<&Vec<u8>> = files.iter().map(|(_, b)| b).filter(|b| b.len() == 0x2000 && identify(b).is_none()).collect();
    // Two 8K chips, even and odd, in either order.
    for (i, a) in eights.iter().enumerate() {
        for b in eights.iter().skip(i + 1) {
            for (even, odd) in [(a, b), (b, a)] {
                if let Some(f) = identify(&interleave(even, odd)) {
                    take(f, &mut found);
                }
            }
        }
    }
    // Four 8K chips of BASIC.
    for start in 0..eights.len().saturating_sub(3) {
        let joined: Vec<u8> = eights[start..start + 4].iter().flat_map(|b| b.iter().copied()).collect();
        if let Some(f) = identify(&joined).filter(|f| f.kind == Kind::Basic) {
            take(f, &mut found);
        }
    }
    found.sort_by_key(|f| f.kind);
    found
}

/// What's been chosen: the ROMs kept, and the DOS disk F9 puts programs on.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chosen {
    pub roms: Vec<(Kind, PathBuf)>,
    /// Off: Limoniter's own BIOS even when the person's is there.
    pub own_bios: bool,
    pub dos_disk: Option<PathBuf>,
    /// The model a fresh machine is.
    pub model: Option<Model>,
    /// A fresh machine's display.
    pub display: Option<crate::pc::machine::Display>,
    /// The sound cards in a fresh machine's slots: "adlib", "blaster", "mpu401".
    pub cards: Vec<String>,
    /// The kinds of the floppy drives, as the panel numbers them, but for the ones it hasn't got. Empty: two of any.
    pub drives: Vec<Option<usize>>,
    read: Vec<(Kind, Arc<Vec<u8>>)>,
}

impl Chosen {
    fn to_text(&self) -> String {
        let mut text: String = self.roms.iter().map(|(k, p)| format!("{}={}\n", k.id(), p.display())).collect();
        if self.own_bios {
            text += "own-bios=yes\n";
        }
        if let Some(d) = self.display {
            text += &format!("display={}\n", d.id());
        }
        if !self.cards.is_empty() {
            text += &format!("cards={}\n", self.cards.join(" "));
        }
        if !self.drives.is_empty() {
            text += &format!("drives={}\n", self.drives.iter().map(|d| d.map_or_else(|| "none".into(), |k| k.to_string())).collect::<Vec<_>>().join(" "));
        }
        if let Some(model) = self.model {
            text += &format!("model={}\n", model.id());
        }
        if let Some(dos) = &self.dos_disk {
            text += &format!("dos-disk={}\n", dos.display());
        }
        text
    }

    fn from_text(text: &str) -> Chosen {
        let mut chosen = Chosen::default();
        for (name, value) in text.lines().filter_map(|l| l.split_once('=')).map(|(n, v)| (n.trim(), v.trim())) {
            match name {
                "own-bios" => chosen.own_bios = value == "yes",
                "dos-disk" if !value.is_empty() => chosen.dos_disk = Some(value.into()),
                "model" => chosen.model = Model::from_id(value),
                "display" => chosen.display = crate::pc::machine::Display::from_id(value),
                "drives" => chosen.drives = value.split_whitespace().map(|d| d.parse().ok()).collect(),
                "cards" => chosen.cards = value.split_whitespace().map(str::to_string).collect(),
                id if !value.is_empty() => {
                    if let Some(kind) = Kind::ALL.into_iter().find(|k| k.id() == id) {
                        chosen.roms.push((kind, value.into()));
                    }
                }
                _ => {}
            }
        }
        chosen
    }

    /// The kinds there are.
    pub fn there(&self) -> Vec<Kind> {
        Kind::ALL.into_iter().filter(|k| self.roms.iter().any(|(r, _)| r == k) || self.read.iter().any(|(r, _)| r == k)).collect()
    }

    /// A ROM's bytes, read if they haven't been.
    pub fn bytes(&self, kind: Kind) -> Option<Arc<Vec<u8>>> {
        if let Some((_, b)) = self.read.iter().find(|(k, _)| *k == kind) {
            return Some(b.clone());
        }
        let (_, path) = self.roms.iter().find(|(k, _)| *k == kind)?;
        let bytes = std::fs::read(path).ok()?;
        (identify(&bytes)?.kind == kind).then(|| Arc::new(bytes))
    }

    /// The ROMs a model runs: the person's BIOS (and BASIC with IBM's) if they have it and want it, else ours.
    pub fn roms_for(&self, model: Model) -> Roms {
        if self.own_bios {
            return Roms::Own;
        }
        let Some(bios) = Kind::bios_for(model).and_then(|k| self.bytes(k)) else { return Roms::Own };
        let basic = matches!(model, Model::Ibm5150 | Model::Ibm5160).then(|| self.bytes(Kind::Basic)).flatten();
        Roms::Theirs { bios: bios.to_vec(), basic: basic.map(|b| b.to_vec()) }
    }
}

#[cfg(not(test))]
static CHOSEN: RwLock<Option<Chosen>> = RwLock::new(None);

#[cfg(test)]
thread_local! {
    static CHOSEN_HERE: std::cell::RefCell<Option<Chosen>> = const { std::cell::RefCell::new(None) };
}

fn known() -> Option<Chosen> {
    #[cfg(test)]
    return CHOSEN_HERE.with_borrow(Clone::clone);
    #[cfg(not(test))]
    CHOSEN.read().ok().and_then(|c| c.clone())
}

fn know(chosen: Chosen) {
    #[cfg(test)]
    CHOSEN_HERE.set(Some(chosen));
    #[cfg(not(test))]
    if let Ok(mut kept) = CHOSEN.write() {
        *kept = Some(chosen);
    }
}

fn own_file(name: &str) -> Option<PathBuf> {
    if cfg!(test) { None } else { crate::settings::data_folder().map(|dir| dir.join(name)) }
}

/// What's been chosen, read the first time it's asked for.
pub fn chosen() -> Chosen {
    if let Some(known) = known() {
        return known;
    }
    let chosen = own_file("pc.txt").and_then(|f| std::fs::read_to_string(f).ok()).map(|t| Chosen::from_text(&t)).unwrap_or_default();
    know(chosen.clone());
    chosen
}

/// Makes a change to what's chosen, and writes it down.
pub fn change(with: impl FnOnce(&mut Chosen)) {
    let mut now = chosen();
    with(&mut now);
    if let Some(file) = own_file("pc.txt") {
        let _ = std::fs::create_dir_all(file.parent().expect("in a folder"));
        let _ = std::fs::write(&file, now.to_text());
    }
    know(now);
}

/// Keeps every ROM that's known among the files or folders chosen; says which.
pub fn choose(paths: &[PathBuf]) -> Result<Vec<Kind>, String> {
    let found = find(paths);
    if found.is_empty() {
        return Err(crate::i18n::tr("There isn't a ROM there that Limoniter knows as an IBM PC's or XT's BIOS, IBM's cassette BASIC, a Compaq Portable's or an Amstrad PC1512's. Each has to be whole: its own checksum is checked.").into());
    }
    let kinds = found.iter().map(|f| f.kind).collect();
    change(|chosen| {
        for f in found {
            let kept = crate::rom_store::keep("pc", Path::new(""), &format!("pc-{}.rom", f.kind.id()), &f.bytes);
            chosen.roms.retain(|(k, _)| *k != f.kind);
            if !kept.as_os_str().is_empty() {
                chosen.roms.push((f.kind, kept));
            }
            chosen.read.retain(|(k, _)| *k != f.kind);
            chosen.read.push((f.kind, Arc::new(f.bytes)));
        }
    });
    Ok(kinds)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An 8K BIOS of the shape IBM's has: a far jump at FFF0h, a date, the model byte, and a sum of zero.
    fn made_up(model: u8, name: &[u8]) -> Vec<u8> {
        let mut rom = vec![0u8; 0x2000];
        rom[0x100..0x100 + name.len()].copy_from_slice(name);
        rom[0x1FF0] = 0xEA;
        rom[0x1FF5..0x1FFD].copy_from_slice(b"10/27/82");
        rom[0x1FFE] = model;
        let sum = rom.iter().fold(0u8, |a, b| a.wrapping_add(*b));
        rom[0x1FFF] = 0u8.wrapping_sub(sum);
        rom
    }

    #[test]
    fn roms_are_known_by_what_is_in_them_and_their_sums() {
        let pc = made_up(0xFF, b"COPR. IBM 1981");
        let found = identify(&pc).unwrap();
        assert_eq!((found.kind, found.about.as_str()), (Kind::Ibm5150, "10/27/82"));
        assert_eq!(identify(&made_up(0xFE, b"COPR. IBM 1981")).unwrap().kind, Kind::Ibm5160);
        let mut broken = pc.clone();
        broken[5] ^= 1;
        assert_eq!(identify(&broken), None, "its sum is checked");
        assert_eq!(identify(&made_up(0xFE, b"COMPAQ")).unwrap().kind, Kind::Compaq);
        // The PC1512's two chips, even and odd.
        let mut amstrad = vec![0u8; 0x4000];
        amstrad[0x200..0x207].copy_from_slice(b"Amstrad");
        amstrad[0x3FF0] = 0xEA;
        let even: Vec<u8> = amstrad.iter().step_by(2).copied().collect();
        let odd: Vec<u8> = amstrad.iter().skip(1).step_by(2).copied().collect();
        let found = from_files(vec![("40044.ic132".into(), odd), ("40043.ic129".into(), even), ("bios.bin".into(), pc)]);
        assert_eq!(found.iter().map(|f| f.kind).collect::<Vec<_>>(), vec![Kind::Ibm5150, Kind::Pc1512]);
        assert_eq!(found[1].bytes, amstrad);
        let mut basic = vec![0u8; 0x8000];
        basic[0x40..0x5F].copy_from_slice(b"The IBM Personal Computer Basic");
        let chips: Vec<(String, Vec<u8>)> = basic.chunks(0x2000).enumerate().map(|(i, c)| (format!("u{}.bin", 29 + i), c.to_vec())).collect();
        assert_eq!(from_files(chips).iter().map(|f| f.kind).collect::<Vec<_>>(), vec![Kind::Basic]);
    }

    #[test]
    fn what_was_chosen_is_kept_as_text() {
        let chosen = Chosen { roms: vec![(Kind::Ibm5160, "/r/xt=1.bin".into())], own_bios: true, dos_disk: Some("/d/dos.img".into()), ..Chosen::default() };
        assert_eq!(Chosen::from_text(&chosen.to_text()), chosen);
        assert_eq!(Chosen::default().roms_for(Model::Ibm5160), Roms::Own);
    }
}
