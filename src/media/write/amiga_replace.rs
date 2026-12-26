//! Replacing a damaged file on an Amiga floppy with the right copy from other disks (see `amiga_repair`, which
//! only takes such a file off). A folder of disk images (ADF, ADZ, or ZIPs of them) is searched for files of the
//! same path, and each candidate is judged against what the damaged disk still has: the size its header says,
//! whether every intact data block is byte for byte the same (decisive), the `$VER:` version against the version
//! the disk's other system files carry, and the date stamp in the header. The repaired copy has the damaged data
//! blocks written again from the chosen file (only the bad ones when every intact block matches, else the whole
//! file, with a warning), checksums fixed; the rest is `amiga_repair`'s work. The original is never changed.

use super::amiga::Adf;
use super::amiga_repair::{self, Repair};
use crate::media::damage::Gap;
use crate::media::{Entry, Volume};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

const BLOCK: usize = 512;
const TABLE: usize = 72;
const T_DATA: u32 = 8;
const MOST_IMAGES: usize = 20_000;

/// A damaged file as the disk still shows it.
#[derive(Clone, Debug)]
pub struct Damage {
    pub header: u32,
    pub size: u64,
    pub date: [u32; 3],
    ffs: bool,
    /// Its data blocks in order, whether each is bad, and what each holds now (its payload as far as the size says).
    data: Vec<u32>,
    bad: Vec<bool>,
    payload: Vec<Vec<u8>>,
}

fn capacity(ffs: bool) -> usize {
    if ffs { BLOCK } else { BLOCK - 24 }
}

fn bad_blocks(gaps: &[Gap], blocks: usize) -> Vec<bool> {
    let mut bad = vec![false; blocks];
    for gap in gaps.iter().filter(|g| g.len > 0) {
        let first = (gap.at / BLOCK as u64) as usize;
        let last = ((gap.at + gap.len - 1) / BLOCK as u64) as usize;
        bad.iter_mut().take(last + 1).skip(first).for_each(|b| *b = true);
    }
    bad
}

/// The block a file's header is in, found from the path (folders by name, any case).
fn locate(volume: &dyn Volume, path: &str) -> Option<(Entry, u32)> {
    let mut folder: Option<Entry> = None;
    let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    for (i, part) in parts.iter().enumerate() {
        let found = volume.list(folder.as_ref()).ok()?.into_iter().find(|e| e.name.eq_ignore_ascii_case(part))?;
        if i + 1 == parts.len() {
            return (!found.is_dir).then(|| (found.clone(), found.location as u32));
        }
        if !found.is_dir {
            return None;
        }
        folder = Some(found);
    }
    None
}

impl Damage {
    /// What the damaged image still says of the file at this path.
    pub fn of(bytes: &[u8], gaps: &[Gap], path: &str) -> Result<Self, String> {
        if !matches!(bytes.len(), 901_120 | 1_802_240) {
            return Err(crate::i18n::tr("Only standard 880K and 1.76MB Amiga floppy images are repaired.").into());
        }
        let volume = crate::media::open(Arc::new(bytes.to_vec()), "damaged.adf")?;
        let (_, header) = locate(&*volume, path).ok_or_else(|| crate::i18n::tf!("{path} isn't listed on the disk."))?;
        let blocks = bytes.len() / BLOCK;
        let bad = bad_blocks(gaps, blocks);
        let magic = bytes.starts_with(b"DOS") && bytes[3] <= 7;
        let mut a = Adf::raw(bytes.to_vec(), magic && bytes[3] & 1 == 1, magic && bytes[3] >= 2);
        if header as usize >= blocks || header < 2 || bad[header as usize] {
            return Err(crate::i18n::tr("The file's header block is damaged too, so it can't be told from a replacement.").into());
        }
        let size = u64::from(a.long(header, 81));
        let mut data = Vec::new();
        let mut list = header;
        let mut seen = vec![header];
        loop {
            if list as usize >= blocks || bad[list as usize] {
                return Err(crate::i18n::tr("A block of the file's own list is damaged, so it can't be replaced block by block.").into());
            }
            let count = a.long(list, 2) as usize;
            if count > TABLE {
                return Err(crate::i18n::tr("The file's list of blocks is damaged.").into());
            }
            for i in 0..count {
                let block = a.long(list, 6 + TABLE - 1 - i);
                if block < 2 || block as usize >= blocks {
                    return Err(crate::i18n::tr("The file's list points outside the disk.").into());
                }
                data.push(block);
            }
            let next = a.long(list, 126);
            if next == 0 {
                break;
            }
            if seen.contains(&next) || seen.len() > 5000 {
                return Err(crate::i18n::tr("The file's list of blocks is cut short.").into());
            }
            seen.push(next);
            list = next;
        }
        if !magic {
            a.ffs = data.first().is_none_or(|b| a.long(*b, 0) != T_DATA);
        }
        let cap = capacity(a.ffs);
        if (data.len() * cap) as u64 != size.div_ceil(cap as u64) * cap as u64 {
            return Err(crate::i18n::tr("The file's list of blocks doesn't fit its size.").into());
        }
        let mut payload = Vec::new();
        let mut flags = Vec::new();
        for (i, block) in data.iter().enumerate() {
            let want = (size - (i * cap) as u64).min(cap as u64) as usize;
            let at = *block as usize * BLOCK + if a.ffs { 0 } else { 24 };
            let mut wrong = bad[*block as usize];
            if !a.ffs && !wrong {
                let sum = (0..BLOCK / 4).fold(0u32, |s, k| s.wrapping_add(a.long(*block, k)));
                wrong = a.long(*block, 0) != T_DATA || a.long(*block, 1) != header || a.long(*block, 2) as usize != i + 1 || sum != 0;
            }
            flags.push(wrong);
            payload.push(bytes[at..at + want].to_vec());
        }
        let date = [a.long(header, 105), a.long(header, 106), a.long(header, 107)];
        Ok(Self { header, size, date, ffs: a.ffs, data, bad: flags, payload })
    }
}

/// How a file compares with what's intact of the damaged one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Match {
    pub same_size: bool,
    pub intact: usize,
    pub equal: usize,
}

impl Match {
    /// Every intact block equal (and there's at least one to go by, or the size is the same).
    pub fn decisive(&self) -> bool {
        self.equal == self.intact && (self.intact > 0 || self.same_size)
    }
}

pub fn compare(damage: &Damage, candidate: &[u8]) -> Match {
    let cap = capacity(damage.ffs);
    let (mut intact, mut equal) = (0, 0);
    for (i, payload) in damage.payload.iter().enumerate() {
        if damage.bad[i] {
            continue;
        }
        intact += 1;
        if candidate.get(i * cap..i * cap + payload.len()) == Some(payload.as_slice()) {
            equal += 1;
        }
    }
    Match { same_size: candidate.len() as u64 == damage.size, intact, equal }
}

/// The text of a `$VER:` string in a file, and the first number of its version ("33" of "33.43").
pub fn version_of(bytes: &[u8]) -> Option<(String, u32)> {
    let at = bytes.windows(5).position(|w| w == b"$VER:")?;
    let text: String = bytes[at + 5..].iter().take_while(|b| **b != 0 && **b != b'\n' && **b != b'\r').take(80).map(|b| char::from(*b)).collect();
    let text = text.trim().to_string();
    let number = text.split_whitespace().find_map(|word| {
        let (major, rest) = word.split_once('.')?;
        (rest.starts_with(|c: char| c.is_ascii_digit()) && !major.is_empty() && major.chars().all(|c| c.is_ascii_digit())).then(|| major.parse().ok())?
    })?;
    Some((text, number))
}

/// The Workbench a library or command version belongs to.
pub fn workbench_of(version: u32) -> &'static str {
    match version {
        0..=32 => "1.0 or 1.1",
        33 => "1.2",
        34 | 35 => "1.3",
        36 => "2.0",
        37 => "2.04",
        38 => "2.1",
        39 => "3.0",
        _ => "3.1",
    }
}

/// What the disk's other files say about its Workbench: the version numbers of their `$VER:` strings, counted.
#[derive(Clone, Debug, Default)]
pub struct Evidence {
    pub versions: BTreeMap<u32, usize>,
}

impl Evidence {
    pub fn of(bytes: &[u8], skip: &str) -> Self {
        let mut out = Self::default();
        let Ok(volume) = crate::media::open(Arc::new(bytes.to_vec()), "damaged.adf") else {
            return out;
        };
        let mut stack: Vec<(Option<Entry>, String, usize)> = vec![(None, String::new(), 0)];
        let mut seen = 0;
        while let Some((dir, prefix, depth)) = stack.pop() {
            let Ok(entries) = volume.list(dir.as_ref()) else { continue };
            for e in entries {
                seen += 1;
                if seen > 2000 {
                    return out;
                }
                let path = format!("{prefix}{}", e.name);
                if e.is_dir {
                    if depth < 3 {
                        stack.push((Some(e), format!("{path}/"), depth + 1));
                    }
                } else if !path.eq_ignore_ascii_case(skip) && e.size < 400_000 {
                    // Only the system's own folders and the program files say which Workbench the disk is of.
                    let lower = path.to_ascii_lowercase();
                    if (lower.starts_with("libs/") || lower.starts_with("devs/") || lower.starts_with("c/") || lower.starts_with("l/") || !lower.contains('/'))
                        && let Ok(data) = volume.read(&e)
                        && let Some((_, v)) = version_of(&data)
                    {
                        *out.versions.entry(v).or_default() += 1;
                    }
                }
            }
        }
        out
    }

    fn total(&self) -> usize {
        self.versions.values().sum()
    }
}

/// A day number as AmigaDOS keeps it (days since 1 Jan 1978), written for people.
pub fn date_text(days: u32) -> String {
    let (mut year, mut left) = (1978u32, days);
    loop {
        let length = if year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400)) { 366 } else { 365 };
        if left < length {
            break;
        }
        left -= length;
        year += 1;
    }
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let lengths = [31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let names = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let mut month = 0;
    while month < 11 && left >= lengths[month] {
        left -= lengths[month];
        month += 1;
    }
    format!("{} {} {year}", left + 1, names[month])
}

/// A file offered in place of the damaged one.
#[derive(Clone, Debug)]
pub struct Candidate {
    /// The disk images it was found on (paths inside the searched folder), the first being where it's read from.
    pub from: Vec<String>,
    pub bytes: Vec<u8>,
    pub score: i32,
    /// Whether every intact block matches: the only kind that's safe to patch in.
    pub decisive: bool,
    pub reasons: Vec<String>,
}

impl Candidate {
    pub fn describe(&self) -> String {
        let more = if self.from.len() > 1 { crate::i18n::tf!(" (and {} other disks)", self.from.len() - 1) } else { String::new() };
        format!("{}{more}: {}", self.from[0], self.reasons.join("; "))
    }
}

/// Every disk image in a folder (and the folders inside it), and the ones inside ZIPs, as (name, bytes).
fn images(folder: &Path, cancel: &AtomicBool, each: &mut dyn FnMut(String, Vec<u8>)) {
    let mut stack = vec![(folder.to_path_buf(), 0usize)];
    let mut count = 0usize;
    while let Some((dir, depth)) = stack.pop() {
        let Ok(read) = std::fs::read_dir(&dir) else { continue };
        let mut entries: Vec<PathBuf> = read.flatten().map(|e| e.path()).collect();
        entries.sort();
        for path in entries {
            if cancel.load(Ordering::Relaxed) || count > MOST_IMAGES {
                return;
            }
            let shown = path.strip_prefix(folder).unwrap_or(&path).display().to_string();
            if path.is_dir() {
                if depth < 8 {
                    stack.push((path, depth + 1));
                }
                continue;
            }
            let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
            match ext.as_str() {
                "adf" if std::fs::metadata(&path).is_ok_and(|m| matches!(m.len(), 901_120 | 1_802_240)) => {
                    if let Ok(bytes) = std::fs::read(&path) {
                        count += 1;
                        each(shown, bytes);
                    }
                }
                "adz" => {
                    if let Ok(bytes) = std::fs::read(&path)
                        && let Ok(bytes) = crate::media::gunzip_bytes(&bytes)
                    {
                        count += 1;
                        each(shown, bytes);
                    }
                }
                "zip" => {
                    if let Ok(volume) = crate::media::open_file(&path) {
                        let mut inner: Vec<(Option<Entry>, String)> = vec![(None, String::new())];
                        while let Some((dir, prefix)) = inner.pop() {
                            let Ok(entries) = volume.list(dir.as_ref()) else { continue };
                            for e in entries {
                                let name = format!("{prefix}{}", e.name);
                                if e.is_dir {
                                    inner.push((Some(e), format!("{name}/")));
                                    continue;
                                }
                                let lower = name.to_ascii_lowercase();
                                if (lower.ends_with(".adf") || lower.ends_with(".adz")) && let Ok(mut bytes) = volume.read(&e) {
                                    if lower.ends_with(".adz") && let Ok(plain) = crate::media::gunzip_bytes(&bytes) {
                                        bytes = plain;
                                    }
                                    if matches!(bytes.len(), 901_120 | 1_802_240) {
                                        count += 1;
                                        each(format!("{shown} / {name}"), bytes);
                                    }
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

/// Looks through a folder of disk images for files that could replace the damaged one, the best first.
pub fn find(bytes: &[u8], gaps: &[Gap], path: &str, folder: &Path, cancel: &AtomicBool) -> Result<Vec<Candidate>, String> {
    let damage = Damage::of(bytes, gaps, path)?;
    let evidence = Evidence::of(bytes, path);
    let mut found: Vec<Candidate> = Vec::new();
    let mut by_bytes: HashMap<Vec<u8>, usize> = HashMap::new();
    images(folder, cancel, &mut |name, image| {
        if !image.starts_with(b"DOS") || image.as_slice() == bytes {
            return;
        }
        let Ok(volume) = crate::media::open(Arc::new(image.clone()), &name) else { return };
        let Some((entry, header)) = locate(&*volume, path) else { return };
        let Ok(data) = volume.read(&entry) else { return };
        if let Some(&i) = by_bytes.get(&data) {
            found[i].from.push(name);
            return;
        }
        let date = if (header as usize) < image.len() / BLOCK { Adf::raw(image.clone(), false, false).long(header, 105) } else { 0 };
        let candidate = judge(&damage, &evidence, data.clone(), date, name);
        by_bytes.insert(data, found.len());
        found.push(candidate);
    });
    found.sort_by_key(|c| std::cmp::Reverse(c.score));
    Ok(found)
}

fn judge(damage: &Damage, evidence: &Evidence, data: Vec<u8>, date: u32, name: String) -> Candidate {
    let m = compare(damage, &data);
    let mut score = 0;
    let mut reasons = Vec::new();
    if m.same_size {
        score += 100;
        reasons.push(crate::i18n::tf!("same size ({} bytes)", damage.size));
    } else {
        reasons.push(crate::i18n::tf!("size {} bytes, the header says {}", data.len(), damage.size));
    }
    if m.intact == 0 {
        reasons.push(crate::i18n::tr("no intact block to compare").to_string());
    } else if m.equal == m.intact {
        score += 1000;
        reasons.push(crate::i18n::tf!("all {} intact blocks match", m.intact));
    } else {
        score += (m.equal * 500 / m.intact) as i32 - 500;
        reasons.push(crate::i18n::tf!("only {} of {} intact blocks match", m.equal, m.intact));
    }
    match version_of(&data) {
        Some((text, v)) if evidence.total() > 0 => {
            if evidence.versions.contains_key(&v) {
                score += 50;
                reasons.push(crate::i18n::tf!("{text}: version {v} is one the disk's other files carry (Workbench {})", workbench_of(v)));
            } else {
                score -= 30;
                reasons.push(crate::i18n::tf!("{text}: version {v} isn't one the disk's other files carry"));
            }
        }
        Some((text, _)) => reasons.push(text),
        None => {}
    }
    if date != 0 && damage.date[0] != 0 {
        if date == damage.date[0] {
            score += 20;
            reasons.push(crate::i18n::tf!("same date stamp ({})", date_text(date)));
        } else {
            score -= 10;
            reasons.push(crate::i18n::tf!("date stamp {} against {}", date_text(date), date_text(damage.date[0])));
        }
    }
    Candidate { from: vec![name], bytes: data, score, decisive: m.decisive(), reasons }
}

/// The repaired copy of a damaged image with the file at `path` made whole from `candidate`; the rest of the
/// repair is `amiga_repair`'s. `source` names where the candidate came from, for the report.
pub fn repair_with_file(bytes: &[u8], gaps: &[Gap], path: &str, candidate: &[u8], source: &str, install_boot: Option<bool>) -> Result<Repair, String> {
    let damage = Damage::of(bytes, gaps, path)?;
    let cap = capacity(damage.ffs);
    let m = compare(&damage, candidate);
    if candidate.is_empty() || candidate.len().div_ceil(cap) != damage.data.len() {
        return Err(crate::i18n::tf!("The file from {source} is {} bytes, so it doesn't fill the {} blocks of the damaged one and can't be put in its place.", candidate.len(), damage.data.len()));
    }
    let whole = m.decisive() && m.same_size;
    let mut a = Adf::raw(bytes.to_vec(), damage.ffs, false);
    let mut done = vec![false; a.blocks as usize];
    let mut written = 0;
    for (i, block) in damage.data.iter().enumerate() {
        if whole && !damage.bad[i] {
            continue;
        }
        let chunk = &candidate[i * cap..(i * cap + cap).min(candidate.len())];
        a.clear(*block);
        if damage.ffs {
            let at = *block as usize * BLOCK;
            a.bytes[at..at + chunk.len()].copy_from_slice(chunk);
        } else {
            a.set_long(*block, 0, T_DATA);
            a.set_long(*block, 1, damage.header);
            a.set_long(*block, 2, i as u32 + 1);
            a.set_long(*block, 3, chunk.len() as u32);
            a.set_long(*block, 4, damage.data.get(i + 1).copied().unwrap_or(0));
            let at = *block as usize * BLOCK + 24;
            a.bytes[at..at + chunk.len()].copy_from_slice(chunk);
            a.checksum_at(*block, 5);
        }
        done[*block as usize] = true;
        written += 1;
    }
    if candidate.len() as u64 != damage.size {
        a.set_long(damage.header, 81, candidate.len() as u32);
        a.checksum_at(damage.header, 5);
    }
    // The sectors now written again aren't missing any more.
    let mut left = Vec::new();
    for gap in gaps.iter().filter(|g| g.len > 0) {
        let first = gap.at / BLOCK as u64;
        let last = (gap.at + gap.len - 1) / BLOCK as u64;
        for b in first..=last {
            if !done.get(b as usize).copied().unwrap_or(false) {
                left.push(Gap { place: gap.place.clone(), at: b * BLOCK as u64, len: BLOCK as u64 });
            }
        }
    }
    let mut out = amiga_repair::repair_with(&a.bytes, &left, install_boot)?;
    if out.removed.iter().any(|r| r.path.eq_ignore_ascii_case(path)) {
        return Err(crate::i18n::tf!("{path} still doesn't read whole after its blocks were replaced."));
    }
    out.replaced.push(if whole {
        crate::i18n::tf!("{path}: {written} damaged blocks written again from {source}; its {} intact blocks all matched and were kept", damage.data.len() - written)
    } else {
        crate::i18n::tf!("{path}: all {} blocks written from {source}", damage.data.len())
    });
    if !whole {
        out.notes.push(crate::i18n::tf!("Warning: the file from {source} doesn't match every intact block of {path} (or is another size), so the whole file was replaced by it. Check it's the right version."));
    }
    out.needed = true;
    Ok(out)
}

/// Repairs an image file with a replacement for one file, and saves the copy and its report beside it.
pub fn save_with_file(image: &Path, path: &str, candidate: &[u8], source: &str, install_boot: Option<bool>) -> Result<(PathBuf, PathBuf, Repair), String> {
    let bytes = std::fs::read(image).map_err(|e| crate::i18n::tf!("{} couldn't be read: {e}", image.display()))?;
    let gaps = crate::media::damage::read_beside(image).unwrap_or_default();
    let repaired = repair_with_file(&bytes, &gaps, path, candidate, source, install_boot)?;
    let (adf, txt) = amiga_repair::repaired_names(image);
    std::fs::write(&adf, &repaired.bytes).map_err(|e| crate::i18n::tf!("{} couldn't be written: {e}", adf.display()))?;
    let name = image.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    std::fs::write(&txt, repaired.report(&name)).map_err(|e| crate::i18n::tf!("{} couldn't be written: {e}", txt.display()))?;
    Ok((adf, txt, repaired))
}

/// The damaged files of an image that a replacement could be looked for: path and size.
#[cfg(test)]
pub fn damaged_files(bytes: &[u8], gaps: &[Gap]) -> Vec<(String, u64)> {
    amiga_repair::repair(bytes, gaps).map(|r| r.removed.into_iter().filter_map(|r| r.size.map(|s| (r.path, s))).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::super::amiga::blank;
    use super::super::{Addition, ImageWriter};
    use super::*;

    fn content(n: u32, len: usize) -> Vec<u8> {
        (0..len as u32).map(|i| (i.wrapping_mul(n + 3) >> 1) as u8).collect()
    }

    /// A disk with a libs folder holding `lib`, and a loose file.
    fn disk(ffs: bool, lib: &[u8], ver: &str) -> Vec<u8> {
        let mut adf = Adf::open(blank("Test", ffs, false)).unwrap();
        adf.make_folder(None, "libs").unwrap();
        let libs = crate::media::open(Arc::new(adf.bytes().to_vec()), "t.adf").unwrap().list(None).unwrap().into_iter().find(|e| e.name == "libs").unwrap();
        adf.add(Some(&libs), &Addition { name: "info.library".into(), bytes: lib.to_vec(), ..Default::default() }).unwrap();
        let mut other = format!("\0$VER: dos.library {ver} (1.1.87)\0").into_bytes();
        other.resize(900, 7);
        adf.add(Some(&libs), &Addition { name: "dos.library".into(), bytes: other, ..Default::default() }).unwrap();
        adf.add(None, &Addition { name: "Small".into(), bytes: content(2, 700), ..Default::default() }).unwrap();
        adf.bytes().to_vec()
    }

    fn lib_block(bytes: &[u8], n: usize) -> u32 {
        let d = Damage::of(bytes, &[], "libs/info.library").unwrap();
        d.data[n]
    }

    fn lib_with(bytes: &[u8]) -> (Vec<u8>, Vec<Gap>) {
        let mut damaged = bytes.to_vec();
        let b = lib_block(bytes, 5) as usize;
        damaged[b * 512..b * 512 + 512].fill(0);
        (damaged, vec![Gap { place: "track".into(), at: b as u64 * 512, len: 512 }])
    }

    fn read(bytes: &[u8], path: &str) -> Vec<u8> {
        let volume = crate::media::open(Arc::new(bytes.to_vec()), "t.adf").unwrap();
        let (entry, _) = locate(&*volume, path).unwrap();
        volume.read(&entry).unwrap()
    }

    fn case(ffs: bool) {
        let right = content(9, 15_744);
        let mut wrong = right.clone();
        wrong[100] ^= 0xFF;
        let original = disk(ffs, &right, "33.1");
        let (damaged, gaps) = lib_with(&original);
        // The plain repair takes the file off.
        assert!(amiga_repair::repair(&damaged, &gaps).unwrap().removed.iter().any(|r| r.path == "libs/info.library"));
        assert_eq!(damaged_files(&damaged, &gaps), vec![("libs/info.library".to_string(), 15_744)]);
        // Two candidate disks in a folder, one right (the wrong one carries a newer $VER too).
        let dir = std::env::temp_dir().join(format!("limoniter-replace-{}-{ffs}", std::process::id()));
        std::fs::create_dir_all(dir.join("Workbench 1.2")).unwrap();
        std::fs::write(dir.join("Workbench 1.2").join("disk1.adf"), disk(ffs, &right, "33.1")).unwrap();
        std::fs::write(dir.join("Workbench 1.2").join("copy.adf"), disk(ffs, &right, "33.1")).unwrap();
        std::fs::write(dir.join("other.adf"), disk(ffs, &wrong, "39.2")).unwrap();
        let found = find(&damaged, &gaps, "libs/info.library", &dir, &AtomicBool::new(false)).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(found.len(), 2, "identical copies are one candidate");
        assert!(found[0].decisive && found[0].bytes == right && found[0].from.len() == 2);
        assert!(!found[1].decisive && found[1].score < found[0].score);
        let text = found[0].describe();
        assert!(text.contains("all ") && text.contains("intact blocks match") && text.contains("same size"), "{text}");
        // Repair with it: only the bad block is written, the file reads back as it was.
        let out = repair_with_file(&damaged, &gaps, "libs/info.library", &found[0].bytes, "disk1.adf", None).unwrap();
        assert!(out.removed.is_empty() && out.notes.iter().all(|n| !n.starts_with("Warning")), "{:?}", out.removed);
        assert_eq!(read(&out.bytes, "libs/info.library"), right);
        assert_eq!(read(&out.bytes, "libs/dos.library"), read(&original, "libs/dos.library"));
        assert!(out.replaced[0].contains("1 damaged blocks"), "{:?}", out.replaced);
        let b = lib_block(&original, 5) as usize * 512;
        assert_eq!(out.bytes[b..b + 512], original[b..b + 512]);
        // The wrong one is allowed, with a warning, and the whole file is its own.
        let out = repair_with_file(&damaged, &gaps, "libs/info.library", &wrong, "other.adf", None).unwrap();
        assert_eq!(read(&out.bytes, "libs/info.library"), wrong);
        assert!(out.notes.iter().any(|n| n.starts_with("Warning")));
        // One of another size can't fill the blocks.
        assert!(repair_with_file(&damaged, &gaps, "libs/info.library", &right[..9000], "x", None).is_err());
    }

    #[test]
    fn an_ofs_file_with_a_bad_block_is_made_whole_from_the_right_disk() {
        case(false);
    }

    #[test]
    fn an_ffs_file_with_a_bad_block_is_made_whole_from_the_right_disk() {
        case(true);
    }

    #[test]
    fn version_strings_and_dates_are_read() {
        assert_eq!(version_of(b"xx\0$VER: info.library 33.43 (4.11.86)\0").unwrap().1, 33);
        assert_eq!(workbench_of(33), "1.2");
        assert_eq!(date_text(3229), "4 Nov 1986");
    }

    /// The person's own disk and Workbench set, named by LIMONITER_REPAIR_DISK and LIMONITER_REPAIR_SET.
    #[test]
    #[ignore]
    fn the_kampfgruppe_disk_gets_workbench_1_2s_info_library() {
        let (Some(disk), Some(set)) = (std::env::var_os("LIMONITER_REPAIR_DISK"), std::env::var_os("LIMONITER_REPAIR_SET")) else {
            return;
        };
        let disk = PathBuf::from(disk);
        let bytes = std::fs::read(&disk).unwrap();
        let gaps = crate::media::damage::read_beside(&disk).unwrap();
        let files = damaged_files(&bytes, &gaps);
        println!("damaged: {files:?}");
        assert!(files.iter().any(|(p, s)| p.eq_ignore_ascii_case("libs/info.library") && *s == 15_744));
        let found = find(&bytes, &gaps, "libs/info.library", Path::new(&set), &AtomicBool::new(false)).unwrap();
        for c in &found {
            println!("{} {} {}", c.score, c.bytes.len(), c.describe());
        }
        let best = &found[0];
        assert!(best.decisive && best.bytes.len() == 15_744 && best.from.iter().any(|f| f.contains("1.2")), "{}", best.describe());
        let out = repair_with_file(&bytes, &gaps, "libs/info.library", &best.bytes, &best.from[0], None).unwrap();
        println!("{}", out.report("Kampfgruppe.adf"));
        assert!(out.removed.is_empty());
        assert_eq!(read(&out.bytes, "libs/info.library"), best.bytes);
        let volume = crate::media::open(Arc::new(out.bytes.clone()), "r.adf").unwrap();
        let mut stack = vec![None];
        while let Some(dir) = stack.pop() {
            for e in volume.list(dir.as_ref()).unwrap() {
                if e.is_dir { stack.push(Some(e)); } else { volume.read(&e).unwrap(); }
            }
        }
    }
}
