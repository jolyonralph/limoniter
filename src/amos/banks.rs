//! AMOS memory banks: the sprites, icons, pictures, samples, music and data AMOS keeps beside a program, in a bank
//! file of their own (.abk, one bank; .abs, a set) or after a program's code ("AmBs"). Each kind is taken out as
//! what it is (a PNG, a WAV, a ProTracker module, text) and a PNG, WAV or module can be turned into a bank again.
//!
//! The formats are as Stuart Caie's amostools (MIT licence) and the AMOS file format notes on exotica.org.uk have
//! them. A bank is "AmSp" or "AmIc" (sprites or icons, which have no name), or "AmBk": its number, a flag word, its
//! length (low 28 bits, counting the 8-letter name) and the name, then the bank's own bytes.
//!
//! Not understood, so kept as the bytes they are: AMOS's own Music banks, AMOS Professional's Resource images, and
//! the data banks programs make for themselves.

use crate::pictures::Picture;

/// How the banks are kept in a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// After an AMOS program's code.
    Program,
    /// A set of banks, an .abs file.
    Set,
    /// One bank alone, an .abk file.
    Single,
}

/// What a bank holds, from its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Sprites,
    Icons,
    PacPic,
    Samples,
    Tracker,
    Music,
    Amal,
    Resource,
    Other(String),
}

impl Kind {
    pub fn of_name(name: &str) -> Kind {
        match name.trim() {
            "Pac.Pic." => Kind::PacPic,
            "Samples" => Kind::Samples,
            "Tracker" => Kind::Tracker,
            "Music" => Kind::Music,
            "Amal" => Kind::Amal,
            "Resource" => Kind::Resource,
            other => Kind::Other(other.to_string()),
        }
    }

    /// The name as a bank spells it, in eight letters.
    fn spelled(&self) -> String {
        let name = match self {
            Kind::PacPic => "Pac.Pic.",
            Kind::Samples => "Samples",
            Kind::Tracker => "Tracker",
            Kind::Music => "Music",
            Kind::Amal => "Amal",
            Kind::Resource => "Resource",
            Kind::Other(name) => name,
            Kind::Sprites | Kind::Icons => "",
        };
        format!("{name:<8.8}")
    }

    pub fn title(&self) -> String {
        match self {
            Kind::Sprites => "Sprites".into(),
            Kind::Icons => "Icons".into(),
            Kind::PacPic => "Packed picture".into(),
            Kind::Samples => "Samples".into(),
            Kind::Tracker => "Tracker music".into(),
            Kind::Music => "Music".into(),
            Kind::Amal => "AMAL programs".into(),
            Kind::Resource => "Resource".into(),
            Kind::Other(name) => name.clone(),
        }
    }
}

/// One memory bank, as it's kept in a file (its header and all).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bank {
    pub number: u16,
    pub kind: Kind,
    pub bytes: Vec<u8>,
}

fn w(b: &[u8], at: usize) -> u16 {
    b.get(at..at + 2).map_or(0, |s| u16::from_be_bytes([s[0], s[1]]))
}

fn l(b: &[u8], at: usize) -> u32 {
    b.get(at..at + 4).map_or(0, |s| u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
}

impl Bank {
    /// The bank starting at the front of `data`, however long it says it is.
    pub fn parse(data: &[u8]) -> Result<Bank, String> {
        let short = || crate::i18n::tr("A memory bank ends before it should.").to_string();
        match data.get(..4) {
            Some(b"AmSp") | Some(b"AmIc") => {
                let icons = &data[..4] == b"AmIc";
                let count = usize::from(w(data, 4));
                let mut at = 6;
                for _ in 0..count {
                    if at + 10 > data.len() {
                        return Err(short());
                    }
                    at += 10 + usize::from(w(data, at)) * 2 * usize::from(w(data, at + 2)) * usize::from(w(data, at + 4));
                }
                at += 64;
                if at > data.len() {
                    return Err(short());
                }
                Ok(Bank { number: if icons { 2 } else { 1 }, kind: if icons { Kind::Icons } else { Kind::Sprites }, bytes: data[..at].to_vec() })
            }
            Some(b"AmBk") => {
                if data.len() < 20 {
                    return Err(short());
                }
                let length = (l(data, 8) & 0x0FFF_FFFF) as usize + 12;
                if length < 20 || length > data.len() {
                    return Err(short());
                }
                let name: String = data[12..20].iter().map(|&b| if (0x20..0x7F).contains(&b) { b as char } else { ' ' }).collect();
                Ok(Bank { number: w(data, 4), kind: Kind::of_name(&name), bytes: data[..length].to_vec() })
            }
            _ => Err(crate::i18n::tr("This isn't an AMOS memory bank: it starts AmSp, AmIc or AmBk.").into()),
        }
    }

    /// A bank of this kind round some bytes. Sound and music wants chip memory, which is the flag word's 0.
    pub fn named(number: u16, kind: Kind, payload: &[u8]) -> Bank {
        let chip = matches!(kind, Kind::Samples | Kind::Tracker | Kind::Music);
        let mut bytes = b"AmBk".to_vec();
        bytes.extend(number.to_be_bytes());
        bytes.extend(u16::from(!chip).to_be_bytes());
        bytes.extend((0x8000_0000 | (payload.len() as u32 + 8)).to_be_bytes());
        bytes.extend(kind.spelled().bytes());
        bytes.extend(payload);
        Bank { number, kind, bytes }
    }

    /// What's after a named bank's header: its own bytes. Sprites and icons have no header to take off.
    pub fn payload(&self) -> &[u8] {
        match self.kind {
            Kind::Sprites | Kind::Icons => &self.bytes,
            _ => self.bytes.get(20..).unwrap_or(&[]),
        }
    }
}

/// Banks, and how they were kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Set {
    pub form: Form,
    /// The program a Program's banks come after: its header and code, as they were.
    pub prefix: Vec<u8>,
    pub banks: Vec<Bank>,
    pub notes: Vec<String>,
}

/// Whether bytes are a bank or set of banks on their own.
pub fn looks_like(data: &[u8]) -> bool {
    data.len() >= 6 && (data.starts_with(b"AmBs") || data.starts_with(b"AmBk") || data.starts_with(b"AmSp") || data.starts_with(b"AmIc"))
}

/// Whether the front of an AMOS program shows it has memory banks: false too where the banks lie beyond what's given.
pub fn program_has_banks(head: &[u8]) -> bool {
    if !super::looks_like(head) {
        return false;
    }
    let code = l(head, 16) as usize;
    head.get(20 + code..20 + code + 6).is_some_and(|b| &b[..4] == b"AmBs" && u16::from_be_bytes([b[4], b[5]]) > 0)
}

impl Set {
    pub fn parse(data: &[u8]) -> Result<Set, String> {
        let (form, prefix, rest) = if super::looks_like(data) {
            let end = 20 + (l(data, 16) as usize).min(data.len() - 20);
            (Form::Program, data[..end].to_vec(), &data[end..])
        } else if data.starts_with(b"AmBs") {
            (Form::Set, Vec::new(), data)
        } else if looks_like(data) {
            (Form::Single, Vec::new(), data)
        } else {
            return Err(crate::i18n::tr("This isn't an AMOS memory bank file: it starts AmBs, AmBk, AmSp or AmIc.").into());
        };
        let mut banks = Vec::new();
        let mut notes = Vec::new();
        if form == Form::Single {
            banks.push(Bank::parse(rest)?);
        } else if rest.starts_with(b"AmBs") {
            let count = usize::from(w(rest, 4));
            let mut at = 6;
            for n in 0..count {
                match Bank::parse(&rest[at.min(rest.len())..]) {
                    Ok(bank) => {
                        at += bank.bytes.len();
                        banks.push(bank);
                    }
                    Err(problem) => {
                        notes.push(crate::i18n::tf!("Bank {} of {count} couldn't be read, so it and any after it are left out. {problem}", n + 1));
                        break;
                    }
                }
            }
        } else if form == Form::Set {
            return Err(crate::i18n::tr("This isn't an AMOS memory bank file.").into());
        }
        Ok(Set { form, prefix, banks, notes })
    }

    /// The file's bytes: the banks put back as they are kept.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = self.prefix.clone();
        if self.form == Form::Single && self.banks.len() == 1 {
            out.extend(&self.banks[0].bytes);
            return out;
        }
        out.extend_from_slice(b"AmBs");
        out.extend((self.banks.len() as u16).to_be_bytes());
        for bank in &self.banks {
            out.extend(&bank.bytes);
        }
        out
    }

    /// A bank number not yet used, from `wanted` up to AMOS's 15.
    pub fn free_number(&self, wanted: u16) -> Option<u16> {
        (wanted..=15).find(|n| !self.banks.iter().any(|b| b.number == *n))
    }

    /// Puts a bank in, in place of one with its number.
    pub fn put(&mut self, bank: Bank) {
        match self.banks.iter().position(|b| b.number == bank.number) {
            Some(at) => self.banks[at] = bank,
            None => {
                self.banks.push(bank);
                self.banks.sort_by_key(|b| b.number);
            }
        }
        // A single bank became several.
        if self.form == Form::Single && self.banks.len() > 1 {
            self.form = Form::Set;
        }
    }
}

// ---------- Sprites and icons ----------

/// One sprite or icon: bitplanes one after the other, each its rows of whole 16-pixel words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sprite {
    /// In pixels, a multiple of 16.
    pub width: usize,
    pub height: usize,
    pub depth: usize,
    pub hot: (i16, i16),
    pub planes: Vec<u8>,
}

pub type Palette = [u16; 32];

pub fn sprites(bank: &Bank) -> Result<(Vec<Sprite>, Palette), String> {
    let data = &bank.bytes;
    let mut at = 6;
    let mut out = Vec::new();
    for _ in 0..w(data, 4) {
        let (words, height, depth) = (usize::from(w(data, at)), usize::from(w(data, at + 2)), usize::from(w(data, at + 4)));
        let size = words * 2 * height * depth;
        let planes = data.get(at + 10..at + 10 + size).ok_or_else(|| crate::i18n::tr("A sprite's picture runs past the end of its bank.").to_string())?.to_vec();
        out.push(Sprite { width: words * 16, height, depth, hot: (w(data, at + 6) as i16, w(data, at + 8) as i16), planes });
        at += 10 + size;
    }
    let mut palette = [0u16; 32];
    for (i, c) in palette.iter_mut().enumerate() {
        *c = w(data, at + i * 2);
    }
    Ok((out, palette))
}

fn colour(palette: &Palette, index: usize) -> [u8; 3] {
    match palette.get(index) {
        Some(c) => [((c >> 8) & 15) as u8 * 17, ((c >> 4) & 15) as u8 * 17, (c & 15) as u8 * 17],
        None => [(index as u8).wrapping_mul(8); 3],
    }
}

fn index_at(s: &Sprite, x: usize, y: usize) -> usize {
    let row = s.width / 8;
    (0..s.depth).fold(0, |n, p| n | usize::from(s.planes[p * row * s.height + y * row + x / 8] >> (7 - x % 8) & 1) << p)
}

/// A sprite as a picture: colour 0 is see-through.
pub fn sprite_picture(s: &Sprite, palette: &Palette) -> Picture {
    let mut picture = Picture { width: s.width, height: s.height, rgba: vec![0; s.width * s.height * 4], aspect: 1.0, info: Vec::new(), cycling: None };
    for y in 0..s.height {
        for x in 0..s.width {
            let index = index_at(s, x, y);
            if index != 0 {
                let [r, g, b] = colour(palette, index);
                picture.rgba[(y * s.width + x) * 4..][..4].copy_from_slice(&[r, g, b, 255]);
            }
        }
    }
    picture
}

/// All the sprites on one sheet, left to right and wrapping, each with a little room round it.
pub fn sheet(sprites: &[Sprite], palette: &Palette) -> Picture {
    let cell_w = sprites.iter().map(|s| s.width).max().unwrap_or(16) + 4;
    let cell_h = sprites.iter().map(|s| s.height).max().unwrap_or(16) + 4;
    let across = (640 / cell_w).clamp(1, sprites.len().max(1));
    let rows = sprites.len().div_ceil(across).max(1);
    let (width, height) = (across * cell_w, rows * cell_h);
    let mut picture = Picture { width, height, rgba: vec![0; width * height * 4], aspect: 1.0, info: Vec::new(), cycling: None };
    for (n, s) in sprites.iter().enumerate() {
        let one = sprite_picture(s, palette);
        let (left, top) = ((n % across) * cell_w + 2, (n / across) * cell_h + 2);
        for y in 0..one.height {
            let from = y * one.width * 4;
            let to = ((top + y) * width + left) * 4;
            picture.rgba[to..to + one.width * 4].copy_from_slice(&one.rgba[from..from + one.width * 4]);
        }
    }
    picture
}

/// A picture as a PNG with a note of its hot spot, which PNG has no place for.
pub fn sprite_png(s: &Sprite, palette: &Palette) -> Result<Vec<u8>, String> {
    let picture = sprite_picture(s, palette);
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, picture.width as u32, picture.height as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.add_text_chunk("Hot spot".into(), format!("{},{}", s.hot.0, s.hot.1)).map_err(|e| e.to_string())?;
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(&picture.rgba).map_err(|e| e.to_string())?;
    }
    Ok(out)
}

/// The hot spot a sprite's PNG says it has, if it does.
pub fn png_hot_spot(png: &[u8]) -> Option<(i16, i16)> {
    let reader = png::Decoder::new(std::io::Cursor::new(png)).read_info().ok()?;
    let chunk = reader.info().uncompressed_latin1_text.iter().find(|c| c.keyword == "Hot spot")?;
    let (x, y) = chunk.text.split_once(',')?;
    Some((x.trim().parse().ok()?, y.trim().parse().ok()?))
}

/// Builds a sprites or icons bank.
pub fn sprite_bank(kind: Kind, sprites: &[Sprite], palette: &Palette) -> Bank {
    let icons = kind == Kind::Icons;
    let mut bytes = if icons { b"AmIc".to_vec() } else { b"AmSp".to_vec() };
    bytes.extend((sprites.len() as u16).to_be_bytes());
    for s in sprites {
        for v in [(s.width / 16) as u16, s.height as u16, s.depth as u16, s.hot.0 as u16, s.hot.1 as u16] {
            bytes.extend(v.to_be_bytes());
        }
        bytes.extend(&s.planes);
    }
    for c in palette {
        bytes.extend(c.to_be_bytes());
    }
    Bank { number: if icons { 2 } else { 1 }, kind, bytes }
}

/// A sprite from a PNG's pixels: see-through ones are colour 0, the rest the nearest of the palette's others.
pub fn sprite_from_picture(image: &crate::quantise::Image, palette: &Palette, hot: (i16, i16)) -> Result<Sprite, String> {
    if image.width == 0 || image.height == 0 || image.width > 1024 || image.height > 1024 {
        return Err(crate::i18n::tr("A sprite must be between 1 and 1024 pixels each way.").into());
    }
    let width = image.width.next_multiple_of(16);
    let mut indexes = vec![0usize; width * image.height];
    for y in 0..image.height {
        for x in 0..image.width {
            let p = &image.rgba[(y * image.width + x) * 4..][..4];
            if p[3] < 128 {
                continue;
            }
            let best = (1..32).min_by_key(|&i| {
                let c = colour(palette, i);
                (0..3).map(|k| (i32::from(c[k]) - i32::from(p[k])).pow(2)).sum::<i32>()
            });
            indexes[y * width + x] = best.unwrap_or(1);
        }
    }
    let top = indexes.iter().copied().max().unwrap_or(0);
    let depth = (usize::BITS - top.leading_zeros()).max(1) as usize;
    let row = width / 8;
    let mut planes = vec![0u8; depth * row * image.height];
    for y in 0..image.height {
        for x in 0..width {
            for p in 0..depth {
                if indexes[y * width + x] >> p & 1 != 0 {
                    planes[p * row * image.height + y * row + x / 8] |= 0x80 >> (x % 8);
                }
            }
        }
    }
    Ok(Sprite { width, height: image.height, depth, hot, planes })
}

/// A palette for sprites made from nothing: the picture's own colours (to 31 of them) in 12 bits each.
pub fn palette_of(image: &crate::quantise::Image) -> Result<Palette, String> {
    let mut palette = [0u16; 32];
    let mut used = 1;
    for p in image.rgba.as_chunks::<4>().0.iter().filter(|p| p[3] >= 128) {
        let c = (u16::from(p[0] >> 4) << 8) | (u16::from(p[1] >> 4) << 4) | u16::from(p[2] >> 4);
        if !palette[1..used].contains(&c) {
            if used == 32 {
                return Err(crate::i18n::tr("The picture has more than 31 colours, which is all a sprite bank's palette holds. Reduce its colours first.").into());
            }
            palette[used] = c;
            used += 1;
        }
    }
    Ok(palette)
}

// ---------- Samples ----------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sample {
    pub name: String,
    pub rate: u16,
    /// Signed 8-bit.
    pub data: Vec<u8>,
}

pub fn samples(bank: &Bank) -> Result<Vec<Sample>, String> {
    let b = bank.payload();
    let count = usize::from(w(b, 0));
    if b.len() < 2 + count * 4 {
        return Err(crate::i18n::tr("The sample bank's list of samples runs past its end.").into());
    }
    let mut out = Vec::new();
    for i in 0..count {
        let at = l(b, 2 + i * 4) as usize;
        if at + 14 > b.len() {
            return Err(crate::i18n::tf!("Sample {} starts past the end of its bank.", i + 1));
        }
        let name: String = b[at..at + 8].iter().map(|&c| if (0x20..0x7F).contains(&c) { c as char } else { ' ' }).collect();
        let length = (l(b, at + 10) as usize).min(b.len() - at - 14);
        out.push(Sample { name: name.trim().to_string(), rate: w(b, at + 8), data: b[at + 14..at + 14 + length].to_vec() });
    }
    Ok(out)
}

pub fn samples_bank(number: u16, samples: &[Sample]) -> Bank {
    let mut payload = (samples.len() as u16).to_be_bytes().to_vec();
    let mut at = 2 + samples.len() * 4;
    let mut body = Vec::new();
    for s in samples {
        payload.extend((at as u32).to_be_bytes());
        body.extend(format!("{:<8.8}", s.name).bytes());
        body.extend(s.rate.to_be_bytes());
        body.extend((s.data.len() as u32).to_be_bytes());
        body.extend(&s.data);
        at = 2 + samples.len() * 4 + body.len();
    }
    payload.extend(body);
    Bank::named(number, Kind::Samples, &payload)
}

/// A sample as a mono 8-bit WAV file at its own rate.
pub fn wav_of(s: &Sample) -> Vec<u8> {
    let rate = u32::from(s.rate.max(1));
    let mut out = b"RIFF".to_vec();
    out.extend((36 + s.data.len() as u32).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(rate.to_le_bytes());
    out.extend(rate.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(8u16.to_le_bytes());
    out.extend(b"data");
    out.extend((s.data.len() as u32).to_le_bytes());
    out.extend(s.data.iter().map(|&b| b ^ 0x80));
    out
}

/// A sample from a WAV file (PCM, 8 or 16 bits, one or two channels mixed to one).
pub fn sample_from_wav(name: &str, wav: &[u8]) -> Result<Sample, String> {
    if wav.get(..4) != Some(b"RIFF") || wav.get(8..12) != Some(b"WAVE") {
        return Err(crate::i18n::tr("This isn't a WAV file.").into());
    }
    let le16 = |at: usize| wav.get(at..at + 2).map_or(0, |s| u16::from_le_bytes([s[0], s[1]]));
    let le32 = |at: usize| wav.get(at..at + 4).map_or(0, |s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]));
    let mut at = 12;
    let mut format = None;
    let mut data = None;
    while at + 8 <= wav.len() {
        let size = le32(at + 4) as usize;
        let body = at + 8;
        match &wav[at..at + 4] {
            b"fmt " => format = Some((le16(body), le16(body + 2) as usize, le32(body + 4), le16(body + 14) as usize)),
            b"data" => data = Some(&wav[body.min(wav.len())..(body + size).min(wav.len())]),
            _ => {}
        }
        at = body + size + (size & 1);
    }
    let (tag, channels, rate, bits) = format.ok_or_else(|| crate::i18n::tr("The WAV file has no format chunk.").to_string())?;
    let data = data.ok_or_else(|| crate::i18n::tr("The WAV file has no sound in it.").to_string())?;
    if tag != 1 || channels == 0 || !matches!(bits, 8 | 16) {
        return Err(crate::i18n::tr("Only plain PCM WAV files of 8 or 16 bits can be made into an AMOS sample.").into());
    }
    let step = channels * bits / 8;
    let mut out: Vec<u8> = data
        .chunks_exact(step)
        .map(|frame| {
            let sum: i32 = (0..channels).map(|c| if bits == 8 { i32::from(frame[c]) - 128 } else { i32::from(i16::from_le_bytes([frame[c * 2], frame[c * 2 + 1]]) >> 8) }).sum();
            (sum / channels as i32) as i8 as u8
        })
        .collect();
    if out.len() % 2 == 1 {
        out.push(0);
    }
    if out.is_empty() {
        return Err(crate::i18n::tr("The WAV file has no sound in it.").into());
    }
    let name: String = name.chars().filter(|c| c.is_ascii_graphic() || *c == ' ').take(8).collect();
    Ok(Sample { name: if name.trim().is_empty() { "Sample".into() } else { name }, rate: rate.clamp(1, 65535) as u16, data: out })
}

// ---------- Tracker ----------

/// Whether bytes are a ProTracker module, by its mark at 1080.
pub fn is_module(b: &[u8]) -> bool {
    b.len() >= 1084 && matches!(&b[1080..1084], b"M.K." | b"M!K!" | b"4CHN" | b"6CHN" | b"8CHN" | b"FLT4" | b"FLT8" | b"N.T.")
}

/// A tracker module's own title, for naming it.
pub fn module_title(b: &[u8]) -> String {
    let title: String = b.iter().take(20).take_while(|&&c| c != 0).map(|&c| if (0x20..0x7F).contains(&c) { c as char } else { ' ' }).collect();
    title.trim().to_string()
}

// ---------- Text banks: AMAL programs and Resource messages ----------

/// The texts in a bank that keeps them one after another as a length byte, the letters and a nought.
pub fn texts(b: &[u8]) -> Vec<String> {
    let printable = |c: u8| (0x20..0x7F).contains(&c) || matches!(c, 0x09 | 0x0A | 0x0D | 0xE5) || c >= 0xA0;
    let mut out = Vec::new();
    let mut i = 0;
    while i + 2 < b.len() {
        let n = usize::from(b[i]);
        let end = i + 1 + n;
        if n >= 3 && end < b.len() && b[end] == 0 && b[i + 1..end].iter().all(|&c| printable(c)) && b[i + 1..end].iter().filter(|c| c.is_ascii_alphabetic()).count() * 2 >= n.min(8) {
            let text: String = b[i + 1..end].iter().map(|&c| if c == 0xE5 || c == 0x0D { '\n' } else { char::from(c) }).collect();
            out.push(text);
            i = end + 1;
        } else {
            i += 1;
        }
    }
    out
}

// ---------- Packed pictures ----------

const SCREEN_MARK: u32 = 0x1203_1990;
const PICTURE_MARK: u32 = 0x0607_1963;

/// A packed picture (Pac.Pic.) as a picture. Its three streams: the bytes that change, a bit for each byte of
/// the picture saying whether it's the next of them or the last again, and a bit for each byte of those saying
/// whether the next is wanted. The picture is cut into "lumps" of rows, each read down its columns.
pub fn pac_pic(payload: &[u8]) -> Result<Picture, String> {
    let bad = || crate::i18n::tr("This packed picture is damaged or isn't one AMOS made.").to_string();
    let magic = l(payload, 0);
    let (bplcon0, palette, at) = if payload.len() > 114 && matches!(magic, SCREEN_MARK | 0x0003_1990 | 0x1203_0090) {
        let mut pal = [0u16; 32];
        for (i, c) in pal.iter_mut().enumerate() {
            *c = w(payload, 26 + i * 2);
        }
        (w(payload, 20), Some(pal), 90)
    } else if payload.len() > 24 && matches!(magic, PICTURE_MARK | 0x0607_0063) {
        (w(payload, 14) << 12 | 0x200, None, 0)
    } else {
        return Err(bad());
    };
    let s = &payload[at..];
    let (width, lumps, lump_height, planes) = (usize::from(w(s, 8)), usize::from(w(s, 10)), usize::from(w(s, 12)), usize::from(w(s, 14)));
    let (rle_at, points_at) = (l(s, 16) as usize, l(s, 20) as usize);
    if width == 0 || lumps == 0 || lump_height == 0 || planes == 0 || planes > 8 || rle_at > s.len() || points_at > s.len() || width * lumps * lump_height * planes > 64 * 1024 * 1024 {
        return Err(bad());
    }
    let height = lumps * lump_height;
    let mut data = vec![0u8; planes * width * height];
    let (mut pic, mut rle, mut points) = (24usize, rle_at, points_at);
    let get = |at: usize| s.get(at).copied().ok_or_else(bad);
    let mut picbyte = get(pic)?;
    pic += 1;
    let mut rlebyte = get(rle)?;
    rle += 1;
    if get(points)? & 0x80 != 0 {
        rlebyte = get(rle)?;
        rle += 1;
    }
    let (mut rbit, mut rrbit) = (7i32, 6i32);
    for p in 0..planes {
        for j in 0..lumps {
            for k in 0..width {
                for row in 0..lump_height {
                    if rlebyte & (1 << rbit) != 0 {
                        picbyte = get(pic)?;
                        pic += 1;
                    }
                    rbit -= 1;
                    data[p * width * height + (j * lump_height + row) * width + k] = picbyte;
                    if rbit < 0 {
                        rbit = 7;
                        if s.get(points).copied().unwrap_or(0) & (1 << rrbit) != 0 {
                            rlebyte = get(rle)?;
                            rle += 1;
                        }
                        rrbit -= 1;
                        if rrbit < 0 {
                            rrbit = 7;
                            points += 1;
                        }
                    }
                }
            }
        }
    }
    let pixels = width * 8;
    let pal = palette.unwrap_or_else(|| std::array::from_fn(|i| (i as u16 & 15) * 0x111));
    let mut picture = Picture { width: pixels, height, rgba: vec![255; pixels * height * 4], aspect: 1.0, info: Vec::new(), cycling: None };
    let ham = bplcon0 & 0x0800 != 0 && planes == 6;
    let ehb = !ham && planes == 6;
    for y in 0..height {
        let mut held = colour(&pal, 0);
        for x in 0..pixels {
            let index = (0..planes).fold(0usize, |n, p| n | usize::from(data[p * width * height + y * width + x / 8] >> (7 - x % 8) & 1) << p);
            let rgb = if ham {
                let value = (index & 15) as u8 * 17;
                match index >> 4 {
                    0 => held = colour(&pal, index & 15),
                    1 => held[2] = value,
                    2 => held[0] = value,
                    _ => held[1] = value,
                }
                held
            } else if ehb && index >= 32 {
                colour(&pal, index - 32).map(|c| c / 2)
            } else {
                colour(&pal, index)
            };
            picture.rgba[(y * pixels + x) * 4..][..3].copy_from_slice(&rgb);
        }
    }
    let (hires, lace) = (bplcon0 & 0x8000 != 0, bplcon0 & 0x0004 != 0);
    picture.aspect = match (hires, lace) {
        (true, false) => 0.5,
        (false, true) => 2.0,
        _ => 1.0,
    };
    let mode = if ham { "HAM" } else if ehb { "Extra half-brite" } else { "" };
    picture.info.push((crate::i18n::tr("Size").into(), crate::i18n::tf!("{} \u{D7} {} pixels, {planes} bitplanes {mode}", pixels, height)));
    Ok(picture)
}

/// A picture packed as AMOS packs a screen, with the screen header AMOS Professional keeps. It's made as it would
/// be unpacked, but its pixels need no more than 32 colours: more are reduced to the 32 nearest.
pub fn pac_pic_bank(number: u16, image: &crate::quantise::Image) -> Result<Bank, String> {
    if image.width == 0 || image.height == 0 || image.width > 1280 || image.height > 1024 {
        return Err(crate::i18n::tr("A screen picture must be between 1 and 1280 pixels across and 1024 down.").into());
    }
    let width = image.width.div_ceil(8);
    let height = image.height.next_multiple_of(8);
    let lumps = height / 8;
    // The colours, in 12 bits each: exactly the picture's own if it has no more than 32, else the 32 that fit.
    let mut palette: Vec<u16> = Vec::new();
    let to_12 = |p: &[u8]| (u16::from(p[0] >> 4) << 8) | (u16::from(p[1] >> 4) << 4) | u16::from(p[2] >> 4);
    for p in image.rgba.as_chunks::<4>().0 {
        let c = to_12(p);
        if !palette.contains(&c) {
            palette.push(c);
            if palette.len() > 32 {
                break;
            }
        }
    }
    let mut indexes = vec![0u8; width * 8 * height];
    if palette.len() <= 32 {
        for y in 0..image.height {
            for x in 0..image.width {
                let c = to_12(&image.rgba[(y * image.width + x) * 4..]);
                indexes[y * width * 8 + x] = palette.iter().position(|&p| p == c).unwrap_or(0) as u8;
            }
        }
    } else {
        use crate::quantise as q;
        let pixels: Vec<[f32; 3]> = image.rgba.as_chunks::<4>().0.iter().map(|p| q::as_f32([p[0], p[1], p[2]])).collect();
        let snap = |c: [f32; 3]| [0, 1, 2].map(|i| ((c[i].clamp(0.0, 255.0) / 17.0).round() as u8) * 17);
        let found = q::find_palette(&pixels, &[None; 32], &snap, None);
        let chosen = q::choose(&pixels, image.width, image.height, &found, q::Dither::None, 0.0);
        for y in 0..image.height {
            for x in 0..image.width {
                indexes[y * width * 8 + x] = chosen[y * image.width + x];
            }
        }
        palette = found.iter().map(|c| to_12(&[c[0], c[1], c[2]])).collect();
    }
    let planes = (usize::BITS - (palette.len().max(2) - 1).leading_zeros()) as usize;
    // Every byte of the picture in the order it's unpacked, and the three streams that make it.
    let mut pic = Vec::new();
    let mut bits: Vec<bool> = Vec::new();
    let mut last: Option<u8> = None;
    for p in 0..planes {
        for j in 0..lumps {
            for k in 0..width {
                for row in 0..8 {
                    let y = j * 8 + row;
                    let byte = (0..8).fold(0u8, |b, bit| b | ((indexes[y * width * 8 + k * 8 + bit] >> p & 1) << (7 - bit)));
                    if last == Some(byte) {
                        bits.push(false);
                    } else {
                        // The first byte is the one the stream starts holding, so it needs no bit.
                        bits.push(last.is_some());
                        pic.push(byte);
                        last = Some(byte);
                    }
                }
            }
        }
    }
    let rle: Vec<u8> = bits.chunks(8).map(|c| c.iter().enumerate().fold(0u8, |b, (i, &on)| b | (u8::from(on) << (7 - i)))).collect();
    // The first bit of the points says to skip the first run byte; then one bit a run byte, all wanting the next.
    let mut points = vec![0u8; (rle.len() + 2).div_ceil(8) + 1];
    for n in 0..rle.len().saturating_sub(1) {
        points[(n + 1) / 8] |= 0x80 >> ((n + 1) % 8);
    }
    let mut payload = Vec::new();
    payload.extend(SCREEN_MARK.to_be_bytes());
    for v in [width * 8, height, 0x80, 0x2C, width * 8, height, 0, 0] {
        payload.extend((v as u16).to_be_bytes());
    }
    payload.extend(((planes as u16) << 12 | 0x200).to_be_bytes());
    payload.extend(0u16.to_be_bytes());
    payload.extend((1u16 << planes).to_be_bytes());
    for i in 0..32 {
        payload.extend(palette.get(i).copied().unwrap_or(0).to_be_bytes());
    }
    payload.resize(90, 0);
    let head = payload.len();
    payload.extend(PICTURE_MARK.to_be_bytes());
    payload.extend([0u8; 4]);
    for v in [width, lumps, 8, planes] {
        payload.extend((v as u16).to_be_bytes());
    }
    let rle_at = 24 + pic.len();
    payload.extend((rle_at as u32).to_be_bytes());
    payload.extend(((rle_at + rle.len()) as u32).to_be_bytes());
    payload.extend(&pic);
    payload.extend(&rle);
    payload.extend(&points);
    debug_assert_eq!(payload.len() - head, 24 + pic.len() + rle.len() + points.len());
    if payload.len() % 2 == 1 {
        payload.push(0);
    }
    Ok(Bank::named(number, Kind::PacPic, &payload))
}

#[cfg(test)]
mod tests;
