//! Telling what an Amiga boot block is, as the old virus checkers did: the standard AmigaDOS boot blocks and
//! Limoniter's own are known from their code, and a brainfile the person chooses names the rest (viruses above all).
//!
//! Limoniter ships no one else's list. The brainfile formats read are Safe Hex International's `Bootblock.brainfile`
//! ("BBBF", which is checksums of four chosen longwords for each virus) and a small text list of Limoniter's own,
//! whose lines are made by hand or by a script. See `amiga_bootblock_scan` for checking a folder of disks.

use crate::i18n::{tf, tr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

/// The boot block's size: the disk's first two sectors.
pub const BOOT_SIZE: usize = 1024;

/// The most a brainfile can be: the biggest known is a few kilobytes, so anything past this isn't one.
const LARGEST_BRAINFILE: u64 = 4 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A boot block virus, or a clone of one.
    Virus,
    /// A loader a program or game put there.
    Loader,
    /// An intro or demo's boot block.
    Intro,
    /// A tool's, such as an anti-virus boot block or a disk copier's.
    Utility,
    /// The one AmigaDOS's Install writes.
    Standard,
    /// Not bootable: the first sectors' checksum is wrong, or they're too short.
    Damaged,
    /// Nothing there: all zeros, or a formatted disk with no boot code.
    Empty,
    /// Boot code nothing here knows.
    Unknown,
    /// Not an AmigaDOS boot block at all (NDOS, a Kickstart disk, or something else).
    NotDos,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    pub name: String,
    pub kind: Kind,
    /// Where the answer came from: "built in", or the brainfile's own description.
    pub source: String,
}

impl Identity {
    fn new(name: impl Into<String>, kind: Kind, source: &str) -> Self {
        Self { name: name.into(), kind, source: source.to_string() }
    }

    /// Whether this is something to warn about.
    pub fn is_virus(&self) -> bool {
        self.kind == Kind::Virus
    }

    /// The line to show the person, such as "Boot block: SCA virus: a known virus; Repair a copy can install a
    /// standard boot block".
    pub fn line(&self) -> String {
        let name = &self.name;
        match self.kind {
            Kind::Virus => tf!("Boot block: {name}: a known virus. Repair a copy can install a standard boot block"),
            Kind::Damaged => tf!("Boot block: {name}. Repair a copy can install a standard boot block"),
            _ => tf!("Boot block: {name}"),
        }
    }

    /// A word for the kind, for lists.
    pub fn kind_word(&self) -> String {
        match self.kind {
            Kind::Virus => tr("Virus"),
            Kind::Loader => tr("Loader"),
            Kind::Intro => tr("Intro or demo"),
            Kind::Utility => tr("Utility"),
            Kind::Standard => tr("Standard"),
            Kind::Damaged => tr("Damaged"),
            Kind::Empty => tr("Empty"),
            Kind::Unknown => tr("Unknown"),
            Kind::NotDos => tr("Not AmigaDOS"),
        }
        .to_string()
    }
}

/// Whether a boot block should be replaced by a standard one: Some(true) for a virus or a damaged one, Some(false)
/// for one that's known and harmless, None when nothing is known and so it's the person's call.
#[allow(dead_code)] // Repair asks only whether it's a virus: a block with a wrong sum is never run, so it's left.
pub fn suggests_new_boot_block(identity: &Identity) -> Option<bool> {
    match identity.kind {
        Kind::Virus | Kind::Damaged => Some(true),
        Kind::Loader | Kind::Intro | Kind::Utility | Kind::Standard => Some(false),
        Kind::Empty | Kind::Unknown | Kind::NotDos => None,
    }
}

/// The checksum Amiga boot blocks keep: all the longwords added with the carry brought round, which comes to all
/// ones when the block is right.
pub fn carry_sum(bytes: &[u8]) -> u32 {
    let mut sum = 0u32;
    for chunk in bytes.as_chunks::<4>().0 {
        let (next, carried) = sum.overflowing_add(u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
        sum = if carried { next.wrapping_add(1) } else { next };
    }
    sum
}

/// What a boot block's checksum longword (bytes 4 to 7) must be for the whole to be right.
pub fn checksum_for(boot: &[u8]) -> u32 {
    let mut copy = boot[..BOOT_SIZE.min(boot.len())].to_vec();
    if copy.len() >= 8 {
        copy[4..8].fill(0);
    }
    !carry_sum(&copy)
}

/// The code the standard boot block of 1.x's Install writes, which Limoniter's own uses too: it finds dos.library
/// and starts it.
const CODE_1X: &[u8] = b"\x43\xFA\x00\x18\x4E\xAE\xFF\xA0\x4A\x80\x67\x0A\x20\x40\x20\x68\x00\x16\x70\x00\x4E\x75\x70\xFF\x4E\x75dos.library\0";

/// The code the standard boot block of 2.0 and later writes: it first opens expansion.library so autoconfiguring
/// boards are ready, then does what 1.x's does.
const CODE_2X: &[u8] = b"\x43\xFA\x00\x3E\x70\x25\x4E\xAE\xFD\xD8\x4A\x80\x67\x0C\x22\x40\x08\xE9\x00\x06\x00\x22\x4E\xAE\xFE\x62\x43\xFA\x00\x18\x4E\xAE\xFF\xA0\x4A\x80\x67\x0A\x20\x40\x20\x68\x00\x16\x70\x00\x4E\x75\x70\xFF\x4E\x75dos.library\0expansion.library\0";

/// Whether the boot code is exactly this, with only zeros after it.
fn code_is(boot: &[u8], code: &[u8]) -> bool {
    let body = &boot[12..];
    body.len() >= code.len() && body[..code.len()] == *code && body[code.len()..].iter().all(|b| *b == 0)
}

/// The DOS type's own name, as the byte after "DOS" says.
fn dos_type_name(flag: u8) -> &'static str {
    match flag {
        0 => "OFS",
        1 => "FFS",
        2 => "OFS international",
        3 => "FFS international",
        4 => "OFS directory cache",
        5 => "FFS directory cache",
        6 => "OFS long names",
        7 => "FFS long names",
        _ => "",
    }
}

fn built_in_source() -> String {
    tr("built in").to_string()
}

/// What a boot block is, by the brainfile chosen in Settings if there is one, and what's built in.
pub fn identify(boot: &[u8]) -> Identity {
    identify_with(boot, current_brain().as_deref())
}

/// What a boot block is, by the brainfile given.
pub fn identify_with(boot: &[u8], brain: Option<&Brain>) -> Identity {
    let built = built_in_source();
    if boot.iter().all(|b| *b == 0) {
        return Identity::new(tr("Empty: nothing in the boot block"), Kind::Empty, &built);
    }
    if boot.len() < BOOT_SIZE {
        return Identity::new(tr("Not bootable: the boot block is cut short"), Kind::Damaged, &built);
    }
    let boot = &boot[..BOOT_SIZE];
    if &boot[..3] != b"DOS" {
        return Identity::new(tr("Not an AmigaDOS boot block (NDOS, a Kickstart disk or something that loads itself)"), Kind::NotDos, &built);
    }
    if let Some(brain) = brain
        && let Some((kind, name)) = brain.look_up(boot)
    {
        return Identity::new(name, kind, &brain.description);
    }
    // A disk formatted with no boot code needs no checksum, so a wrong one there isn't damage.
    if boot[12..].iter().all(|b| *b == 0) {
        return Identity::new(tr("Formatted, with no boot code: not bootable"), Kind::Empty, &built);
    }
    if u32::from_be_bytes([boot[4], boot[5], boot[6], boot[7]]) != checksum_for(boot) {
        return Identity::new(tr("Not bootable: its checksum is wrong"), Kind::Damaged, &built);
    }
    let flavour = dos_type_name(boot[3]);
    let with_type = |name: String| if flavour.is_empty() { name } else { format!("{name} ({flavour})") };
    if code_is(boot, CODE_2X) {
        return Identity::new(with_type(tr("Standard AmigaDOS boot block (2.0 and later)").to_string()), Kind::Standard, &built);
    }
    if code_is(boot, CODE_1X) {
        return Identity::new(with_type(tr("Standard AmigaDOS boot block (1.x, or Limoniter's own)").to_string()), Kind::Standard, &built);
    }
    Identity::new(tr("Boot code Limoniter doesn't know"), Kind::Unknown, &built)
}

/// A boot block of the standard sort, ready to write: `dos_type` is the byte after "DOS", `root` the root block's
/// number (880 on a floppy), and `new_style` chooses 2.0's code rather than 1.x's.
#[allow(dead_code)] // Written into a repaired copy by the repair; tests use it too.
pub fn standard_boot_block(dos_type: u8, root: u32, new_style: bool) -> [u8; BOOT_SIZE] {
    let mut boot = [0u8; BOOT_SIZE];
    boot[..3].copy_from_slice(b"DOS");
    boot[3] = dos_type;
    boot[8..12].copy_from_slice(&root.to_be_bytes());
    let code: &[u8] = if new_style { CODE_2X } else { CODE_1X };
    boot[12..12 + code.len()].copy_from_slice(code);
    let sum = checksum_for(&boot);
    boot[4..8].copy_from_slice(&sum.to_be_bytes());
    boot
}

// ---------------------------------------------------------------------------------------------------------------
// Brainfiles

/// One virus of a BBBF brainfile: which four longwords of the boot block are added, and what they must come to.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Sum {
    at: [u8; 4],
    total: u32,
    kind: Kind,
    name: String,
}

/// One entry of Limoniter's own list: the hash of the boot code, from byte 12 on.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Hashed {
    hash: u64,
    kind: Kind,
    name: String,
}

/// A brainfile read: what it names, and a way to look a boot block up in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Brain {
    /// What the brainfile calls itself, for the answer's source: "Bootblock.brainfile BBBF 1.09 (22.3.95)".
    pub description: String,
    sums: Vec<Sum>,
    hashes: Vec<Hashed>,
}

/// The hash Limoniter's own list uses for a boot block: FNV-1a over everything from byte 12, so the DOS type, the
/// checksum and the root block's number don't matter.
pub fn code_hash(boot: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in boot.iter().skip(12).take(BOOT_SIZE - 12) {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

fn latin1(bytes: &[u8]) -> String {
    bytes.iter().map(|b| char::from(*b)).collect()
}

impl Brain {
    /// How many boot blocks it names.
    pub fn len(&self) -> usize {
        self.sums.len() + self.hashes.len()
    }

    /// Reads a brainfile: a BBBF one, or Limoniter's own text list. Whatever's wrong with it is said, and nothing in
    /// it can make this panic: a bad entry ends the read of a BBBF file or is passed over in a list.
    pub fn parse(bytes: &[u8]) -> Result<Brain, String> {
        if bytes.starts_with(b"BBBF") {
            Self::parse_bbbf(bytes)
        } else if bytes.iter().take(512).all(|b| *b == b'\t' || *b == b'\n' || *b == b'\r' || (0x20..0x7F).contains(b) || *b >= 0xA0) && !bytes.is_empty() {
            Self::parse_list(bytes)
        } else {
            Err(tr("This isn't a boot block brainfile Limoniter reads: it reads Safe Hex International's Bootblock.brainfile, and its own text list.").into())
        }
    }

    /// Safe Hex International's format: "BBBF", a four byte total of the entries that Limoniter doesn't check (the
    /// library's own check of it is a hash of the names), the entry count in two bytes, then each entry as the four
    /// longword numbers to add, the total they must come to, and the name ending in a zero. A "$VER:" string ends it.
    fn parse_bbbf(bytes: &[u8]) -> Result<Brain, String> {
        let count = bytes.get(8..10).map(|c| usize::from(u16::from_be_bytes([c[0], c[1]]))).ok_or_else(|| tr("This brainfile is cut short.").to_string())?;
        let mut at = 10;
        let mut sums = Vec::new();
        while sums.len() < count && at + 9 <= bytes.len() && !bytes[at..].starts_with(b"$VER:") {
            let places = [bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]];
            let total = u32::from_be_bytes([bytes[at + 4], bytes[at + 5], bytes[at + 6], bytes[at + 7]]);
            let Some(end) = bytes[at + 8..].iter().take(80).position(|b| *b == 0) else { break };
            let name = latin1(&bytes[at + 8..at + 8 + end]);
            at += 9 + end;
            // A nameless entry can't be told to the person: leave it out and carry on.
            if name.is_empty() {
                continue;
            }
            // The library says a hit is a virus, with " virus!" added; the ones named "anti" are boot blocks that
            // some anti-virus programs write over a virus, and those aren't.
            let (kind, name) = if name.ends_with(" anti") {
                (Kind::Utility, format!("{name}-virus boot block"))
            } else if name.to_lowercase().contains("virus") {
                (Kind::Virus, name)
            } else {
                (Kind::Virus, format!("{name} virus"))
            };
            sums.push(Sum { at: places, total, kind, name });
        }
        if sums.is_empty() {
            return Err(tr("This brainfile names no boot blocks.").into());
        }
        let version = bytes[at.min(bytes.len())..].strip_prefix(b"$VER:").map(|v| latin1(&v[..v.iter().take(60).position(|b| *b == 0).unwrap_or(v.len().min(60))]).trim().to_string()).filter(|v| !v.is_empty());
        let description = match version {
            Some(version) => tf!("brainfile {version}"),
            None => tr("brainfile").to_string(),
        };
        Ok(Brain { description, sums, hashes: Vec::new() })
    }

    /// Limoniter's own text list: lines of the code's hash as 16 hexadecimal digits, a kind word (virus, loader,
    /// intro, utility or standard) and the name. Lines starting with # are comments, and a line that doesn't read is
    /// passed over.
    fn parse_list(bytes: &[u8]) -> Result<Brain, String> {
        let mut hashes = Vec::new();
        for line in latin1(bytes).lines().take(200_000) {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut words = line.splitn(3, char::is_whitespace);
            let (Some(hash), Some(kind), Some(name)) = (words.next(), words.next(), words.next()) else { continue };
            let Ok(hash) = u64::from_str_radix(hash, 16) else { continue };
            let kind = match kind.to_lowercase().as_str() {
                "virus" => Kind::Virus,
                "loader" => Kind::Loader,
                "intro" | "demo" => Kind::Intro,
                "utility" => Kind::Utility,
                "standard" => Kind::Standard,
                _ => continue,
            };
            let name = name.trim();
            if !name.is_empty() {
                hashes.push(Hashed { hash, kind, name: name.chars().take(80).collect() });
            }
        }
        if hashes.is_empty() {
            return Err(tr("This list names no boot blocks.").into());
        }
        Ok(Brain { description: tr("boot block list").to_string(), sums: Vec::new(), hashes })
    }

    /// The first entry a 1024 byte boot block matches.
    fn look_up(&self, boot: &[u8]) -> Option<(Kind, String)> {
        if boot.len() < BOOT_SIZE {
            return None;
        }
        let long = |i: u8| {
            let at = usize::from(i) * 4;
            u32::from_be_bytes([boot[at], boot[at + 1], boot[at + 2], boot[at + 3]])
        };
        if let Some(found) = self.sums.iter().find(|s| s.at.iter().fold(0u32, |sum, i| sum.wrapping_add(long(*i))) == s.total) {
            return Some((found.kind, found.name.clone()));
        }
        if self.hashes.is_empty() {
            return None;
        }
        let hash = code_hash(boot);
        self.hashes.iter().find(|h| h.hash == hash).map(|h| (h.kind, h.name.clone()))
    }
}

/// Reads a brainfile from a file, refusing anything too big to be one.
pub fn read_brainfile(path: &Path) -> Result<Brain, String> {
    let size = std::fs::metadata(path).map_err(|e| tf!("{} couldn't be read: {e}", path.display()))?.len();
    if size > LARGEST_BRAINFILE {
        return Err(tr("That file is too big to be a boot block brainfile.").into());
    }
    let bytes = std::fs::read(path).map_err(|e| tf!("{} couldn't be read: {e}", path.display()))?;
    Brain::parse(&bytes)
}

// ---------------------------------------------------------------------------------------------------------------
// The brainfile chosen in Settings

fn settings_file() -> Option<PathBuf> {
    crate::settings::data_folder().map(|dir| dir.join("boot-brainfile.txt"))
}

type Loaded = (PathBuf, Option<Arc<Brain>>);

static CHOSEN: RwLock<Option<Loaded>> = RwLock::new(None);

thread_local! {
    /// Tests keep their choice here, so they don't share it.
    static TEST_CHOSEN: std::cell::RefCell<Option<Loaded>> = const { std::cell::RefCell::new(None) };
}

fn loaded_from(path: PathBuf) -> Loaded {
    let brain = read_brainfile(&path).ok().map(Arc::new);
    (path, brain)
}

fn stored() -> Option<Loaded> {
    if cfg!(test) {
        return TEST_CHOSEN.with(|c| c.borrow().clone());
    }
    if let Some(known) = CHOSEN.read().ok().and_then(|c| c.clone()) {
        return Some(known);
    }
    let text = std::fs::read_to_string(settings_file()?).ok()?;
    let path = PathBuf::from(text.lines().next()?.trim());
    if path.as_os_str().is_empty() {
        return None;
    }
    let loaded = loaded_from(path);
    if let Ok(mut kept) = CHOSEN.write() {
        *kept = Some(loaded.clone());
    }
    Some(loaded)
}

/// The brainfile path chosen, if any.
pub fn brainfile_path() -> Option<PathBuf> {
    stored().map(|(path, _)| path)
}

/// The brainfile chosen, read (once), or None if none is chosen or it can't be read.
pub fn current_brain() -> Option<Arc<Brain>> {
    stored().and_then(|(_, brain)| brain)
}

/// Chooses a brainfile, or none, and keeps the choice. A file that isn't one is refused and the choice stays.
pub fn set_brainfile(path: Option<&Path>) -> Result<(), String> {
    let loaded = match path {
        Some(path) => {
            let brain = read_brainfile(path)?;
            Some((path.to_path_buf(), Some(Arc::new(brain))))
        }
        None => None,
    };
    if cfg!(test) {
        TEST_CHOSEN.with(|c| *c.borrow_mut() = loaded);
        return Ok(());
    }
    if let Some(file) = settings_file() {
        if let Some(folder) = file.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        let _ = std::fs::write(&file, path.map(|p| format!("{}\n", p.display())).unwrap_or_default());
    }
    if let Ok(mut kept) = CHOSEN.write() {
        *kept = loaded;
    }
    Ok(())
}

/// What the Settings row says about the brainfile in use.
pub fn brainfile_summary() -> String {
    match stored() {
        None => tr("None: only the standard boot blocks are known").to_string(),
        Some((path, Some(brain))) => tf!("{} ({} boot blocks, {})", path.display(), brain.len(), brain.description),
        Some((path, None)) => tf!("{} (can't be read)", path.display()),
    }
}

#[cfg(test)]
pub(crate) mod tests;
