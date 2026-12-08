//! Ogg pages (the framing Vorbis travels in): the page header with its lacing values and the CRC-32 the format
//! uses (polynomial 0x04C11DB7, no reflection, zero at the start), after the Ogg framing specification (RFC 3533).
//!
//! Parts of the Vorbis encoder in this folder follow the Vorbis I specification and the design of Xiph.Org's
//! libvorbis and libogg (BSD-3-Clause licence, Copyright (c) 2002-2020 Xiph.Org Foundation): the packet formats,
//! floor 1, the residue partitioning, the codebook layout and the Ogg paging are implemented here in safe Rust.
//! None of libvorbis's own code, tables or tuned codebooks are copied; the floor table is the one the specification
//! prints, and the codebooks are built from the sound being encoded.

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

pub fn crc(data: &[u8]) -> u32 {
    let table = crc_table();
    let mut c = 0u32;
    for &b in data {
        c = (c << 8) ^ table[((c >> 24) as u8 ^ b) as usize];
    }
    c
}

/// A page holding whole packets, with the flags and the granule position the last of them ends at.
pub fn page(packets: &[&[u8]], flags: u8, granule: i64, serial: u32, sequence: u32) -> Vec<u8> {
    let mut lacing = Vec::new();
    for p in packets {
        let mut left = p.len();
        while left >= 255 {
            lacing.push(255u8);
            left -= 255;
        }
        lacing.push(left as u8);
    }
    let mut out = Vec::with_capacity(27 + lacing.len() + packets.iter().map(|p| p.len()).sum::<usize>());
    out.extend_from_slice(b"OggS");
    out.push(0);
    out.push(flags);
    out.extend_from_slice(&granule.to_le_bytes());
    out.extend_from_slice(&serial.to_le_bytes());
    out.extend_from_slice(&sequence.to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.push(lacing.len() as u8);
    out.extend_from_slice(&lacing);
    for p in packets {
        out.extend_from_slice(p);
    }
    let c = crc(&out);
    out[22..26].copy_from_slice(&c.to_le_bytes());
    out
}

/// How many lacing values a packet takes.
pub fn lacing_len(len: usize) -> usize {
    len / 255 + 1
}

#[cfg(test)]
/// The packets of an Ogg stream and the pages' granule positions, read back (for checking what's written).
pub fn parse(bytes: &[u8]) -> Result<Vec<(u8, i64, Vec<Vec<u8>>)>, String> {
    let mut at = 0;
    let mut pages = Vec::new();
    let mut partial: Vec<u8> = Vec::new();
    while at < bytes.len() {
        if bytes.get(at..at + 4) != Some(b"OggS") {
            return Err(format!("no page at {at}"));
        }
        let flags = bytes[at + 5];
        let granule = i64::from_le_bytes(bytes[at + 6..at + 14].try_into().unwrap());
        let stored = u32::from_le_bytes(bytes[at + 22..at + 26].try_into().unwrap());
        let segments = usize::from(bytes[at + 26]);
        let lacing = &bytes[at + 27..at + 27 + segments];
        let body_len: usize = lacing.iter().map(|&l| usize::from(l)).sum();
        let end = at + 27 + segments + body_len;
        if end > bytes.len() {
            return Err("page runs past the end".into());
        }
        let mut copy = bytes[at..end].to_vec();
        copy[22..26].fill(0);
        if crc(&copy) != stored {
            return Err(format!("bad CRC on the page at {at}"));
        }
        let mut body = &bytes[at + 27 + segments..end];
        let mut packets = Vec::new();
        for &l in lacing {
            let (now, rest) = body.split_at(usize::from(l));
            partial.extend_from_slice(now);
            body = rest;
            if l < 255 {
                packets.push(std::mem::take(&mut partial));
            }
        }
        pages.push((flags, granule, packets));
        at = end;
    }
    Ok(pages)
}
