//! The MSX's cassette: 1200 baud FSK, bytes of a 0 start bit, eight bits lowest first and two 1 stop bits, in blocks
//! after a tone, a long one (the BIOS's 15360 waves of 2400 Hz) before a file's header and a short one (3840)
//! before the rest.

use super::fsk::{self, Reader};
use super::signal::Edges;
use super::{Block, Meta};

/// The waves a tone has to be longer than to be a file's header's.
const LONG_ABOVE: usize = 9000;

pub fn decode(edges: &Edges, rising: bool) -> Vec<Block> {
    let t = edges.of_direction(rising);
    let per = fsk::periods(&t);
    let mut blocks = Vec::new();
    let mut from = 0;
    while let Some(tone) = fsk::find_tone(&per, from, 600) {
        from = tone.end;
        let mut reader = Reader::new(&per, tone.end, tone.wave, 1);
        let mut bytes = Vec::new();
        let mut bad = 0;
        while let Some((b, ok)) = reader.byte(2) {
            bytes.push(b);
            bad += usize::from(!ok);
            if bytes.len() > 70_000 {
                break;
            }
        }
        from = from.max(reader.at);
        // A tone that nothing followed isn't a block; a frame of garbage at its end is the quiet after it.
        if bytes.len() < 8 {
            continue;
        }
        let long_tone = tone.end - tone.start > LONG_ABOVE;
        let header = bytes.len() >= 10 && matches!(bytes[0], 0xD3 | 0xEA | 0xD0) && bytes[..10].iter().all(|b| *b == bytes[0]);
        let label = if header {
            let kind = match bytes[0] {
                0xD3 => crate::i18n::tr("BASIC program"),
                0xEA => crate::i18n::tr("ASCII file"),
                _ => crate::i18n::tr("Binary file"),
            };
            let name: String = bytes.iter().skip(10).take(6).map(|b| if (0x20..0x7F).contains(b) { *b as char } else { ' ' }).collect();
            crate::i18n::tf!("Header, {kind}: {}", name.trim_end())
        } else {
            crate::i18n::tf!("Data, {} bytes", bytes.len())
        };
        let mut block = Block { start: t[tone.start], end: t[reader.at.min(t.len() - 1)], label, speed: tone.wave / fsk::SHORT, meta: Meta::Msx { long_tone }, good: bad == 0, ..Block::default() };
        if bad > 0 {
            block.problem = crate::i18n::tf!("{bad} bytes had a bad stop bit.");
        } else if long_tone != header && header {
            block.note = crate::i18n::tr("A header, but after the short tone.").to_string();
        }
        block.bytes = bytes;
        blocks.push(block);
    }
    blocks
}
