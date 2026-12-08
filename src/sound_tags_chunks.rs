//! Tags kept in chunks: a WAV's LIST INFO and `id3 ` chunk (RIFF, little-endian), and an AIFF's or 8SVX's NAME, AUTH,
//! (c) and ANNO text chunks and an AIFF's ID3 chunk (IFF, big-endian).

use super::id3;
use super::{Container, Field, Splice, Tags, text_of};

struct Chunk {
    id: [u8; 4],
    /// Where the chunk starts (its id), the size it says, and where its data starts.
    start: usize,
    size: usize,
    data: usize,
}

impl Chunk {
    /// Where the chunk ends, with the pad byte that makes its size even.
    fn end(&self, len: usize) -> usize {
        (self.data + self.size + (self.size & 1)).min(len)
    }
}

fn chunks_of(bytes: &[u8], big: bool) -> Vec<Chunk> {
    let mut out = Vec::new();
    let mut at = 12;
    while at + 8 <= bytes.len() {
        let size = if big { u32::from_be_bytes([bytes[at + 4], bytes[at + 5], bytes[at + 6], bytes[at + 7]]) } else { u32::from_le_bytes([bytes[at + 4], bytes[at + 5], bytes[at + 6], bytes[at + 7]]) } as usize;
        let id = [bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]];
        if !id.iter().all(|b| (0x20..0x7F).contains(b)) {
            break;
        }
        let chunk = Chunk { id, start: at, size, data: at + 8 };
        let end = chunk.data + size + (size & 1);
        // A chunk that claims more than the file has (a streamed WAV's data) is the last.
        if end > bytes.len() {
            out.push(Chunk { size: bytes.len() - at - 8, ..chunk });
            break;
        }
        out.push(chunk);
        at = end;
    }
    out
}

fn is_id3_chunk(id: &[u8; 4]) -> bool {
    id.eq_ignore_ascii_case(b"id3 ")
}

/// A text from a chunk: up to the first zero, as UTF-8 or else Latin-1.
fn chunk_text(b: &[u8]) -> String {
    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    text_of(&b[..end]).trim_end().to_string()
}

/// A text chunk's id as a field id (a trailing space is part of "(c) ").
fn id_text(id: &[u8; 4]) -> String {
    id.iter().map(|&b| b as char).collect()
}

/// Whether an id is a RIFF INFO one (an ID3 frame never begins with an I that isn't IPLS).
fn is_info_id(id: &str) -> bool {
    id.len() == 4 && id.starts_with('I') && id != "IPLS" && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn is_iff_text_id(id: &str) -> bool {
    matches!(id, "NAME" | "AUTH" | "(c) " | "ANNO")
}

pub(super) fn read_wav(bytes: &[u8]) -> Result<Tags, String> {
    let mut tags = Tags::empty(Container::Wav);
    for c in chunks_of(bytes, false) {
        let data = &bytes[c.data..(c.data + c.size).min(bytes.len())];
        if &c.id == b"LIST" && data.starts_with(b"INFO") {
            let mut at = 4;
            while at + 8 <= data.len() {
                let size = u32::from_le_bytes([data[at + 4], data[at + 5], data[at + 6], data[at + 7]]) as usize;
                let Some(text) = data.get(at + 8..at + 8 + size) else { break };
                tags.fields.push(Field::new(&id_text(&[data[at], data[at + 1], data[at + 2], data[at + 3]]), &chunk_text(text)));
                at += 8 + size + (size & 1);
            }
        } else if is_id3_chunk(&c.id) {
            let (fields, pictures, version) = id3::read_chunk(data);
            tags.id3_was = version;
            tags.id3_out = if version == 3 { 3 } else { 4 };
            tags.fields.extend(fields);
            tags.pictures = pictures;
        }
    }
    Ok(tags)
}

pub(super) fn read_form(bytes: &[u8], container: Container) -> Result<Tags, String> {
    let mut tags = Tags::empty(container);
    for c in chunks_of(bytes, true) {
        let data = &bytes[c.data..(c.data + c.size).min(bytes.len())];
        let id = id_text(&c.id);
        if is_iff_text_id(&id) {
            tags.fields.push(Field::new(&id, &chunk_text(data)));
        } else if is_id3_chunk(&c.id) && container == Container::Aiff {
            let (fields, pictures, version) = id3::read_chunk(data);
            tags.id3_was = version;
            tags.id3_out = if version == 3 { 3 } else { 4 };
            tags.fields.extend(fields);
            tags.pictures = pictures;
        }
    }
    Ok(tags)
}

/// A chunk as bytes: its id, its size, its data and the pad byte.
fn chunk_bytes(id: &[u8], data: &[u8], big: bool) -> Vec<u8> {
    let mut out = id.to_vec();
    out.extend_from_slice(&if big { (data.len() as u32).to_be_bytes() } else { (data.len() as u32).to_le_bytes() });
    out.extend_from_slice(data);
    if data.len() & 1 == 1 {
        out.push(0);
    }
    out
}

fn text_chunk_data(value: &str, zero: bool) -> Vec<u8> {
    let mut b = value.as_bytes().to_vec();
    if zero {
        b.push(0);
    }
    b
}

/// The RIFF size field for the file as it will be.
fn riff_size_splice(bytes: &[u8], splices: &[Splice], big: bool) -> Splice {
    let grown: i64 = splices.iter().map(|s| s.insert.len() as i64 - s.remove as i64).sum();
    let old = if big { u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) } else { u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) };
    let new = (i64::from(old) + grown).max(0) as u32;
    Splice { at: 4, remove: 4, insert: if big { new.to_be_bytes().to_vec() } else { new.to_le_bytes().to_vec() } }
}

/// The id3 chunk's data for these tags: the tag itself, which the chunk's own size holds.
fn id3_data(tags: &Tags, fields: &[Field], keep: usize) -> Result<Vec<u8>, String> {
    id3::build_v2(fields, &tags.pictures, tags.id3_out, tags.id3_was, keep)
}

/// Where chunks are added at the end of the file, and the pad byte that the last chunk is missing, if it is.
fn append_at(bytes: &[u8], chunks: &[Chunk]) -> (usize, Vec<u8>) {
    match chunks.last() {
        Some(last) => {
            let end = last.end(bytes.len());
            let missing = last.size & 1 == 1 && last.data + last.size >= bytes.len();
            (end, if missing { vec![0] } else { Vec::new() })
        }
        None => (12.min(bytes.len()), Vec::new()),
    }
}

pub(super) fn plan_wav(bytes: &[u8], tags: &Tags) -> Result<Vec<Splice>, String> {
    if bytes.len() < 12 {
        return Err(crate::i18n::tr("This WAV file is too short.").into());
    }
    let chunks = chunks_of(bytes, false);
    let info_fields: Vec<&Field> = tags.fields.iter().filter(|f| f.binary.is_none() && is_info_id(&f.id)).collect();
    let id3_fields: Vec<Field> = tags.fields.iter().filter(|f| !is_info_id(&f.id) || f.binary.is_some()).cloned().collect();
    let info = (!info_fields.is_empty()).then(|| {
        let mut data = b"INFO".to_vec();
        for f in &info_fields {
            data.extend(chunk_bytes(f.id.as_bytes(), &text_chunk_data(&f.value, true), false));
        }
        chunk_bytes(b"LIST", &data, false)
    });
    let old_info = chunks.iter().find(|c| &c.id == b"LIST" && bytes.get(c.data..c.data + 4) == Some(b"INFO"));
    let old_id3 = chunks.iter().find(|c| is_id3_chunk(&c.id));
    let tag = id3_data(tags, &id3_fields, old_id3.map_or(0, |c| c.size))?;
    let id3_chunk = (!tag.is_empty()).then(|| chunk_bytes(b"id3 ", &tag, false));
    let (end, pad) = append_at(bytes, &chunks);
    let mut splices = Vec::new();
    let mut added: Vec<u8> = Vec::new();
    for (old, new) in [(old_info, info), (old_id3, id3_chunk)] {
        match (old, new) {
            (Some(c), n) => splices.push(Splice { at: c.start, remove: c.end(bytes.len()) - c.start, insert: n.unwrap_or_default() }),
            (None, Some(n)) => added.extend(n),
            (None, None) => {}
        }
    }
    if !added.is_empty() {
        splices.push(Splice { at: end, remove: 0, insert: [pad, added].concat() });
    }
    splices.sort_by_key(|s| s.at);
    if splices.is_empty() {
        return Ok(splices);
    }
    let size = riff_size_splice(bytes, &splices, false);
    splices.insert(0, size);
    Ok(splices)
}

pub(super) fn plan_form(bytes: &[u8], tags: &Tags) -> Result<Vec<Splice>, String> {
    if bytes.len() < 12 {
        return Err(crate::i18n::tr("This file is too short.").into());
    }
    let container = tags.container;
    let chunks = chunks_of(bytes, true);
    let text_fields: Vec<&Field> = tags.fields.iter().filter(|f| f.binary.is_none() && is_iff_text_id(&f.id)).collect();
    let id3_fields: Vec<Field> = if container == Container::Aiff { tags.fields.iter().filter(|f| !is_iff_text_id(&f.id) || f.binary.is_some()).cloned().collect() } else { Vec::new() };
    let old_text: Vec<&Chunk> = chunks.iter().filter(|c| is_iff_text_id(&id_text(&c.id))).collect();
    let old_id3 = chunks.iter().find(|c| is_id3_chunk(&c.id));
    let new_text: Vec<Vec<u8>> = text_fields.iter().map(|f| chunk_bytes(f.id.as_bytes(), &text_chunk_data(&f.value, false), true)).collect();
    let tag = if container == Container::Aiff { id3_data(tags, &id3_fields, old_id3.map_or(0, |c| c.size))? } else { Vec::new() };
    let id3_chunk = (!tag.is_empty()).then(|| chunk_bytes(b"ID3 ", &tag, true));
    let (end, pad) = append_at(bytes, &chunks);
    let mut splices = Vec::new();
    let mut added: Vec<u8> = Vec::new();
    // Each old text chunk is replaced by the new one in its place; chunks left over are taken away, and new ones after
    // the last are put after it (with none to begin with: before the sound for 8SVX, at the end for AIFF).
    for (n, c) in old_text.iter().enumerate() {
        splices.push(Splice { at: c.start, remove: c.end(bytes.len()) - c.start, insert: new_text.get(n).cloned().unwrap_or_default() });
    }
    if new_text.len() > old_text.len() {
        let more: Vec<u8> = new_text[old_text.len()..].concat();
        match old_text.last() {
            Some(last) => splices.push(Splice { at: last.end(bytes.len()), remove: 0, insert: more }),
            None => match chunks.iter().find(|c| &c.id == b"BODY").filter(|_| container == Container::Svx) {
                Some(body) => splices.push(Splice { at: body.start, remove: 0, insert: more }),
                None => added.extend(more),
            },
        }
    }
    match (old_id3, id3_chunk) {
        (Some(c), n) => splices.push(Splice { at: c.start, remove: c.end(bytes.len()) - c.start, insert: n.unwrap_or_default() }),
        (None, Some(n)) => added.extend(n),
        (None, None) => {}
    }
    if !added.is_empty() {
        splices.push(Splice { at: end, remove: 0, insert: [pad, added].concat() });
    }
    splices.sort_by_key(|s| s.at);
    if splices.is_empty() {
        return Ok(splices);
    }
    let size = riff_size_splice(bytes, &splices, true);
    splices.insert(0, size);
    Ok(splices)
}
