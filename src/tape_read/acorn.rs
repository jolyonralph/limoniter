//! The BBC Micro's and Electron's cassette filing system: blocks that each start after a carrier with a `*`, then
//! the file's name and a zero, where it loads and runs, the block's number, its length, a flag (&80 on the last
//! block) and four spare bytes, a CRC of those, up to 256 bytes of data and the CRC of the data (CRC-16 with the
//! polynomial &1021). Read at 1200 baud or at 300.

use super::fsk::{self, Reader};
use super::signal::Edges;
use super::{Block, Meta};

/// The CRC the cassette filing system uses.
pub fn crc(bytes: &[u8]) -> u16 {
    bytes.iter().fold(0u16, |crc, b| (0..8).fold(crc ^ (u16::from(*b) << 8), |c, _| if c & 0x8000 != 0 { (c << 1) ^ 0x1021 } else { c << 1 }))
}

/// What the cassette filing system's block holds.
#[derive(Clone, Debug, Default)]
pub struct Info {
    pub name: String,
    pub load: u32,
    pub exec: u32,
    pub number: u16,
    pub flag: u8,
    pub data: Vec<u8>,
    /// Waves of carrier before the block.
    pub tone: usize,
}

pub fn decode(edges: &Edges, rising: bool, slow: bool) -> Vec<Block> {
    let t = edges.of_direction(rising);
    let per = fsk::periods(&t);
    let mut blocks = Vec::new();
    let mut from = 0;
    while let Some(tone) = fsk::find_tone(&per, from, 200) {
        from = tone.end;
        let mut reader = Reader::new(&per, tone.end, tone.wave, if slow { 4 } else { 1 });
        let Some((sync, ok)) = reader.byte(1) else { continue };
        if sync != b'*' || !ok {
            continue;
        }
        let mut framing = 0;
        let mut bytes = vec![b'*'];
        let take = |reader: &mut Reader, bytes: &mut Vec<u8>, framing: &mut usize| -> Option<u8> {
            let (b, ok) = reader.byte(1)?;
            *framing += usize::from(!ok);
            bytes.push(b);
            Some(b)
        };
        let mut header = Vec::new();
        let mut complete = true;
        'read: {
            for _ in 0..12 {
                let Some(b) = take(&mut reader, &mut bytes, &mut framing) else {
                    complete = false;
                    break 'read;
                };
                header.push(b);
                if b == 0 {
                    break;
                }
            }
            if header.last() != Some(&0) {
                complete = false;
                break 'read;
            }
            for _ in 0..17 {
                let Some(b) = take(&mut reader, &mut bytes, &mut framing) else {
                    complete = false;
                    break 'read;
                };
                header.push(b);
            }
        }
        let start_time = t[tone.end.min(t.len() - 1)];
        let mut block = Block { start: t[tone.start], end: t[reader.at.min(t.len() - 1)], speed: tone.wave / fsk::SHORT, meta: Meta::Acorn, ..Block::default() };
        if !complete {
            block.bytes = bytes;
            block.label = crate::i18n::tr("Cut short in the header").to_string();
            block.problem = crate::i18n::tr("The tape stops in the middle of a block's header.").to_string();
            block.start = start_time.min(block.start);
            blocks.push(block);
            from = reader.at;
            continue;
        }
        let name_end = header.iter().position(|b| *b == 0).unwrap_or(0);
        let name: String = header[..name_end].iter().map(|b| if (0x20..0x7F).contains(b) { *b as char } else { '?' }).collect();
        let r = &header[name_end + 1..];
        let le = |a: usize, n: usize| r[a..a + n].iter().rev().fold(0u32, |v, b| v << 8 | u32::from(*b));
        let (load, exec, number, length, flag) = (le(0, 4), le(4, 4), le(8, 2) as u16, le(10, 2) as usize, r[12]);
        let (mut crc_a, mut crc_b) = (0u8, 0u8);
        let mut got = 0;
        for k in 0..2 {
            if let Some(b) = take(&mut reader, &mut bytes, &mut framing) {
                if k == 0 { crc_a = b } else { crc_b = b }
                got += 1;
            }
        }
        let header_ok = got == 2 && u16::from_be_bytes([crc_a, crc_b]) == crc(&header);
        let mut problems: Vec<String> = Vec::new();
        if !header_ok {
            problems.push(crate::i18n::tr("The header's CRC is wrong.").to_string());
        }
        let mut data = Vec::new();
        let mut data_ok = true;
        if length > 0 && length <= 256 && got == 2 {
            let mut crc_bytes = [0u8; 2];
            let mut short = false;
            for _ in 0..length {
                match take(&mut reader, &mut bytes, &mut framing) {
                    Some(b) => data.push(b),
                    None => {
                        short = true;
                        break;
                    }
                }
            }
            if !short {
                for c in &mut crc_bytes {
                    match take(&mut reader, &mut bytes, &mut framing) {
                        Some(b) => *c = b,
                        None => short = true,
                    }
                }
            }
            data_ok = !short && u16::from_be_bytes(crc_bytes) == crc(&data);
            if short {
                problems.push(crate::i18n::tr("The tape stops in the middle of the block's data.").to_string());
            } else if !data_ok {
                problems.push(crate::i18n::tr("The data's CRC is wrong.").to_string());
            }
        } else if length > 256 {
            data_ok = false;
            problems.push(crate::i18n::tf!("The header says {length} bytes of data, more than a block holds."));
        }
        if framing > 0 {
            problems.push(crate::i18n::tf!("{framing} bytes had a bad stop bit."));
        }
        block.end = t[reader.at.min(t.len() - 1)];
        block.good = header_ok && data_ok && framing == 0 && got == 2;
        block.problem = problems.join(" ");
        block.label = if name.is_empty() { crate::i18n::tf!("Block {number}, {} bytes", data.len()) } else { crate::i18n::tf!("{name} block {number}, {} bytes", data.len()) };
        block.bytes = bytes;
        block.acorn = Info { name, load, exec, number, flag, data, tone: tone.end - tone.start };
        from = reader.at;
        blocks.push(block);
    }
    blocks
}
