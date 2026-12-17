//! The tape images and files a reading is written as.

use super::{Block, Edges, Machine, Meta, Reading};

/// A tape image: its bytes, the ending it's saved with, and what it's called.
pub struct Image {
    pub ending: &'static str,
    pub kind: String,
    pub bytes: Vec<u8>,
    pub notes: Vec<String>,
}

/// A file found on a tape.
pub struct SavedFile {
    pub name: String,
    pub bytes: Vec<u8>,
    pub good: bool,
}

fn real(reading: &Reading) -> impl Iterator<Item = &Block> {
    reading.blocks.iter()
}

/// The tape image for a reading, in the format its machine's emulators and Limoniter's own tape browser read.
pub fn image(reading: &Reading, edges: &Edges) -> Option<Image> {
    let mut notes = Vec::new();
    let (ending, kind, bytes) = match reading.machine {
        Machine::Spectrum | Machine::Cpc => {
            let ending = if reading.machine == Machine::Cpc { "cdt" } else { "tzx" };
            (ending, if ending == "cdt" { crate::i18n::tr("Amstrad CPC tape (CDT)") } else { crate::i18n::tr("ZX Spectrum tape (TZX)") }.to_string(), tzx(reading))
        }
        Machine::Zx81 | Machine::Zx80 => {
            let block = reading.blocks.first()?;
            let (name, program) = super::zx81::split(&block.bytes);
            let _ = name;
            (if reading.machine == Machine::Zx80 { "o" } else { "p" }, crate::i18n::tr("ZX81 or ZX80 program").to_string(), program.to_vec())
        }
        Machine::Commodore => {
            let speed = mean_speed(reading);
            ("tap", crate::i18n::tr("Commodore tape (TAP)").to_string(), c64_tap(edges, reading.rising, speed))
        }
        Machine::Bbc => ("uef", crate::i18n::tr("BBC Micro and Electron tape (UEF)").to_string(), uef(reading)),
        Machine::Msx => ("cas", crate::i18n::tr("MSX cassette (CAS)").to_string(), cas(reading)),
        // A VZ tape is kept as its first file; the rest are in the files.
        Machine::Vz => ("vz", crate::i18n::tr("VZ200 program (VZ)").to_string(), reading.blocks.first()?.bytes.clone()),
    };
    if reading.machine == Machine::Spectrum && reading.blocks.iter().any(|b| b.unchecked && b.meta != Meta::Unknown) {
        notes.push(crate::i18n::tr("Fast blocks are kept with the timings measured on the tape.").to_string());
    }
    if matches!(reading.machine, Machine::Zx81 | Machine::Zx80 | Machine::Vz) && reading.blocks.len() > 1 {
        notes.push(crate::i18n::tr("Only the first program is in the image; the rest are in the files.").to_string());
    }
    if bytes.is_empty() {
        return None;
    }
    Some(Image { ending, kind, bytes, notes })
}

/// A Spectrum `.tap` of the standard blocks, bad ones kept as they were read.
#[cfg(test)]
pub fn tap(reading: &Reading) -> Vec<u8> {
    let mut out = Vec::new();
    for b in real(reading).filter(|b| b.meta == Meta::Spectrum && !b.unchecked) {
        out.extend_from_slice(&(b.bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&b.bytes);
    }
    out
}

fn mean_speed(reading: &Reading) -> f64 {
    let speeds: Vec<f64> = real(reading).filter(|b| b.speed > 0.0).map(|b| b.speed).collect();
    if speeds.is_empty() { 1.0 } else { speeds.iter().sum::<f64>() / speeds.len() as f64 }
}

const CLOCK: f64 = 3_500_000.0;
const CSW_RATE: u32 = 96_000;

fn tstates(seconds: f64) -> u16 {
    (seconds * CLOCK).round().clamp(1.0, 65535.0) as u16
}

fn csw(out: &mut Vec<u8>, pulses: &[f64], pause_ms: u16) {
    let mut data = Vec::new();
    let mut carry = 0.0;
    for &p in pulses {
        let exact = p * f64::from(CSW_RATE) + carry;
        let n = exact.round().max(1.0);
        carry = exact - n;
        if n < 256.0 {
            data.push(n as u8);
        } else {
            data.push(0);
            data.extend_from_slice(&(n as u32).to_le_bytes());
        }
    }
    out.push(0x18);
    out.extend_from_slice(&((10 + data.len()) as u32).to_le_bytes());
    out.extend_from_slice(&pause_ms.to_le_bytes());
    out.extend_from_slice(&CSW_RATE.to_le_bytes()[..3]);
    out.push(1);
    out.extend_from_slice(&(pulses.len() as u32).to_le_bytes());
    out.extend_from_slice(&data);
}

fn text(out: &mut Vec<u8>, message: &str) {
    let bytes: Vec<u8> = message.bytes().filter(u8::is_ascii).take(255).collect();
    out.push(0x30);
    out.push(bytes.len() as u8);
    out.extend_from_slice(&bytes);
}

/// A TZX (or a CDT) of the blocks: standard speed blocks where the tape's speed was near right, turbo blocks with the
/// timings measured where it wasn't, and the pulses as a CSW recording for what was bad or not understood.
pub fn tzx(reading: &Reading) -> Vec<u8> {
    let mut out = b"ZXTape!\x1A\x01\x14".to_vec();
    let blocks = &reading.blocks;
    for (n, b) in blocks.iter().enumerate() {
        let gap = blocks.get(n + 1).map_or(1.0, |next| (next.start - b.end).max(0.0));
        let pause = ((gap * 1000.0).round() as i64).clamp(1, 65535) as u16;
        if b.meta == Meta::Unknown {
            csw(&mut out, &b.pulses, 1);
            continue;
        }
        if !b.good && !b.pulses.is_empty() {
            text(&mut out, &crate::i18n::tf!("Bad block at {:.1} s: {}", b.start, b.problem));
            csw(&mut out, &b.pulses, pause);
            continue;
        }
        let standard = !b.unchecked && (b.speed - 1.0).abs() < 0.04;
        if standard {
            out.push(0x10);
            out.extend_from_slice(&pause.to_le_bytes());
            out.extend_from_slice(&(b.bytes.len() as u16).to_le_bytes());
            out.extend_from_slice(&b.bytes);
        } else {
            let t = &b.timing;
            out.push(0x11);
            for v in [tstates(t.pilot), tstates(t.sync1), tstates(t.sync2), tstates(t.zero), tstates(t.one), t.pilots.min(65535) as u16] {
                out.extend_from_slice(&v.to_le_bytes());
            }
            out.push(if t.spare_bits == 0 { 8 } else { t.spare_bits });
            out.extend_from_slice(&pause.to_le_bytes());
            out.extend_from_slice(&(b.bytes.len() as u32).to_le_bytes()[..3]);
            out.extend_from_slice(&b.bytes);
        }
    }
    out
}

/// The tape's pulses as a Commodore TAP (version 1), whole, so that a turbo loader is kept. Pulses are the time
/// between edges going the same way, in eighths of a cycle of the PAL machine's clock, set right for the speed.
pub fn c64_tap(edges: &Edges, rising: bool, speed: f64) -> Vec<u8> {
    let t = edges.of_direction(rising);
    let mut data = Vec::with_capacity(t.len());
    for w in t.windows(2) {
        let cycles = (w[1] - w[0]) / speed.max(0.1) * 985_248.0;
        let units = (cycles / 8.0).round();
        if (1.0..=255.0).contains(&units) {
            data.push(units as u8);
        } else {
            data.push(0);
            data.extend_from_slice(&(cycles.round() as u32).to_le_bytes()[..3]);
        }
    }
    let mut out = b"C64-TAPE-RAW".to_vec();
    out.extend([1, 0, 0, 0]);
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend(data);
    out
}

/// A UEF: the tape's origin, its baud rate if 300, and each block with its carrier tone before it.
pub fn uef(reading: &Reading) -> Vec<u8> {
    let mut out = b"UEF File!\0\x0A\x00".to_vec();
    let mut chunk = |id: u16, body: &[u8]| {
        out.extend_from_slice(&id.to_le_bytes());
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(body);
    };
    chunk(0x0000, b"Limoniter tape reader\0");
    if reading.slow {
        chunk(0x0117, &300u16.to_le_bytes());
    }
    for b in real(reading) {
        chunk(0x0110, &(b.acorn.tone.clamp(1, 65535) as u16).to_le_bytes());
        chunk(0x0100, &b.bytes);
    }
    out
}

/// An MSX CAS: each block after the marker, at an eight-byte boundary.
pub fn cas(reading: &Reading) -> Vec<u8> {
    let mut out = Vec::new();
    for b in real(reading) {
        while out.len() % 8 != 0 {
            out.push(0);
        }
        out.extend_from_slice(&[0x1F, 0xA6, 0xDE, 0xBA, 0xCC, 0x13, 0x7D, 0x74]);
        out.extend_from_slice(&b.bytes);
    }
    out
}

fn clean(name: &str) -> String {
    let c: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == ' ' { c } else { '_' }).collect();
    let c = c.trim().to_string();
    if c.is_empty() { "tape".to_string() } else { c }
}

fn unique(files: &[SavedFile], name: String, ending: &str) -> String {
    let mut candidate = format!("{name}.{ending}");
    let mut n = 2;
    while files.iter().any(|f| f.name == candidate) {
        candidate = format!("{name}-{n}.{ending}");
        n += 1;
    }
    candidate
}

/// The files on the tape: Commodore programs as `.prg`, Spectrum files as `.tap` each, BBC files as their data with
/// a `.inf` beside, ZX81 and ZX80 programs as `.p` and `.o`, and MSX files as `.cas`.
pub fn files(reading: &Reading) -> Vec<SavedFile> {
    let mut files: Vec<SavedFile> = Vec::new();
    match reading.machine {
        Machine::Commodore => {
            let blocks: Vec<&Block> = real(reading).collect();
            let mut n = 0;
            while n < blocks.len() {
                let h = blocks[n];
                if h.bytes.len() == 192 && matches!(h.bytes[0], 1 | 3) && n + 1 < blocks.len() {
                    let d = blocks[n + 1];
                    let start = [h.bytes[1], h.bytes[2]];
                    let end = u16::from_le_bytes([h.bytes[3], h.bytes[4]]);
                    let expected = usize::from(end.wrapping_sub(u16::from_le_bytes(start)));
                    let mut data = d.bytes.clone();
                    let sized = data.len() == expected;
                    data.truncate(expected);
                    let mut bytes = start.to_vec();
                    bytes.extend(data);
                    let name: String = h.bytes[5..21].iter().map(|b| if (0x20..0x7F).contains(b) { *b as char } else { ' ' }).collect();
                    let good = h.good && d.good && sized;
                    let stem = clean(&name) + if good { "" } else { "-bad" };
                    let name = unique(&files, stem, "prg");
                    files.push(SavedFile { name, bytes, good });
                    n += 2;
                } else {
                    n += 1;
                }
            }
        }
        Machine::Spectrum => {
            let blocks: Vec<&Block> = real(reading).filter(|b| b.meta == Meta::Spectrum && !b.unchecked).collect();
            let mut n = 0;
            while n < blocks.len() {
                let b = blocks[n];
                let header = b.bytes.len() == 19 && b.bytes[0] == 0;
                let mut bytes = Vec::new();
                let mut good = b.good;
                let mut take = 1;
                let mut name = String::from("block");
                if header {
                    name = String::from_utf8_lossy(&b.bytes[2..12]).trim_end().to_string();
                    if let Some(d) = blocks.get(n + 1).filter(|d| d.bytes.first() != Some(&0) || d.bytes.len() != 19) {
                        take = 2;
                        good &= d.good;
                        bytes.extend((b.bytes.len() as u16).to_le_bytes());
                        bytes.extend(&b.bytes);
                        bytes.extend((d.bytes.len() as u16).to_le_bytes());
                        bytes.extend(&d.bytes);
                    }
                }
                if bytes.is_empty() {
                    bytes.extend((b.bytes.len() as u16).to_le_bytes());
                    bytes.extend(&b.bytes);
                }
                let stem = clean(&name) + if good { "" } else { "-bad" };
                let name = unique(&files, stem, "tap");
                files.push(SavedFile { name, bytes, good });
                n += take;
            }
        }
        Machine::Bbc => {
            let mut at = 0;
            let blocks: Vec<&Block> = real(reading).collect();
            while at < blocks.len() {
                let first = &blocks[at];
                let name = first.acorn.name.clone();
                let mut data = Vec::new();
                let mut good = true;
                let mut end = at;
                while end < blocks.len() && blocks[end].acorn.name == name {
                    data.extend_from_slice(&blocks[end].acorn.data);
                    good &= blocks[end].good;
                    let last = blocks[end].acorn.flag & 0x80 != 0;
                    end += 1;
                    if last {
                        break;
                    }
                }
                let basic = first.acorn.exec & 0xFFFF == 0x8023 || first.acorn.exec & 0xFFFF == 0x801F;
                let stem = clean(&name) + if good { "" } else { "-bad" };
                let file = unique(&files, stem, if basic { "bbc" } else { "bin" });
                let inf = format!("{} {:06X} {:06X} {:06X}\n", clean(&name), first.acorn.load & 0xFFFFFF, first.acorn.exec & 0xFFFFFF, data.len());
                files.push(SavedFile { name: format!("{file}.inf"), bytes: inf.into_bytes(), good });
                files.push(SavedFile { name: file, bytes: data, good });
                at = end.max(at + 1);
            }
        }
        Machine::Zx81 | Machine::Zx80 => {
            for b in real(reading) {
                let (name, program) = super::zx81::split(&b.bytes);
                let stem = clean(&name.unwrap_or_else(|| "program".into())) + if b.good { "" } else { "-bad" };
                let file = unique(&files, stem, if reading.machine == Machine::Zx80 { "o" } else { "p" });
                files.push(SavedFile { name: file, bytes: program.to_vec(), good: b.good });
            }
        }
        Machine::Msx => {
            let mut n = 0;
            let blocks: Vec<&Block> = real(reading).collect();
            while n < blocks.len() {
                let mut one = reading_with(reading, &blocks[n..(n + 2).min(blocks.len())]);
                let b = blocks[n];
                let (stem, take) = if matches!(b.meta, Meta::Msx { long_tone: true }) || b.label.starts_with("Header") { (clean(b.label.rsplit(": ").next().unwrap_or("tape")), 2) } else { ("data".to_string(), 1) };
                if take == 1 {
                    one = reading_with(reading, &blocks[n..=n]);
                }
                let good = blocks[n..(n + take).min(blocks.len())].iter().all(|b| b.good);
                let file = unique(&files, stem + if good { "" } else { "-bad" }, "cas");
                files.push(SavedFile { name: file, bytes: cas(&one), good });
                n += take;
            }
        }
        Machine::Vz => {
            for b in real(reading) {
                let name = crate::msbasic_z80::read_vz(&b.bytes).map(|(name, ..)| name).unwrap_or_default();
                let file = unique(&files, clean(if name.is_empty() { "program" } else { &name }), "vz");
                files.push(SavedFile { name: file, bytes: b.bytes.clone(), good: b.good });
            }
        }
        Machine::Cpc => {}
    }
    files
}

fn reading_with(reading: &Reading, blocks: &[&Block]) -> Reading {
    Reading { machine: reading.machine, blocks: blocks.iter().map(|b| (*b).clone()).collect(), rising: reading.rising, seconds: reading.seconds, others: Vec::new(), slow: reading.slow }
}
