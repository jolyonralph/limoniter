//! Files damaged by sectors that couldn't be read. A Greaseweazle read, or Limoniter's own decoding of a flux image,
//! knows which sectors never read cleanly: they're left as zeros in the image. Which files those sectors belong to
//! comes from the file system: each reader that can says which of the disk's sectors a file or folder uses (its
//! headers and lists as well as its data), and which hold the file system's own parts (the root, the bitmap, the
//! FAT, the directory). Where a sector is, is given in bytes of the disk's sectors laid one after another, track by
//! track and a cylinder's sides in turn: for a plain image (an ADF, an ST, a D64), that's the image's own bytes.
//!
//! A read image keeps the list beside it, in a small text file named after it with `.missing` added (`game.adf`
//! has `game.adf.missing`), so opening it later still marks the damaged files.

use super::{Entry, InfoSection, Volume};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// A sector that couldn't be read: where it is on the disk, for people, and where its bytes are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gap {
    pub place: String,
    pub at: u64,
    pub len: u64,
}

impl Gap {
    fn overlaps(&self, (at, len): (u64, u64)) -> bool {
        self.at < at + len && at < self.at + self.len
    }
}

/// The side file kept beside a read image.
pub fn side_file(image: &Path) -> PathBuf {
    let mut name = image.as_os_str().to_owned();
    name.push(".missing");
    PathBuf::from(name)
}

const HEADING: &str = "# Sectors of this image that couldn't be read, left as zeros (written by Limoniter).\n# Each line: where the sector is on the disk, then its bytes in the image as start+length.\n";

/// The side file's text.
pub fn to_text(gaps: &[Gap]) -> String {
    let mut text = HEADING.to_string();
    for gap in gaps {
        text.push_str(&format!("{}: {}+{}\n", gap.place, gap.at, gap.len));
    }
    text
}

/// The gaps a side file lists; lines it can't read are passed over.
pub fn from_text(text: &str) -> Vec<Gap> {
    text.lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .filter_map(|line| {
            let (place, bytes) = line.rsplit_once(": ")?;
            let (at, len) = bytes.trim().split_once('+')?;
            Some(Gap { place: place.trim().to_string(), at: at.parse().ok()?, len: len.parse().ok().filter(|l| *l > 0)? })
        })
        .collect()
}

/// Writes the side file beside an image, or takes away an old one when nothing is missing.
pub fn keep_beside(image: &Path, gaps: &[Gap]) -> std::io::Result<()> {
    let side = side_file(image);
    if gaps.is_empty() {
        return match std::fs::remove_file(&side) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    std::fs::write(side, to_text(gaps))
}

/// The gaps kept beside an image, if it has a side file.
pub fn read_beside(image: &Path) -> Option<Vec<Gap>> {
    let text = std::fs::read_to_string(side_file(image)).ok()?;
    Some(from_text(&text)).filter(|gaps| !gaps.is_empty())
}

/// What the gaps hit.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// Damaged files and folders, by their paths on the disk.
    pub files: Vec<String>,
    /// The file system's own parts that are hit: "the root block", "the bitmap".
    pub parts: Vec<String>,
    /// Gaps in nothing the file system lists: free space, or a header that can't be read any more.
    pub loose: usize,
    /// Whether the file system says where its files are at all; if not, nothing can be said about them.
    pub known: bool,
    /// The folders (by their entries' keys) that hold something damaged, however deep.
    holding: BTreeSet<Key>,
}

/// An entry, told apart from the others of its disk.
type Key = (String, u64, u64, bool);

fn key(entry: &Entry) -> Key {
    (entry.name.clone(), entry.location, entry.extra, entry.is_dir)
}

/// The most entries looked at, so a damaged disk whose folders loop still ends.
const MOST_ENTRIES: usize = 20_000;

/// Finds what each gap hits: every file and folder the volume lists, and its own parts.
pub fn report(volume: &dyn Volume, gaps: &[Gap]) -> Report {
    let mut report = Report::default();
    let mut used = vec![false; gaps.len()];
    for (name, extents) in volume.structure() {
        report.known = true;
        let mut hit = false;
        for (i, gap) in gaps.iter().enumerate() {
            if extents.iter().any(|e| gap.overlaps(*e)) {
                used[i] = true;
                hit = true;
            }
        }
        if hit {
            report.parts.push(name);
        }
    }
    let mut seen = 0;
    walk(volume, None, "", 0, gaps, &mut used, &mut report, &mut seen);
    report.loose = used.iter().filter(|u| !**u).count();
    report
}

#[allow(clippy::too_many_arguments)]
fn walk(volume: &dyn Volume, dir: Option<&Entry>, prefix: &str, depth: usize, gaps: &[Gap], used: &mut [bool], report: &mut Report, seen: &mut usize) -> bool {
    let Ok(entries) = volume.list(dir) else { return false };
    let mut any = false;
    for entry in entries {
        *seen += 1;
        if *seen > MOST_ENTRIES {
            break;
        }
        let path = format!("{prefix}{}", entry.name);
        let mut damaged = false;
        if let Some(extents) = volume.extents(&entry) {
            report.known = true;
            for (i, gap) in gaps.iter().enumerate() {
                if extents.iter().any(|e| gap.overlaps(*e)) {
                    used[i] = true;
                    damaged = true;
                }
            }
        }
        if damaged {
            report.files.push(if entry.is_dir { format!("{path}/") } else { path.clone() });
        }
        let inside = entry.is_dir && depth < 32 && walk(volume, Some(&entry), &format!("{path}/"), depth + 1, gaps, used, report, seen);
        if inside {
            report.holding.insert(key(&entry));
        }
        any |= damaged || inside;
    }
    any
}

/// A list of names, shortened past twelve.
fn list(names: &[String]) -> String {
    if names.len() > 12 { crate::i18n::tf!("{} and {} more", names[..12].join(", "), names.len() - 12) } else { names.join(", ") }
}

/// The sentence that says what's damaged: "2 sectors missing: these files are damaged: …".
pub fn summary(report: &Report, gaps: &[Gap]) -> String {
    let count = gaps.len();
    let mut said = if count == 1 { crate::i18n::tr("1 sector missing").to_string() } else { crate::i18n::tf!("{count} sectors missing") };
    if !report.known {
        said += crate::i18n::tr(": this disk's files can't be told apart by sector, so which are damaged isn't known.");
        return said;
    }
    match report.files.len() {
        0 => said += crate::i18n::tr(": no file is damaged."),
        1 => said += &crate::i18n::tf!(": this file is damaged: {}.", report.files[0]),
        _ => said += &crate::i18n::tf!(": these files are damaged: {}.", list(&report.files)),
    }
    if !report.parts.is_empty() {
        said += &crate::i18n::tf!(" The disk's own {} {} hit, so files may be missing from the list or wrong.", report.parts.join(", "), if report.parts.len() == 1 { "is" } else { "are" });
    }
    if report.loose > 0 && !report.files.is_empty() {
        said += &crate::i18n::tf!(" {} more in no file listed (free space, or a file's header that's lost).", report.loose);
    } else if report.loose > 0 && report.parts.is_empty() {
        said += crate::i18n::tr(" They're in no file listed: free space, or a file's header that's lost.");
    }
    said
}

/// A volume whose image has sectors missing: everything as the volume inside says, with the damage said in its
/// notes and each damaged file marked.
pub struct Damaged {
    inner: Box<dyn Volume>,
    gaps: Vec<Gap>,
    report: Report,
    /// What each entry's mark says, worked out once each, as the browser asks every frame.
    marks: Mutex<HashMap<Key, Option<String>>>,
}

/// Wraps a volume in the damage its gaps do; with no gaps, it's the volume as it was.
pub fn wrap(inner: Box<dyn Volume>, gaps: Vec<Gap>) -> Box<dyn Volume> {
    if gaps.is_empty() {
        return inner;
    }
    let report = report(&*inner, &gaps);
    // A file system that can't say where its files are has nothing to mark; the image's own notes say what's missing.
    if !report.known {
        return inner;
    }
    Box::new(Damaged { inner, gaps, report, marks: Mutex::new(HashMap::new()) })
}

impl Damaged {
    fn mark(&self, entry: &Entry) -> Option<String> {
        let hit: Vec<&Gap> = match self.inner.extents(entry) {
            Some(extents) => self.gaps.iter().filter(|gap| extents.iter().any(|e| gap.overlaps(*e))).collect(),
            None => Vec::new(),
        };
        if !hit.is_empty() {
            let places: Vec<String> = hit.iter().map(|g| g.place.clone()).collect();
            let bytes: u64 = hit.iter().map(|g| g.len).sum();
            return Some(if entry.is_dir {
                crate::i18n::tf!("Damaged: this folder's own sectors couldn't all be read ({}), so it may not list everything it held.", list(&places))
            } else {
                crate::i18n::tf!("Damaged: {} couldn't be read, so {bytes} bytes of it are zeros or lost.", list(&places))
            });
        }
        self.report.holding.contains(&key(entry)).then(|| crate::i18n::tr("Holds damaged files.").to_string())
    }
}

impl Volume for Damaged {
    fn describe(&self) -> String {
        self.inner.describe()
    }

    fn list(&self, dir: Option<&Entry>) -> Result<Vec<Entry>, String> {
        self.inner.list(dir)
    }

    fn read(&self, entry: &Entry) -> Result<Vec<u8>, String> {
        self.inner.read(entry)
    }

    fn label(&self) -> Option<String> {
        self.inner.label()
    }

    fn notes(&self) -> Vec<String> {
        let mut notes = vec![summary(&self.report, &self.gaps)];
        notes.extend(self.inner.notes());
        notes
    }

    fn text_preset(&self, entry: &Entry) -> Option<&'static str> {
        self.inner.text_preset(entry)
    }

    fn info(&self) -> Vec<InfoSection> {
        let mut info = self.inner.info();
        let mut rows = vec![(crate::i18n::tr("Sectors missing").to_string(), list(&self.gaps.iter().map(|g| g.place.clone()).collect::<Vec<_>>()))];
        if !self.report.files.is_empty() {
            rows.push((crate::i18n::tr("Damaged files").to_string(), list(&self.report.files)));
        }
        if !self.report.parts.is_empty() {
            rows.push((crate::i18n::tr("Damaged parts of the disk").to_string(), self.report.parts.join(", ")));
        }
        info.push(InfoSection { title: crate::i18n::tr("Damage").into(), rows });
        info
    }

    fn reading_bytes(&self, entry: &Entry, bytes: Vec<u8>) -> Vec<u8> {
        self.inner.reading_bytes(entry, bytes)
    }

    fn tape_blocks(&self, entry: &Entry) -> Option<(usize, usize)> {
        self.inner.tape_blocks(entry)
    }

    fn picture(&self) -> Option<Vec<u8>> {
        self.inner.picture()
    }

    fn extents(&self, entry: &Entry) -> Option<Vec<(u64, u64)>> {
        self.inner.extents(entry)
    }

    fn structure(&self) -> Vec<(String, Vec<(u64, u64)>)> {
        self.inner.structure()
    }

    fn damage(&self, entry: &Entry) -> Option<String> {
        let mut marks = self.marks.lock().ok()?;
        marks.entry(key(entry)).or_insert_with(|| self.mark(entry)).clone()
    }
}

/// What a Greaseweazle read's sector map shows: the tracks it read, how many sectors each has, and the ones it
/// couldn't read. `gw read` with a format prints it at the end, as
///
/// ```text
/// Cyl-> 0         1
/// H. S: 0123456789012
/// 0. 0: ......X......
/// ```
///
/// a column a cylinder (its tens above its units, a space where the tens are as before), a row each side and sector,
/// "." for a sector read and "X" for one that wasn't.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GwMap {
    pub sectors: std::collections::BTreeMap<(u32, u32), usize>,
    pub missing: Vec<(u32, u32, usize)>,
}

/// The sector map in what `gw read` printed, if it printed one.
pub fn gw_map(text: &str) -> Option<GwMap> {
    let lines: Vec<&str> = text.lines().map(|l| l.trim_end_matches('\r')).collect();
    let at = lines.iter().rposition(|l| l.starts_with("Cyl-> "))?;
    let units = lines.get(at + 1)?.strip_prefix("H. S: ")?;
    let tens: Vec<char> = lines[at]["Cyl-> ".len()..].chars().collect();
    let mut cylinders = Vec::new();
    let mut ten = 0;
    for (i, unit) in units.chars().enumerate() {
        if let Some(digit) = tens.get(i).and_then(|c| c.to_digit(10)) {
            ten = digit;
        }
        cylinders.push(ten * 10 + unit.to_digit(10)?);
    }
    let mut map = GwMap::default();
    for line in &lines[at + 2..] {
        let Some((place, row)) = line.split_once(": ") else { break };
        let Some((head, sector)) = place.split_once('.') else { break };
        let (Ok(head), Ok(sector)) = (head.trim().parse::<u32>(), sector.trim().parse::<usize>()) else { break };
        for (column, mark) in row.chars().enumerate() {
            let Some(&cylinder) = cylinders.get(column) else { break };
            match mark {
                '.' | 'X' => {
                    let count = map.sectors.entry((cylinder, head)).or_default();
                    *count = (*count).max(sector + 1);
                    if mark == 'X' {
                        map.missing.push((cylinder, head, sector));
                    }
                }
                _ => {}
            }
        }
    }
    (!map.sectors.is_empty()).then_some(map)
}

/// Where a read's missing sectors are in the image `gw` wrote: its tracks in order from cylinder 0, each
/// cylinder's sides in turn, each track as many sectors as the map gives it (or the one before it on that side, for
/// a track that wasn't read). The sector size is the one that makes the map's disk the image's length, else
/// `size`. `first` is the number the disk gives its first sector on a track.
pub fn gw_gaps(map: &GwMap, image_len: u64, size: u64, first: u32) -> Vec<Gap> {
    let heads: BTreeSet<u32> = map.sectors.keys().map(|(_, h)| *h).collect();
    let last = map.sectors.keys().map(|(c, _)| *c).max().unwrap_or(0);
    let mut counts: HashMap<(u32, u32), u64> = HashMap::new();
    let mut before: HashMap<u32, u64> = HashMap::new();
    let mut total = 0;
    for cylinder in 0..=last {
        for head in &heads {
            let count = map.sectors.get(&(cylinder, *head)).map(|n| *n as u64).or_else(|| before.get(head).copied()).or_else(|| map.sectors.values().max().map(|n| *n as u64)).unwrap_or(0);
            before.insert(*head, count);
            counts.insert((cylinder, *head), count);
            total += count;
        }
    }
    let size = [128u64, 256, 512, 1024, 2048, 4096].into_iter().find(|s| total * s == image_len).unwrap_or(size);
    let one_side = heads.len() == 1;
    let mut gaps = Vec::new();
    for &(cylinder, head, sector) in &map.missing {
        let mut at = 0;
        for c in 0..=cylinder {
            for h in &heads {
                if (c, *h) == (cylinder, head) {
                    break;
                }
                at += counts.get(&(c, *h)).copied().unwrap_or(0);
            }
        }
        let number = first + sector as u32;
        let place = if one_side { crate::i18n::tf!("track {cylinder} sector {number}") } else { crate::i18n::tf!("track {cylinder} side {head} sector {number}") };
        gaps.push(Gap { place, at: (at + sector as u64) * size, len: size });
    }
    gaps
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_side_file_reads_back_what_was_written() {
        let gaps = vec![Gap { place: "track 1 side 0 sector 3".into(), at: 12800, len: 512 }, Gap { place: "track 40 side 1 sector 10".into(), at: 456_192, len: 512 }];
        let text = to_text(&gaps);
        assert!(text.starts_with('#'));
        assert_eq!(from_text(&text), gaps);
        assert!(from_text("nonsense\n: 1+\nx: 5+0\n").is_empty());
    }

    #[test]
    fn gw_s_sector_map_gives_the_places_and_bytes_of_the_sectors_it_couldnt_read() {
        let mut text = String::from("Reading c=0-11:h=0-1 revs=3\nT0.0: Amiga (11/11 sectors)\nCyl-> 0         1 \nH. S: 012345678901\n");
        for head in 0..2 {
            for sector in 0..11 {
                let row: String = (0..12).map(|c| if (c, head, sector) == (10, 1, 4) || (c, head, sector) == (1, 0, 0) { 'X' } else { '.' }).collect();
                text.push_str(&format!("{head}.{sector:2}: {row}\n"));
            }
        }
        text.push_str("Found 262 sectors of 264 (99%)\n");
        let map = gw_map(&text).unwrap();
        assert_eq!(map.sectors.len(), 24);
        assert_eq!(map.missing, [(1, 0, 0), (10, 1, 4)]);
        // A whole ADF was written: the size is the ADF's, whatever the map covers.
        let gaps = gw_gaps(&map, 901_120, 512, 0);
        assert_eq!(gaps[0], Gap { place: "track 1 side 0 sector 0".into(), at: 22 * 512, len: 512 });
        assert_eq!(gaps[1], Gap { place: "track 10 side 1 sector 4".into(), at: (21 * 11 + 4) * 512, len: 512 });
        // The size comes from the image when the map covers it: 24 tracks of 11 sectors of 256 bytes.
        assert_eq!(gw_gaps(&map, 24 * 11 * 256, 512, 0)[0].len, 256);
        assert!(gw_map("Reading c=0-79:h=0-1\nT0.0: Raw Flux (1 flux samples)\n").is_none());
    }

    #[test]
    fn a_commodore_map_has_fewer_sectors_on_the_inner_tracks() {
        // Tracks 1 to 35 of a 1541 disk, as cylinders 0 to 34, one side: 21 sectors to track 17, then 19, 18, 17.
        let per = |t: u32| -> u32 { match t + 1 {
            1..=17 => 21,
            18..=24 => 19,
            25..=30 => 18,
            _ => 17,
        } };
        let tens: String = (0..35u32).map(|c| if c % 10 == 0 { char::from_digit(c / 10, 10).unwrap() } else { ' ' }).collect();
        let units: String = (0..35u32).map(|c| char::from_digit(c % 10, 10).unwrap()).collect();
        let mut text = format!("Cyl-> {tens}\nH. S: {units}\n");
        for sector in 0..21 {
            let row: String = (0..35).map(|c| if sector >= per(c) { ' ' } else if (c, sector) == (30, 2) { 'X' } else { '.' }).collect();
            text.push_str(&format!("0.{sector:2}: {row}\n"));
        }
        let map = gw_map(&text).unwrap();
        let gaps = gw_gaps(&map, 174_848, 256, 0);
        let before: u64 = (0..30).map(|c| u64::from(per(c))).sum();
        assert_eq!(gaps, [Gap { place: "track 30 sector 2".into(), at: (before + 2) * 256, len: 256 }]);
    }

    /// Every file of a volume, with its path, however deep.
    fn files(volume: &dyn Volume, dir: Option<&Entry>, prefix: &str, out: &mut Vec<(String, Entry)>) {
        for entry in volume.list(dir).unwrap_or_default() {
            let path = format!("{prefix}{}", entry.name);
            if entry.is_dir {
                files(volume, Some(&entry), &format!("{path}/"), out);
            } else {
                out.push((path, entry));
            }
        }
    }

    /// On each file system that says where its files are, each file's sectors are its own: spoiling the first of
    /// them changes the file as read, and a gap in the first or the last names that file and no other.
    #[test]
    fn each_file_system_says_which_sectors_each_file_uses() {
        use super::super::write::{Addition, Blank, writer};
        let text: Vec<u8> = (0..3000u32).map(|n| b"The quick brown fox. "[n as usize % 21]).collect();
        let small = b"HELLO".to_vec();
        for blank in [Blank::AmigaDd, Blank::AmigaDdFfs, Blank::PcFloppy720, Blank::AtariSt720, Blank::D64, Blank::D81, Blank::Plus3] {
            let name = format!("disk.{}", blank.ending());
            let mut disk = writer(&name, blank.make("DAMAGE")).unwrap();
            disk.add(None, &Addition { name: "LONG".into(), bytes: text.clone(), ..Default::default() }).unwrap();
            disk.add(None, &Addition { name: "SHORT".into(), bytes: small.clone(), ..Default::default() }).unwrap();
            if disk.has_folders() {
                disk.make_folder(None, "Inner").unwrap();
                let inner = super::super::write::tests::entry(&*super::super::write::tests::reopened(&*disk, &name), None, "Inner");
                disk.add(Some(&inner), &Addition { name: "DEEP".into(), bytes: text[..1200].to_vec(), ..Default::default() }).unwrap();
            }
            let bytes = disk.bytes().to_vec();
            let volume = super::super::open(std::sync::Arc::new(bytes.clone()), &name).unwrap();
            let mut all = Vec::new();
            files(&*volume, None, "", &mut all);
            assert!(all.len() >= 2, "{name}: {all:?}");
            assert!(!volume.structure().is_empty(), "{name}");
            for (path, entry) in &all {
                let extents = volume.extents(entry).unwrap_or_else(|| panic!("{name}: {path} has no extents"));
                assert!(!extents.is_empty(), "{name}: {path}");
                for (at, len) in [extents[0], *extents.last().unwrap()] {
                    let gap = Gap { place: "there".into(), at, len };
                    let report = report(&*volume, std::slice::from_ref(&gap));
                    assert_eq!(report.files.as_slice(), std::slice::from_ref(path), "{name}: {path}");
                }
                // The first of them (a header, or the start of the data) is spoilt.
                let (at, len) = extents[0];
                // The bytes really are the file's: a +3 disk's are counted in its plain sectors, not the DSK's.
                let spoilt = if blank == Blank::Plus3 {
                    let layout = crate::greaseweazle_dsk::layout("zx.3dos.ss40").unwrap();
                    let mut flat = crate::greaseweazle_dsk::to_sectors(&bytes, layout).unwrap();
                    flat[at as usize..(at + len) as usize].fill(0xA5);
                    crate::greaseweazle_dsk::from_sectors(&flat, layout).unwrap()
                } else {
                    let mut copy = bytes.clone();
                    copy[at as usize..(at + len) as usize].fill(0xA5);
                    copy
                };
                let again = super::super::open(std::sync::Arc::new(spoilt), &name).unwrap();
                let mut found = Vec::new();
                files(&*again, None, "", &mut found);
                let before = volume.read(entry).unwrap();
                let after = found.iter().find(|(p, _)| p == path).map(|(_, e)| again.read(e));
                assert!(!matches!(after, Some(Ok(ref b)) if *b == before), "{name}: spoiling {path}'s first sector didn't change it");
            }
        }
    }

    /// A volume of two files and a folder, each on its own sectors, to see the report and the marks.
    struct Little;
    impl Volume for Little {
        fn describe(&self) -> String {
            "little".into()
        }
        fn list(&self, dir: Option<&Entry>) -> Result<Vec<Entry>, String> {
            Ok(match dir {
                None => vec![Entry::dir("Games".into(), 3, 0), Entry::file("A".into(), 10, 1), Entry::file("B".into(), 10, 2)],
                Some(_) => vec![Entry::file("C".into(), 10, 4)],
            })
        }
        fn read(&self, _: &Entry) -> Result<Vec<u8>, String> {
            Ok(Vec::new())
        }
        fn extents(&self, entry: &Entry) -> Option<Vec<(u64, u64)>> {
            Some(vec![(entry.location * 512, 512)])
        }
        fn structure(&self) -> Vec<(String, Vec<(u64, u64)>)> {
            vec![("root".into(), vec![(0, 512)])]
        }
    }

    #[test]
    fn damaged_files_are_said_and_marked_and_their_folders_too() {
        let gaps = vec![Gap { place: "sector 2".into(), at: 1024, len: 512 }, Gap { place: "sector 4".into(), at: 2048, len: 512 }, Gap { place: "sector 9".into(), at: 9 * 512, len: 512 }];
        let volume = wrap(Box::new(Little), gaps);
        assert_eq!(volume.notes()[0], "3 sectors missing: these files are damaged: Games/C, B. 1 more in no file listed (free space, or a file's header that's lost).");
        let top = volume.list(None).unwrap();
        assert_eq!(volume.damage(&top[0]).as_deref(), Some("Holds damaged files."));
        assert_eq!(volume.damage(&top[1]), None);
        assert_eq!(volume.damage(&top[2]).as_deref(), Some("Damaged: sector 2 couldn't be read, so 512 bytes of it are zeros or lost."));
        let root_hit = wrap(Box::new(Little), vec![Gap { place: "sector 0".into(), at: 0, len: 512 }]);
        assert_eq!(root_hit.notes()[0], "1 sector missing: no file is damaged. The disk's own root is hit, so files may be missing from the list or wrong.");
        // Nothing missing: the volume as it was.
        assert!(wrap(Box::new(Little), Vec::new()).notes().is_empty());
    }
}
