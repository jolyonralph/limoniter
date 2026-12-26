//! ZIP archives, from PKWARE's APPNOTE: the central directory at the end gives every file's name, sizes and where
//! its local header is. Stored and deflated files can be read; others are listed and say why they can't be.
//! Folders are worked out from the names, as many archives don't list them.

use super::riscos::{self, Filed};
use super::{Entry, Source, Volume, tidy_name};
use crate::charset;
use std::sync::Arc;

struct Member {
    path: String,
    method: u16,
    compressed: u64,
    size: u64,
    header: u64,
    encrypted: bool,
    detail: String,
    crc: u32,
    acorn: Option<Filed>,
}

pub struct Zip {
    source: Arc<dyn Source>,
    members: Vec<Member>,
    zip64: bool,
}

/// Unpacks a shrunk file (method 1), PKZIP's first way and still used for small files in 1991, from PKWARE's APPNOTE: LZW
/// with codes of 9 to 13 bits, where code 256 then 1 makes them a bit longer, and 256 then 2 takes out the strings nothing
/// else is made from, whose codes are used again. None if it isn't right.
fn unshrink(data: &[u8], size: usize) -> Option<Vec<u8>> {
    const FREE: u16 = u16::MAX;
    let mut bits = Bits { data, at: 0 };
    let mut width = 9;
    let mut before = [FREE; 8192];
    let mut last = [0u8; 8192];
    let mut out = Vec::with_capacity(size.min(1 << 24));
    let mut previous: Option<(u16, u8)> = None;
    let mut next = 257usize;
    let mut string = Vec::new();
    while out.len() < size {
        let code = bits.take(width)? as u16;
        if code == 256 {
            match bits.take(width)? {
                1 if width < 13 => width += 1,
                2 => {
                    let mut needed = [false; 8192];
                    for b in before[257..].iter().filter(|b| **b != FREE) {
                        needed[usize::from(*b)] = true;
                    }
                    for (code, needed) in needed.iter().enumerate().skip(257) {
                        if !needed {
                            before[code] = FREE;
                        }
                    }
                    next = 257;
                }
                _ => return None,
            }
            continue;
        }
        // A code not made yet is the one about to be: the last string with its own first letter after it.
        string.clear();
        let mut at = code;
        if code > 256 && before[usize::from(code)] == FREE {
            let (last_code, first) = previous?;
            string.push(first);
            at = last_code;
        }
        while at > 256 {
            if string.len() > 8192 || before[usize::from(at)] == FREE {
                return None;
            }
            string.push(last[usize::from(at)]);
            at = before[usize::from(at)];
        }
        let first = at as u8;
        string.push(first);
        out.extend(string.iter().rev());
        if let Some((last_code, _)) = previous {
            while next < 8192 && before[next] != FREE {
                next += 1;
            }
            if next < 8192 {
                before[next] = last_code;
                last[next] = first;
            }
        }
        previous = Some((code, first));
    }
    (out.len() == size).then_some(out)
}

/// Unpacks an imploded file (method 6), the usual one until Deflate came in 1993, from PKWARE's APPNOTE. The flags say
/// how far back copies reach and whether letters have a code of their own. None if it isn't right.
fn explode(data: &[u8], flags: u16, size: usize) -> Option<Vec<u8>> {
    let (far, letters_coded) = (if flags & 2 != 0 { 7 } else { 6 }, flags & 4 != 0);
    let mut bits = Bits { data, at: 0 };
    let letters = if letters_coded { Some(shannon_fano(&mut bits, 256)?) } else { None };
    let lengths = shannon_fano(&mut bits, 64)?;
    let distances = shannon_fano(&mut bits, 64)?;
    let shortest = if letters_coded { 3 } else { 2 };
    let mut out = Vec::with_capacity(size.min(1 << 24));
    while out.len() < size {
        if bits.take(1)? == 1 {
            out.push(match &letters {
                Some(codes) => bits.coded(codes)?,
                None => bits.take(8)? as u8,
            });
            continue;
        }
        let near = bits.take(far)?;
        let back = (usize::from(bits.coded(&distances)?) << far | near) + 1;
        let mut length = usize::from(bits.coded(&lengths)?);
        if length == 63 {
            length += bits.take(8)?;
        }
        for _ in 0..(length + shortest).min(size - out.len()) {
            // Before the file's start there are zeros.
            out.push(out.len().checked_sub(back).map_or(0, |from| out[from]));
        }
    }
    Some(out)
}

/// Bits from the bottom of each byte up.
struct Bits<'a> {
    data: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    fn take(&mut self, count: usize) -> Option<usize> {
        let mut value = 0;
        for i in 0..count {
            value |= usize::from(self.data.get(self.at / 8)? >> (self.at % 8) & 1) << i;
            self.at += 1;
        }
        Some(value)
    }

    /// The value whose code comes next. The codes are (length, code, value), a code's first bit its highest.
    fn coded(&mut self, codes: &std::collections::HashMap<(u8, u16), u8>) -> Option<u8> {
        let mut code = 0;
        for length in 1..=16 {
            code = code << 1 | self.take(1)? as u16;
            if let Some(value) = codes.get(&(length, code)) {
                return Some(*value);
            }
        }
        None
    }
}

/// The Shannon-Fano codes of an imploded file, kept as runs of lengths: each value by its code's length and bits.
fn shannon_fano(bits: &mut Bits, count: usize) -> Option<std::collections::HashMap<(u8, u16), u8>> {
    let mut lengths = Vec::with_capacity(count);
    for _ in 0..=bits.take(8)? {
        let length = bits.take(4)? as u8 + 1;
        lengths.extend(std::iter::repeat_n(length, bits.take(4)? + 1));
    }
    if lengths.len() != count {
        return None;
    }
    let mut order: Vec<usize> = (0..count).collect();
    order.sort_by_key(|value| lengths[*value]);
    // Codes are given out from the longest, each starting on from the last in the top of 16 bits.
    let (mut code, mut step) = (0u16, 0u16);
    let mut codes = std::collections::HashMap::new();
    for value in order.into_iter().rev() {
        code = code.wrapping_add(step);
        step = 1 << (16 - lengths[value]);
        codes.insert((lengths[value], code >> (16 - lengths[value])), value as u8);
    }
    Some(codes)
}

impl Zip {
    pub fn open(source: Arc<dyn Source>) -> Result<Self, String> {
        let len = source.len();
        let tail_len = len.min(65_536 + 22);
        let tail = source.read_vec(len - tail_len, tail_len as usize)?;
        let end = (0..tail.len().saturating_sub(21)).rev().find(|&i| tail[i..i + 4] == *b"PK\x05\x06").ok_or(crate::i18n::tr("This ZIP archive has no central directory at its end."))?;
        let record = &tail[end..];
        let word = |b: &[u8], at: usize| u64::from(u16::from_le_bytes([b[at], b[at + 1]]));
        let long = |b: &[u8], at: usize| u64::from(u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]));
        let mut count = word(record, 10);
        let mut size = long(record, 12);
        let mut start = long(record, 16);
        let mut zip64 = false;
        // A ZIP64 archive's real numbers are in its own end record, found by the locator just before.
        if (count == 0xFFFF || start == 0xFFFF_FFFF) && end >= 20 && tail[end - 20..end - 16] == *b"PK\x06\x07" {
            let at = u64::from_le_bytes(tail[end - 12..end - 4].try_into().unwrap_or([0; 8]));
            let big = source.read_vec(at, 56)?;
            if big[..4] == *b"PK\x06\x06" {
                let quad = |at: usize| u64::from_le_bytes(big[at..at + 8].try_into().unwrap_or([0; 8]));
                (count, size, start) = (quad(32), quad(40), quad(48));
                zip64 = true;
            }
        }
        if start + size > len || size > 256 * 1024 * 1024 {
            return Err(crate::i18n::tr("This ZIP archive's directory isn't where it says it is.").into());
        }
        let directory = source.read_vec(start, size as usize)?;
        let dos = charset::known("cp437");
        let mut members = Vec::new();
        let mut at = 0;
        while members.len() < count as usize && at + 46 <= directory.len() && directory[at..at + 4] == *b"PK\x01\x02" {
            let d = &directory[at..];
            let (flags, method) = (word(d, 8), word(d, 10) as u16);
            let (name_len, extra_len, comment_len) = (word(d, 28) as usize, word(d, 30) as usize, word(d, 32) as usize);
            let Some(raw_name) = d.get(46..46 + name_len) else {
                break;
            };
            // Names are UTF-8 when the archive says so, and otherwise the DOS set.
            let path = if flags & 0x800 != 0 { String::from_utf8_lossy(raw_name).into_owned() } else { raw_name.iter().map(|b| crate::ansi_art::glyph(dos, *b)).collect() };
            let (mut compressed, mut size, mut header) = (long(d, 20), long(d, 24), long(d, 42));
            let mut acorn = None;
            if let Some(extra) = d.get(46 + name_len..46 + name_len + extra_len) {
                let mut e = 0;
                while e + 4 <= extra.len() {
                    let (id, n) = (word(extra, e), word(extra, e + 2) as usize);
                    if id == 1 {
                        let mut field = extra.get(e + 4..e + 4 + n).unwrap_or(&[]).as_chunks::<8>().0.iter().map(|c| u64::from_le_bytes(*c));
                        if size == 0xFFFF_FFFF {
                            size = field.next().unwrap_or(size);
                        }
                        if compressed == 0xFFFF_FFFF {
                            compressed = field.next().unwrap_or(compressed);
                        }
                        if header == 0xFFFF_FFFF {
                            header = field.next().unwrap_or(header);
                        }
                    }
                    // An archive made on RISC OS keeps each file's load and execution addresses: field "AC", which
                    // starts ARC0 (the Acorn extra field in Info-ZIP's list).
                    if id == 0x4341
                        && let Some(field) = extra.get(e + 4..e + 4 + n)
                        && field.starts_with(b"ARC0")
                        && n >= 12
                    {
                        acorn = Some(Filed { load: long(field, 4) as u32, exec: long(field, 8) as u32 });
                    }
                    e += 4 + n;
                }
            }
            let (time, date) = (word(d, 12), word(d, 14));
            let detail = format!("{}-{:02}-{:02} {:02}:{:02}", 1980 + (date >> 9), (date >> 5) & 0xF, date & 0x1F, time >> 11, (time >> 5) & 0x3F);
            members.push(Member { path: path.replace('\\', "/"), method, compressed, size, header, encrypted: flags & 1 != 0, detail, crc: long(d, 16) as u32, acorn });
            at += 46 + name_len + extra_len + comment_len;
        }
        Ok(Self { source, members, zip64 })
    }
}

impl Zip {
    /// Every member as the central directory lists it, folders' own entries (names ending in a slash) included.
    pub fn rows(&self) -> Vec<super::ArchiveRow> {
        let method = |m: &Member| match m.method {
            0 => "Stored".to_string(),
            8 => "Deflated".to_string(),
            1 => "Shrunk".to_string(),
            6 => "Imploded".to_string(),
            9 => "Deflate64".to_string(),
            12 => "BZip2".to_string(),
            14 => "LZMA".to_string(),
            93 => "Zstandard".to_string(),
            95 => "XZ".to_string(),
            99 => "AES".to_string(),
            other => format!("Method {other}"),
        };
        self.members.iter().map(|m| super::ArchiveRow { path: m.path.clone(), size: m.size, packed: m.compressed, method: method(m), date: m.detail.clone(), encrypted: m.encrypted, crc: Some(m.crc) }).collect()
    }

    pub fn is_zip64(&self) -> bool {
        self.zip64
    }
}

impl Volume for Zip {
    fn describe(&self) -> String {
        crate::i18n::tf!("ZIP archive{} \u{B7} {} file(s)", if self.zip64 { " (ZIP64)" } else { "" }, self.members.iter().filter(|m| !m.path.ends_with('/')).count())
    }

    /// A folder is the members whose path starts with its own; the folders inside it come from the paths too.
    fn list(&self, dir: Option<&Entry>) -> Result<Vec<Entry>, String> {
        let prefix = dir.map_or(String::new(), |d| format!("{}/", self.folder_path(d)));
        let mut folders: Vec<String> = Vec::new();
        let mut files = Vec::new();
        for (index, member) in self.members.iter().enumerate() {
            let Some(rest) = member.path.strip_prefix(&prefix) else {
                continue;
            };
            match rest.split_once('/') {
                Some((folder, _)) if !folder.is_empty() => {
                    if !folders.iter().any(|f| f == folder) {
                        folders.push(folder.to_string());
                    }
                }
                None if !rest.is_empty() => {
                    let mut entry = Entry::file(tidy_name(rest), member.size, index as u64);
                    entry.kind = match (member.encrypted, member.method) {
                        (true, _) => "Encrypted".into(),
                        (_, 0) => "Stored".into(),
                        (_, 8) => "Deflated".into(),
                        (_, 1) => "Shrunk".into(),
                        (_, other) => format!("Method {other}"),
                    };
                    entry.detail = member.detail.clone();
                    entry.acorn = member.acorn;
                    // A RISC OS file's type says what it is, as its name has no ending.
                    if let Some(kind) = member.acorn.and_then(Filed::kind) {
                        let (named, ending) = riscos::file_type(kind);
                        entry.kind = named;
                        if let Some(ending) = ending {
                            entry.open_name = format!("{}.{ending}", entry.name);
                        }
                    } else if let Some(name) = riscos::open_name(&entry.name) {
                        entry.open_name = name;
                    }
                    files.push(entry);
                }
                _ => {}
            }
        }
        let mut out: Vec<Entry> = folders
            .into_iter()
            .map(|folder| {
                let mut entry = Entry::dir(tidy_name(&folder), 0, 0);
                entry.open_name = format!("{prefix}{folder}");
                entry
            })
            .collect();
        out.extend(files);
        Ok(out)
    }

    fn read(&self, entry: &Entry) -> Result<Vec<u8>, String> {
        let member = self.members.get(entry.location as usize).ok_or(crate::i18n::tr("That file isn't in the archive."))?;
        if member.encrypted {
            return Err(crate::i18n::tr("This file is encrypted, and Limoniter doesn't take passwords.").into());
        }
        if member.size > super::MOST_FILE_BYTES || member.compressed > super::MOST_FILE_BYTES {
            return Err(crate::i18n::tr("This file is larger than the 1 GB that can be opened.").into());
        }
        let local = self.source.read_vec(member.header, 30)?;
        if local[..4] != *b"PK\x03\x04" {
            return Err(crate::i18n::tr("The archive's directory points somewhere that isn't a file.").into());
        }
        let skip = 30 + u64::from(u16::from_le_bytes([local[26], local[27]])) + u64::from(u16::from_le_bytes([local[28], local[29]]));
        let data = self.source.read_vec(member.header + skip, member.compressed as usize)?;
        match member.method {
            0 => Ok(data),
            8 => {
                let out = miniz_oxide::inflate::decompress_to_vec_with_limit(&data, member.size as usize).map_err(|e| crate::i18n::tf!("The file couldn't be unpacked: {e:?}"))?;
                if out.len() as u64 != member.size {
                    return Err(crate::i18n::tr("The file unpacked to a different size than the archive says.").into());
                }
                Ok(out)
            }
            6 => explode(&data, u16::from_le_bytes([local[6], local[7]]), member.size as usize).ok_or_else(|| crate::i18n::tr("The file couldn't be unpacked: what's in the archive is damaged.").to_string()),
            1 => unshrink(&data, member.size as usize).ok_or_else(|| crate::i18n::tr("The file couldn't be unpacked: what's in the archive is damaged.").to_string()),
            other => Err(crate::i18n::tf!("This file is packed with method {other}; Limoniter reads stored, deflated, imploded and shrunk files.")),
        }
    }
}

impl Zip {
    /// The path of every file (not folder) in the archive.
    pub fn file_names(&self) -> Vec<String> {
        self.members.iter().filter(|m| !m.path.ends_with('/')).map(|m| m.path.clone()).collect()
    }

    /// One file's bytes, by its whole path in the archive ("xl/workbook.xml"), or None if it isn't there.
    pub fn read_path(&self, path: &str) -> Option<Result<Vec<u8>, String>> {
        let index = self.members.iter().position(|m| m.path == path)?;
        Some(self.read(&Entry::file(path.to_string(), self.members[index].size, index as u64)))
    }

    /// A folder entry keeps its whole path in its open name.
    fn folder_path(&self, entry: &Entry) -> String {
        entry.open_name.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{find, fixture, names, volume};
    use super::super::{Volume, open};
    use std::sync::Arc;

    #[test]
    fn a_zip_lists_its_folders_and_unpacks_its_files() {
        let zip = volume("nested.zip");
        let top = zip.list(None).unwrap();
        assert_eq!(names(&top), ["disks"]);
        let inside = zip.list(Some(find(&top, "disks"))).unwrap();
        let disk = zip.read(find(&inside, "test.d64")).unwrap();
        assert_eq!(disk, fixture("test.d64"), "it unpacks to the same bytes");
        // And what's in it opens in turn.
        let d64: Box<dyn Volume> = open(Arc::new(disk), "test.d64").unwrap();
        assert_eq!(names(&d64.list(None).unwrap()), ["HELLO", "NOTES"]);
    }

    #[test]
    fn shrunk_files_unpack() {
        // AAAAAA as A, AA and AAA: each code is the one about to be made.
        let pack = |codes: &[(usize, usize)]| {
            let mut out = vec![0u8; codes.iter().map(|c| c.1).sum::<usize>().div_ceil(8)];
            let mut at = 0;
            for (code, width) in codes {
                for i in 0..*width {
                    out[at / 8] |= ((code >> i & 1) as u8) << (at % 8);
                    at += 1;
                }
            }
            out
        };
        assert_eq!(super::unshrink(&pack(&[(65, 9), (257, 9), (258, 9)]), 6).unwrap(), b"AAAAAA");
        assert_eq!(super::unshrink(&pack(&[(65, 9), (300, 9), (300, 9)]), 40), None, "it ends too soon");
        // A long one, shrunk with the table as the unpacker has it, which is cleared when it's full.
        let text: Vec<u8> = (0..60_000u32).map(|i| (((i * i) >> 7) ^ (i / 11)) as u8 & 0x1F).collect();
        let mut table: std::collections::BTreeMap<usize, (usize, u8)> = std::collections::BTreeMap::new();
        // Strings by what they're made of; one made from a code just cleared is left out, as what it stands for may change.
        let mut made: std::collections::HashMap<(usize, u8), usize> = std::collections::HashMap::new();
        let mut next_free = 257;
        let (mut codes, mut width, mut at, mut previous, mut cleared) = (Vec::new(), 9, 0, None::<usize>, 0);
        while at < text.len() {
            let mut code = usize::from(text[at]);
            let first = text[at];
            at += 1;
            // What the unpacker adds for the code before, once this one has said its first letter, comes after this one.
            while let Some(longer) = text.get(at).and_then(|next| made.get(&(code, *next))) {
                code = *longer;
                at += 1;
            }
            while code >> width != 0 {
                codes.extend([(256, width), (1, width)]);
                width += 1;
            }
            codes.push((code, width));
            let free = (next_free..8192).find(|c| !table.contains_key(c));
            next_free = free.unwrap_or(8192);
            if let (Some(before), Some(free)) = (previous, free) {
                if before < 256 || table.contains_key(&before) {
                    made.insert((before, first), free);
                }
                table.insert(free, (before, first));
            }
            previous = Some(code);
            if free.is_none() {
                codes.extend([(256, width), (2, width)]);
                let needed: std::collections::HashSet<usize> = table.values().map(|v| v.0).collect();
                table.retain(|c, _| needed.contains(c));
                made.retain(|_, c| table.contains_key(c));
                next_free = 257;
                cleared += 1;
            }
        }
        assert!(cleared > 1 && width > 9);
        assert!(super::unshrink(&pack(&codes), text.len()).unwrap() == text);
    }

    #[test]
    fn imploded_files_unpack() {
        // Codes all of one length, so each is its value upside down: 8 bits for letters, 6 for lengths and distances.
        let mut bits: Vec<bool> = Vec::new();
        let low = |bits: &mut Vec<bool>, value: usize, n: usize| bits.extend((0..n).map(|i| value >> i & 1 != 0));
        let high = |bits: &mut Vec<bool>, value: usize, n: usize| bits.extend((0..n).rev().map(|i| value >> i & 1 != 0));
        low(&mut bits, 15, 8);
        (0..16).for_each(|_| low(&mut bits, 0xF7, 8));
        for _ in 0..2 {
            low(&mut bits, 3, 8);
            (0..4).for_each(|_| low(&mut bits, 0xF5, 8));
        }
        for letter in b"ab" {
            low(&mut bits, 1, 1);
            high(&mut bits, 255 - usize::from(*letter), 8);
        }
        // Two back, 3 + 63 + 10 long; then from before the start, 3 long.
        for (back, length, more) in [(1, 63, Some(10)), (200, 0, None)] {
            low(&mut bits, 0, 1);
            low(&mut bits, back & 127, 7);
            high(&mut bits, 63 - (back >> 7), 6);
            high(&mut bits, 63 - length, 6);
            if let Some(more) = more {
                low(&mut bits, more, 8);
            }
        }
        let data: Vec<u8> = bits.chunks(8).map(|byte| byte.iter().enumerate().map(|(i, on)| u8::from(*on) << i).sum()).collect();
        let wanted = ["ab".repeat(39).as_bytes(), &[0, 0, 0]].concat();
        assert_eq!(super::explode(&data, 6, 81), Some(wanted));
        assert_eq!(super::explode(&data[..20], 6, 81), None);
    }

    /// A zip made on RISC OS keeps a file's type in the Acorn field, and one made elsewhere may have it on the name.
    #[test]
    fn a_risc_os_zips_files_keep_their_types() {
        // Two stored files, no check sums: what `list` reads is in the central directory.
        let mut zip = Vec::new();
        let mut central = Vec::new();
        for (name, extra) in [("Prog", Some([0xFFFF_FB3Au32, 0x1234_5678])), ("Obey,feb", None)] {
            let field: Vec<u8> = extra.map(|[load, exec]| [b"AC\x14\0ARC0".as_slice(), &load.to_le_bytes(), &exec.to_le_bytes(), &[3, 0, 0, 0, 0, 0, 0, 0]].concat()).unwrap_or_default();
            let at = zip.len() as u32;
            let sizes = [0u8; 12];
            zip.extend([b"PK\x03\x04\x0a\0\0\0\0\0\0\0\0\0".as_slice(), &sizes, &(name.len() as u16).to_le_bytes(), &[0, 0], name.as_bytes()].concat());
            central.extend([b"PK\x01\x02\x0a\x0d\x0a\0\0\0\0\0\0\0\0\0".as_slice(), &sizes, &(name.len() as u16).to_le_bytes(), &(field.len() as u16).to_le_bytes(), &[0; 10], &at.to_le_bytes(), name.as_bytes(), &field].concat());
        }
        let start = zip.len() as u32;
        zip.extend(&central);
        zip.extend([b"PK\x05\x06\0\0\0\0\x02\0\x02\0".as_slice(), &(central.len() as u32).to_le_bytes(), &start.to_le_bytes(), &[0, 0]].concat());
        let files = open(Arc::new(zip), "t.zip").unwrap().list(None).unwrap();
        let prog = find(&files, "Prog");
        assert_eq!((prog.open_name.as_str(), prog.acorn.map(|a| (a.load, a.exec))), ("Prog.bbc", Some((0xFFFF_FB3A, 0x1234_5678))));
        assert_eq!(find(&files, "Obey,feb").open_name, "Obey.obey");
    }
}
