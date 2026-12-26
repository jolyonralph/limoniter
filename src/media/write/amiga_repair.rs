//! Repairing a damaged Amiga floppy (ADF, DD or HD, OFS or FFS): a copy of the image with the files that
//! used a bad block taken out, every bad block (and every block of a file taken out) overwritten with zeros as a
//! freshly formatted disk has, the folders and bitmap put right, so the missing files can be copied back on from
//! another source. The original is never changed.
//!
//! A block is bad when the sector it's in couldn't be read (the gaps kept beside a Greaseweazle read), or when
//! the file system itself proves it: a header, extension or folder block reached from the root whose checksum or
//! type is wrong, and, on the Old File System, a data block whose checksum, header key or sequence number is wrong.
//!
//! The walk from the root says which files are whole. A hash chain cut short by a bad block loses what came after
//! it, so the disk is scanned for headers nobody lists whose folder's chain was cut, or whose folder is lost: those
//! are put back in their folder (a lost folder is made again, named `Recovered-<block>` unless its name can still
//! be read). Headers of files deleted long ago are left alone when the old bitmap says their blocks are free. In
//! the end the bitmap is rebuilt from everything that can be reached.

use super::amiga::{Adf, now};
use crate::media::damage::Gap;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

const BLOCK: usize = 512;
const TABLE: usize = 72;
const T_HEADER: u32 = 2;
const T_LIST: u32 = 16;
const T_DATA: u32 = 8;
const ST_ROOT: u32 = 1;
const ST_USERDIR: u32 = 2;
const ST_SOFTLINK: u32 = 3;
const ST_LINKDIR: u32 = 4;
const ST_FILE: u32 = (-3i32) as u32;
const ST_LINKFILE: u32 = (-4i32) as u32;
/// The most entries looked at, as in `media::damage`, so a disk whose folders loop still ends.
const MOST_ENTRIES: usize = 20_000;
/// How many times the disk is scanned again for entries that a folder just put back leads to.
const MOST_ROUNDS: usize = 12;

/// The standard boot code AmigaDOS's Install puts at byte 12 of the boot block: find `dos.library` among the
/// resident modules and return its init pointer to the Kickstart (or -1 if it isn't there).
const BOOT_CODE: [u8; 26] = [
    0x43, 0xFA, 0x00, 0x18, // lea dosname(pc),a1  (pc is 14, and 14 + 0x18 = 38)
    0x4E, 0xAE, 0xFF, 0xA0, // jsr FindResident(a6)
    0x4A, 0x80, //             tst.l d0
    0x67, 0x0A, //             beq.s fail  (pc is 24, and 24 + 10 = 34)
    0x20, 0x40, //             move.l d0,a0
    0x20, 0x68, 0x00, 0x16, // move.l RT_INIT(a0),a0
    0x70, 0x00, //             moveq #0,d0
    0x4E, 0x75, //             rts
    0x70, 0xFF, //             fail: moveq #-1,d0
    0x4E, 0x75, //             rts
];
const BOOT_NAME: &[u8] = b"dos.library\0";

/// The boot block's checksum: the longs added with their carries wrapped round, the checksum field counted as 0,
/// and the result inverted. With it in place the same sum over the whole block comes to 0xFFFFFFFF.
fn boot_checksum(block: &[u8]) -> u32 {
    let mut sum = 0u64;
    for (i, long) in block[..1024].as_chunks::<4>().0.iter().enumerate() {
        if i != 1 {
            sum += u64::from(u32::from_be_bytes(*long));
            if sum > 0xFFFF_FFFF {
                sum = (sum & 0xFFFF_FFFF) + 1;
            }
        }
    }
    !(sum as u32)
}

/// The standard bootable boot block of a DOS type, for a root block at `root`.
fn standard_boot(dos: u8, root: u32) -> Vec<u8> {
    let mut block = vec![0u8; 1024];
    block[..3].copy_from_slice(b"DOS");
    block[3] = dos;
    block[8..12].copy_from_slice(&root.to_be_bytes());
    block[12..12 + BOOT_CODE.len()].copy_from_slice(&BOOT_CODE);
    block[38..38 + BOOT_NAME.len()].copy_from_slice(BOOT_NAME);
    let sum = boot_checksum(&block);
    block[4..8].copy_from_slice(&sum.to_be_bytes());
    block
}

/// Whether a boot block is the standard bootable one, whatever its DOS type and root pointer.
fn is_standard_boot(bytes: &[u8]) -> bool {
    if bytes.len() < 1024 || !bytes.starts_with(b"DOS") {
        return false;
    }
    let root = u32::from_be_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
    standard_boot(bytes[3], root) == bytes[..1024]
}

/// A file or folder that couldn't be kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Removed {
    pub path: String,
    /// Its size from its header, when the header could be read.
    pub size: Option<u64>,
    pub why: String,
}

/// What a repair did, and the repaired image.
#[derive(Clone, Debug, Default)]
pub struct Repair {
    pub bytes: Vec<u8>,
    /// Whether anything was found to repair: with nothing damaged, the copy only has its bitmap checked.
    pub needed: bool,
    pub removed: Vec<Removed>,
    pub relinked: Vec<String>,
    pub recreated: Vec<String>,
    /// Entries found only by searching the whole disk, as the root and bitmap were both lost: they may be old
    /// deleted files.
    pub searched: Vec<String>,
    /// Whether installing a standard bootable boot block is offered, and whether it's ticked: None when the boot
    /// block is the standard one already.
    pub boot_offer: Option<bool>,
    /// The disk's own parts that were rebuilt: "the root block", "the bitmap", "the boot block".
    pub rebuilt: Vec<String>,
    /// Blocks overwritten with zeros.
    pub cleaned: usize,
    pub free_blocks: usize,
    pub free_bytes: u64,
    pub notes: Vec<String>,
    /// Files made whole again from copies on other disks (see `amiga_replace`).
    pub replaced: Vec<String>,
}

fn list(names: &[String], most: usize) -> String {
    if names.len() > most { crate::i18n::tf!("{} and {} more", names[..most].join(", "), names.len() - most) } else { names.join(", ") }
}

impl Repair {
    /// A short account of what's about to be done, for the button's preview.
    pub fn preview(&self) -> String {
        let mut said = Vec::new();
        for r in &self.replaced {
            said.push(format!("{r}."));
        }
        if self.removed.is_empty() {
            said.push(crate::i18n::tr("No file has to be removed.").to_string());
        } else {
            let names: Vec<String> = self.removed.iter().map(|r| r.path.clone()).collect();
            said.push(crate::i18n::tf!("{} files and folders will be removed: {}.", names.len(), list(&names, 8)));
        }
        if !self.relinked.is_empty() {
            said.push(crate::i18n::tf!("{} found beyond a damaged part of a folder will be put back: {}.", self.relinked.len(), list(&self.relinked, 6)));
        }
        if !self.recreated.is_empty() {
            said.push(crate::i18n::tf!("Folders made again: {}.", list(&self.recreated, 6)));
        }
        if !self.rebuilt.is_empty() {
            said.push(crate::i18n::tf!("Rebuilt: {}.", self.rebuilt.join(", ")));
        }
        if !self.searched.is_empty() {
            said.push(crate::i18n::tf!("{} found by searching the disk, as the root and bitmap are lost, go in a folder called Recovered: {}.", self.searched.len(), list(&self.searched, 6)));
        }
        said.push(crate::i18n::tf!("{} blocks will be overwritten with clean formatted ones; {} KB will be free.", self.cleaned, self.free_bytes / 1024));
        said.join(" ")
    }

    /// The report that's kept beside the repaired image: what to replace from another copy of the disk.
    pub fn report(&self, image: &str) -> String {
        let mut text = crate::i18n::tf!("Repair of {image}, made by Limoniter. The original image wasn't changed.\n\n");
        if !self.replaced.is_empty() {
            text += crate::i18n::tr("Files made whole again from other disks:\n");
            for r in &self.replaced {
                text += &format!("  {r}\n");
            }
            text += "\n";
        }
        if self.removed.is_empty() {
            text += crate::i18n::tr("No file had to be removed.\n");
        } else {
            text += crate::i18n::tr("Files and folders removed (replace these from another copy of the disk):\n");
            for r in &self.removed {
                let size = r.size.map(|s| crate::i18n::tf!(" ({s} bytes)")).unwrap_or_default();
                text += &format!("  {}{size}: {}\n", r.path, r.why);
            }
        }
        if !self.relinked.is_empty() {
            text += crate::i18n::tr("\nFiles and folders put back in their folders after a damaged part of the folder:\n");
            for r in &self.relinked {
                text += &format!("  {r}\n");
            }
        }
        if !self.searched.is_empty() {
            text += crate::i18n::tr("\nFound by searching the disk (the root and bitmap were lost, so these are in the folder Recovered; they may be old deleted files):\n");
            for r in &self.searched {
                text += &format!("  {r}\n");
            }
        }
        if !self.recreated.is_empty() {
            text += crate::i18n::tr("\nFolders made again (their own header was lost, so their names and dates are Limoniter's):\n");
            for r in &self.recreated {
                text += &format!("  {r}\n");
            }
        }
        if !self.rebuilt.is_empty() {
            text += &crate::i18n::tf!("\nParts of the disk rebuilt: {}.\n", self.rebuilt.join(", "));
        }
        for note in &self.notes {
            text += &format!("{note}\n");
        }
        text += &crate::i18n::tf!("\nBlocks cleaned (overwritten with zeros): {}.\nFree space now: {} bytes in {} blocks.\n", self.cleaned, self.free_bytes, self.free_blocks);
        text
    }
}

/// An entry found in a folder.
struct Child {
    block: u32,
    sec: u32,
    /// The hash table slot whose chain it was found in; None for one put back.
    slot: Option<usize>,
}

struct Dir {
    path: String,
    kids: Vec<Child>,
}

/// A block a hash chain led to that can't be a header.
struct Lost {
    block: u32,
    parent: u32,
}

#[derive(Default)]
struct Walk {
    dirs: HashMap<u32, Dir>,
    reached: HashSet<u32>,
    /// Whole files: their header and every block they list.
    good: HashMap<u32, Vec<u32>>,
    removed: Vec<(Removed, Vec<u32>)>,
    lost: Vec<Lost>,
    broken: HashMap<u32, HashSet<usize>>,
    /// Blocks found bad by what they hold.
    proved: Vec<u32>,
    paths: HashMap<u32, String>,
}

/// An orphan that couldn't be put back, said once its folder's path is known.
struct OrphanLoss {
    parent: u32,
    name: String,
    size: Option<u64>,
    why: String,
    blocks: Vec<u32>,
}

#[derive(Default)]
struct State {
    adopted: HashMap<u32, Vec<u32>>,
    rejected: HashSet<u32>,
    losses: Vec<OrphanLoss>,
    broken: HashMap<u32, HashSet<usize>>,
    root_lost: bool,
    /// The root and the bitmap are both lost: what's found by searching goes in a folder of its own.
    searching: bool,
    recovered: Option<u32>,
    searched: HashSet<u32>,
    relinked: Vec<u32>,
    recreated: Vec<u32>,
}

struct Fix {
    a: Adf,
    dos: u8,
    /// Blocks that couldn't be read, or are proved bad.
    bad: Vec<bool>,
    /// The old bitmap's free flags, when it can be trusted.
    free: Option<Vec<bool>>,
    boot_damaged: bool,
    /// Whether a standard bootable boot block is to be written.
    install_boot: bool,
}

impl Fix {
    fn lg(&self, block: u32, index: usize) -> u32 {
        if block >= self.a.blocks || index >= BLOCK / 4 { 0 } else { self.a.long(block, index) }
    }

    fn sum_ok(&self, block: u32) -> bool {
        block < self.a.blocks && (0..BLOCK / 4).fold(0u32, |sum, i| sum.wrapping_add(self.a.long(block, i))) == 0
    }

    fn in_disk(&self, block: u32) -> bool {
        block >= 2 && block < self.a.blocks
    }

    /// A header block whose checksum and type say it's whole: its secondary type.
    fn header(&self, block: u32) -> Option<u32> {
        if !self.in_disk(block) || self.bad[block as usize] || self.lg(block, 0) != T_HEADER || !self.sum_ok(block) {
            return None;
        }
        let sec = self.lg(block, 127);
        matches!(sec, ST_ROOT | ST_USERDIR | ST_SOFTLINK | ST_LINKDIR | ST_FILE | ST_LINKFILE).then_some(sec)
    }

    fn long_names(&self) -> bool {
        self.dos >= 6
    }

    fn name_at(&self, block: u32) -> usize {
        block as usize * BLOCK + if self.long_names() { 328 } else { 432 }
    }

    fn name(&self, block: u32) -> String {
        if block >= self.a.blocks {
            return String::new();
        }
        let at = self.name_at(block);
        let most = if self.long_names() { 107 } else { 30 };
        let length = usize::from(self.a.bytes[at]).min(most);
        self.a.bytes[at + 1..at + 1 + length].iter().map(|b| char::from(*b)).collect()
    }

    /// Whether a block's name field holds something a name could be.
    fn plausible_name(&self, block: u32) -> bool {
        if block >= self.a.blocks {
            return false;
        }
        let at = self.name_at(block);
        let most = if self.long_names() { 107 } else { 30 };
        let length = usize::from(self.a.bytes[at]);
        length > 0 && length <= most && self.a.bytes[at + 1..at + 1 + length].iter().all(|b| *b >= 32 && *b != 127 && *b != b'/' && *b != b':')
    }

    fn set_name(&mut self, block: u32, name: &str) {
        let at = self.name_at(block);
        let width = if self.long_names() { 112 } else { 32 };
        let bytes: Vec<u8> = name.chars().map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?')).take(if self.long_names() { 107 } else { 30 }).collect();
        self.a.bytes[at..at + width].fill(0);
        self.a.bytes[at] = bytes.len() as u8;
        self.a.bytes[at + 1..at + 1 + bytes.len()].copy_from_slice(&bytes);
    }

    fn seal(&mut self, block: u32) {
        self.a.checksum_at(block, 5);
    }

    fn date(&mut self, block: u32, at: usize) {
        for (i, value) in now().iter().enumerate() {
            self.a.set_long(block, at + i, *value);
        }
    }

    /// The data blocks a file lists, with its extension blocks, or why it isn't whole. Blocks found bad by what
    /// they hold are added to `proved`. The blocks are given either way, for taking the file off.
    fn check_file(&self, header: u32, proved: &mut Vec<u32>) -> Result<Vec<u32>, (Vec<u32>, String)> {
        let size = u64::from(self.lg(header, 81));
        let capacity: u64 = if self.a.ffs { BLOCK as u64 } else { BLOCK as u64 - 24 };
        let mut blocks = vec![header];
        let mut fail: Option<String> = None;
        fn note(fail: &mut Option<String>, why: String) {
            if fail.is_none() {
                *fail = Some(why);
            }
        }
        let mut seen = HashSet::from([header]);
        let mut list = header;
        let mut count_all = 0u64;
        loop {
            let count = self.lg(list, 2) as usize;
            if count > TABLE {
                note(&mut fail, crate::i18n::tr("its list of blocks is damaged").to_string());
                break;
            }
            for i in 0..count {
                let data = self.lg(list, 6 + TABLE - 1 - i);
                count_all += 1;
                if !self.in_disk(data) {
                    note(&mut fail, crate::i18n::tr("its list points outside the disk").to_string());
                    continue;
                }
                blocks.push(data);
                if self.bad[data as usize] {
                    note(&mut fail, crate::i18n::tr("a block of its data couldn't be read").to_string());
                } else if !self.a.ffs {
                    let wrong = self.lg(data, 0) != T_DATA || self.lg(data, 1) != header || u64::from(self.lg(data, 2)) != count_all || self.lg(data, 3) as usize > BLOCK - 24 || !self.sum_ok(data);
                    if wrong {
                        proved.push(data);
                        note(&mut fail, crate::i18n::tr("a block of its data is damaged").to_string());
                    }
                }
            }
            let next = self.lg(list, 126);
            if next == 0 {
                break;
            }
            if !self.in_disk(next) || !seen.insert(next) {
                note(&mut fail, crate::i18n::tr("its list of blocks is cut short").to_string());
                break;
            }
            blocks.push(next);
            if self.bad[next as usize] {
                note(&mut fail, crate::i18n::tr("a block of its list couldn't be read").to_string());
                break;
            }
            if self.lg(next, 0) != T_LIST || !self.sum_ok(next) || self.lg(next, 125) != header {
                proved.push(next);
                note(&mut fail, crate::i18n::tr("a block of its list is damaged").to_string());
                break;
            }
            list = next;
        }
        if fail.is_none() && count_all * capacity < size {
            note(&mut fail, crate::i18n::tr("its blocks hold less than its size").to_string());
        }
        match fail {
            None => Ok(blocks),
            Some(why) => Err((blocks, why)),
        }
    }

    fn walk(&self, state: &State) -> Walk {
        let mut w = Walk::default();
        let root = self.a.root;
        w.reached.insert(root);
        let mut stack = vec![(root, String::new())];
        let mut seen = 0usize;
        while let Some((dir, path)) = stack.pop() {
            let mut candidates: Vec<(u32, Option<usize>)> = Vec::new();
            if let Some(adopted) = state.adopted.get(&dir) {
                for block in adopted {
                    if w.reached.insert(*block) {
                        candidates.push((*block, None));
                    }
                }
            }
            'slots: for slot in 0..TABLE {
                let mut next = self.lg(dir, 6 + slot);
                while next != 0 {
                    seen += 1;
                    if seen > MOST_ENTRIES {
                        break 'slots;
                    }
                    if !w.reached.insert(next) {
                        w.broken.entry(dir).or_default().insert(slot);
                        break;
                    }
                    match self.header(next) {
                        Some(sec) if sec != ST_ROOT => {
                            candidates.push((next, Some(slot)));
                            next = self.lg(next, 124);
                        }
                        _ => {
                            if self.in_disk(next) {
                                w.lost.push(Lost { block: next, parent: dir });
                                if !self.bad[next as usize] {
                                    w.proved.push(next);
                                }
                            }
                            w.broken.entry(dir).or_default().insert(slot);
                            break;
                        }
                    }
                }
            }
            let mut kids = Vec::new();
            for (block, slot) in candidates {
                let Some(sec) = self.header(block) else { continue };
                let name = self.name(block);
                match sec {
                    ST_FILE => match self.check_file(block, &mut w.proved) {
                        Ok(blocks) => {
                            w.good.insert(block, blocks);
                            w.paths.insert(block, format!("{path}{name}"));
                            kids.push(Child { block, sec, slot });
                        }
                        Err((blocks, why)) => w.removed.push((Removed { path: format!("{path}{name}"), size: Some(u64::from(self.lg(block, 81))), why }, blocks)),
                    },
                    ST_USERDIR => {
                        w.paths.insert(block, format!("{path}{name}/"));
                        kids.push(Child { block, sec, slot });
                        stack.push((block, format!("{path}{name}/")));
                    }
                    _ => {
                        w.paths.insert(block, format!("{path}{name}"));
                        kids.push(Child { block, sec, slot });
                    }
                }
            }
            w.dirs.insert(dir, Dir { path, kids });
        }
        w
    }

    /// The old bitmap's free flags, if the block is a whole bitmap block.
    fn read_bitmap(&self, block: u32) -> Option<Vec<bool>> {
        if !self.in_disk(block) || self.bad[block as usize] || !self.sum_ok(block) {
            return None;
        }
        Some((0..self.a.blocks).map(|b| b >= 2 && (self.lg(block, 1 + (b as usize - 2) / 32) >> ((b - 2) % 32)) & 1 == 1).collect())
    }

    /// Finds the old bitmap: the root's own pointer when the root is whole and says the bitmap is valid; when the
    /// root is lost, a bitmap block that looks like one (where AmigaDOS puts it, just past the root, first).
    fn find_bitmap(&self, root_ok: bool) -> Option<Vec<bool>> {
        let root = self.a.root;
        if root_ok {
            return if self.lg(root, 78) == 0xFFFF_FFFF { self.read_bitmap(self.lg(root, 79)) } else { None };
        }
        let candidates = std::iter::once(root + 1).chain(2..self.a.blocks);
        for block in candidates {
            // Header, list and data blocks add up to zero as a bitmap does: only its first long tells it apart.
            if block == root || (block != root + 1 && matches!(self.lg(block, 0), 0 | T_HEADER | T_LIST | T_DATA)) || self.lg(block, 0) == 0 {
                continue;
            }
            if let Some(free) = self.read_bitmap(block)
                && !free[root as usize]
                && !free[block as usize]
            {
                return Some(free);
            }
        }
        None
    }

    /// Whether the disk's data blocks are the Old File System's.
    fn looks_ofs(&self) -> bool {
        (2..self.a.blocks).any(|b| !self.bad[b as usize] && self.lg(b, 0) == T_DATA && self.in_disk(self.lg(b, 1)) && self.sum_ok(b) && self.header(self.lg(b, 1)) == Some(ST_FILE))
    }

    /// Makes the root block again, empty, in its place.
    fn rebuild_root(&mut self, name: &str) {
        let root = self.a.root;
        self.a.clear(root);
        self.a.set_long(root, 0, T_HEADER);
        self.a.set_long(root, 3, TABLE as u32);
        self.a.set_long(root, 78, 0xFFFF_FFFF);
        self.a.set_long(root, 127, ST_ROOT);
        self.set_name(root, name);
        self.date(root, 105);
        self.date(root, 118);
        self.date(root, 121);
        self.bad[root as usize] = false;
        self.seal(root);
    }

    /// Makes a folder's header again, where the old one was lost.
    fn recreate_dir(&mut self, block: u32, parent: u32, name: &str) {
        self.a.clear(block);
        self.a.set_long(block, 0, T_HEADER);
        self.a.set_long(block, 1, block);
        self.date(block, 105);
        self.set_name(block, name);
        self.a.set_long(block, 125, parent);
        self.a.set_long(block, 127, ST_USERDIR);
        self.bad[block as usize] = false;
        self.seal(block);
    }

    /// Looks for headers nobody lists whose folder's chain was cut, or whose folder is lost, and puts them back.
    /// Returns whether anything was done, so the walk is made again.
    fn adopt_orphans(&mut self, w: &Walk, state: &mut State) -> bool {
        for (dir, slots) in &w.broken {
            state.broken.entry(*dir).or_default().extend(slots.iter().copied());
        }
        let root = self.a.root;
        let adopted: HashSet<u32> = state.adopted.values().flatten().copied().collect();
        let used_by_files: HashSet<u32> = w.good.values().flatten().copied().collect();
        let mut claimed: HashSet<u32> = used_by_files.clone();
        claimed.extend(w.dirs.keys().copied());
        let mut done = false;
        let mut made: HashSet<u32> = HashSet::new();
        for block in 2..self.a.blocks {
            if w.reached.contains(&block) || adopted.contains(&block) || state.rejected.contains(&block) || state.recreated.contains(&block) {
                continue;
            }
            let Some(sec) = self.header(block) else { continue };
            if sec == ST_ROOT {
                continue;
            }
            // A header in a block the old bitmap calls free is a file deleted long ago.
            if self.free.as_ref().is_some_and(|free| free[block as usize]) {
                continue;
            }
            let parent = self.lg(block, 125);
            let slot = self.a.hash(&self.name(block));
            let cut = |dir: u32| state.broken.get(&dir).is_some_and(|s| s.contains(&slot));
            let place = if parent == root && state.searching {
                // Nothing says what is in the root, so what's found goes in a folder of its own.
                match state.recovered {
                    Some(folder) => Some(folder),
                    None => {
                        // A block with nothing in it, that nothing reaches.
                        let spare = (2..self.a.blocks).find(|b| !self.bad[*b as usize] && !w.reached.contains(b) && !claimed.contains(b) && self.a.bytes[*b as usize * BLOCK..][..BLOCK].iter().all(|x| *x == 0));
                        spare.inspect(|folder| {
                            let folder = *folder;
                            self.recreate_dir(folder, root, crate::i18n::tr("Recovered"));
                            state.adopted.entry(root).or_default().push(folder);
                            state.recreated.push(folder);
                            state.recovered = Some(folder);
                            made.insert(folder);
                            done = true;
                        })
                    }
                }
            } else if parent == root {
                (state.root_lost || cut(root)).then_some(parent)
            } else if w.dirs.contains_key(&parent) || made.contains(&parent) {
                (made.contains(&parent) || cut(parent)).then_some(parent)
            } else if self.in_disk(parent) && !used_by_files.contains(&parent) && (self.bad[parent as usize] || (self.lg(parent, 0) == T_HEADER && self.lg(parent, 127) == ST_USERDIR && self.header(parent).is_none())) {
                // Its folder's header is lost: the folder is made again.
                let at = w.lost.iter().find(|l| l.block == parent);
                let name = if self.plausible_name(parent) && !self.bad[parent as usize] { self.name(parent) } else { crate::i18n::tf!("Recovered-{parent}") };
                self.recreate_dir(parent, at.map_or(root, |l| l.parent), &name);
                if at.is_none() {
                    state.adopted.entry(root).or_default().push(parent);
                }
                state.recreated.push(parent);
                made.insert(parent);
                done = true;
                Some(parent)
            } else {
                None
            };
            let Some(parent) = place else { continue };
            if sec == ST_FILE {
                let mut proved = Vec::new();
                let checked = self.check_file(block, &mut proved);
                for b in proved {
                    self.bad[b as usize] = true;
                }
                let checked = match checked {
                    Ok(blocks) if blocks.iter().any(|b| claimed.contains(b)) => Err((blocks, crate::i18n::tr("some of its blocks are also used by another file, so it can't be told which is whole").to_string())),
                    other => other,
                };
                match checked {
                    Err((blocks, why)) => {
                        state.rejected.insert(block);
                        state.losses.push(OrphanLoss { parent, name: self.name(block), size: Some(u64::from(self.lg(block, 81))), why, blocks });
                        continue;
                    }
                    Ok(blocks) => claimed.extend(blocks),
                }
            }
            if state.searching && parent == state.recovered.unwrap_or(0) {
                state.searched.insert(block);
            }
            state.adopted.entry(parent).or_default().push(block);
            state.relinked.push(block);
            done = true;
        }
        done
    }

    fn run(&mut self, gaps: usize) -> Result<Repair, String> {
        let blocks = self.a.blocks;
        let root = self.a.root;
        let original_bad: BTreeSet<u32> = (0..blocks).filter(|b| self.bad[*b as usize]).collect();
        let mut out = Repair::default();
        // The root.
        let root_ok = self.header(root) == Some(ST_ROOT);
        self.free = self.find_bitmap(root_ok);
        let bitmap_untrusted = self.free.is_none();
        let mut state = State::default();
        if !root_ok {
            let readable = !self.bad[root as usize] && self.lg(root, 0) == T_HEADER && self.lg(root, 127) == ST_ROOT && self.plausible_name(root);
            let name = if readable { self.name(root) } else { crate::i18n::tr("Recovered").to_string() };
            self.rebuild_root(&name);
            state.root_lost = true;
            state.searching = self.free.is_none();
            out.rebuilt.push(crate::i18n::tr("the root block").to_string());
        }
        // The walk, and the entries it can't reach, until nothing more is found.
        let mut proved_all: Vec<u32> = Vec::new();
        let mut w = self.walk(&state);
        for round in 0..MOST_ROUNDS {
            proved_all.extend(w.proved.iter().copied());
            if !self.adopt_orphans(&w, &mut state) {
                break;
            }
            w = self.walk(&state);
            if round + 1 == MOST_ROUNDS {
                proved_all.extend(w.proved.iter().copied());
            }
        }
        let mut proved: BTreeSet<u32> = proved_all.into_iter().filter(|b| self.in_disk(*b)).collect();
        proved.extend(w.proved.iter().copied().filter(|b| self.in_disk(*b)));
        // Blocks proved bad are bad for everything after.
        for b in &proved {
            if !state.recreated.contains(b) {
                self.bad[*b as usize] = true;
            }
        }
        let recreated: HashSet<u32> = state.recreated.iter().copied().collect();
        // Hard links whose target is gone go too.
        let mut kept: HashSet<u32> = HashSet::from([root]);
        kept.extend(w.good.values().flatten().copied());
        kept.extend(w.dirs.keys().copied());
        let targets: HashSet<u32> = w.good.keys().chain(w.dirs.keys()).copied().collect();
        let mut removed: Vec<(Removed, Vec<u32>)> = std::mem::take(&mut w.removed);
        let mut unlinked: HashSet<u32> = HashSet::new();
        let mut link_targets: HashMap<u32, Vec<u32>> = HashMap::new();
        let dir_blocks: Vec<u32> = w.dirs.keys().copied().collect();
        for dir in &dir_blocks {
            let Some(entry) = w.dirs.get_mut(dir) else { continue };
            let mut keep = Vec::new();
            for kid in std::mem::take(&mut entry.kids) {
                if matches!(kid.sec, ST_LINKFILE | ST_LINKDIR) {
                    let target = self.lg(kid.block, 117);
                    if targets.contains(&target) && target != root {
                        link_targets.entry(target).or_default().push(kid.block);
                    } else {
                        unlinked.insert(kid.block);
                        removed.push((Removed { path: w.paths.get(&kid.block).cloned().unwrap_or_default(), size: None, why: crate::i18n::tr("the file it links to was removed").to_string() }, vec![kid.block]));
                        continue;
                    }
                }
                keep.push(kid);
            }
            entry.kids = keep;
        }
        for dir in &dir_blocks {
            if let Some(entry) = w.dirs.get(dir) {
                kept.extend(entry.kids.iter().map(|k| k.block));
            }
        }
        // Entries lost whole: an unreadable header in a chain that isn't a folder made again.
        let mut lost_headers: Vec<u32> = Vec::new();
        for lost in &w.lost {
            if recreated.contains(&lost.block) {
                continue;
            }
            lost_headers.push(lost.block);
            let folder = w.dirs.get(&lost.parent).map_or_else(String::new, |d| d.path.clone());
            removed.push((Removed { path: crate::i18n::tf!("{folder}(unknown entry, header block {})", lost.block), size: None, why: crate::i18n::tr("its header couldn't be read, so its name and size are lost").to_string() }, vec![lost.block]));
        }
        for loss in &state.losses {
            let folder = w.dirs.get(&loss.parent).map_or_else(|| crate::i18n::tf!("(folder at block {})/", loss.parent), |d| d.path.clone());
            removed.push((Removed { path: format!("{folder}{}", loss.name), size: loss.size, why: loss.why.clone() }, loss.blocks.clone()));
        }
        // OFS data blocks of an entry whose header was lost say whose they were.
        let mut clean: BTreeSet<u32> = original_bad.iter().copied().chain(proved.iter().copied()).collect();
        if !self.a.ffs && !lost_headers.is_empty() {
            for b in 2..blocks {
                if self.lg(b, 0) == T_DATA && lost_headers.contains(&self.lg(b, 1)) && self.sum_ok(b) {
                    clean.insert(b);
                }
            }
        }
        for (_, blocks) in &removed {
            clean.extend(blocks.iter().copied().filter(|b| self.in_disk(*b)));
        }
        clean.retain(|b| !kept.contains(b));
        // Folders: each one's hash chains are written out as they now are.
        let mut changed_dirs = false;
        for dir in &dir_blocks {
            let Some(entry) = w.dirs.get(dir) else { continue };
            let mut chains: Vec<Vec<u32>> = vec![Vec::new(); TABLE];
            // Entries put back go at the head of their chain, as AmigaDOS links a new one.
            for kid in entry.kids.iter().filter(|k| k.slot.is_none() || recreated.contains(&k.block)) {
                let at = self.a.hash(&self.name(kid.block));
                chains[at].push(kid.block);
            }
            for kid in entry.kids.iter().filter(|k| k.slot.is_some() && !recreated.contains(&k.block)) {
                chains[kid.slot.unwrap_or(0)].push(kid.block);
            }
            let mut touched = false;
            for (slot, chain) in chains.iter().enumerate() {
                let head = chain.first().copied().unwrap_or(0);
                if self.lg(*dir, 6 + slot) != head {
                    self.a.set_long(*dir, 6 + slot, head);
                    touched = true;
                }
                for (i, block) in chain.iter().enumerate() {
                    let next = chain.get(i + 1).copied().unwrap_or(0);
                    if self.lg(*block, 124) != next {
                        self.a.set_long(*block, 124, next);
                        self.seal(*block);
                    }
                }
            }
            if touched {
                changed_dirs = true;
                if *dir != root {
                    self.date(*dir, 105);
                    self.seal(*dir);
                }
            }
        }
        // Hard links: a target's list of links is made again where a link was lost.
        let all_targets: HashSet<u32> = link_targets.keys().copied().chain(removed.iter().flat_map(|(_, b)| b.iter().copied()).filter_map(|b| self.header(b).filter(|s| matches!(*s, ST_LINKFILE | ST_LINKDIR)).map(|_| self.lg(b, 117)))).filter(|t| targets.contains(t)).collect();
        for target in all_targets {
            let links = link_targets.get(&target).cloned().unwrap_or_default();
            let first = links.first().copied().unwrap_or(0);
            if self.lg(target, 118) != first {
                self.a.set_long(target, 118, first);
                self.seal(target);
            }
            for (i, link) in links.iter().enumerate() {
                let next = links.get(i + 1).copied().unwrap_or(0);
                if self.lg(*link, 118) != next {
                    self.a.set_long(*link, 118, next);
                    self.seal(*link);
                }
            }
        }
        // The disk's cleaned blocks.
        for b in &clean {
            self.a.clear(*b);
        }
        out.cleaned = clean.len();
        // Boot block.
        let mut dos = self.dos;
        let had_cache = matches!(dos, 4 | 5);
        let needed = !clean.is_empty() || !removed.is_empty() || !state.relinked.is_empty() || !state.recreated.is_empty() || !out.rebuilt.is_empty() || self.boot_damaged || self.install_boot || gaps > 0;
        if had_cache && needed {
            // The directory cache would be stale; the disk goes back to the same file system without one.
            dos -= 2;
            for dir in &dir_blocks {
                if self.lg(*dir, 126) != 0 {
                    self.a.set_long(*dir, 126, 0);
                    self.seal(*dir);
                }
            }
            out.notes.push(crate::i18n::tr("The disk had a directory cache, which the removals would leave out of date; it was dropped, and the disk is now an ordinary one of the same kind.").to_string());
        }
        if self.install_boot {
            let old = if self.boot_damaged { crate::i18n::tr("was damaged").to_string() } else { crate::i18n::tr("wasn't the standard one").to_string() };
            self.a.bytes[..2 * BLOCK].copy_from_slice(&standard_boot(dos, root));
            out.rebuilt.push(crate::i18n::tr("the boot block").to_string());
            out.notes.push(crate::i18n::tf!("The boot block {old}: a standard bootable one for DOS\\{dos} was installed. It starts the disk's AmigaDOS as the Workbench's Install command does; any other boot code the disk had is gone."));
        } else if self.boot_damaged {
            self.a.bytes[..2 * BLOCK].fill(0);
            self.a.bytes[..3].copy_from_slice(b"DOS");
            self.a.bytes[3] = dos;
            self.a.bytes[8..12].copy_from_slice(&root.to_be_bytes());
            out.rebuilt.push(crate::i18n::tr("the boot block").to_string());
            out.notes.push(crate::i18n::tf!("The boot block was damaged: a standard one for DOS\\{dos} was written. It isn't bootable, so a bootable disk needs its boot block put back (or installed with the Workbench's Install command)."));
        } else if had_cache && needed {
            self.a.bytes[3] = dos;
            // A bootable block's checksum covers the type.
            if self.a.bytes[4..8] != [0; 4] {
                let sum = boot_checksum(&self.a.bytes[..1024]);
                self.a.bytes[4..8].copy_from_slice(&sum.to_be_bytes());
            }
        }
        // The bitmap: from what can be reached.
        let mut used: HashSet<u32> = kept.clone();
        used.extend([root]);
        let old_bitmap = self.lg(root, 79);
        let usable = |b: u32| self.in_disk(b) && b != root && !kept.contains(&b);
        let bitmap = if usable(old_bitmap) && !state.root_lost {
            old_bitmap
        } else {
            (root + 1..blocks).chain(2..root).find(|b| usable(*b)).ok_or_else(|| crate::i18n::tr("The disk has no room for its bitmap.").to_string())?
        };
        used.insert(bitmap);
        self.a.clear(bitmap);
        for b in 2..blocks {
            if !used.contains(&b) {
                let index = (b - 2) as usize;
                let at = 1 + index / 32;
                let value = self.a.long(bitmap, at);
                self.a.set_long(bitmap, at, value | (1 << (index % 32)));
            }
        }
        self.a.checksum_at(bitmap, 0);
        self.a.set_long(root, 78, 0xFFFF_FFFF);
        for i in 79..=104 {
            self.a.set_long(root, i, 0);
        }
        self.a.set_long(root, 79, bitmap);
        if had_cache && needed {
            self.a.set_long(root, 126, 0);
        }
        if bitmap_untrusted || state.root_lost {
            out.rebuilt.push(crate::i18n::tr("the bitmap").to_string());
        }
        if needed || changed_dirs || bitmap_untrusted {
            self.date(root, 105);
            self.date(root, 118);
        }
        self.seal(root);
        let free = (2..blocks).filter(|b| !used.contains(b)).count();
        out.free_blocks = free;
        out.free_bytes = free as u64 * if self.a.ffs { BLOCK as u64 } else { BLOCK as u64 - 24 };
        // The report.
        removed.sort_by_key(|a| a.0.path.to_lowercase());
        out.removed = removed.into_iter().map(|(r, _)| r).collect();
        out.searched = state.searched.iter().filter(|b| kept.contains(b)).map(|b| w.paths.get(b).cloned().unwrap_or_else(|| format!("(block {b})"))).collect();
        out.searched.sort_by_key(|p| p.to_lowercase());
        out.relinked = state.relinked.iter().filter(|b| kept.contains(b) && !state.searched.contains(b)).map(|b| w.paths.get(b).cloned().unwrap_or_else(|| format!("(block {b})"))).collect();
        out.relinked.sort_by_key(|p| p.to_lowercase());
        out.recreated = state.recreated.iter().map(|b| w.paths.get(b).cloned().unwrap_or_else(|| format!("(block {b})"))).collect();
        out.needed = needed;
        out.bytes = self.a.bytes.clone();
        Ok(out)
    }
}

/// The repaired copy of an ADF, and the account of what was done. Fails on an image that isn't a standard-size
/// AmigaDOS floppy, or if what it made doesn't read back whole.
pub fn repair(bytes: &[u8], gaps: &[Gap]) -> Result<Repair, String> {
    repair_with(bytes, gaps, None)
}

/// As `repair`, with the choice of installing a standard bootable boot block: None is the default (yes if the
/// boot block is damaged, no if it reads fine, whatever it is: old disks often carry boot-block viruses).
pub fn repair_with(bytes: &[u8], gaps: &[Gap], install_boot: Option<bool>) -> Result<Repair, String> {
    if !matches!(bytes.len(), 901_120 | 1_802_240) {
        return Err(crate::i18n::tr("Only standard 880K and 1.76MB Amiga floppy images are repaired.").into());
    }
    let blocks = (bytes.len() / BLOCK) as u32;
    let mut bad = vec![false; blocks as usize];
    for gap in gaps.iter().filter(|g| g.len > 0) {
        let first = gap.at / BLOCK as u64;
        let last = (gap.at.saturating_add(gap.len) - 1) / BLOCK as u64;
        for b in first..=last.min(u64::from(blocks) - 1) {
            bad[b as usize] = true;
        }
    }
    let magic = bytes.starts_with(b"DOS") && bytes[3] <= 7;
    let boot_damaged = bad[0] || bad[1] || !magic;
    if !magic && !(bad[0] || bad[1]) {
        return Err(crate::i18n::tr("This disk has no AmigaDOS boot block, so it's probably not an AmigaDOS disk: it isn't repaired.").into());
    }
    let dos = if magic { bytes[3] } else { 0xFF };
    let standard = !boot_damaged && is_standard_boot(bytes);
    // A known virus is ticked to go, as a damaged one is; a known loader or anything unknown is left as it is.
    let virus = !boot_damaged && !standard && crate::amiga_bootblock_id::identify(&bytes[..bytes.len().min(crate::amiga_bootblock_id::BOOT_SIZE)]).is_virus();
    let offer = (!standard).then(|| install_boot.unwrap_or(boot_damaged || virus));
    let mut fix = Fix { a: Adf::raw(bytes.to_vec(), dos != 0xFF && dos & 1 == 1, dos != 0xFF && dos >= 2), dos: if magic { dos } else { 0 }, bad, free: None, boot_damaged, install_boot: offer == Some(true) };
    if !magic {
        // The kind of file system is told by its data blocks.
        let ofs = fix.looks_ofs();
        fix.dos = if ofs { 0 } else { 1 };
        fix.a.ffs = !ofs;
        fix.a.international = false;
    }
    let mut out = fix.run(gaps.len())?;
    out.boot_offer = offer;
    if !magic {
        out.needed = true;
    }
    verify(&out.bytes)?;
    Ok(out)
}

/// Opens the repaired bytes as the reader does, reads every file, and checks the bitmap against what the reader
/// finds in use.
fn verify(bytes: &[u8]) -> Result<(), String> {
    let volume = crate::media::open(std::sync::Arc::new(bytes.to_vec()), "repaired.adf").map_err(|e| crate::i18n::tf!("The repaired disk doesn't open: {e}"))?;
    let blocks = bytes.len() / BLOCK;
    let mut used: HashSet<u32> = HashSet::from([0, 1]);
    for (_, extents) in volume.structure() {
        used.extend(extents.iter().flat_map(|(at, len)| (*at / BLOCK as u64..(*at + *len).div_ceil(BLOCK as u64)).map(|b| b as u32)));
    }
    let mut seen = 0usize;
    let mut stack: Vec<(Option<crate::media::Entry>, usize)> = vec![(None, 0)];
    while let Some((dir, depth)) = stack.pop() {
        for entry in volume.list(dir.as_ref())? {
            seen += 1;
            if seen > MOST_ENTRIES {
                return Ok(());
            }
            if let Some(extents) = volume.extents(&entry) {
                used.extend(extents.iter().flat_map(|(at, len)| (*at / BLOCK as u64..(*at + *len).div_ceil(BLOCK as u64)).map(|b| b as u32)));
            }
            if entry.is_dir {
                if depth < 32 {
                    stack.push((Some(entry), depth + 1));
                }
            } else {
                volume.read(&entry).map_err(|e| crate::i18n::tf!("{} doesn't read back from the repaired disk: {e}", entry.name))?;
            }
        }
    }
    let root = blocks as u32 / 2;
    let bitmap = u32::from_be_bytes(bytes[root as usize * BLOCK + 79 * 4..][..4].try_into().unwrap_or([0; 4])) as usize;
    if bitmap < 2 || bitmap >= blocks {
        return Err(crate::i18n::tr("The repaired disk's bitmap is missing.").into());
    }
    for b in 2..blocks {
        let index = b - 2;
        let at = bitmap * BLOCK + (1 + index / 32) * 4;
        let free = u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap_or([0; 4])) >> (index % 32) & 1 == 1;
        if free == used.contains(&(b as u32)) {
            return Err(crate::i18n::tf!("The repaired disk's bitmap disagrees with its files at block {b}."));
        }
    }
    Ok(())
}

/// Where a repaired copy of an image goes: beside it as `NAME (repaired).adf` and `NAME (repaired).txt`, with
/// ` (2)` and so on added when the names are taken.
pub fn repaired_names(image: &Path) -> (PathBuf, PathBuf) {
    repaired_names_as(image, "adf")
}

/// As `repaired_names`, with the copy's own ending.
pub fn repaired_names_as(image: &Path, ending: &str) -> (PathBuf, PathBuf) {
    let folder = image.parent().map(Path::to_path_buf).unwrap_or_default();
    let stem = image.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "disk".into());
    for n in 1.. {
        let more = if n == 1 { String::new() } else { format!(" ({n})") };
        let adf = folder.join(format!("{stem} (repaired){more}.{ending}"));
        let txt = folder.join(format!("{stem} (repaired){more}.txt"));
        if !adf.exists() && !txt.exists() {
            return (adf, txt);
        }
    }
    unreachable!()
}

/// Works out the repair of an image file (with the missing sectors kept beside it, if there's a list) without
/// saving anything. None for an image that isn't an Amiga floppy, or has nothing to repair.
pub fn plan(image: &Path) -> Option<Repair> {
    let is_adf = image.extension().is_some_and(|e| e.eq_ignore_ascii_case("adf"));
    let size = std::fs::metadata(image).ok()?.len();
    if !is_adf || !matches!(size, 901_120 | 1_802_240) {
        return None;
    }
    let bytes = std::fs::read(image).ok()?;
    let gaps = crate::media::damage::read_beside(image).unwrap_or_default();
    // Offered when something's damaged, or when the boot block is a known virus even on an otherwise sound disk.
    repair(&bytes, &gaps).ok().filter(|r| r.needed || r.boot_offer == Some(true))
}

/// Repairs an image file and saves the copy and its report beside it; says where they went.
pub fn save(image: &Path, install_boot: Option<bool>) -> Result<(PathBuf, PathBuf, Repair), String> {
    let bytes = std::fs::read(image).map_err(|e| crate::i18n::tf!("{} couldn't be read: {e}", image.display()))?;
    let gaps = crate::media::damage::read_beside(image).unwrap_or_default();
    let repaired = repair_with(&bytes, &gaps, install_boot)?;
    let (adf, txt) = repaired_names(image);
    std::fs::write(&adf, &repaired.bytes).map_err(|e| crate::i18n::tf!("{} couldn't be written: {e}", adf.display()))?;
    let name = image.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    std::fs::write(&txt, repaired.report(&name)).map_err(|e| crate::i18n::tf!("{} couldn't be written: {e}", txt.display()))?;
    Ok((adf, txt, repaired))
}

#[cfg(test)]
mod tests {
    use super::super::tests::{entry, names, tool};
    use super::super::{Addition, ImageWriter};
    use super::*;
    use crate::media::Volume;
    use std::sync::Arc;

    fn add(adf: &mut Adf, folder: Option<&crate::media::Entry>, name: &str, bytes: &[u8]) {
        adf.add(folder, &Addition { name: name.into(), bytes: bytes.to_vec(), ..Default::default() }).unwrap();
    }

    fn content(n: u32, len: usize) -> Vec<u8> {
        (0..len as u32).map(|i| (i.wrapping_mul(n + 3) >> 1) as u8).collect()
    }

    fn open(bytes: &[u8]) -> Box<dyn Volume> {
        crate::media::open(Arc::new(bytes.to_vec()), "t.adf").unwrap()
    }

    /// A disk with a folder of files, a big file with an extension block, and loose files.
    fn disk(ffs: bool, hd: bool) -> Adf {
        let mut adf = Adf::open(super::super::amiga::blank("Test", ffs, hd)).unwrap();
        add(&mut adf, None, "Big", &content(1, 60_000));
        add(&mut adf, None, "Small", &content(2, 700));
        adf.make_folder(None, "Docs").unwrap();
        let docs = entry(&*open(adf.bytes()), None, "Docs");
        for n in 0..5 {
            add(&mut adf, Some(&docs), &format!("note{n}"), &content(10 + n, 1500 + n as usize * 100));
        }
        adf
    }

    fn location(bytes: &[u8], folder: Option<&str>, name: &str) -> u32 {
        let volume = open(bytes);
        let parent = folder.map(|f| entry(&*volume, None, f));
        entry(&*volume, parent.as_ref(), name).location as u32
    }

    fn gap(block: u32) -> Gap {
        Gap { place: format!("block {block}"), at: u64::from(block) * 512, len: 512 }
    }

    fn data_blocks(bytes: &[u8], header: u32) -> Vec<u32> {
        let volume = open(bytes);
        let all = volume.structure();
        drop(all);
        let adf = Adf::raw(bytes.to_vec(), false, false);
        let mut out = Vec::new();
        let mut list = header;
        for _ in 0..8 {
            let count = adf.long(list, 2) as usize;
            out.extend((0..count).map(|i| adf.long(list, 6 + 71 - i)));
            list = adf.long(list, 126);
            if list == 0 {
                break;
            }
        }
        out
    }

    fn readable(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
        let volume = open(bytes);
        let mut out = Vec::new();
        let mut stack = vec![(None, String::new())];
        while let Some((dir, prefix)) = stack.pop() {
            for e in volume.list(dir.as_ref()).unwrap() {
                if e.is_dir {
                    let path = format!("{prefix}{}/", e.name);
                    stack.push((Some(e), path));
                } else {
                    out.push((format!("{prefix}{}", e.name), volume.read(&e).unwrap()));
                }
            }
        }
        out.sort();
        out
    }

    /// The sum the Kickstart makes of a boot block: every long, the carries wrapped round.
    fn boot_total(bytes: &[u8]) -> u32 {
        let mut sum = 0u64;
        for long in bytes[..1024].as_chunks::<4>().0 {
            sum += u64::from(u32::from_be_bytes(*long));
            if sum > 0xFFFF_FFFF {
                sum = (sum & 0xFFFF_FFFF) + 1;
            }
        }
        sum as u32
    }

    #[test]
    fn a_boot_block_that_reads_is_replaced_only_when_asked() {
        let adf = disk(true, false);
        let mut bytes = adf.bytes().to_vec();
        // Some other boot code, as a boot-block virus would leave.
        bytes[12..20].copy_from_slice(&[0x60, 0x00, 0x01, 0x00, 0x4E, 0x71, 0x4E, 0x71]);
        let left = repair(&bytes, &[]).unwrap();
        assert_eq!(left.boot_offer, Some(false));
        assert!(!left.needed);
        assert_eq!(left.bytes[..1024], bytes[..1024]);
        let done = repair_with(&bytes, &[], Some(true)).unwrap();
        assert!(done.needed);
        assert_eq!(boot_total(&done.bytes), 0xFFFF_FFFF);
        assert_eq!(done.bytes[3], 1);
        assert_eq!(readable(&done.bytes), readable(&bytes));
        assert!(done.report("t.adf").contains("bootable one for DOS\\1"));
        // A disk that has the standard block already offers nothing.
        let standard = repair_with(&bytes, &[], Some(true)).unwrap().bytes;
        assert_eq!(repair(&standard, &[]).unwrap().boot_offer, None);
    }

    #[test]
    fn with_root_and_bitmap_lost_what_is_found_goes_in_a_folder_called_recovered() {
        let adf = disk(true, false);
        let bytes = adf.bytes().to_vec();
        let bitmap = u32::from_be_bytes(bytes[880 * 512 + 79 * 4..][..4].try_into().unwrap());
        let fixed = repair(&bytes, &[gap(880), gap(bitmap)]).unwrap();
        let files = readable(&fixed.bytes);
        let got: Vec<&str> = files.iter().map(|f| f.0.as_str()).collect();
        assert!(got.contains(&"Recovered/Big") && got.contains(&"Recovered/Docs/note3") && got.contains(&"Recovered/Small"), "{got:?}");
        assert_eq!(got.len(), 7);
        assert_eq!(names_of(&*open(&fixed.bytes)), ["Recovered"]);
        assert!(fixed.searched.contains(&"Recovered/Big".to_string()), "{:?}", fixed.searched);
        assert!(fixed.report("t.adf").contains("may be old deleted files"));
        // A file whose blocks are another's too can't be put back.
        let mut crossed = Adf::raw(bytes.clone(), true, false);
        let (big, small) = (location(&bytes, None, "Big"), location(&bytes, None, "Small"));
        let first = data_blocks(&bytes, big)[0];
        crossed.set_long(small, 6 + 71, first);
        crossed.checksum_at(small, 5);
        let fixed = repair(&crossed.bytes, &[gap(880), gap(bitmap)]).unwrap();
        let files = readable(&fixed.bytes);
        assert_eq!(files.iter().filter(|f| f.0 == "Recovered/Big" || f.0 == "Recovered/Small").count(), 1, "{:?}", files.iter().map(|f| &f.0).collect::<Vec<_>>());
        assert_eq!(fixed.removed.len(), 1);
        assert!(fixed.removed[0].why.contains("also used by another file"), "{:?}", fixed.removed);
    }

    fn all_zero(bytes: &[u8], block: u32) -> bool {
        bytes[block as usize * 512..][..512].iter().all(|b| *b == 0)
    }

    #[test]
    fn a_damaged_ofs_data_block_takes_its_file_off_with_no_list_of_gaps() {
        let adf = disk(false, false);
        let mut bytes = adf.bytes().to_vec();
        let note2 = location(&bytes, Some("Docs"), "note2");
        let data = data_blocks(&bytes, note2);
        bytes[data[0] as usize * 512 + 100] ^= 0x55;
        let fixed = repair(&bytes, &[]).unwrap();
        assert!(fixed.needed);
        assert_eq!(fixed.removed.len(), 1, "{:?}", fixed.removed);
        assert_eq!(fixed.removed[0].path, "Docs/note2");
        assert_eq!(fixed.removed[0].size, Some(1700));
        let files = readable(&fixed.bytes);
        assert_eq!(files.len(), 6);
        assert!(files.iter().all(|(n, _)| n != "Docs/note2"));
        assert_eq!(files.iter().find(|(n, _)| n == "Big").unwrap().1, content(1, 60_000));
        assert!(all_zero(&fixed.bytes, note2) && data.iter().all(|b| all_zero(&fixed.bytes, *b)));
        // The space comes back: the same disk without the file has as many free blocks.
        let mut clean = disk(false, false);
        let docs = entry(&*open(clean.bytes()), None, "Docs");
        clean.delete(Some(&docs), &entry(&*open(clean.bytes()), Some(&docs), "note2")).unwrap();
        assert_eq!(fixed.free_blocks, clean.free_blocks());
    }

    #[test]
    fn an_ffs_gap_in_a_big_file_takes_it_off_and_leaves_the_rest_whole() {
        for hd in [false, true] {
            let adf = disk(true, hd);
            let bytes = adf.bytes().to_vec();
            let big = location(&bytes, None, "Big");
            let data = data_blocks_ffs(&bytes, big);
            // A block listed in the extension block.
            let hit = data[data.len() - 3];
            let fixed = repair(&bytes, &[gap(hit)]).unwrap();
            assert_eq!(fixed.removed.iter().map(|r| r.path.as_str()).collect::<Vec<_>>(), ["Big"]);
            assert_eq!(fixed.removed[0].size, Some(60_000));
            assert!(data.iter().all(|b| all_zero(&fixed.bytes, *b)) && all_zero(&fixed.bytes, big));
            let files = readable(&fixed.bytes);
            assert_eq!(files.len(), 6);
            assert_eq!(files.iter().find(|(n, _)| n == "Small").unwrap().1, content(2, 700));
            assert!(fixed.report("t.adf").contains("Big (60000 bytes)"));
            assert!(fixed.preview().contains("Big"));
        }
    }

    fn data_blocks_ffs(bytes: &[u8], header: u32) -> Vec<u32> {
        data_blocks(bytes, header)
    }

    /// File names that all hash into one slot of the root's table.
    fn colliding(adf: &Adf, count: usize) -> Vec<String> {
        let first = adf.hash("c0");
        let mut found = vec!["c0".to_string()];
        for n in 1..2000 {
            let name = format!("c{n}");
            if adf.hash(&name) == first {
                found.push(name);
                if found.len() == count {
                    break;
                }
            }
        }
        found
    }

    #[test]
    fn a_header_lost_mid_chain_loses_that_file_and_relinks_those_after_it() {
        for ffs in [false, true] {
            let mut adf = Adf::open(super::super::amiga::blank("Chain", ffs, false)).unwrap();
            let names = colliding(&adf, 4);
            assert_eq!(names.len(), 4);
            for (n, name) in names.iter().enumerate() {
                add(&mut adf, None, name, &content(n as u32, 900));
            }
            let bytes = adf.bytes().to_vec();
            // Added last is first in the chain: the third from the head is names[1].
            let victim = location(&bytes, None, &names[2]);
            let fixed = repair(&bytes, &[gap(victim)]).unwrap();
            let files = readable(&fixed.bytes);
            let got: Vec<&str> = files.iter().map(|(n, _)| n.as_str()).collect();
            // The one lost has no readable name; the one before it in the chain lost its link to the rest, which are put back.
            assert_eq!(got.len(), 3, "{got:?} {:?}", fixed.removed);
            assert!(!got.contains(&names[2].as_str()), "{got:?}");
            assert!(fixed.relinked.iter().any(|r| *r == names[1] || *r == names[0]) || !fixed.relinked.is_empty());
            assert_eq!(fixed.removed.len(), 1);
            assert!(fixed.removed[0].path.contains(&victim.to_string()));
            for (n, name) in names.iter().enumerate().filter(|(n, _)| *n != 2) {
                assert_eq!(files.iter().find(|(f, _)| f == name).unwrap().1, content(n as u32, 900), "{name}");
            }
            // All of them can be found by name again.
            let again = open(&fixed.bytes);
            assert_eq!(names_of(&*again).len(), 3);
        }
    }

    fn names_of(volume: &dyn Volume) -> Vec<String> {
        names(volume, None)
    }

    #[test]
    fn a_lost_folder_header_makes_a_recovered_folder_of_its_files() {
        for ffs in [false, true] {
            let adf = disk(ffs, false);
            let bytes = adf.bytes().to_vec();
            let docs = location(&bytes, None, "Docs");
            let fixed = repair(&bytes, &[gap(docs)]).unwrap();
            let folder = format!("Recovered-{docs}");
            assert_eq!(fixed.recreated, [format!("{folder}/")], "{:?}", fixed);
            let files = readable(&fixed.bytes);
            for n in 0..5 {
                let (_, got) = files.iter().find(|(f, _)| *f == format!("{folder}/note{n}")).unwrap_or_else(|| panic!("note{n} in {files:?}"));
                assert_eq!(*got, content(10 + n, 1500 + n as usize * 100));
            }
            assert!(fixed.removed.is_empty(), "{:?}", fixed.removed);
            assert_eq!(names_of(&*open(&fixed.bytes)).len(), 3);
        }
    }

    #[test]
    fn a_lost_root_is_made_again_and_the_top_files_come_back() {
        for (ffs, hd) in [(false, false), (true, false), (true, true)] {
            let adf = disk(ffs, hd);
            let bytes = adf.bytes().to_vec();
            let root = (bytes.len() / 1024) as u32;
            let fixed = repair(&bytes, &[gap(root)]).unwrap();
            assert!(fixed.rebuilt.contains(&"the root block".to_string()), "{:?}", fixed.rebuilt);
            let volume = open(&fixed.bytes);
            assert_eq!(volume.label().as_deref(), Some("Recovered"));
            let files = readable(&fixed.bytes);
            assert_eq!(files.len(), 7, "{:?}", files.iter().map(|f| &f.0).collect::<Vec<_>>());
            assert_eq!(files.iter().find(|(n, _)| n == "Docs/note3").unwrap().1, content(13, 1800));
            assert!(fixed.removed.is_empty());
        }
    }

    #[test]
    fn a_lost_bitmap_is_rebuilt_and_no_file_goes() {
        let adf = disk(false, false);
        let bytes = adf.bytes().to_vec();
        let bitmap = u32::from_be_bytes(bytes[880 * 512 + 79 * 4..][..4].try_into().unwrap());
        let before = readable(&bytes);
        let fixed = repair(&bytes, &[gap(bitmap)]).unwrap();
        assert_eq!(readable(&fixed.bytes), before);
        assert!(fixed.removed.is_empty());
        assert_eq!(fixed.free_blocks, adf.free_blocks());
        assert!(fixed.rebuilt.contains(&"the bitmap".to_string()));
    }

    #[test]
    fn a_sound_disk_with_a_known_virus_on_its_boot_block_is_offered_a_standard_one() {
        let dir = std::env::temp_dir().join(format!("limoniter-repair-virus-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut bytes = disk(false, false).bytes().to_vec();
        // A made-up boot block, not any real one: some code after the header, the block's sum kept right.
        bytes[12..20].copy_from_slice(b"\x60\xFEmadeup");
        bytes[4..8].fill(0);
        let sum = !crate::amiga_bootblock_id::carry_sum(&bytes[..1024]);
        bytes[4..8].copy_from_slice(&sum.to_be_bytes());
        let image = dir.join("sound.adf");
        std::fs::write(&image, &bytes).unwrap();
        // Unknown, nothing's offered on an otherwise sound disk.
        crate::amiga_bootblock_id::set_brainfile(None).unwrap();
        assert!(plan(&image).is_none());
        // Named a virus by the list chosen, a repair is offered with the standard boot block ticked.
        let list = dir.join("list.txt");
        std::fs::write(&list, format!("{:016x} virus Made-up\n", crate::amiga_bootblock_id::code_hash(&bytes[..1024]))).unwrap();
        crate::amiga_bootblock_id::set_brainfile(Some(&list)).unwrap();
        let offered = plan(&image).expect("offered for the virus");
        assert_eq!(offered.boot_offer, Some(true));
        let (copy, _, _) = save(&image, None).unwrap();
        let fixed = std::fs::read(&copy).unwrap();
        assert_eq!(&fixed[12..16], &[0x43, 0xFA, 0x00, 0x18]);
        assert_eq!(boot_total(&fixed), 0xFFFF_FFFF);
        assert_eq!(readable(&fixed).len(), readable(&bytes).len());
        crate::amiga_bootblock_id::set_brainfile(None).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_lost_boot_block_gets_a_standard_one_of_the_right_kind() {
        for ffs in [false, true] {
            let adf = disk(ffs, false);
            let mut bytes = adf.bytes().to_vec();
            bytes[..1024].fill(0);
            let fixed = repair(&bytes, &[gap(0)]).unwrap();
            assert_eq!(&fixed.bytes[..4], &[b'D', b'O', b'S', u8::from(ffs)]);
            assert!(fixed.rebuilt.contains(&"the boot block".to_string()));
            assert!(fixed.report("t.adf").contains("boot block was damaged"));
            // It's the standard bootable one: the Kickstart's own sum over the block comes to all ones.
            assert_eq!(fixed.boot_offer, Some(true));
            assert_eq!(boot_total(&fixed.bytes), 0xFFFF_FFFF);
            assert_eq!(&fixed.bytes[8..12], &880u32.to_be_bytes());
            assert_eq!(&fixed.bytes[12..16], &[0x43, 0xFA, 0x00, 0x18]);
            assert_eq!(&fixed.bytes[38..50], b"dos.library\0");
            assert!(fixed.bytes[50..1024].iter().all(|b| *b == 0));
            // Unticked, it's the plain non-bootable one.
            let plain = repair_with(&bytes, &[gap(0)], Some(false)).unwrap();
            assert_eq!(&plain.bytes[4..12], &[0, 0, 0, 0, 0, 0, 3, 0x70]);
            assert!(plain.bytes[12..1024].iter().all(|b| *b == 0));
            assert_eq!(readable(&fixed.bytes).len(), 7);
            assert!(fixed.removed.is_empty());
        }
    }

    #[test]
    fn an_undamaged_disk_is_copied_with_its_files_and_free_space() {
        let adf = disk(true, false);
        let bytes = adf.bytes().to_vec();
        let fixed = repair(&bytes, &[]).unwrap();
        assert!(!fixed.needed);
        assert_eq!(fixed.bytes, bytes);
        // An out-of-date bitmap flag is put right and nothing else is touched.
        let mut stale = bytes.clone();
        stale[880 * 512 + 78 * 4..][..4].copy_from_slice(&0u32.to_be_bytes());
        let mut adf2 = Adf::raw(stale.clone(), true, false);
        adf2.checksum_at(880, 5);
        let fixed = repair(adf2.bytes.as_slice(), &[]).unwrap();
        assert!(!fixed.needed);
        assert_eq!(readable(&fixed.bytes), readable(&bytes));
        assert_eq!(&fixed.bytes[..880 * 512], &bytes[..880 * 512]);
    }

    #[test]
    fn deleted_files_are_not_brought_back_by_the_scan() {
        let mut adf = disk(false, false);
        add(&mut adf, None, "Gone", &content(5, 3000));
        let gone = entry(&*open(adf.bytes()), None, "Gone");
        adf.delete(None, &gone).unwrap();
        let bytes = adf.bytes().to_vec();
        let root = 880;
        // The root is lost: only what the old bitmap says is in use is put back.
        let fixed = repair(&bytes, &[gap(root + 5000 - 5000)]).unwrap();
        let files = readable(&fixed.bytes);
        assert!(files.iter().all(|(n, _)| n != "Gone"), "{:?}", files.iter().map(|f| &f.0).collect::<Vec<_>>());
        assert_eq!(files.len(), 7);
    }

    #[test]
    fn a_repaired_copy_takes_new_files() {
        let adf = disk(false, false);
        let bytes = adf.bytes().to_vec();
        let note1 = location(&bytes, Some("Docs"), "note1");
        let fixed = repair(&bytes, &[gap(note1)]).unwrap();
        let mut writer = super::super::writer("t (repaired).adf", fixed.bytes).unwrap();
        let docs = entry(&*open(writer.bytes()), None, "Docs");
        writer.add(Some(&docs), &Addition { name: "note1".into(), bytes: content(11, 1600), ..Default::default() }).unwrap();
        let files = readable(writer.bytes());
        assert_eq!(files.iter().find(|(n, _)| n == "Docs/note1").unwrap().1, content(11, 1600));
        assert_eq!(files.len(), 7);
    }

    #[test]
    fn a_directory_cache_disk_goes_back_to_an_ordinary_one() {
        let adf = disk(false, false);
        let mut bytes = adf.bytes().to_vec();
        bytes[3] = 4;
        let note0 = location(&bytes, Some("Docs"), "note0");
        let fixed = repair(&bytes, &[gap(note0)]).unwrap();
        assert_eq!(fixed.bytes[3], 2);
        assert!(fixed.notes.iter().any(|n| n.contains("directory cache")));
        assert_eq!(readable(&fixed.bytes).len(), 6);
    }

    #[test]
    fn names_for_the_copy_are_free_ones() {
        let dir = std::env::temp_dir().join(format!("limoniter-repair-names-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let image = dir.join("game.adf");
        let (adf, txt) = repaired_names(&image);
        assert_eq!(adf, dir.join("game (repaired).adf"));
        assert_eq!(txt, dir.join("game (repaired).txt"));
        std::fs::write(&adf, b"x").unwrap();
        assert_eq!(repaired_names(&image).0, dir.join("game (repaired) (2).adf"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn saving_writes_the_copy_and_its_report_and_leaves_the_original() {
        let dir = std::env::temp_dir().join(format!("limoniter-repair-save-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let adf = disk(false, false);
        let bytes = adf.bytes().to_vec();
        let image = dir.join("game.adf");
        std::fs::write(&image, &bytes).unwrap();
        let note1 = data_blocks(&bytes, location(&bytes, Some("Docs"), "note1"))[0];
        crate::media::damage::keep_beside(&image, &[gap(note1)]).unwrap();
        let (copy, text, _) = save(&image, None).unwrap();
        assert_eq!(std::fs::read(&image).unwrap(), bytes);
        let said = std::fs::read_to_string(text).unwrap();
        assert!(said.contains("Docs/note1"), "{said}");
        assert!(!crate::media::damage::side_file(&copy).exists());
        assert_eq!(readable(&std::fs::read(copy).unwrap()).len(), 6);
        assert!(plan(&image).is_some());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn truncations_and_random_damage_never_panic() {
        let adf = disk(false, false);
        let good = adf.bytes().to_vec();
        for len in [0, 1, 511, 512, 4096, 900_000, 901_119, 901_121] {
            let _ = repair(&good[..len.min(good.len())], &[]);
        }
        let mut seed = 0x1234_5678_u64;
        let mut next = move || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as u32
        };
        for round in 0..400 {
            let mut bytes = good.clone();
            let mut gaps = Vec::new();
            for _ in 0..1 + next() % 8 {
                match next() % 4 {
                    0 => {
                        let at = (next() as usize) % bytes.len();
                        bytes[at] = next() as u8;
                    }
                    // A header-ish long set to a wild value, to make loops and absurd pointers.
                    1 => {
                        let block = [880u32, 881, 882, 883, 884, 885, 886][(next() % 7) as usize];
                        let index = (next() % 128) as usize;
                        let value = [0, 1, 880, 0xFFFF_FFFF, next() % 2000, next()][(next() % 6) as usize];
                        bytes[block as usize * 512 + index * 4..][..4].copy_from_slice(&value.to_be_bytes());
                    }
                    2 => gaps.push(gap(next() % 1760)),
                    _ => {
                        let at = (next() as usize) % (bytes.len() - 600);
                        bytes[at..at + 512].fill(0);
                    }
                }
            }
            if round % 5 == 0 {
                bytes[3] = (next() % 9) as u8;
            }
            let _ = repair(&bytes, &gaps);
        }
    }

    #[test]
    #[ignore = "needs amitools' xdftool"]
    fn repairs_that_xdftool_can_check() {
        let Some(xdftool) = tool("xdftool").or_else(|| Some(std::path::PathBuf::from("/root/reftools/bin/xdftool")).filter(|p| p.is_file())) else { return };
        let dir = std::env::temp_dir().join(format!("limoniter-repair-xdf-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for ffs in [false, true] {
            let adf = disk(ffs, false);
            let bytes = adf.bytes().to_vec();
            let docs = location(&bytes, None, "Docs");
            let note1 = location(&bytes, Some("Docs"), "note1");
            for (n, hit) in [docs, note1].into_iter().enumerate() {
                let fixed = repair(&bytes, &[gap(hit)]).unwrap();
                let path = dir.join(format!("r{ffs}{n}.adf"));
                std::fs::write(&path, &fixed.bytes).unwrap();
                let info = crate::platform::command(&xdftool).arg("-r").arg(&path).arg("info").output().unwrap();
                let info = String::from_utf8_lossy(&info.stdout).to_string();
                let used: usize = info.lines().find(|l| l.starts_with("used:")).and_then(|l| l.split_whitespace().nth(1)).and_then(|n| n.parse().ok()).unwrap_or_else(|| panic!("{info}"));
                assert_eq!(used, 1760 - fixed.free_blocks, "{info}");
                let listed = crate::platform::command(&xdftool).arg(&path).arg("list").output().unwrap();
                assert!(listed.status.success(), "{}", String::from_utf8_lossy(&listed.stderr));
                let extra = dir.join("extra.in");
                std::fs::write(&extra, vec![0x5A; 30_000]).unwrap();
                let wrote = crate::platform::command(&xdftool).arg(&path).arg("write").arg(&extra).arg("Extra").output().unwrap();
                assert!(wrote.status.success(), "{}", String::from_utf8_lossy(&wrote.stderr));
            }
        }
        // A repaired boot block is one xdftool takes for a good bootable one.
        let adf = disk(false, false);
        let mut bytes = adf.bytes().to_vec();
        bytes[..1024].fill(0);
        let fixed = repair(&bytes, &[gap(0)]).unwrap();
        let path = dir.join("boot.adf");
        std::fs::write(&path, &fixed.bytes).unwrap();
        let info = crate::platform::command(&xdftool).arg(&path).arg("boot").arg("show").output().unwrap();
        let info = format!("{}{}", String::from_utf8_lossy(&info.stdout), String::from_utf8_lossy(&info.stderr));
        assert!(info.contains("bootable: True") && info.contains("valid:     True"), "{info}");
        std::fs::remove_dir_all(dir).ok();
    }
}
