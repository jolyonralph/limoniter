//! File properties for sound files (`file_kinds_media`): MP3/MP2/MP1, WAV, FLAC, Ogg Vorbis and AIFF through
//! Symphonia (format, codec, length, rate, channels, bits, bit rate, every tag, cover pictures), plus what only the
//! file's own chunks say (a WAV's cue points, loops and INFO text; an AIFF's markers and instrument), and the
//! older kinds (8SVX, VOC, AU) from `sound`. Headers and tags are read, never the whole stream.

use crate::image_format::{be16, be32, latin1, le16, le32, row, section, t, table};
use crate::image_meta::{Report, Section, Table};
use std::io::{Read, Seek, SeekFrom};
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::{MetadataOptions, RawValue, StandardVisualKey};

/// The most a chunk is read for its text and tables.
const MOST_CHUNK: u64 = 1 << 20;
const MOST_ROWS: usize = 2000;

pub type Open<'a> = &'a dyn Fn() -> Option<Box<dyn MediaSource>>;

/// Whether the start of a file, or its name, says it's a sound file this reads.
pub fn looks_like(head: &[u8], name: &str) -> bool {
    crate::sound::recognised(head, name)
}

pub fn seconds_text(seconds: f64) -> String {
    let ms = (seconds.max(0.0) * 1000.0).round() as u64;
    let (h, m, s, ms) = (ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000);
    if h > 0 { format!("{h}:{m:02}:{s:02}.{ms:03}") } else { format!("{m}:{s:02}.{ms:03}") }
}

fn read_at<R: Read + Seek + ?Sized>(r: &mut R, at: u64, n: u64) -> Vec<u8> {
    let mut out = Vec::new();
    if r.seek(SeekFrom::Start(at)).is_ok() {
        let _ = r.take(n.min(MOST_CHUNK)).read_to_end(&mut out);
    }
    out
}

/// The sound file's report. `open` gives the file's bytes afresh each time it's called.
pub fn report(open: Open, name: &str, size: u64) -> Report {
    let mut head = Vec::new();
    if let Some(mut f) = open() {
        head = read_at(&mut *f, 0, 64);
    }
    let mut summary: Vec<(String, String)> = Vec::new();
    let mut sections: Vec<Section> = Vec::new();
    let mut embedded: Vec<(String, Vec<u8>)> = Vec::new();

    let old = head.starts_with(b"Creative Voice File") || head.starts_with(b".snd") || (head.starts_with(b"FORM") && head.get(8..12) == Some(b"8SVX"));
    if old {
        let mut bytes = Vec::new();
        if let Some(f) = open() {
            let _ = f.take(64 << 20).read_to_end(&mut bytes);
        }
        match crate::sound::info(&bytes, name) {
            Ok(info) => {
                let mut sec = section("Sound");
                for (k, v) in info_rows(&info) {
                    row(&mut sec, &k, v);
                }
                summary = sec.rows.clone();
                sections.push(sec);
                if let Some(p) = &info.cover {
                    embedded.push((t("Cover"), p.bytes.to_vec()));
                }
            }
            Err(e) => summary.push((t("Read"), e)),
        }
        sections.extend(chunk_sections(open, &head, size));
        return Report { summary, sections, embedded, ..Report::default() };
    }

    let mut sound = section("Sound");
    let mut tags = table("Tags", &["Source", "Tag", "Value"]);
    let mut read_to = String::new();
    match symphonia_facts(open, name, size, &mut sound, &mut tags, &mut embedded) {
        Ok(()) => {}
        Err(e) => read_to = e,
    }
    if !read_to.is_empty() {
        row(&mut sound, "Not read", read_to);
    }
    // The main facts first, then the file's own name for what it is.
    let keep = ["Format", "Encoding", "Length", "Sample rate", "Channels", "Bits", "Bit rate"];
    summary = sound.rows.iter().filter(|(k, _)| keep.iter().any(|w| t(w) == *k)).cloned().collect();
    if summary.is_empty() {
        summary = sound.rows.clone();
    }
    for key in ["TIT2", "TITLE", "TPE1", "ARTIST", "TALB", "ALBUM"] {
        if let Some(r) = tags.rows.iter().find(|r| r[1].eq_ignore_ascii_case(key)) {
            let label = match key {
                "TIT2" | "TITLE" => "Title",
                "TPE1" | "ARTIST" => "Artist",
                _ => "Album",
            };
            if !summary.iter().any(|(k, _)| *k == t(label)) {
                summary.push((t(label), r[2].clone()));
            }
        }
    }
    sections.push(sound);
    if !tags.rows.is_empty() {
        sections.push(Section { title: t("Tags"), rows: Vec::new(), tables: vec![tags] });
    }
    sections.extend(chunk_sections(open, &head, size));
    Report { summary, sections, embedded, ..Report::default() }
}

fn info_rows(info: &crate::sound::Info) -> Vec<(String, String)> {
    let mut rows = vec![("Format".to_string(), info.format.clone())];
    if !info.codec.is_empty() && info.codec != info.format {
        rows.push(("Encoding".into(), info.codec.clone()));
    }
    if let Some(s) = info.seconds {
        rows.push(("Length".into(), seconds_text(s)));
    }
    rows.push(("Sample rate".into(), format!("{} Hz", info.rate)));
    rows.push(("Channels".into(), channels_text(info.channels)));
    if let Some(b) = info.bits {
        rows.push(("Bits".into(), b.to_string()));
    }
    rows.extend(info.tags.iter().cloned());
    rows
}

fn channels_text(n: usize) -> String {
    match n {
        1 => t("1 (mono)"),
        2 => t("2 (stereo)"),
        n => n.to_string(),
    }
}

fn raw_text(v: &RawValue) -> String {
    match v {
        RawValue::Binary(b) => crate::i18n::tf!("({} bytes of data)", b.len()),
        RawValue::Boolean(b) => b.to_string(),
        RawValue::Flag => t("(flag)"),
        RawValue::Float(f) => f.to_string(),
        RawValue::SignedInt(i) => i.to_string(),
        RawValue::String(s) => s.to_string(),
        RawValue::StringList(l) => l.join("; "),
        RawValue::UnsignedInt(u) => u.to_string(),
        _ => t("(a value of another kind)"),
    }
}

fn symphonia_facts(open: Open, name: &str, size: u64, sound: &mut Section, tags: &mut Table, embedded: &mut Vec<(String, Vec<u8>)>) -> Result<(), String> {
    let source = open().ok_or_else(|| t("The sound file couldn't be opened."))?;
    let mut hint = Hint::new();
    if let Some((_, ending)) = name.rsplit_once('.') {
        hint.with_extension(&ending.to_ascii_lowercase());
    }
    let stream = MediaSourceStream::new(source, Default::default());
    let mut reader = symphonia::default::get_probe().probe(&hint, stream, FormatOptions::default(), MetadataOptions::default()).map_err(|e| crate::i18n::tf!("This isn't a sound file Limoniter can read ({e}).", e = e.to_string()))?;
    let about = reader.format_info();
    let format = match about.short_name {
        "mp1" => "MPEG audio, layer 1 (MP1)",
        "mp2" => "MPEG audio, layer 2 (MP2)",
        "mp3" => "MPEG audio, layer 3 (MP3)",
        "wave" => "WAV",
        "aiff" => "AIFF",
        "flac" => "FLAC",
        "ogg" => "Ogg",
        _ => about.long_name,
    };
    row(sound, "Format", t(format));
    let mut seconds = None;
    let mut data_bytes = None;
    if let Some(track) = reader.first_track_known_codec(TrackType::Audio).cloned()
        && let Some(params) = track.codec_params.as_ref().and_then(|p| p.audio())
    {
        let codec = symphonia::default::get_codecs().get_audio_decoder(params.codec).map(|c| c.codec.info.long_name.to_string()).unwrap_or_default();
        if !codec.is_empty() && !about.short_name.starts_with("mp") && about.short_name != "flac" {
            row(sound, "Encoding", codec);
        }
        let rate = params.sample_rate;
        seconds = match (track.time_base, track.duration) {
            (Some(base), Some(duration)) => base.calc_duration(duration).map(|d| d.as_secs_f64()),
            _ => match (track.num_frames, rate) {
                (Some(frames), Some(rate)) if rate > 0 => Some(frames as f64 / f64::from(rate)),
                _ => None,
            },
        };
        match seconds {
            Some(s) => row(sound, "Length", seconds_text(s)),
            None => row(sound, "Length", t("not recorded in the file")),
        }
        if let Some(rate) = rate {
            row(sound, "Sample rate", format!("{rate} Hz"));
        }
        if let Some(c) = params.channels.as_ref() {
            row(sound, "Channels", channels_text(c.count()));
        }
        if let Some(b) = params.bits_per_sample {
            row(sound, "Bits", b.to_string());
        }
        data_bytes = Some(size);
    } else {
        row(sound, "Length", t("not recorded in the file"));
    }
    // Bit rate: an MP3's own header says, and whether it's variable; for the rest, the file's size over its length.
    let mut mp3 = None;
    if about.short_name.starts_with("mp")
        && let Some(mut f) = open()
    {
        mp3 = mpeg_header(&mut *f);
    }
    if let Some(h) = &mp3 {
        let avg = seconds.filter(|s| *s > 0.0).map(|s| ((size.saturating_sub(h.start) as f64) * 8.0 / s / 1000.0).round() as u32);
        if h.vbr {
            row(sound, "Bit rate", crate::i18n::tf!("{} kbit/s on average (variable, VBR)", avg.unwrap_or(h.kbps)));
        } else {
            row(sound, "Bit rate", crate::i18n::tf!("{} kbit/s (constant)", h.kbps));
        }
        row(sound, "MPEG version", h.version.clone());
        if let Some(m) = &h.mode {
            row(sound, "Channel mode", t(m));
        }
        if let Some(f) = h.frames {
            row(sound, "Frames", f.to_string());
        }
    } else if let (Some(s), Some(_)) = (seconds.filter(|s| *s > 0.0), data_bytes) {
        row(sound, "Bit rate", crate::i18n::tf!("{} kbit/s on average", (size as f64 * 8.0 / s / 1000.0).round() as u64));
    }
    row(sound, "File size", crate::i18n::tf!("{} bytes", crate::amiga_tools::group(size)));

    let mut covers = 0;
    if let Some(rev) = reader.metadata().skip_to_latest() {
        let source = rev.info.long_name;
        for tag in rev.media.tags.iter().chain(rev.per_track.iter().flat_map(|p| p.metadata.tags.iter())) {
            if tags.rows.len() < MOST_ROWS {
                tags.rows.push(vec![source.to_string(), tag.raw.key.clone(), raw_text(&tag.raw.value)]);
            }
        }
        for v in rev.media.visuals.iter().chain(rev.per_track.iter().flat_map(|p| p.metadata.visuals.iter())) {
            if v.data.is_empty() || v.data.len() > 16 << 20 {
                continue;
            }
            covers += 1;
            let kind = match v.usage {
                Some(StandardVisualKey::FrontCover) => "Front cover",
                Some(StandardVisualKey::BackCover) => "Back cover",
                Some(StandardVisualKey::Media) => "Disc",
                _ => "Picture",
            };
            embedded.push((format!("{} {covers}", t(kind)), v.data.to_vec()));
        }
    }
    if covers > 0 {
        row(sound, "Pictures", covers.to_string());
    }
    Ok(())
}

struct Mpeg {
    kbps: u32,
    vbr: bool,
    frames: Option<u32>,
    version: String,
    mode: Option<&'static str>,
    /// Where the first frame starts (after any ID3v2 tag).
    start: u64,
}

/// The first MPEG frame's header, and the Xing/Info/VBRI header after it.
fn mpeg_header<R: Read + Seek + ?Sized>(r: &mut R) -> Option<Mpeg> {
    let head = read_at(r, 0, 10);
    let mut start = 0u64;
    if head.starts_with(b"ID3") && head.len() >= 10 {
        start = 10 + (u64::from(head[6] & 0x7F) << 21 | u64::from(head[7] & 0x7F) << 14 | u64::from(head[8] & 0x7F) << 7 | u64::from(head[9] & 0x7F));
        if head[5] & 0x10 != 0 {
            start += 10;
        }
    }
    let buf = read_at(r, start, 16 * 1024);
    let at = (0..buf.len().saturating_sub(4)).find(|&i| buf[i] == 0xFF && buf[i + 1] & 0xE0 == 0xE0 && (buf[i + 1] >> 3) & 3 != 1 && (buf[i + 1] >> 1) & 3 != 0 && buf[i + 2] >> 4 != 15 && buf[i + 2] >> 4 != 0)?;
    let (b1, b2, b3) = (buf[at + 1], buf[at + 2], buf[at + 3]);
    let version = (b1 >> 3) & 3; // 3 = MPEG 1, 2 = MPEG 2, 0 = MPEG 2.5
    let layer = 4 - ((b1 >> 1) & 3); // 1, 2 or 3
    let idx = usize::from(b2 >> 4);
    const V1: [[u32; 15]; 3] = [
        [0, 32, 64, 96, 128, 160, 192, 224, 256, 288, 320, 352, 384, 416, 448],
        [0, 32, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384],
        [0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320],
    ];
    const V2: [[u32; 15]; 3] = [[0, 32, 48, 56, 64, 80, 96, 112, 128, 144, 160, 176, 192, 224, 256], [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160], [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160]];
    let kbps = if version == 3 { V1 } else { V2 }[usize::from(layer - 1)][idx];
    let mode = ["Stereo", "Joint stereo", "Dual channel", "Mono"][usize::from(b3 >> 6)];
    let channels = if b3 >> 6 == 3 { 1 } else { 2 };
    let side = match (version, channels) {
        (3, 1) => 17,
        (3, _) => 32,
        (_, 1) => 9,
        _ => 17,
    };
    let (mut vbr, mut frames) = (false, None);
    let xing = at + 4 + side;
    if let Some(tag) = buf.get(xing..xing + 12)
        && (tag.starts_with(b"Xing") || tag.starts_with(b"Info"))
    {
        vbr = tag.starts_with(b"Xing");
        if be32(tag, 4) & 1 != 0 {
            frames = Some(be32(tag, 8));
        }
    }
    if let Some(vb) = buf.get(at + 36..at + 36 + 18)
        && vb.starts_with(b"VBRI")
    {
        vbr = true;
        frames = Some(be32(vb, 14));
    }
    let ver = match version {
        3 => "MPEG 1",
        2 => "MPEG 2",
        _ => "MPEG 2.5",
    };
    Some(Mpeg { kbps, vbr, frames, version: format!("{ver}, layer {layer}"), mode: Some(mode), start: start + at as u64 })
}

fn chunk_sections(open: Open, head: &[u8], size: u64) -> Vec<Section> {
    let Some(mut f) = open() else { return Vec::new() };
    if head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WAVE") {
        wav_sections(&mut *f, size)
    } else if head.starts_with(b"FORM") && matches!(head.get(8..12), Some(b"AIFF" | b"AIFC")) {
        aiff_sections(&mut *f, size)
    } else {
        Vec::new()
    }
}

fn pstring(b: &[u8], at: usize) -> (String, usize) {
    let n = usize::from(b.get(at).copied().unwrap_or(0));
    (latin1(b.get(at + 1..at + 1 + n).unwrap_or(&[])), 1 + n + ((1 + n) & 1))
}

fn zstring(b: &[u8]) -> String {
    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    String::from_utf8(b[..end].to_vec()).unwrap_or_else(|_| latin1(&b[..end]))
}

fn riff_name(id: &[u8]) -> &'static str {
    match id {
        b"IART" => "Artist",
        b"INAM" => "Title",
        b"IPRD" => "Product (album)",
        b"ICMT" => "Comment",
        b"ICRD" => "Date created",
        b"IGNR" => "Genre",
        b"ICOP" => "Copyright",
        b"ISFT" => "Software",
        b"ITRK" => "Track number",
        b"IENG" => "Engineer",
        b"ISRC" => "Source",
        b"ISBJ" => "Subject",
        b"IKEY" => "Keywords",
        b"ITCH" => "Technician",
        b"ILNG" => "Language",
        b"IMED" => "Medium",
        b"ICMS" => "Commissioned by",
        b"IARL" => "Archival location",
        b"ISRF" => "Source form",
        b"IPLT" => "Palette setting",
        b"IDIT" => "Date and time digitised",
        _ => "",
    }
}

fn wav_tag(code: u32) -> String {
    let name = match code {
        1 => "PCM (integer)",
        2 => "Microsoft ADPCM",
        3 => "IEEE float",
        6 => "A-law",
        7 => "mu-law",
        0x11 => "IMA ADPCM",
        0x31 => "GSM 6.10",
        0x55 => "MPEG layer 3",
        0xFFFE => "Extensible",
        _ => "",
    };
    if name.is_empty() { format!("0x{code:04X}") } else { format!("{} (0x{code:04X})", t(name)) }
}

pub fn wav_sections<R: Read + Seek + ?Sized>(r: &mut R, size: u64) -> Vec<Section> {
    let mut chunks = table("Chunks", &["Offset", "ID", "Size", "Holds"]);
    let mut details = section("WAV details");
    let (mut cues, mut loops, mut info, mut labels) = (table("Cue points", &["Id", "Position (samples)", "Chunk", "Sample offset", "Label"]), table("Sample loops", &["Id", "Type", "Start", "End", "Fraction", "Play count"]), table("Text (INFO)", &["Code", "Meaning", "Text"]), Vec::new());
    let mut pos = 12u64;
    let mut end = size;
    let mut fail = String::new();
    while pos + 8 <= end && chunks.rows.len() < MOST_ROWS {
        let h = read_at(r, pos, 8);
        if h.len() < 8 {
            fail = crate::i18n::tf!("The file ends inside a chunk header at byte {}.", pos);
            break;
        }
        let id = h[..4].to_vec();
        let len = u64::from(le32(&h, 4));
        let body_at = pos + 8;
        let body = if id == b"data" { Vec::new() } else { read_at(r, body_at, len) };
        let holds = match &id[..] {
            b"fmt " => {
                row(&mut details, "Encoding tag", wav_tag(le16(&body, 0)));
                row(&mut details, "Channels", le16(&body, 2).to_string());
                row(&mut details, "Sample rate", format!("{} Hz", le32(&body, 4)));
                row(&mut details, "Byte rate", le32(&body, 8).to_string());
                row(&mut details, "Block align", le16(&body, 12).to_string());
                row(&mut details, "Bits", le16(&body, 14).to_string());
                "Format"
            }
            b"fact" => {
                row(&mut details, "Sample frames (fact)", le32(&body, 0).to_string());
                "Frame count"
            }
            b"data" => {
                row(&mut details, "Audio data", crate::i18n::tf!("{} bytes", len));
                "Sound data"
            }
            b"cue " => {
                let n = le32(&body, 0) as usize;
                for i in 0..n.min(2000) {
                    let o = 4 + i * 24;
                    if body.len() < o + 24 {
                        break;
                    }
                    cues.rows.push(vec![le32(&body, o).to_string(), le32(&body, o + 4).to_string(), latin1(&body[o + 8..o + 12]), le32(&body, o + 20).to_string(), String::new()]);
                }
                "Cue points"
            }
            b"smpl" => {
                row(&mut details, "MIDI unity note", le32(&body, 12).to_string());
                row(&mut details, "Pitch fraction", le32(&body, 16).to_string());
                row(&mut details, "Sample period", crate::i18n::tf!("{} ns", le32(&body, 8)));
                let n = le32(&body, 28) as usize;
                for i in 0..n.min(2000) {
                    let o = 36 + i * 24;
                    if body.len() < o + 24 {
                        break;
                    }
                    let kind = match le32(&body, o + 4) {
                        0 => t("Forward"),
                        1 => t("Alternating"),
                        2 => t("Backward"),
                        k => k.to_string(),
                    };
                    let count = if le32(&body, o + 20) == 0 { t("Forever") } else { le32(&body, o + 20).to_string() };
                    loops.rows.push(vec![le32(&body, o).to_string(), kind, le32(&body, o + 8).to_string(), le32(&body, o + 12).to_string(), le32(&body, o + 16).to_string(), count]);
                }
                "Sampler loops"
            }
            b"bext" => {
                row(&mut details, "Description (bext)", zstring(body.get(..256).unwrap_or(&body)));
                row(&mut details, "Originator", zstring(body.get(256..288).unwrap_or(&[])));
                "Broadcast extension"
            }
            b"LIST" if body.starts_with(b"INFO") => {
                let mut o = 4;
                while o + 8 <= body.len() {
                    let l = le32(&body, o + 4) as usize;
                    let text = zstring(body.get(o + 8..(o + 8 + l).min(body.len())).unwrap_or(&[]));
                    let code = latin1(&body[o..o + 4]);
                    info.rows.push(vec![code, t(riff_name(&body[o..o + 4])), text]);
                    o += 8 + l + (l & 1);
                }
                "Text (INFO)"
            }
            b"LIST" if body.starts_with(b"adtl") => {
                let mut o = 4;
                while o + 8 <= body.len() {
                    let l = le32(&body, o + 4) as usize;
                    let kind = &body[o..o + 4];
                    if kind == b"labl" || kind == b"note" || kind == b"ltxt" {
                        let start = o + 8 + if kind == b"ltxt" { 20 } else { 4 };
                        labels.push((le32(&body, o + 8), zstring(body.get(start..(o + 8 + l).min(body.len())).unwrap_or(&[]))));
                    }
                    o += 8 + l + (l & 1);
                }
                "Cue labels"
            }
            b"id3 " | b"ID3 " => "ID3 tag",
            b"JUNK" | b"PAD " => "Padding",
            _ => "",
        };
        chunks.rows.push(vec![pos.to_string(), latin1(&id), len.to_string(), t(holds)]);
        pos = body_at + len + (len & 1);
        if pos > end {
            if body_at + len > size {
                fail = crate::i18n::tf!("The {} chunk at byte {} says it's {} bytes, but the file ends first.", latin1(&id), pos - 8 - len - (len & 1), len);
            }
            end = 0;
        }
    }
    for (id, text) in labels {
        if let Some(r) = cues.rows.iter_mut().find(|r| r[0] == id.to_string()) {
            r[4] = text;
        }
    }
    if !fail.is_empty() {
        row(&mut details, "Stopped reading", fail);
    }
    let mut out = vec![Section { title: t("WAV details"), rows: details.rows, tables: Vec::new() }];
    let mut tables: Vec<Table> = Vec::new();
    for tb in [cues, loops, info, chunks] {
        if !tb.rows.is_empty() {
            tables.push(tb);
        }
    }
    out.push(Section { title: t("WAV chunks"), rows: Vec::new(), tables });
    out
}

/// An 80-bit extended float, as AIFF keeps its sample rate.
fn extended(b: &[u8]) -> f64 {
    if b.len() < 10 {
        return 0.0;
    }
    let exp = i32::from(u16::from_be_bytes([b[0], b[1]]) & 0x7FFF);
    let mant = u64::from_be_bytes([b[2], b[3], b[4], b[5], b[6], b[7], b[8], b[9]]);
    if exp == 0 && mant == 0 {
        return 0.0;
    }
    let v = mant as f64 * 2f64.powi(exp - 16383 - 63);
    if b[0] & 0x80 != 0 { -v } else { v }
}

pub fn aiff_sections<R: Read + Seek + ?Sized>(r: &mut R, size: u64) -> Vec<Section> {
    let mut chunks = table("Chunks", &["Offset", "ID", "Size", "Holds"]);
    let mut details = section("AIFF details");
    let (mut marks, mut text) = (table("Markers", &["Id", "Position (samples)", "Name"]), table("Text", &["Chunk", "Meaning", "Text"]));
    let mut pos = 12u64;
    let mut fail = String::new();
    while pos + 8 <= size && chunks.rows.len() < MOST_ROWS {
        let h = read_at(r, pos, 8);
        if h.len() < 8 {
            fail = crate::i18n::tf!("The file ends inside a chunk header at byte {}.", pos);
            break;
        }
        let id = h[..4].to_vec();
        let len = u64::from(be32(&h, 4));
        let body = if id == b"SSND" { read_at(r, pos + 8, 16) } else { read_at(r, pos + 8, len) };
        let holds = match &id[..] {
            b"COMM" => {
                row(&mut details, "Channels", be16(&body, 0).to_string());
                row(&mut details, "Sample frames", be32(&body, 2).to_string());
                row(&mut details, "Bits", be16(&body, 6).to_string());
                row(&mut details, "Sample rate", format!("{} Hz", extended(body.get(8..18).unwrap_or(&[])).round()));
                if body.len() >= 23 {
                    let (n, _) = pstring(&body, 22);
                    row(&mut details, "Compression", format!("{} ({n})", latin1(&body[18..22])));
                }
                "Format"
            }
            b"SSND" => {
                row(&mut details, "Audio data", crate::i18n::tf!("{} bytes", len.saturating_sub(8)));
                "Sound data"
            }
            b"NAME" | b"AUTH" | b"(c) " | b"ANNO" => {
                let meaning = match &id[..] {
                    b"NAME" => "Title",
                    b"AUTH" => "Author",
                    b"(c) " => "Copyright",
                    _ => "Annotation",
                };
                text.rows.push(vec![latin1(&id), t(meaning), zstring(&body)]);
                "Text"
            }
            b"COMT" => {
                let n = be16(&body, 0) as usize;
                let mut o = 2;
                for _ in 0..n.min(500) {
                    if body.len() < o + 8 {
                        break;
                    }
                    let l = be16(&body, o + 6) as usize;
                    text.rows.push(vec!["COMT".into(), t("Comment"), latin1(body.get(o + 8..(o + 8 + l).min(body.len())).unwrap_or(&[]))]);
                    o += 8 + l + (l & 1);
                }
                "Comments"
            }
            b"MARK" => {
                let n = be16(&body, 0) as usize;
                let mut o = 2;
                for _ in 0..n.min(2000) {
                    if body.len() < o + 7 {
                        break;
                    }
                    let (name, used) = pstring(&body, o + 6);
                    marks.rows.push(vec![be16(&body, o).to_string(), be32(&body, o + 2).to_string(), name]);
                    o += 6 + used;
                }
                "Markers"
            }
            b"INST" => {
                let b = |i: usize| body.get(i).copied().unwrap_or(0);
                row(&mut details, "Base note", b(0).to_string());
                row(&mut details, "Detune (cents)", (b(1) as i8).to_string());
                row(&mut details, "Key range", format!("{} to {}", b(2), b(3)));
                row(&mut details, "Velocity range", format!("{} to {}", b(4), b(5)));
                row(&mut details, "Gain (dB)", (be16(&body, 6) as u16 as i16).to_string());
                for (label, o) in [("Sustain loop", 8), ("Release loop", 14)] {
                    let mode = match be16(&body, o) {
                        0 => t("No looping"),
                        1 => t("Forward"),
                        2 => t("Back and forth"),
                        m => m.to_string(),
                    };
                    row(&mut details, label, crate::i18n::tf!("{} from marker {} to marker {}", mode, be16(&body, o + 2), be16(&body, o + 4)));
                }
                "Instrument"
            }
            b"ID3 " | b"id3 " => "ID3 tag",
            _ => "",
        };
        chunks.rows.push(vec![pos.to_string(), latin1(&id), len.to_string(), t(holds)]);
        if pos + 8 + len > size {
            fail = crate::i18n::tf!("The {} chunk at byte {} says it's {} bytes, but the file ends first.", latin1(&id), pos, len);
            break;
        }
        pos += 8 + len + (len & 1);
    }
    if !fail.is_empty() {
        row(&mut details, "Stopped reading", fail);
    }
    let mut tables = Vec::new();
    for tb in [marks, text, chunks] {
        if !tb.rows.is_empty() {
            tables.push(tb);
        }
    }
    vec![Section { title: t("AIFF details"), rows: details.rows, tables: Vec::new() }, Section { title: t("AIFF chunks"), rows: Vec::new(), tables }]
}
