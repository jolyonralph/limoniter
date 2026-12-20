//! SoundFont 2 files (.sf2), read to take instruments from: the RIFF chunks, the presets, their instruments and
//! zones (key and velocity ranges, root key, tuning, loop points and the volume envelope), and the 16-bit sample a
//! note of a program plays. SoundFont 3 (compressed) files and the 24-bit extension are not read.
//!
//! `pick` cuts out one sample for a note, which is what a module can hold. `player` plays SoundFonts as they're meant
//! to be, every zone, envelope, filter and modulator, straight from the samples here.

mod bank;
mod modulators;
pub mod packed;
pub mod part;
pub mod player;

use modulators::RawModulator;
use std::io::{Read, Seek, SeekFrom};
use std::ops::Range;

/// Generator numbers, as the SoundFont 2 specification lists them.
mod gen_id {
    pub const START_OFFSET: usize = 0;
    pub const END_OFFSET: usize = 1;
    pub const LOOP_START_OFFSET: usize = 2;
    pub const LOOP_END_OFFSET: usize = 3;
    pub const START_COARSE: usize = 4;
    pub const PAN: usize = 17;
    pub const ATTACK: usize = 34;
    pub const HOLD: usize = 35;
    pub const DECAY: usize = 36;
    pub const SUSTAIN: usize = 37;
    pub const RELEASE: usize = 38;
    pub const INSTRUMENT: usize = 41;
    pub const KEY_RANGE: usize = 43;
    pub const VEL_RANGE: usize = 44;
    pub const LOOP_START_COARSE: usize = 45;
    pub const END_COARSE: usize = 12;
    pub const LOOP_END_COARSE: usize = 50;
    pub const COARSE_TUNE: usize = 51;
    pub const FINE_TUNE: usize = 52;
    pub const SAMPLE_ID: usize = 53;
    pub const SAMPLE_MODES: usize = 54;
    pub const ROOT_KEY: usize = 58;
    pub const ATTENUATION: usize = 48;
    pub const COUNT: usize = 64;
}
use gen_id::*;

/// The generators of one zone; `None` is "not set here".
#[derive(Clone, Debug)]
struct Zone {
    gens: [Option<i32>; COUNT],
    mods: Vec<RawModulator>,
}

impl Zone {
    fn new() -> Zone {
        Zone { gens: [None; COUNT], mods: Vec::new() }
    }
    fn range(&self, id: usize) -> (u8, u8) {
        match self.gens[id] {
            Some(v) => ((v & 0xFF) as u8, ((v >> 8) & 0xFF) as u8),
            None => (0, 127),
        }
    }
}

#[derive(Clone, Debug)]
struct Header {
    name: String,
    start: u32,
    end: u32,
    loop_start: u32,
    loop_end: u32,
    rate: u32,
    pitch: u8,
    correction: i8,
    kind: u16,
}

#[derive(Clone, Debug)]
struct Preset {
    name: String,
    number: u16,
    bank: u16,
    global: Zone,
    zones: Vec<Zone>,
}

#[derive(Clone, Debug)]
struct Instrument {
    global: Zone,
    zones: Vec<Zone>,
}

#[derive(Clone, Debug)]
pub struct SoundFont {
    pub name: String,
    samples: Vec<i16>,
    presets: Vec<Preset>,
    instruments: Vec<Instrument>,
    headers: Vec<Header>,
}

/// A volume envelope in seconds; the sustain is a fraction of full volume.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Envelope {
    pub attack: f32,
    pub hold: f32,
    pub decay: f32,
    pub sustain: f32,
    pub release: f32,
}

/// What a note of a program plays: the sample cut out, and how it's tuned.
#[derive(Clone, Debug)]
pub struct Picked {
    pub name: String,
    pub preset: String,
    pub data: Vec<i16>,
    pub rate: u32,
    /// The MIDI key the sample sounds as at its own rate.
    pub root_key: u8,
    pub tune_cents: i32,
    /// Loop points in the cut sample, where the zone loops.
    pub looped: Option<(usize, usize)>,
    /// 0 to 1.
    pub volume: f32,
    /// -1 (left) to 1 (right).
    pub pan: f32,
    pub envelope: Envelope,
}

fn le16(b: &[u8], at: usize) -> u16 {
    b.get(at..at + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]))
}

fn le32(b: &[u8], at: usize) -> u32 {
    b.get(at..at + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn name_of(b: &[u8]) -> String {
    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    b[..end].iter().map(|&c| if (0x20..0x7F).contains(&c) { c as char } else { ' ' }).collect::<String>().trim().to_string()
}

/// The chunks of a RIFF list body: (id, data).
fn chunks(b: &[u8]) -> Vec<(&[u8], &[u8])> {
    let mut out = Vec::new();
    let mut p = 0;
    while p + 8 <= b.len() {
        let size = le32(b, p + 4) as usize;
        let end = (p + 8 + size).min(b.len());
        out.push((&b[p..p + 4], &b[p + 8..end]));
        p += 8 + size + (size & 1);
    }
    out
}

/// A list of bags and generators turned into zones: the first zone with no instrument or sample is the global one.
fn zones(bags: &[u8], gens: &[u8], mods: &[u8], from: usize, to: usize, last_gen: usize, terminal: usize) -> (Zone, Vec<Zone>) {
    let mut global = Zone::new();
    let mut out = Vec::new();
    for b in from..to {
        let gen_from = usize::from(le16(bags, b * 4));
        let gen_to = if b + 1 < bags.len() / 4 { usize::from(le16(bags, (b + 1) * 4)) } else { terminal };
        let mut z = Zone::new();
        for g in gen_from..gen_to.min(gens.len() / 4) {
            let (oper, amount) = (usize::from(le16(gens, g * 4)), le16(gens, g * 4 + 2));
            if oper < COUNT {
                z.gens[oper] = Some(if matches!(oper, KEY_RANGE | VEL_RANGE) { i32::from(amount) } else { i32::from(amount as i16) });
            }
        }
        let mod_from = usize::from(le16(bags, b * 4 + 2));
        let mod_to = if b + 1 < bags.len() / 4 { usize::from(le16(bags, (b + 1) * 4 + 2)) } else { mods.len() / 10 };
        z.mods.extend((mod_from..mod_to.min(mods.len() / 10)).map(|m| RawModulator::read(&mods[m * 10..])));
        if z.gens[last_gen].is_some() {
            out.push(z);
        } else if b == from {
            global = z;
        }
    }
    (global, out)
}

/// Where the parts of a SoundFont are in its file, by byte, so that they can be had without reading all of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Places {
    pub len: u64,
    /// What's in the list of what it says of itself, and in the one of its presets, instruments and zones.
    pub info: Range<u64>,
    pub tables: Range<u64>,
    /// The samples, two bytes each, and the third byte of each where there's one for every sample.
    pub samples: Range<u64>,
    pub low: Range<u64>,
}

impl Places {
    /// Found by going from chunk to chunk.
    pub fn find(file: &mut (impl Read + Seek)) -> std::io::Result<Option<Places>> {
        let len = file.seek(SeekFrom::End(0))?;
        let mut head = [0u8; 12];
        if len < 12 {
            return Ok(None);
        }
        file.seek(SeekFrom::Start(0))?;
        file.read_exact(&mut head)?;
        if &head[..4] != b"RIFF" || &head[8..12] != b"sfbk" {
            return Ok(None);
        }
        let mut places = Places { len, ..Places::default() };
        for (id, list) in chunk_places(file, 12..len)? {
            if &id != b"LIST" || list.end - list.start < 4 {
                continue;
            }
            let mut kind = [0u8; 4];
            file.seek(SeekFrom::Start(list.start))?;
            file.read_exact(&mut kind)?;
            let inside = list.start + 4..list.end;
            match &kind {
                b"INFO" => places.info = inside,
                b"pdta" => places.tables = inside,
                b"sdta" => {
                    for (id, body) in chunk_places(file, inside)? {
                        match &id {
                            b"smpl" => places.samples = body.start..body.end - (body.end - body.start) % 2,
                            b"sm24" => places.low = body,
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
        let count = places.count() as u64;
        let low = places.low.start;
        // With one too few, they can't be told to belong to these samples.
        places.low = if count > 0 && places.low.end - low >= count { low..low + count } else { 0..0 };
        Ok(Some(places))
    }

    /// How many samples there are.
    pub fn count(&self) -> usize {
        ((self.samples.end - self.samples.start) / 2) as usize
    }

    /// Some of the file's bytes.
    fn bytes(file: &mut (impl Read + Seek), at: &Range<u64>) -> std::io::Result<Vec<u8>> {
        file.seek(SeekFrom::Start(at.start))?;
        let mut out = Vec::new();
        file.take(at.end - at.start).read_to_end(&mut out)?;
        Ok(out)
    }
}

/// The chunks in a stretch of a file, each with its name and where its body is. The last may be cut short.
fn chunk_places(file: &mut (impl Read + Seek), within: Range<u64>) -> std::io::Result<Vec<([u8; 4], Range<u64>)>> {
    let mut out = Vec::new();
    let mut at = within.start;
    while at + 8 <= within.end {
        let mut head = [0u8; 8];
        file.seek(SeekFrom::Start(at))?;
        file.read_exact(&mut head)?;
        let size = u64::from(le32(&head, 4));
        out.push(([head[0], head[1], head[2], head[3]], at + 8..(at + 8 + size).min(within.end)));
        at += 8 + size + (size & 1);
    }
    Ok(out)
}

/// What a SoundFont says of itself, for whoever's thinking of passing it on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Words {
    pub name: String,
    pub author: String,
    pub copyright: String,
    pub comment: String,
}

impl Words {
    fn read(info: &[u8]) -> Words {
        let chunks = chunks(info);
        let of = |id: &[u8; 4]| {
            let text = chunks.iter().find(|(i, _)| i == id).map_or(&[][..], |(_, b)| b);
            let text = &text[..text.iter().position(|b| *b == 0).unwrap_or(text.len())];
            // Older ones are in whatever Windows had.
            let text = std::str::from_utf8(text).map_or_else(|_| text.iter().map(|b| char::from(*b)).collect(), str::to_string);
            text.replace("\r\n", "\n").replace(|c: char| c.is_control() && c != '\n', " ").trim().to_string()
        };
        Words { name: of(b"INAM"), author: of(b"IENG"), copyright: of(b"ICOP"), comment: of(b"ICMT") }
    }
}

/// So many samples, read a little at a time so there's never a second copy of them.
fn read_samples(file: &mut impl Read, count: usize) -> std::io::Result<Vec<i16>> {
    let mut out = Vec::new();
    out.try_reserve_exact(count).map_err(|_| std::io::ErrorKind::OutOfMemory)?;
    let mut some = vec![0u8; (count * 2).min(1 << 20)];
    while out.len() < count {
        let now = ((count - out.len()) * 2).min(some.len());
        file.read_exact(&mut some[..now])?;
        out.extend(some[..now].as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)));
    }
    Ok(out)
}

impl SoundFont {
    #[cfg(test)]
    pub fn read(bytes: &[u8]) -> Result<SoundFont, String> {
        SoundFont::read_from(&mut std::io::Cursor::new(bytes))
    }

    pub fn read_from(file: &mut (impl Read + Seek)) -> Result<SoundFont, String> {
        let wrong = |e: std::io::Error| crate::i18n::tf!("The SoundFont couldn't be read ({e}).");
        let Some(places) = Places::find(file).map_err(wrong)? else {
            return Err(crate::i18n::tr("This isn't a SoundFont 2 file: it doesn't start RIFF, sfbk.").into());
        };
        let info = Places::bytes(file, &places.info).map_err(wrong)?;
        let tables = Places::bytes(file, &places.tables).map_err(wrong)?;
        let mut font = SoundFont::of_tables(&info, &tables)?;
        if places.count() == 0 {
            return Err(crate::i18n::tr("The SoundFont is missing its presets, instruments or samples.").into());
        }
        file.seek(SeekFrom::Start(places.samples.start)).map_err(wrong)?;
        font.samples = read_samples(file, places.count()).map_err(wrong)?;
        Ok(font)
    }

    /// All of one but its samples.
    fn of_tables(info: &[u8], tables: &[u8]) -> Result<SoundFont, String> {
        let mut name = String::new();
        for (id, body) in chunks(info) {
            if id == b"INAM" {
                name = name_of(body);
            }
            if id == b"ifil" && le16(body, 0) >= 3 {
                return Err(crate::i18n::tr("This is a SoundFont 3 file, with compressed samples, which isn't read.").into());
            }
        }
        let pdta = chunks(tables);
        let get = |id: &[u8]| pdta.iter().find(|(i, _)| *i == id).map_or(&[][..], |(_, d)| d);
        let (phdr, pbag, pgen, inst, ibag, igen, shdr) = (get(b"phdr"), get(b"pbag"), get(b"pgen"), get(b"inst"), get(b"ibag"), get(b"igen"), get(b"shdr"));
        let (pmod, imod) = (get(b"pmod"), get(b"imod"));
        if phdr.len() < 38 * 2 || inst.len() < 22 * 2 || shdr.len() < 46 * 2 {
            return Err(crate::i18n::tr("The SoundFont is missing its presets, instruments or samples.").into());
        }
        let headers: Vec<Header> = (0..shdr.len() / 46 - 1)
            .map(|i| {
                let h = &shdr[i * 46..];
                Header { name: name_of(&h[..20]), start: le32(h, 20), end: le32(h, 24), loop_start: le32(h, 28), loop_end: le32(h, 32), rate: le32(h, 36), pitch: h[40], correction: h[41] as i8, kind: le16(h, 44) }
            })
            .collect();
        let count = inst.len() / 22 - 1;
        let instruments: Vec<Instrument> = (0..count)
            .map(|i| {
                let (from, to) = (usize::from(le16(inst, i * 22 + 20)), usize::from(le16(inst, (i + 1) * 22 + 20)));
                let (global, zs) = zones(ibag, igen, imod, from, to.min(ibag.len() / 4), SAMPLE_ID, igen.len() / 4);
                Instrument { global, zones: zs }
            })
            .collect();
        let count = phdr.len() / 38 - 1;
        let presets: Vec<Preset> = (0..count)
            .map(|i| {
                let h = &phdr[i * 38..];
                let (from, to) = (usize::from(le16(h, 24)), usize::from(le16(phdr, (i + 1) * 38 + 24)));
                let (global, zs) = zones(pbag, pgen, pmod, from, to.min(pbag.len() / 4), INSTRUMENT, pgen.len() / 4);
                Preset { name: name_of(&h[..20]), number: le16(h, 20), bank: le16(h, 22), global, zones: zs }
            })
            .collect();
        Ok(SoundFont { name, samples: Vec::new(), presets, instruments, headers })
    }

    fn find_preset(&self, bank: u16, program: u8) -> Option<&Preset> {
        let program = u16::from(program);
        let exact = self.presets.iter().find(|p| p.bank == bank && p.number == program);
        if bank == 128 {
            // A drum kit by its number, else the first one there is.
            return exact.or_else(|| self.presets.iter().find(|p| p.bank == 128 && p.number == 0)).or_else(|| self.presets.iter().find(|p| p.bank == 128));
        }
        exact.or_else(|| self.presets.iter().find(|p| p.bank == 0 && p.number == program))
    }

    /// Whether the font has this program (bank 128 for drums).
    pub fn has(&self, bank: u16, program: u8) -> bool {
        self.find_preset(bank, program).is_some_and(|p| !p.zones.is_empty())
    }

    /// The sample a key at a velocity plays in a program, from the first zone that covers both.
    pub fn pick(&self, bank: u16, program: u8, key: u8, velocity: u8) -> Option<Picked> {
        let preset = self.find_preset(bank, program)?;
        for pz in &preset.zones {
            let (lo, hi) = pz.range(KEY_RANGE);
            let (vlo, vhi) = pz.range(VEL_RANGE);
            let in_preset = (lo..=hi).contains(&key) && (vlo..=vhi).contains(&velocity);
            let in_global = {
                let (glo, ghi) = preset.global.range(KEY_RANGE);
                (glo..=ghi).contains(&key)
            };
            if !in_preset || !in_global {
                continue;
            }
            let Some(inst) = pz.gens[INSTRUMENT].and_then(|i| self.instruments.get(i as usize)) else { continue };
            for iz in &inst.zones {
                let (ilo, ihi) = iz.range(KEY_RANGE);
                let (ivlo, ivhi) = iz.range(VEL_RANGE);
                if !(ilo..=ihi).contains(&key) || !(ivlo..=ivhi).contains(&velocity) {
                    continue;
                }
                // The instrument's own generators, then the preset's added to them.
                let mut g = [0i32; COUNT];
                let mut set = [false; COUNT];
                for (i, v) in inst.global.gens.iter().enumerate() {
                    if let Some(v) = v {
                        g[i] = *v;
                        set[i] = true;
                    }
                }
                for (i, v) in iz.gens.iter().enumerate() {
                    if let Some(v) = v {
                        g[i] = *v;
                        set[i] = true;
                    }
                }
                for z in [&preset.global, pz] {
                    for id in [COARSE_TUNE, FINE_TUNE, ATTENUATION, PAN] {
                        if let Some(v) = z.gens[id] {
                            g[id] += v;
                        }
                    }
                }
                let Some(h) = self.headers.get(g[SAMPLE_ID] as usize) else { continue };
                return self.cut(h, &g, &set, preset);
            }
        }
        None
    }

    fn cut(&self, h: &Header, g: &[i32; COUNT], set: &[bool; COUNT], preset: &Preset) -> Option<Picked> {
        let offset = |fine: usize, coarse: usize| i64::from(g[fine]) + 32768 * i64::from(g[coarse]);
        let start = i64::from(h.start) + offset(START_OFFSET, START_COARSE);
        let end = i64::from(h.end) + offset(END_OFFSET, END_COARSE);
        let (start, end) = (start.max(0) as usize, (end.max(0) as usize).min(self.samples.len()));
        if end <= start + 1 {
            return None;
        }
        let data = self.samples[start..end].to_vec();
        let loop_start = i64::from(h.loop_start) + offset(LOOP_START_OFFSET, LOOP_START_COARSE) - start as i64;
        let loop_end = i64::from(h.loop_end) + offset(LOOP_END_OFFSET, LOOP_END_COARSE) - start as i64;
        let loops = g[SAMPLE_MODES] & 1 == 1 && loop_start >= 0 && loop_end > loop_start + 1 && (loop_end as usize) <= data.len();
        let seconds = |id: usize, default: f32| if set[id] { 2f32.powf(g[id] as f32 / 1200.0) } else { default };
        let seconds = |id: usize| seconds(id, 0.001).min(20.0);
        let root = if set[ROOT_KEY] && (0..128).contains(&g[ROOT_KEY]) { g[ROOT_KEY] as u8 } else if h.pitch < 128 { h.pitch } else { 60 };
        Some(Picked {
            name: h.name.clone(),
            preset: preset.name.clone(),
            data,
            rate: h.rate.clamp(1000, 192_000),
            root_key: root,
            tune_cents: g[COARSE_TUNE] * 100 + g[FINE_TUNE] + i32::from(h.correction),
            looped: loops.then_some((loop_start as usize, loop_end as usize)),
            volume: 10f32.powf(-(g[ATTENUATION].clamp(0, 1440) as f32) / 200.0),
            pan: (g[PAN] as f32 / 500.0).clamp(-1.0, 1.0),
            envelope: Envelope {
                attack: seconds(ATTACK),
                hold: seconds(HOLD),
                decay: seconds(DECAY),
                sustain: if set[SUSTAIN] { 10f32.powf(-(g[SUSTAIN].clamp(0, 1440) as f32) / 200.0) } else { 1.0 },
                release: seconds(RELEASE).max(0.02),
            },
        })
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub(super) fn chunk(id: &[u8], body: &[u8]) -> Vec<u8> {
        let mut out = id.to_vec();
        out.extend((body.len() as u32).to_le_bytes());
        out.extend(body);
        if body.len() % 2 == 1 {
            out.push(0);
        }
        out
    }

    pub(super) fn list(kind: &[u8], parts: &[Vec<u8>]) -> Vec<u8> {
        let mut body = kind.to_vec();
        for p in parts {
            body.extend(p);
        }
        chunk(b"LIST", &body)
    }

    pub(super) fn padded(name: &str) -> Vec<u8> {
        let mut v = name.as_bytes().to_vec();
        v.resize(20, 0);
        v
    }

    pub(super) fn gen_(oper: u16, amount: u16) -> Vec<u8> {
        let mut v = oper.to_le_bytes().to_vec();
        v.extend(amount.to_le_bytes());
        v
    }

    /// A SoundFont with two samples (a sine of 100 points at 22050 Hz, root 60, looped; a short click), an instrument
    /// of both split at key 72, and presets: bank 0 program 5 ("Test Sine") and bank 128 program 0 ("Drums", all
    /// keys the click).
    pub fn tiny() -> Vec<u8> {
        let mut smpl = Vec::new();
        for i in 0..400 {
            smpl.extend((((i as f32 * std::f32::consts::TAU / 100.0).sin() * 12000.0) as i16).to_le_bytes());
        }
        for i in 0..50 {
            smpl.extend(((if i < 5 { 20000 } else { 0 }) as i16).to_le_bytes());
        }
        let sh = |name: &str, start: u32, end: u32, ls: u32, le: u32, pitch: u8| {
            let mut v = padded(name);
            for x in [start, end, ls, le, 22050] {
                v.extend(x.to_le_bytes());
            }
            v.push(pitch);
            v.push(0);
            v.extend(0u16.to_le_bytes());
            v.extend(1u16.to_le_bytes());
            v
        };
        let mut shdr = sh("sine", 0, 400, 100, 300, 60);
        shdr.extend(sh("click", 400, 450, 400, 450, 36));
        shdr.extend(sh("EOS", 0, 0, 0, 0, 0));
        // Instrument 0: sine for keys 0 to 71 looped, an octave-shifted copy for 72 and up. Instrument 1: the click.
        let mut igen = Vec::new();
        for (lo, hi, mode, tune) in [(0u8, 71u8, 1u16, 0u16), (72, 127, 1, 0xFF9C)] {
            igen.extend(gen_(KEY_RANGE as u16, u16::from(lo) | (u16::from(hi) << 8)));
            igen.extend(gen_(SAMPLE_MODES as u16, mode));
            igen.extend(gen_(FINE_TUNE as u16, tune));
            igen.extend(gen_(SAMPLE_ID as u16, 0));
        }
        let ibag: Vec<u8> = [0u16, 4, 8, 9].iter().flat_map(|&g| [g.to_le_bytes(), [0, 0]].concat()).collect();
        igen.extend(gen_(SAMPLE_ID as u16, 1));
        igen.extend(gen_(0, 0));
        let mut inst = padded("Sine");
        inst.extend(0u16.to_le_bytes());
        inst.extend(padded("Click"));
        inst.extend(2u16.to_le_bytes());
        inst.extend(padded("EOI"));
        inst.extend(3u16.to_le_bytes());
        let pbag: Vec<u8> = [0u16, 1, 2, 2].iter().flat_map(|&g| [g.to_le_bytes(), [0, 0]].concat()).collect();
        let mut pgen = gen_(INSTRUMENT as u16, 0);
        pgen.extend(gen_(INSTRUMENT as u16, 1));
        pgen.extend(gen_(0, 0));
        let ph = |name: &str, number: u16, bank: u16, bag: u16| {
            let mut v = padded(name);
            v.extend(number.to_le_bytes());
            v.extend(bank.to_le_bytes());
            v.extend(bag.to_le_bytes());
            v.extend([0u8; 12]);
            v
        };
        let mut phdr = ph("Test Sine", 5, 0, 0);
        phdr.extend(ph("Drums", 0, 128, 1));
        phdr.extend(ph("EOP", 0, 0, 2));
        let info = list(b"INFO", &[chunk(b"ifil", &[2, 0, 1, 0]), chunk(b"INAM", b"Tiny test font\0")]);
        let sdta = list(b"sdta", &[chunk(b"smpl", &smpl)]);
        let pdta = list(
            b"pdta",
            &[chunk(b"phdr", &phdr), chunk(b"pbag", &pbag), chunk(b"pmod", &[0; 10]), chunk(b"pgen", &pgen), chunk(b"inst", &inst), chunk(b"ibag", &ibag), chunk(b"imod", &[0; 10]), chunk(b"igen", &igen), chunk(b"shdr", &shdr)],
        );
        let mut body = b"sfbk".to_vec();
        for p in [info, sdta, pdta] {
            body.extend(p);
        }
        chunk(b"RIFF", &body)
    }

    #[test]
    fn reads_presets_zones_and_cuts_samples() {
        let sf = SoundFont::read(&tiny()).unwrap();
        assert_eq!(sf.name, "Tiny test font");
        assert!(sf.has(0, 5));
        assert!(sf.has(128, 0));
        assert!(!sf.has(0, 6));
        let low = sf.pick(0, 5, 60, 100).unwrap();
        assert_eq!((low.root_key, low.rate, low.data.len()), (60, 22050, 400));
        assert_eq!(low.looped, Some((100, 300)));
        let high = sf.pick(0, 5, 80, 100).unwrap();
        assert_eq!(high.tune_cents, -100);
        // A drum key gets the click from the drum kit, whatever the program asked.
        let drum = sf.pick(128, 9, 38, 100).unwrap();
        assert_eq!((drum.data.len(), drum.looped), (50, None));
        assert!(SoundFont::read(b"RIFF\0\0\0\0WAVE").is_err());
        for n in (0..tiny().len()).step_by(7) {
            let _ = SoundFont::read(&tiny()[..n]);
        }
    }
}
