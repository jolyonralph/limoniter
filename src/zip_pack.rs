//! A small ZIP writer, for the files that are zips underneath (DOCX and EPUB). Each file is deflated or, if asked,
//! stored as it is; names are UTF-8 and the dates are a fixed one so the same book always makes the same bytes.

/// The DOS date 1 January 2026 (years count from 1980).
const DOS_DATE: u16 = (46 << 9) | (1 << 5) | 1;

struct Entry {
    name: String,
    crc: u32,
    packed: usize,
    size: usize,
    method: u16,
    offset: usize,
}

#[derive(Default)]
pub struct Zip {
    out: Vec<u8>,
    entries: Vec<Entry>,
}

fn put16(out: &mut Vec<u8>, n: u16) {
    out.extend_from_slice(&n.to_le_bytes());
}

fn put32(out: &mut Vec<u8>, n: u32) {
    out.extend_from_slice(&n.to_le_bytes());
}

impl Zip {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a file, deflated (or stored, for a file that must be readable as it is, such as an EPUB's `mimetype`).
    pub fn add(&mut self, name: &str, data: &[u8], deflate: bool) {
        let crc = crate::dev_hash::crc32(data);
        let (method, body) = if deflate { (8, miniz_oxide::deflate::compress_to_vec(data, 6)) } else { (0, data.to_vec()) };
        let offset = self.out.len();
        let out = &mut self.out;
        put32(out, 0x0403_4B50);
        put16(out, 20);
        // Bit 11: the name is UTF-8.
        put16(out, 0x0800);
        put16(out, method);
        put16(out, 0);
        put16(out, DOS_DATE);
        put32(out, crc);
        put32(out, body.len() as u32);
        put32(out, data.len() as u32);
        put16(out, name.len() as u16);
        put16(out, 0);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&body);
        self.entries.push(Entry { name: name.to_string(), crc, packed: body.len(), size: data.len(), method, offset });
    }

    /// The finished file.
    pub fn finish(mut self) -> Vec<u8> {
        let start = self.out.len();
        let out = &mut self.out;
        for e in &self.entries {
            put32(out, 0x0201_4B50);
            put16(out, 20);
            put16(out, 20);
            put16(out, 0x0800);
            put16(out, e.method);
            put16(out, 0);
            put16(out, DOS_DATE);
            put32(out, e.crc);
            put32(out, e.packed as u32);
            put32(out, e.size as u32);
            put16(out, e.name.len() as u16);
            put16(out, 0);
            put16(out, 0);
            put16(out, 0);
            put16(out, 0);
            put32(out, 0);
            put32(out, e.offset as u32);
            out.extend_from_slice(e.name.as_bytes());
        }
        let size = out.len() - start;
        put32(out, 0x0605_4B50);
        put16(out, 0);
        put16(out, 0);
        put16(out, self.entries.len() as u16);
        put16(out, self.entries.len() as u16);
        put32(out, size as u32);
        put32(out, start as u32);
        put16(out, 0);
        self.out
    }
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
}
