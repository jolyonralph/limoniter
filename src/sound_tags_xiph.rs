//! Vorbis comments (the tags of FLAC and Ogg Vorbis), FLAC's metadata blocks and Ogg's pages: read into fields and
//! pictures, and written back with the sound's own bytes (FLAC's frames, Ogg's audio packets) left as they are.

use super::{Container, Field, Picture, Splice, Tags};
use crate::conversions::{base64_decode, base64_encode};

fn le32(b: &[u8], at: usize) -> usize {
    b.get(at..at + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
}

fn be32(b: &[u8], at: usize) -> usize {
    b.get(at..at + 4).map_or(0, |b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize)
}

/// A Vorbis comment: its vendor and its `KEY=value` lines, with a picture found among them taken out.
fn parse_comment(b: &[u8], tags: &mut Tags) -> bool {
    let vendor_len = le32(b, 0);
    let Some(vendor) = b.get(4..4 + vendor_len) else { return false };
    tags.vendor = String::from_utf8_lossy(vendor).into_owned();
    let mut at = 4 + vendor_len;
    let count = le32(b, at);
    at += 4;
    for _ in 0..count {
        let len = le32(b, at);
        let Some(line) = b.get(at + 4..at + 4 + len) else { break };
        at += 4 + len;
        let text = String::from_utf8_lossy(line).into_owned();
        let Some((key, value)) = text.split_once('=') else { continue };
        if key.eq_ignore_ascii_case("METADATA_BLOCK_PICTURE")
            && let Some(p) = base64_decode(value).ok().and_then(|raw| parse_picture(&raw))
        {
            tags.pictures.push(p);
            continue;
        }
        tags.fields.push(Field::new(key, value));
    }
    true
}

fn build_comment(tags: &Tags, with_pictures: bool) -> Vec<u8> {
    let vendor = if tags.vendor.is_empty() { "Limoniter" } else { &tags.vendor };
    let mut lines: Vec<Vec<u8>> = tags
        .fields
        .iter()
        .filter(|f| f.binary.is_none() && !f.id.is_empty() && !f.id.contains('=') && !f.id.starts_with("APE:"))
        .filter(|f| !f.value.is_empty())
        .map(|f| format!("{}={}", f.id, f.value).into_bytes())
        .collect();
    if with_pictures {
        for p in &tags.pictures {
            lines.push(format!("METADATA_BLOCK_PICTURE={}", base64_encode(&picture_block(p), false)).into_bytes());
        }
    }
    let mut out = Vec::new();
    out.extend_from_slice(&(vendor.len() as u32).to_le_bytes());
    out.extend_from_slice(vendor.as_bytes());
    out.extend_from_slice(&(lines.len() as u32).to_le_bytes());
    for l in lines {
        out.extend_from_slice(&(l.len() as u32).to_le_bytes());
        out.extend(l);
    }
    out
}

/// A FLAC PICTURE block's body (which Ogg's METADATA_BLOCK_PICTURE holds in Base64).
fn parse_picture(b: &[u8]) -> Option<Picture> {
    let kind = be32(b, 0);
    let mime_len = be32(b, 4);
    let mime = b.get(8..8 + mime_len)?;
    let mut at = 8 + mime_len;
    let desc_len = be32(b, at);
    let desc = b.get(at + 4..at + 4 + desc_len)?;
    at += 4 + desc_len + 16;
    let data_len = be32(b, at);
    let data = b.get(at + 4..at + 4 + data_len)?;
    Some(Picture { kind: kind.min(255) as u8, media_type: String::from_utf8_lossy(mime).into_owned(), description: String::from_utf8_lossy(desc).into_owned(), bytes: data.to_vec().into() })
}

fn picture_block(p: &Picture) -> Vec<u8> {
    let (w, h) = p.size().unwrap_or((0, 0));
    let depth = if p.is_png() { 32 } else { 24 };
    let mut out = Vec::new();
    out.extend_from_slice(&u32::from(p.kind).to_be_bytes());
    out.extend_from_slice(&(p.media_type.len() as u32).to_be_bytes());
    out.extend_from_slice(p.media_type.as_bytes());
    out.extend_from_slice(&(p.description.len() as u32).to_be_bytes());
    out.extend_from_slice(p.description.as_bytes());
    for v in [w, h, depth, 0] {
        out.extend_from_slice(&v.to_be_bytes());
    }
    out.extend_from_slice(&(p.bytes.len() as u32).to_be_bytes());
    out.extend_from_slice(&p.bytes);
    out
}

// ---------- FLAC ----------

struct Block {
    kind: u8,
    start: usize,
    len: usize,
}

/// Where FLAC's marker is, and its metadata blocks, with where the last one ends.
fn flac_blocks(bytes: &[u8]) -> Result<(usize, Vec<Block>, usize), String> {
    let marker = if bytes.starts_with(b"fLaC") { 0 } else { super::id3::v2_total(bytes).filter(|n| bytes.get(*n..*n + 4) == Some(b"fLaC")).ok_or_else(|| crate::i18n::tr("This isn't a FLAC file.").to_string())? };
    let mut at = marker + 4;
    let mut blocks = Vec::new();
    loop {
        let Some(h) = bytes.get(at..at + 4) else { return Err(crate::i18n::tr("The FLAC file ends in its metadata.").into()) };
        let last = h[0] & 0x80 != 0;
        let len = (usize::from(h[1]) << 16) | (usize::from(h[2]) << 8) | usize::from(h[3]);
        if at + 4 + len > bytes.len() {
            return Err(crate::i18n::tr("The FLAC file ends in its metadata.").into());
        }
        blocks.push(Block { kind: h[0] & 0x7F, start: at, len });
        at += 4 + len;
        if last {
            break;
        }
    }
    Ok((marker, blocks, at))
}

pub(super) fn read_flac(bytes: &[u8]) -> Result<Tags, String> {
    let (_, blocks, _) = flac_blocks(bytes)?;
    let mut tags = Tags::empty(Container::Flac);
    for b in &blocks {
        let body = &bytes[b.start + 4..b.start + 4 + b.len];
        match b.kind {
            4 => {
                parse_comment(body, &mut tags);
            }
            6 => {
                if let Some(p) = parse_picture(body) {
                    tags.pictures.push(p);
                }
            }
            _ => {}
        }
    }
    Ok(tags)
}

fn block_header(kind: u8, last: bool, len: usize) -> [u8; 4] {
    [kind | if last { 0x80 } else { 0 }, (len >> 16) as u8, (len >> 8) as u8, len as u8]
}

pub(super) fn plan_flac(bytes: &[u8], tags: &Tags) -> Result<Vec<Splice>, String> {
    let (marker, blocks, end) = flac_blocks(bytes)?;
    let first = marker + 4;
    // The blocks that stay, as they are, then the comment, then the pictures.
    let mut pieces: Vec<(u8, Vec<u8>)> = Vec::new();
    for b in &blocks {
        if !matches!(b.kind, 1 | 4 | 6) {
            pieces.push((b.kind, bytes[b.start + 4..b.start + 4 + b.len].to_vec()));
        }
    }
    pieces.push((4, build_comment(tags, false)));
    for p in &tags.pictures {
        pieces.push((6, picture_block(p)));
    }
    if pieces.iter().any(|(_, b)| b.len() >= 1 << 24) {
        return Err(crate::i18n::tr("A picture is too big for a FLAC file's block (16 MB).").into());
    }
    let used: usize = pieces.iter().map(|(_, b)| 4 + b.len()).sum();
    let room = end - first;
    // Padding fills what the old blocks took, so that the sound doesn't move; it is made when it won't fit.
    let pad = if used == room {
        None
    } else if used + 4 <= room {
        Some(room - used - 4)
    } else {
        Some(4096)
    };
    let mut out = Vec::with_capacity(used + 8);
    let count = pieces.len();
    for (i, (kind, body)) in pieces.iter().enumerate() {
        out.extend_from_slice(&block_header(*kind, pad.is_none() && i + 1 == count, body.len()));
        out.extend_from_slice(body);
    }
    if let Some(n) = pad {
        out.extend_from_slice(&block_header(1, true, n));
        out.resize(out.len() + n, 0);
    }
    Ok(vec![Splice { at: first, remove: room, insert: out }])
}

// ---------- Ogg Vorbis ----------

fn crc_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    for (i, entry) in table.iter_mut().enumerate() {
        let mut r = (i as u32) << 24;
        for _ in 0..8 {
            r = if r & 0x8000_0000 != 0 { (r << 1) ^ 0x04C1_1DB7 } else { r << 1 };
        }
        *entry = r;
    }
    table
}

fn crc(table: &[u32; 256], data: &[u8]) -> u32 {
    data.iter().fold(0u32, |c, &b| (c << 8) ^ table[((c >> 24) as u8 ^ b) as usize])
}

#[cfg(test)]
pub(super) fn crc_table_for_tests() -> [u32; 256] {
    crc_table()
}

struct Page {
    start: usize,
    end: usize,
    seq: u32,
    serial: u32,
    /// The lacing values, and where the body begins.
    lacing: Vec<u8>,
    body: usize,
}

fn pages_of(bytes: &[u8]) -> Result<Vec<Page>, String> {
    let bad = || crate::i18n::tr("The Ogg file's pages can't be followed.").to_string();
    let mut at = 0;
    let mut pages = Vec::new();
    while at < bytes.len() {
        if bytes.get(at..at + 4) != Some(b"OggS") || at + 27 > bytes.len() {
            return Err(bad());
        }
        let segments = usize::from(bytes[at + 26]);
        let lacing = bytes.get(at + 27..at + 27 + segments).ok_or_else(bad)?.to_vec();
        let body = at + 27 + segments;
        let end = body + lacing.iter().map(|&l| usize::from(l)).sum::<usize>();
        if end > bytes.len() {
            return Err(bad());
        }
        pages.push(Page { start: at, end, seq: le32(bytes, at + 18) as u32, serial: le32(bytes, at + 14) as u32, lacing, body });
        at = end;
    }
    Ok(pages)
}

/// The three header packets of the Ogg Vorbis stream, and how many pages they take.
fn headers(bytes: &[u8], pages: &[Page]) -> Result<(Vec<Vec<u8>>, usize), String> {
    let mut packets: Vec<Vec<u8>> = Vec::new();
    let mut partial: Vec<u8> = Vec::new();
    for (n, page) in pages.iter().enumerate() {
        if page.serial != pages[0].serial {
            return Err(crate::i18n::tr("This Ogg file holds more than one stream, and its tags can't be edited.").into());
        }
        let mut at = page.body;
        for &l in &page.lacing {
            partial.extend_from_slice(&bytes[at..at + usize::from(l)]);
            at += usize::from(l);
            if l < 255 {
                packets.push(std::mem::take(&mut partial));
                if packets.len() == 3 {
                    // The audio starts on a page of its own, so these pages end with the last header.
                    if !partial.is_empty() || page.lacing.last().is_some_and(|&l| l == 255) || at != page.end {
                        return Err(crate::i18n::tr("The Ogg file's headers share a page with sound, and its tags can't be edited.").into());
                    }
                    return Ok((packets, n + 1));
                }
            }
        }
    }
    Err(crate::i18n::tr("The Ogg file's headers can't be found.").into())
}

pub(super) fn read_ogg(bytes: &[u8]) -> Result<Tags, String> {
    let pages = pages_of(bytes)?;
    let (packets, _) = headers(bytes, &pages)?;
    check_vorbis(&packets)?;
    let mut tags = Tags::empty(Container::Ogg);
    parse_comment(&packets[1][7..], &mut tags);
    Ok(tags)
}

fn check_vorbis(packets: &[Vec<u8>]) -> Result<(), String> {
    if packets[0].starts_with(b"\x01vorbis") && packets[1].starts_with(b"\x03vorbis") {
        Ok(())
    } else {
        Err(crate::i18n::tr("Limoniter can edit the tags of Ogg Vorbis files, not of other sound in Ogg.").into())
    }
}

/// Packets as pages: a page holds up to 255 lacing values, a packet that doesn't end on one carries on in the next,
/// and the second packet (the comment) starts a page of its own, as the specification asks.
fn paginate(packets: &[&[u8]], serial: u32, first_seq: u32) -> Vec<u8> {
    let table = crc_table();
    let mut segments: Vec<(&[u8], bool)> = Vec::new();
    for (n, packet) in packets.iter().enumerate() {
        let mut rest: &[u8] = packet;
        let mut first = true;
        loop {
            let take = rest.len().min(255);
            segments.push((&rest[..take], first && n == 1));
            first = false;
            rest = &rest[take..];
            if take < 255 {
                break;
            }
        }
    }
    let mut out = Vec::new();
    let mut seq = first_seq;
    let mut at = 0;
    let mut continued = false;
    while at < segments.len() {
        let mut end = at + 1;
        while end < segments.len() && end - at < 255 && !segments[end].1 {
            end += 1;
        }
        let page_segments = &segments[at..end];
        let ends_packet = page_segments.last().is_some_and(|(s, _)| s.len() < 255);
        let mut page = b"OggS".to_vec();
        page.push(0);
        page.push(u8::from(continued));
        page.extend_from_slice(&(if ends_packet { 0u64 } else { u64::MAX }).to_le_bytes());
        page.extend_from_slice(&serial.to_le_bytes());
        page.extend_from_slice(&seq.to_le_bytes());
        page.extend_from_slice(&[0; 4]);
        page.push(page_segments.len() as u8);
        page.extend(page_segments.iter().map(|(s, _)| s.len() as u8));
        for (s, _) in page_segments {
            page.extend_from_slice(s);
        }
        let c = crc(&table, &page);
        page[22..26].copy_from_slice(&c.to_le_bytes());
        out.extend(page);
        continued = !ends_packet;
        seq += 1;
        at = end;
    }
    out
}

pub(super) fn plan_ogg(bytes: &[u8], tags: &Tags) -> Result<Vec<Splice>, String> {
    let pages = pages_of(bytes)?;
    let (packets, header_pages) = headers(bytes, &pages)?;
    check_vorbis(&packets)?;
    let mut comment = b"\x03vorbis".to_vec();
    comment.extend(build_comment(tags, true));
    comment.push(1);
    let serial = pages[0].serial;
    let first = pages[0].end;
    let old_end = pages[header_pages - 1].end;
    // The comment and the setup packet on new pages, numbered on from the first page.
    let new_headers = paginate(&[&comment, &packets[2]], serial, 1);
    let new_count = pages_of(&new_headers)?.len();
    let mut out = vec![Splice { at: first, remove: old_end - first, insert: new_headers }];
    // The pages of sound are numbered again, and their checksums made again, if the headers took another number of pages.
    let shift = (1 + new_count) as i64 - header_pages as i64;
    if shift != 0 {
        let table = crc_table();
        for page in &pages[header_pages..] {
            let seq = (i64::from(page.seq) + shift) as u32;
            let mut copy = bytes[page.start..page.end].to_vec();
            copy[18..22].copy_from_slice(&seq.to_le_bytes());
            copy[22..26].fill(0);
            let c = crc(&table, &copy);
            let mut fixed = seq.to_le_bytes().to_vec();
            fixed.extend_from_slice(&c.to_le_bytes());
            out.push(Splice { at: page.start + 18, remove: 8, insert: fixed });
        }
    }
    Ok(out)
}
