//! The sample library: each instrument is one WAV file at the depth it came in (a module's 8-bit sample stays
//! 8-bit; a selection from the sound editor is 16-bit), mono, with the standard `smpl` chunk (loop and the note),
//! `LIST INFO` (the name and a comment) and a chunk of Limoniter's own, `lmno`, holding where it was taken from as
//! JSON (other programs skip it). Folders are real folders under the library's folder, and files put there by hand
//! show up. This is the part with no window: reading and writing the files, and the folder work.

use crate::i18n::{tf, tr};
use serde::{Deserialize, Serialize};
use std::path::{Component, Path, PathBuf};

/// The chunk Limoniter keeps an instrument's source in.
pub const SOURCE_CHUNK: &[u8; 4] = b"lmno";

/// Where an instrument was taken from.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Source {
    /// The source file's path and name.
    pub path: String,
    pub file: String,
    /// The part taken, in frames and in seconds.
    pub start_frame: usize,
    pub end_frame: usize,
    pub start_seconds: f64,
    pub end_seconds: f64,
    /// The source's format, rate, depth and channels.
    pub format: String,
    pub rate: u32,
    pub bits: u32,
    pub channels: usize,
    /// Title, artist, album and the rest, when the source had them.
    pub tags: Vec<(String, String)>,
    /// The module, the sample slot (from 1; 0 for none) and the sample's own name, when it came from a module.
    pub module: String,
    pub slot: usize,
    pub sample_name: String,
    /// The day it was added.
    pub added: String,
}

impl Source {
    pub fn today() -> String {
        chrono::Local::now().format("%Y-%m-%d").to_string()
    }

    /// Whether it says anything.
    pub fn is_empty(&self) -> bool {
        *self == Source::default()
    }

    /// Where it came from, in words, a line to each thing known.
    pub fn lines(&self) -> Vec<String> {
        let mut out = Vec::new();
        if !self.module.is_empty() {
            let slot = if self.slot > 0 { tf!(", sample {}", self.slot) } else { String::new() };
            let name = if self.sample_name.is_empty() { String::new() } else { format!(" \u{201c}{}\u{201d}", self.sample_name) };
            out.push(tf!("From the module {}{slot}{name}", self.module));
        }
        if !self.path.is_empty() || !self.file.is_empty() {
            out.push(tf!("File: {}", if self.path.is_empty() { &self.file } else { &self.path }));
        }
        if self.end_frame > self.start_frame {
            out.push(tf!("The part taken: {:.3} s to {:.3} s (frames {} to {})", self.start_seconds, self.end_seconds, self.start_frame, self.end_frame));
        }
        if !self.format.is_empty() || self.rate > 0 {
            let ch = match self.channels {
                1 => tr("mono"),
                2 => tr("stereo"),
                _ => "",
            };
            out.push(tf!("The source: {} \u{b7} {} Hz \u{b7} {}-bit \u{b7} {}", self.format, self.rate, self.bits, ch));
        }
        for (k, v) in &self.tags {
            out.push(format!("{k}: {v}"));
        }
        if !self.added.is_empty() {
            out.push(tf!("Added {}", self.added));
        }
        out
    }
}

/// A loop in an instrument, in frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InsLoop {
    pub pingpong: bool,
    pub start: usize,
    pub end: usize,
}

/// One instrument.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Instrument {
    pub name: String,
    pub comment: String,
    /// The rate it was made at.
    pub rate: u32,
    /// 8 or 16. An 8-bit instrument's values are kept as the byte shifted up, which comes back as it was.
    pub bits: u8,
    pub data: Vec<i16>,
    /// The note its sound is, as MIDI's number with a fraction (69 is A4, 440 Hz); none when it isn't known.
    pub note: Option<f64>,
    pub looped: Option<InsLoop>,
    pub source: Source,
}

fn le16(b: &[u8], at: usize) -> usize {
    b.get(at..at + 2).map_or(0, |b| usize::from(u16::from_le_bytes([b[0], b[1]])))
}

fn le32(b: &[u8], at: usize) -> usize {
    b.get(at..at + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
}

fn chunk(out: &mut Vec<u8>, id: &[u8; 4], body: &[u8]) {
    out.extend(id);
    out.extend((body.len() as u32).to_le_bytes());
    out.extend(body);
    if body.len() % 2 == 1 {
        out.push(0);
    }
}

fn info_entry(out: &mut Vec<u8>, id: &[u8; 4], text: &str) {
    if text.is_empty() {
        return;
    }
    let mut body = text.as_bytes().to_vec();
    body.push(0);
    chunk(out, id, &body);
}

impl Instrument {
    pub fn frames(&self) -> usize {
        self.data.len()
    }

    pub fn seconds(&self) -> f64 {
        self.data.len() as f64 / f64::from(self.rate.max(1))
    }

    /// The sound as floats, -1 to 1.
    pub fn floats(&self) -> Vec<f32> {
        self.data.iter().map(|&v| f32::from(v) / 32768.0).collect()
    }

    /// The instrument as a WAV file.
    pub fn to_wav(&self) -> Vec<u8> {
        let bits = if self.bits == 8 { 8u16 } else { 16 };
        let rate = self.rate.max(1);
        let mut data = Vec::with_capacity(self.data.len() * usize::from(bits / 8));
        for &v in &self.data {
            if bits == 8 {
                data.push(((v >> 8) + 128) as u8);
            } else {
                data.extend(v.to_le_bytes());
            }
        }
        let mut body = Vec::new();
        body.extend(b"WAVE");
        let mut fmt = Vec::new();
        fmt.extend(1u16.to_le_bytes());
        fmt.extend(1u16.to_le_bytes());
        fmt.extend(rate.to_le_bytes());
        fmt.extend((rate * u32::from(bits / 8)).to_le_bytes());
        fmt.extend((bits / 8).to_le_bytes());
        fmt.extend(bits.to_le_bytes());
        chunk(&mut body, b"fmt ", &fmt);
        chunk(&mut body, b"data", &data);
        // The sampler chunk: the note and its fraction of a semitone, and the loop.
        let mut smpl = Vec::new();
        let (unity, fraction) = match self.note {
            Some(n) => {
                let n = n.clamp(0.0, 127.99);
                let whole = n.floor();
                (whole as u32, ((n - whole) * 4_294_967_296.0).min(4_294_967_295.0) as u32)
            }
            None => (60, 0),
        };
        for v in [0u32, 0, (1e9 / f64::from(rate)).round() as u32, unity, fraction, 0, 0, u32::from(self.looped.is_some()), 0] {
            smpl.extend(v.to_le_bytes());
        }
        if let Some(l) = self.looped {
            for v in [0u32, u32::from(l.pingpong), l.start as u32, l.end.saturating_sub(1) as u32, 0, 0] {
                smpl.extend(v.to_le_bytes());
            }
        }
        chunk(&mut body, b"smpl", &smpl);
        let mut list = Vec::new();
        list.extend(b"INFO");
        info_entry(&mut list, b"INAM", &self.name);
        info_entry(&mut list, b"ICMT", &self.comment);
        info_entry(&mut list, b"ISFT", "Limoniter");
        chunk(&mut body, b"LIST", &list);
        // Whether the note is known goes with the source, so a file with no note reads back with none.
        let mut meta = serde_json::to_value(&self.source).unwrap_or_default();
        if let Some(o) = meta.as_object_mut() {
            o.insert("note_known".into(), serde_json::Value::Bool(self.note.is_some()));
        }
        chunk(&mut body, SOURCE_CHUNK, meta.to_string().as_bytes());
        let mut out = Vec::with_capacity(body.len() + 8);
        out.extend(b"RIFF");
        out.extend((body.len() as u32).to_le_bytes());
        out.extend(body);
        out
    }

    /// An instrument from a WAV file, whoever wrote it: its name from the file's `INAM` or `fallback_name`. Plain
    /// 8-bit and 16-bit mono PCM are kept as they are; anything else the WAV reader takes is mixed to 16-bit mono.
    pub fn from_wav(bytes: &[u8], fallback_name: &str) -> Result<Instrument, String> {
        if bytes.len() < 12 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
            return Err(tr("This isn't a WAV file.").into());
        }
        let mut ins = Instrument { name: fallback_name.to_string(), ..Instrument::default() };
        let (mut at, mut fmt, mut data) = (12usize, None, None);
        let mut note_known = None;
        let mut smpl_note = None;
        while at + 8 <= bytes.len() {
            let size = le32(bytes, at + 4);
            let end = (at + 8 + size).min(bytes.len());
            let body = &bytes[at + 8..end];
            match &bytes[at..at + 4] {
                b"fmt " if body.len() >= 16 => fmt = Some((le16(body, 0), le16(body, 2).max(1), le32(body, 4) as u32, le16(body, 14))),
                b"data" => data = Some(body),
                b"smpl" if body.len() >= 36 => {
                    let unity = le32(body, 12) as f64;
                    let fraction = le32(body, 16) as f64 / 4_294_967_296.0;
                    smpl_note = Some(unity + fraction);
                    if le32(body, 28) >= 1 && body.len() >= 60 {
                        let kind = le32(body, 40);
                        let (start, last) = (le32(body, 44), le32(body, 48));
                        ins.looped = Some(InsLoop { pingpong: kind == 1, start, end: last + 1 });
                    }
                }
                b"LIST" if body.starts_with(b"INFO") => {
                    let mut p = 4;
                    while p + 8 <= body.len() {
                        let n = le32(body, p + 4);
                        let text = body.get(p + 8..(p + 8 + n).min(body.len())).map(|t| String::from_utf8_lossy(t).trim_end_matches('\0').to_string()).unwrap_or_default();
                        match &body[p..p + 4] {
                            b"INAM" if !text.is_empty() => ins.name = text,
                            b"ICMT" => ins.comment = text,
                            _ => {}
                        }
                        p += 8 + n + (n & 1);
                    }
                }
                id if id == SOURCE_CHUNK => {
                    if let Ok(v) = serde_json::from_slice::<serde_json::Value>(body) {
                        note_known = v.get("note_known").and_then(serde_json::Value::as_bool);
                        ins.source = serde_json::from_value(v).unwrap_or_default();
                    }
                }
                _ => {}
            }
            at += 8 + size + (size & 1);
        }
        let (Some((tag, channels, rate, bits)), Some(data)) = (fmt, data) else { return Err(tr("This WAV has no sound in it.").into()) };
        ins.rate = rate.max(1);
        if matches!(tag, 1 | 0xFFFE) && channels == 1 && matches!(bits, 8 | 16) {
            ins.bits = bits as u8;
            ins.data = if bits == 8 { data.iter().map(|&b| (i16::from(b) - 128) << 8).collect() } else { data.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)).collect() };
        } else {
            ins.bits = 16;
            ins.data = crate::tracker::import::read_wav(bytes)?;
        }
        if ins.data.is_empty() {
            return Err(tr("This WAV has no sound in it.").into());
        }
        // A note written by another program is believed; one of ours says whether it knew.
        ins.note = if note_known == Some(false) { None } else { smpl_note.filter(|n| *n > 0.0 || note_known == Some(true)) };
        if let Some(l) = &mut ins.looped {
            l.end = l.end.min(ins.data.len());
            if l.end <= l.start {
                ins.looped = None;
            }
        }
        if ins.source.added.is_empty() && ins.source.is_empty() {
            ins.source.file = fallback_name.to_string();
        }
        Ok(ins)
    }

    /// An instrument from a sound file of any kind the sound editor reads: mixed to mono, kept 8-bit if the file was,
    /// its pitch found for the note.
    pub fn import(bytes: &[u8], file_name: &str, path: Option<&Path>) -> Result<Instrument, String> {
        let stem = Path::new(file_name).file_stem().map_or_else(|| file_name.to_string(), |s| s.to_string_lossy().into_owned());
        let lower = file_name.to_ascii_lowercase();
        if lower.ends_with(".wav")
            && let Ok(mut ins) = Instrument::from_wav(bytes, &stem)
            && ins.bits == 8
            && ins.source.added.is_empty()
        {
            if ins.note.is_none() {
                ins.note = crate::sound_pitch::detect(&ins.floats(), f64::from(ins.rate)).filter(|p| p.clarity > 0.6).map(|p| crate::sound_pitch::Note::of(p.hz).exact);
            }
            ins.source = Source { path: path.map(|p| p.display().to_string()).unwrap_or_default(), file: file_name.to_string(), end_frame: ins.data.len(), end_seconds: ins.seconds(), format: "WAV".into(), rate: ins.rate, bits: 8, channels: 1, added: Source::today(), ..Source::default() };
            return Ok(ins);
        }
        let info = crate::sound::info(bytes, file_name)?;
        let loaded = crate::sound_edit::load(bytes, file_name)?;
        let mono = loaded.wave.mixed(0, loaded.wave.len());
        let bits8 = info.bits == Some(8);
        let data: Vec<i16> = mono.iter().map(|&v| if bits8 { ((v * 128.0).round().clamp(-128.0, 127.0) as i16) << 8 } else { (v.clamp(-1.0, 1.0) * 32767.0).round() as i16 }).collect();
        let rate = loaded.wave.rate.round() as u32;
        let note = crate::sound_pitch::detect(&mono, loaded.wave.rate).filter(|p| p.clarity > 0.6).map(|p| crate::sound_pitch::Note::of(p.hz).exact);
        let source = Source {
            path: path.map(|p| p.display().to_string()).unwrap_or_default(),
            file: file_name.to_string(),
            start_frame: 0,
            end_frame: data.len(),
            start_seconds: 0.0,
            end_seconds: data.len() as f64 / loaded.wave.rate.max(1.0),
            format: loaded.format_name.clone(),
            rate: info.rate,
            bits: info.bits.unwrap_or(16),
            channels: info.channels,
            tags: info.tags.clone(),
            added: Source::today(),
            ..Source::default()
        };
        let name = info.tags.iter().find(|(k, _)| k.eq_ignore_ascii_case("title")).map(|(_, v)| v.clone()).filter(|t| !t.is_empty()).unwrap_or(stem);
        Ok(Instrument { name, rate, bits: if bits8 { 8 } else { 16 }, data, note, source, ..Instrument::default() })
    }
}

/// A file name made of a name: what a file can't hold turned to a dash, and no dots or spaces at the ends.
pub fn file_stem_of(name: &str) -> String {
    let s: String = name.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '-' } else { c }).collect();
    let s = s.trim().trim_matches('.').trim().to_string();
    if s.is_empty() { tr("Instrument").into() } else { s.chars().take(100).collect() }
}

/// An instrument named for its disk, the Amiga sample disks' way (`st-01:bassdrum`): the disk and the name, split at the
/// first colon and trimmed; none when there's no colon or either side is empty.
pub fn disk_split(name: &str) -> Option<(String, String)> {
    let (disk, rest) = name.split_once(':')?;
    let (disk, rest) = (disk.trim(), rest.trim());
    (!disk.is_empty() && !rest.is_empty()).then(|| (disk.to_string(), rest.to_string()))
}

/// One line of a folder's list.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// From the library's folder, with the file's name.
    pub rel: PathBuf,
    pub name: String,
    pub frames: usize,
    pub rate: u32,
    pub bits: u8,
    pub note: Option<f64>,
    pub looped: bool,
    pub from: String,
    /// The loop, in frames, when it has one.
    pub loop_range: Option<(usize, usize)>,
    /// A small picture of the sound: the lowest and highest of each stretch, -128 to 127, `PICTURE_WIDTH` of them.
    pub picture: Vec<(i8, i8)>,
}

/// How many stretches a small waveform picture has.
pub const PICTURE_WIDTH: usize = 48;

/// The lowest and highest of each of `PICTURE_WIDTH` equal stretches of a sound.
pub fn picture_of(data: &[i16]) -> Vec<(i8, i8)> {
    (0..PICTURE_WIDTH)
        .map(|i| {
            let a = i * data.len() / PICTURE_WIDTH;
            let b = ((i + 1) * data.len() / PICTURE_WIDTH).max(a + 1).min(data.len());
            let part = data.get(a..b).unwrap_or(&[]);
            let (lo, hi) = part.iter().fold((0i16, 0i16), |(lo, hi), &v| (lo.min(v), hi.max(v)));
            ((lo >> 8) as i8, (hi >> 8) as i8)
        })
        .collect()
}

impl Entry {
    fn of(rel: PathBuf, ins: &Instrument) -> Entry {
        let from = if !ins.source.module.is_empty() {
            if ins.source.slot > 0 { format!("{} #{}", ins.source.module, ins.source.slot) } else { ins.source.module.clone() }
        } else {
            ins.source.file.clone()
        };
        Entry { rel, name: ins.name.clone(), frames: ins.frames(), rate: ins.rate, bits: ins.bits, note: ins.note, looped: ins.looped.is_some(), from, loop_range: ins.looped.map(|l| (l.start, l.end)), picture: picture_of(&ins.data) }
    }
}

/// The library: a folder.
#[derive(Clone, Debug)]
pub struct Library {
    pub root: PathBuf,
}

/// A path under the library, made safe: only ordinary names, never `..` or a drive.
fn clean(rel: &Path) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for c in rel.components() {
        match c {
            Component::Normal(n) => out.push(n),
            Component::CurDir => {}
            _ => return None,
        }
    }
    Some(out)
}

fn is_wav(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("wav"))
}

impl Library {
    pub fn new(root: PathBuf) -> Library {
        Library { root }
    }

    /// The real path of a place in the library.
    pub fn path(&self, rel: &Path) -> Result<PathBuf, String> {
        let rel = clean(rel).ok_or_else(|| tr("That isn't a place in the library.").to_string())?;
        Ok(self.root.join(rel))
    }

    /// Makes the library's own folder if there isn't one.
    pub fn ensure(&self) -> Result<(), String> {
        std::fs::create_dir_all(&self.root).map_err(|e| tf!("Couldn't make {}: {e}", self.root.display()))
    }

    /// The folders in a folder, by name.
    pub fn folders(&self, rel: &Path) -> Vec<PathBuf> {
        let Ok(dir) = self.path(rel) else { return Vec::new() };
        let mut out: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| e.path().is_dir()).map(|e| rel.join(e.file_name())).collect();
        out.sort_by_key(|p| p.to_string_lossy().to_lowercase());
        out
    }

    /// Every folder under it, depth first, each after the one it's in.
    pub fn all_folders(&self) -> Vec<PathBuf> {
        let mut out = Vec::new();
        let mut stack = vec![PathBuf::new()];
        while let Some(f) = stack.pop() {
            for sub in self.folders(&f).into_iter().rev() {
                stack.push(sub);
            }
            out.push(f);
        }
        out
    }

    /// The instruments in a folder, by name.
    pub fn instruments(&self, rel: &Path) -> Vec<Entry> {
        let Ok(dir) = self.path(rel) else { return Vec::new() };
        let mut out: Vec<Entry> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().is_file() && is_wav(&e.path()))
            .filter_map(|e| {
                let stem = e.path().file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                let ins = Instrument::from_wav(&std::fs::read(e.path()).ok()?, &stem).ok()?;
                Some(Entry::of(rel.join(e.file_name()), &ins))
            })
            .collect();
        // By name, then (for two of the same name) by file name, so the order is the same on every system.
        out.sort_by_key(|e| (e.name.to_lowercase(), e.rel.file_stem().map(|f| f.to_string_lossy().to_lowercase()).unwrap_or_default()));
        out
    }

    /// The instruments in every folder whose name, folder or note has the text in it (any case; a note may be written
    /// `c4`, `c-4` or `C 4`).
    pub fn search(&self, text: &str) -> Vec<Entry> {
        let text = text.trim().to_lowercase();
        if text.is_empty() {
            return Vec::new();
        }
        let plain = |t: &str| t.to_lowercase().replace(['-', ' '], "");
        let squeezed = plain(&text);
        let mut out: Vec<Entry> = self
            .all_folders()
            .iter()
            .flat_map(|f| self.instruments(f))
            .filter(|e| e.name.to_lowercase().contains(&text) || e.rel.to_string_lossy().to_lowercase().contains(&text) || e.note.is_some_and(|n| plain(&crate::sound_pitch::describe(n)).starts_with(&squeezed)))
            .collect();
        // By name, then (for two of the same name) by file name, so the order is the same on every system.
        out.sort_by_key(|e| (e.name.to_lowercase(), e.rel.file_stem().map(|f| f.to_string_lossy().to_lowercase()).unwrap_or_default()));
        out
    }

    pub fn load(&self, rel: &Path) -> Result<Instrument, String> {
        let path = self.path(rel)?;
        let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let bytes = std::fs::read(&path).map_err(|e| tf!("The file couldn't be read ({e}).")).map_err(|e| format!("{}: {e}", path.display()))?;
        Instrument::from_wav(&bytes, &stem)
    }

    fn unique(dir: &Path, stem: &str, ext: &str) -> PathBuf {
        let mut path = dir.join(format!("{stem}{ext}"));
        let mut n = 2;
        while path.exists() {
            path = dir.join(format!("{stem} {n}{ext}"));
            n += 1;
        }
        path
    }

    /// Saves an instrument in a folder (made if it isn't there); where it went, from the library.
    pub fn save(&self, folder: &Path, ins: &Instrument) -> Result<PathBuf, String> {
        let dir = self.path(folder)?;
        std::fs::create_dir_all(&dir).map_err(|e| tf!("Couldn't make {}: {e}", dir.display()))?;
        let path = Self::unique(&dir, &file_stem_of(&ins.name), ".wav");
        std::fs::write(&path, ins.to_wav()).map_err(|e| tf!("Couldn't save {}: {e}", path.display()))?;
        Ok(folder.join(path.file_name().unwrap_or_default()))
    }

    /// The folder a disk's instruments go in: the top-level folder of that name in any case, or the name for a new one.
    pub fn disk_folder(&self, disk: &str) -> PathBuf {
        let stem = file_stem_of(disk);
        self.folders(Path::new("")).into_iter().find(|f| f.to_string_lossy().to_lowercase() == stem.to_lowercase()).unwrap_or_else(|| PathBuf::from(stem))
    }

    /// For an instrument named for its disk: its name made the part after the colon (the whole name kept as the sample's
    /// name in its source when that has none) and the disk's folder returned; one with another kind of name is left alone.
    pub fn disk_target(&self, ins: &mut Instrument) -> Option<PathBuf> {
        let (disk, rest) = disk_split(&ins.name)?;
        if ins.source.sample_name.is_empty() {
            ins.source.sample_name = ins.name.clone();
        }
        ins.name = rest;
        Some(self.disk_folder(&disk))
    }

    /// Whether the folder already holds an instrument of this name (any case) with this very sample data.
    pub fn holds_same(&self, folder: &Path, ins: &Instrument) -> bool {
        let name = ins.name.to_lowercase();
        self.instruments(folder).iter().filter(|e| e.name.to_lowercase() == name && e.frames == ins.frames()).any(|e| self.load(&e.rel).is_ok_and(|l| l.data == ins.data))
    }

    /// Writes an instrument over its own file (Put back).
    pub fn overwrite(&self, rel: &Path, ins: &Instrument) -> Result<(), String> {
        let path = self.path(rel)?;
        std::fs::write(&path, ins.to_wav()).map_err(|e| tf!("Couldn't save {}: {e}", path.display()))
    }

    fn name_ok(name: &str) -> Result<String, String> {
        let name = name.trim();
        if name.is_empty() || name == "." || name == ".." || name.chars().any(|c| c.is_control() || "<>:\"/\\|?*".contains(c)) {
            return Err(tr("That isn't a name a folder can have.").into());
        }
        Ok(name.to_string())
    }

    /// A new folder in a folder; where it is, from the library.
    pub fn new_folder(&self, parent: &Path, name: &str) -> Result<PathBuf, String> {
        let name = Self::name_ok(name)?;
        let rel = parent.join(&name);
        let path = self.path(&rel)?;
        if path.exists() {
            return Err(tf!("There is already a {name} there."));
        }
        std::fs::create_dir_all(&path).map_err(|e| tf!("Couldn't make {}: {e}", path.display()))?;
        Ok(rel)
    }

    /// Renames a folder, or an instrument (its name inside the file too, and the file's name with it).
    pub fn rename(&self, rel: &Path, new_name: &str) -> Result<PathBuf, String> {
        let path = self.path(rel)?;
        let parent = rel.parent().map(Path::to_path_buf).unwrap_or_default();
        if path.is_dir() {
            let name = Self::name_ok(new_name)?;
            let to = parent.join(&name);
            let real = self.path(&to)?;
            if real.exists() {
                return Err(tf!("There is already a {name} there."));
            }
            std::fs::rename(&path, &real).map_err(|e| tf!("Couldn't rename {}: {e}", path.display()))?;
            return Ok(to);
        }
        let mut ins = self.load(rel)?;
        let name = new_name.trim();
        if name.is_empty() {
            return Err(tr("An instrument needs a name.").into());
        }
        ins.name = name.to_string();
        let dir = self.path(&parent)?;
        let target = Self::unique(&dir, &file_stem_of(name), ".wav");
        // Under its own name already: written over in place.
        let same_stem = path.file_stem().is_some_and(|s| s.to_string_lossy() == file_stem_of(name));
        let target = if same_stem { path.clone() } else { target };
        std::fs::write(&target, ins.to_wav()).map_err(|e| tf!("Couldn't save {}: {e}", target.display()))?;
        if target != path {
            std::fs::remove_file(&path).map_err(|e| tf!("Couldn't remove {}: {e}", path.display()))?;
        }
        Ok(parent.join(target.file_name().unwrap_or_default()))
    }

    /// Moves a folder or an instrument into another folder; where it is now.
    pub fn move_to(&self, rel: &Path, folder: &Path) -> Result<PathBuf, String> {
        let from = self.path(rel)?;
        let dest_dir = self.path(folder)?;
        if from.is_dir() && (folder == rel || folder.starts_with(rel)) {
            return Err(tr("A folder can't be moved into itself.").into());
        }
        if !dest_dir.is_dir() {
            return Err(tr("That folder isn't there.").into());
        }
        let name = rel.file_name().ok_or_else(|| tr("That isn't a place in the library.").to_string())?;
        let to = folder.join(name);
        let real = self.path(&to)?;
        if real == from {
            return Ok(to);
        }
        if real.exists() {
            return Err(tf!("There is already a {} there.", name.to_string_lossy()));
        }
        std::fs::rename(&from, &real).map_err(|e| tf!("Couldn't move {}: {e}", from.display()))?;
        Ok(to)
    }

    /// Removes a folder or instrument with `remove` (the bin, in the program; a test's own way in a test).
    pub fn delete_with(&self, rel: &Path, remove: &dyn Fn(&Path) -> Result<(), String>) -> Result<(), String> {
        if clean(rel).is_none_or(|c| c.as_os_str().is_empty()) {
            return Err(tr("The library's own folder can't be deleted here.").into());
        }
        remove(&self.path(rel)?)
    }

    /// Moves it to the bin.
    pub fn delete(&self, rel: &Path) -> Result<(), String> {
        self.delete_with(rel, &|p| crate::trash::move_to_bin(p))
    }

    /// Whether there are any instruments anywhere in the library's folder.
    pub fn has_instruments(&self) -> bool {
        self.all_folders().iter().any(|f| !self.instruments(f).is_empty())
    }

    /// Writes Limoniter's starter instruments into their folders: only the ones that aren't there (by file or by name in
    /// the folder), never over one. How many were added and how many were there already.
    pub fn add_starters(&self) -> Result<(usize, usize), String> {
        let (mut added, mut there) = (0, 0);
        let mut held: std::collections::HashMap<&'static str, Vec<String>> = std::collections::HashMap::new();
        for s in crate::instrument_starters::all() {
            let folder = PathBuf::from(s.folder);
            let names = held.entry(s.folder).or_insert_with(|| self.instruments(&folder).into_iter().map(|e| e.name.to_lowercase()).collect());
            let file = self.path(&folder.join(format!("{}.wav", file_stem_of(&s.ins.name))))?;
            if file.exists() || names.contains(&s.ins.name.to_lowercase()) {
                there += 1;
                continue;
            }
            self.save(&folder, &s.ins)?;
            added += 1;
        }
        Ok((added, there))
    }

    /// Takes sound files in (WAV, 8SVX, AIFF, anything the editor reads) into a folder; how many, and what went wrong.
    pub fn import_files(&self, folder: &Path, files: &[PathBuf]) -> (usize, Vec<String>) {
        let (mut count, mut problems) = (0, Vec::new());
        for f in files {
            let name = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let made = std::fs::read(f).map_err(|e| tf!("The file couldn't be read ({e}).")).and_then(|b| Instrument::import(&b, &name, Some(f))).and_then(|ins| self.save(folder, &ins));
            match made {
                Ok(_) => count += 1,
                Err(why) => problems.push(format!("{name}: {why}")),
            }
        }
        (count, problems)
    }
}

/// The folder the library is in when the settings don't say: `Instruments` in Limoniter's own data folder.
pub fn default_root(data_folder: Option<PathBuf>) -> PathBuf {
    data_folder.unwrap_or_else(|| PathBuf::from(".")).join("Instruments")
}

/// Where the first-use box suggests the library go: the folder already in use if it has instruments in it (so nobody's
/// are lost), else `Limoniter Samples` in Documents (or in the home folder when there is no Documents).
pub fn suggested_root(in_use: &Path, documents: Option<PathBuf>, home: Option<PathBuf>) -> PathBuf {
    if Library::new(in_use.to_path_buf()).has_instruments() {
        return in_use.to_path_buf();
    }
    let base = documents.filter(|d| d.is_dir()).or(home).unwrap_or_else(|| PathBuf::from("."));
    base.join("Limoniter Samples")
}

/// The person's Documents folder, and their home.
pub fn documents_and_home() -> (Option<PathBuf>, Option<PathBuf>) {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
    (home.as_ref().map(|h| h.join("Documents")), home)
}

/// Whether a location has been chosen: the first use asks until it has.
pub fn is_set_up() -> bool {
    pref_file().and_then(|f| std::fs::read_to_string(f).ok()).is_some_and(|t| !t.trim().is_empty())
}

/// Whether choosing an instrument in the library plays it (the person's choice; on until they turn it off).
pub fn play_when_chosen() -> bool {
    crate::app::settings_folder().and_then(|d| std::fs::read_to_string(d.join("instrument-library-play.txt")).ok()).is_none_or(|t| t.trim() != "off")
}

pub fn set_play_when_chosen(on: bool) {
    if let Some(d) = crate::app::settings_folder() {
        let _ = std::fs::create_dir_all(&d);
        let _ = std::fs::write(d.join("instrument-library-play.txt"), if on { "on" } else { "off" });
    }
}

/// The file beside the settings that says where the library is, when it's been moved. (A file of its own, so an
/// older Limoniter rewriting its settings doesn't lose it.)
fn pref_file() -> Option<PathBuf> {
    crate::app::settings_folder().map(|d| d.join("instrument-library.txt"))
}

/// Where the library is: the folder chosen in the settings, or the usual one.
pub fn configured_root() -> PathBuf {
    let chosen = pref_file().and_then(|f| std::fs::read_to_string(f).ok()).map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
    chosen.map_or_else(|| default_root(crate::app::settings_folder()), PathBuf::from)
}

/// Chooses the library's folder (none for the usual one).
pub fn set_root(folder: Option<&Path>) {
    let Some(file) = pref_file() else { return };
    match folder {
        Some(f) => {
            let _ = std::fs::create_dir_all(file.parent().unwrap_or(Path::new(".")));
            let _ = std::fs::write(file, f.display().to_string());
        }
        None => {
            let _ = std::fs::remove_file(file);
        }
    }
}

#[cfg(test)]
#[path = "instrument_library_tests.rs"]
mod tests;
