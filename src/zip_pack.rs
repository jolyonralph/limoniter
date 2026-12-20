//! A small ZIP writer, for the files that are zips underneath (DOCX and EPUB). Each file is deflated or, if asked,
//! stored as it is; names are UTF-8 and the dates are a fixed one so the same book always makes the same bytes.

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom, Write};

/// The DOS date 1 January 2026 (years count from 1980).
const DOS_DATE: u16 = (46 << 9) | (1 << 5) | 1;

struct Entry {
    name: String,
    crc: u32,
    packed: u32,
    size: u32,
    method: u16,
    offset: u32,
}

/// Deflated, or kept as it is: how a zip says which.
pub const DEFLATED: u16 = 8;
pub const STORED: u16 = 0;

/// A zip written as it's made, so that a big one is never all in memory.
pub struct Writer<W: Write> {
    out: W,
    at: u64,
    entries: Vec<Entry>,
}

#[derive(Default)]
pub struct Zip {
    writer: Writer<Vec<u8>>,
}

fn put16(out: &mut Vec<u8>, n: u16) {
    out.extend_from_slice(&n.to_le_bytes());
}

fn put32(out: &mut Vec<u8>, n: u32) {
    out.extend_from_slice(&n.to_le_bytes());
}

impl<W: Write + Default> Default for Writer<W> {
    fn default() -> Self {
        Writer::new(W::default())
    }
}

impl<W: Write> Writer<W> {
    pub fn new(out: W) -> Self {
        Writer { out, at: 0, entries: Vec::new() }
    }

    /// How long the file would be if it were finished now.
    pub fn len(&self) -> u64 {
        self.at + 22 + self.entries.iter().map(|e| 46 + e.name.len() as u64).sum::<u64>()
    }

    /// Adds a file that's packed already: its body, and the CRC and size of what it unpacks to. One too many, or one
    /// that would take it past the 4 GB that a zip can tell of, is an error of the kind `FileTooLarge`.
    pub fn add_packed(&mut self, name: &str, method: u16, crc: u32, size: u64, body: &[u8]) -> std::io::Result<()> {
        let too_big = || std::io::Error::from(std::io::ErrorKind::FileTooLarge);
        if self.len() + body.len() as u64 + 76 + 2 * name.len() as u64 > u64::from(u32::MAX) || self.entries.len() >= 0xFFFE {
            return Err(too_big());
        }
        let size = u32::try_from(size).map_err(|_| too_big())?;
        let mut head = Vec::with_capacity(30 + name.len());
        put32(&mut head, 0x0403_4B50);
        put16(&mut head, 20);
        // Bit 11: the name is UTF-8.
        put16(&mut head, 0x0800);
        put16(&mut head, method);
        put16(&mut head, 0);
        put16(&mut head, DOS_DATE);
        put32(&mut head, crc);
        put32(&mut head, body.len() as u32);
        put32(&mut head, size);
        put16(&mut head, name.len() as u16);
        put16(&mut head, 0);
        head.extend_from_slice(name.as_bytes());
        self.out.write_all(&head)?;
        self.out.write_all(body)?;
        self.entries.push(Entry { name: name.to_string(), crc, packed: body.len() as u32, size, method, offset: self.at as u32 });
        self.at += (head.len() + body.len()) as u64;
        Ok(())
    }

    /// Writes the list of what's in it, which ends it.
    pub fn finish(mut self) -> std::io::Result<W> {
        let mut list = Vec::new();
        for e in &self.entries {
            put32(&mut list, 0x0201_4B50);
            put16(&mut list, 20);
            put16(&mut list, 20);
            put16(&mut list, 0x0800);
            put16(&mut list, e.method);
            put16(&mut list, 0);
            put16(&mut list, DOS_DATE);
            put32(&mut list, e.crc);
            put32(&mut list, e.packed);
            put32(&mut list, e.size);
            put16(&mut list, e.name.len() as u16);
            put16(&mut list, 0);
            put16(&mut list, 0);
            put16(&mut list, 0);
            put16(&mut list, 0);
            put32(&mut list, 0);
            put32(&mut list, e.offset);
            list.extend_from_slice(e.name.as_bytes());
        }
        let size = list.len();
        put32(&mut list, 0x0605_4B50);
        put16(&mut list, 0);
        put16(&mut list, 0);
        put16(&mut list, self.entries.len() as u16);
        put16(&mut list, self.entries.len() as u16);
        put32(&mut list, size as u32);
        put32(&mut list, self.at as u32);
        put16(&mut list, 0);
        self.out.write_all(&list)?;
        Ok(self.out)
    }
}

impl Zip {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a file, deflated (or stored, for a file that must be readable as it is, such as an EPUB's `mimetype`).
    pub fn add(&mut self, name: &str, data: &[u8], deflate: bool) {
        let crc = crate::dev_hash::crc32(data);
        let (method, body) = if deflate { (DEFLATED, miniz_oxide::deflate::compress_to_vec(data, 6)) } else { (STORED, data.to_vec()) };
        // Only writing to a disk fails, and nothing made whole in memory is near 4 GB.
        self.writer.add_packed(name, method, crc, data.len() as u64, &body).expect("a zip in memory is under 4 GB");
    }

    /// The finished file.
    pub fn finish(self) -> Vec<u8> {
        self.writer.finish().expect("writing to memory doesn't fail")
    }
}

/// One file in a zip.
#[derive(Clone, Debug)]
pub struct Found {
    pub name: String,
    method: u16,
    pub crc: u32,
    packed: u64,
    pub size: u64,
    /// Where its own heading is.
    at: u64,
}

/// A zip that's read a file at a time, from several threads if need be.
pub struct Reader {
    file: std::sync::Mutex<std::fs::File>,
    len: u64,
    list: HashMap<String, Found>,
    /// Its list was damaged, so what's in it was found by going through it from the start.
    pub pieced: bool,
}

fn le(bytes: &[u8], at: usize, count: usize) -> u64 {
    (0..count).rev().fold(0, |n, i| n << 8 | u64::from(bytes.get(at + i).copied().unwrap_or(0)))
}

impl Reader {
    pub fn open(mut file: std::fs::File) -> std::io::Result<Reader> {
        let len = file.seek(SeekFrom::End(0))?;
        let listed = listed(&mut file, len)?;
        let pieced = listed.is_none();
        let list = match listed {
            Some(list) => list,
            None => walked(&mut file, len)?,
        };
        Ok(Reader { file: std::sync::Mutex::new(file), len, list: list.into_iter().map(|f| (f.name.clone(), f)).collect(), pieced })
    }

    pub fn find(&self, name: &str) -> Option<&Found> {
        self.list.get(name)
    }

    /// The names of all that's in it, in no order.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.list.keys().map(String::as_str)
    }

    /// A file as it's packed, and how. None if it isn't there or is cut short.
    pub fn packed(&self, name: &str) -> Option<(&Found, u16, Vec<u8>)> {
        let found = self.find(name)?;
        let mut file = self.file.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut head = [0u8; 30];
        file.seek(SeekFrom::Start(found.at)).ok()?;
        file.read_exact(&mut head).ok()?;
        (head.starts_with(b"PK\x03\x04")).then_some(())?;
        let body = found.at + 30 + le(&head, 26, 2) + le(&head, 28, 2);
        (body + found.packed <= self.len).then_some(())?;
        let mut out = vec![0; usize::try_from(found.packed).ok()?];
        file.seek(SeekFrom::Start(body)).ok()?;
        file.read_exact(&mut out).ok()?;
        Some((found, found.method, out))
    }

    /// A file's bytes, up to `most` of them. None if it isn't there, or isn't what was put in.
    pub fn read(&self, name: &str, most: u64) -> Option<Vec<u8>> {
        let (found, method, body) = self.packed(name)?;
        (found.size <= most).then_some(())?;
        let data = match method {
            STORED => body,
            DEFLATED => miniz_oxide::inflate::decompress_to_vec_with_limit(&body, found.size as usize).ok()?,
            _ => return None,
        };
        (data.len() as u64 == found.size && crate::dev_hash::crc32(&data) == found.crc).then_some(data)
    }
}

/// What the list at the end of a zip says is in it. None if there isn't a whole one.
fn listed(file: &mut std::fs::File, len: u64) -> std::io::Result<Option<Vec<Found>>> {
    // It may have a comment after it.
    let from = len.saturating_sub(22 + 0xFFFF);
    file.seek(SeekFrom::Start(from))?;
    let mut tail = Vec::new();
    file.take(len - from).read_to_end(&mut tail)?;
    let Some(end) = tail.windows(4).rposition(|w| w == b"PK\x05\x06").filter(|e| tail.len() - e >= 22) else { return Ok(None) };
    let (count, size, at) = (le(&tail, end + 10, 2), le(&tail, end + 12, 4), le(&tail, end + 16, 4));
    if at + size > len {
        return Ok(None);
    }
    file.seek(SeekFrom::Start(at))?;
    let mut bytes = Vec::new();
    file.take(size).read_to_end(&mut bytes)?;
    let mut out = Vec::new();
    let mut p = 0;
    for _ in 0..count {
        let name = p + 46..p + 46 + le(&bytes, p + 28, 2) as usize;
        if !bytes[p.min(bytes.len())..].starts_with(b"PK\x01\x02") || name.end > bytes.len() {
            return Ok(None);
        }
        out.push(Found { name: String::from_utf8_lossy(&bytes[name.clone()]).into_owned(), method: le(&bytes, p + 10, 2) as u16, crc: le(&bytes, p + 16, 4) as u32, packed: le(&bytes, p + 20, 4), size: le(&bytes, p + 24, 4), at: le(&bytes, p + 42, 4) });
        p = name.end + (le(&bytes, p + 30, 2) + le(&bytes, p + 32, 2)) as usize;
    }
    Ok(Some(out))
}

/// What's in a zip whose list is gone, from the heading each file has, which says how long it is.
fn walked(file: &mut std::fs::File, len: u64) -> std::io::Result<Vec<Found>> {
    let mut out = Vec::new();
    let mut at = 0;
    while at + 30 <= len {
        let mut head = [0u8; 30];
        file.seek(SeekFrom::Start(at))?;
        file.read_exact(&mut head)?;
        let (named, extra) = (le(&head, 26, 2), le(&head, 28, 2));
        if !head.starts_with(b"PK\x03\x04") || at + 30 + named > len {
            break;
        }
        let mut name = vec![0; named as usize];
        file.read_exact(&mut name)?;
        let packed = le(&head, 18, 4);
        out.push(Found { name: String::from_utf8_lossy(&name).into_owned(), method: le(&head, 8, 2) as u16, crc: le(&head, 14, 4) as u32, packed, size: le(&head, 22, 4), at });
        at += 30 + named + extra + packed;
    }
    Ok(out)
}

/// Reads every file out of a zip made here, checking each one's CRC: for the tests of what the writers make.
#[cfg(test)]
pub fn read_all(bytes: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    let u16_at = |at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]) as usize;
    let u32_at = |at: usize| u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]) as usize;
    let end = bytes.len().checked_sub(22).filter(|e| &bytes[*e..*e + 4] == b"PK\x05\x06").ok_or("no end record")?;
    let count = u16_at(end + 10);
    let mut at = u32_at(end + 16);
    let mut files = Vec::new();
    for _ in 0..count {
        if &bytes[at..at + 4] != b"PK\x01\x02" {
            return Err("bad central entry".into());
        }
        let (method, crc, packed, size, name_len, extra, comment, local) = (u16_at(at + 10), u32_at(at + 16), u32_at(at + 20), u32_at(at + 24), u16_at(at + 28), u16_at(at + 30), u16_at(at + 32), u32_at(at + 42));
        let name = String::from_utf8(bytes[at + 46..at + 46 + name_len].to_vec()).map_err(|e| e.to_string())?;
        let data_at = local + 30 + u16_at(local + 26) + u16_at(local + 28);
        let body = &bytes[data_at..data_at + packed];
        let data = if method == 0 { body.to_vec() } else { miniz_oxide::inflate::decompress_to_vec(body).map_err(|e| format!("{e:?}"))? };
        if data.len() != size || crate::dev_hash::crc32(&data) as usize != crc {
            return Err(format!("{name} is damaged"));
        }
        files.push((name, data));
        at += 46 + name_len + extra + comment;
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_goes_in_comes_out_through_the_readers_here() {
        let mut zip = Zip::new();
        zip.add("mimetype", b"application/epub+zip", false);
        let long = "Words, words. ".repeat(500);
        zip.add("OEBPS/a.xhtml", long.as_bytes(), true);
        let bytes = zip.finish();
        // The first file is stored and at the very start, as EPUB wants.
        assert_eq!(&bytes[0..4], b"PK\x03\x04");
        assert_eq!(&bytes[30..38], b"mimetype");
        assert_eq!(&bytes[38..58], b"application/epub+zip");
        assert!(bytes.len() < long.len() / 2);
        let files = read_all(&bytes).unwrap();
        assert_eq!(files.len(), 2);
        assert_eq!(files[0], ("mimetype".to_string(), b"application/epub+zip".to_vec()));
        assert_eq!(files[1].1, long.as_bytes());
    }

    #[test]
    fn it_never_goes_past_what_a_zip_can_tell_of() {
        let mut zip = Writer::new(std::io::sink());
        zip.at = u64::from(u32::MAX) - 1000;
        zip.add_packed("a", STORED, 0, 100, &[0; 100]).unwrap();
        let full = |r: std::io::Result<()>| r.unwrap_err().kind() == std::io::ErrorKind::FileTooLarge;
        assert!(full(zip.add_packed("b", STORED, 0, 900, &[0; 900])));
        assert!(full(zip.add_packed("b", DEFLATED, 0, 1 << 32, &[0; 10])));
        zip.add_packed("b", STORED, 0, 100, &[0; 100]).unwrap();
        assert!(zip.len() < u64::from(u32::MAX));
    }
}
