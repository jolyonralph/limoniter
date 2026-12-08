//! A sound file's tags, read and written in every kind Limoniter edits: MP3 (ID3v1, ID3v2.2 to 2.4, APEv2), FLAC
//! (Vorbis comment and PICTURE blocks), Ogg Vorbis (comments and METADATA_BLOCK_PICTURE), WAV (LIST INFO and an `id3 `
//! chunk), AIFF (NAME, AUTH, (c), ANNO and an ID3 chunk) and 8SVX (its text chunks).
//!
//! The tags are one list of fields (each under the id the file keeps it by: `TIT2`, `ARTIST`, `INAM`) and a list of
//! pictures. The usual fields (title, artist and the rest) are got and set by meaning through [`Std`], which finds
//! each one's id in whatever the file is, and that same meaning carries tags from one kind of file to another.
//!
//! Writing is a plan: [`plan`] says which stretches of the file are replaced by what, and everything else is left as
//! it is, so the sound's own bytes are never touched (and a hex view can show just those stretches changing).
//! [`write_file`] makes the plan on the whole file, writes a new file beside it and puts that in place of the old.

use std::sync::Arc;

#[path = "sound_tags_chunks.rs"]
mod chunks;
#[path = "sound_tags_id3.rs"]
mod id3;
#[path = "sound_tags_xiph.rs"]
mod xiph;

pub use id3::GENRES;

/// The kinds of file whose tags can be edited.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Container {
    Mp3,
    Flac,
    Ogg,
    Wav,
    Aiff,
    Svx,
}

impl Container {
    /// Whether the file's tags can hold pictures.
    pub fn pictures(self) -> bool {
        !matches!(self, Container::Svx)
    }

    /// What the file's kind is called.
    pub fn label(self) -> &'static str {
        match self {
            Container::Mp3 => "MP3",
            Container::Flac => "FLAC",
            Container::Ogg => "Ogg Vorbis",
            Container::Wav => "WAV",
            Container::Aiff => "AIFF",
            Container::Svx => "IFF 8SVX",
        }
    }

    /// Which kind the bytes are, if they are one whose tags can be edited.
    pub fn of_bytes(bytes: &[u8]) -> Option<Container> {
        let form = |kind: &[u8]| bytes.starts_with(b"FORM") && bytes.get(8..12) == Some(kind);
        if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WAVE") {
            Some(Container::Wav)
        } else if form(b"AIFF") || form(b"AIFC") {
            Some(Container::Aiff)
        } else if form(b"8SVX") {
            Some(Container::Svx)
        } else if bytes.starts_with(b"OggS") {
            Some(Container::Ogg)
        } else if bytes.starts_with(b"fLaC") || (bytes.starts_with(b"ID3") && id3::flac_after_tag(bytes)) {
            Some(Container::Flac)
        } else if bytes.starts_with(b"ID3") || mpeg_sync(bytes) || bytes.len() > 128 && &bytes[bytes.len() - 128..bytes.len() - 125] == b"TAG" {
            Some(Container::Mp3)
        } else {
            None
        }
    }
}

fn mpeg_sync(bytes: &[u8]) -> bool {
    bytes.len() > 4 && bytes[0] == 0xFF && bytes[1] & 0xE0 == 0xE0
}

/// One tag: the id the file keeps it under, and its text. A frame or block Limoniter can't show as text (an ID3
/// `PRIV`, say) keeps its bytes in `binary` and is carried along as it is.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Field {
    pub id: String,
    pub value: String,
    /// The language of a comment or lyrics (three letters), when the file has one.
    pub lang: String,
    pub binary: Option<Vec<u8>>,
    /// An ID3 frame's own flags, kept for the frames that can't be read (compressed or encrypted ones).
    pub flags: u16,
}

impl Field {
    pub fn new(id: &str, value: &str) -> Field {
        Field { id: id.to_string(), value: value.to_string(), ..Field::default() }
    }
}

/// A picture in the tags.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    /// What it is a picture of, by the ID3 list: 3 is the front cover, 4 the back cover, 8 the artist.
    pub kind: u8,
    pub media_type: String,
    pub description: String,
    pub bytes: Arc<[u8]>,
}

/// The names of the picture types (ID3's list, which FLAC and Vorbis comments use too).
pub const PICTURE_KINDS: [&str; 21] = [
    "Other",
    "File icon (32x32)",
    "Other file icon",
    "Front cover",
    "Back cover",
    "Leaflet page",
    "Media (CD label)",
    "Lead artist",
    "Artist",
    "Conductor",
    "Band",
    "Composer",
    "Lyricist",
    "Recording location",
    "During recording",
    "During performance",
    "Video capture",
    "A bright coloured fish",
    "Illustration",
    "Band logotype",
    "Publisher logotype",
];

impl Picture {
    /// A picture of the kind that PNG or JPEG bytes are, as they are; None for anything else.
    pub fn from_bytes(kind: u8, bytes: Vec<u8>) -> Option<Picture> {
        let media_type = media_type_of(&bytes)?;
        Some(Picture { kind, media_type: media_type.to_string(), description: String::new(), bytes: bytes.into() })
    }

    pub fn is_png(&self) -> bool {
        self.bytes.starts_with(b"\x89PNG") || (!self.is_jpeg() && self.media_type.to_ascii_lowercase().contains("png"))
    }

    pub fn is_jpeg(&self) -> bool {
        self.bytes.starts_with(&[0xFF, 0xD8, 0xFF])
    }

    /// Its width and height in pixels, read from the header, if it is a PNG or JPEG.
    pub fn size(&self) -> Option<(u32, u32)> {
        image_size(&self.bytes)
    }
}

/// "image/png" or "image/jpeg" for bytes that are one of those.
pub fn media_type_of(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG") {
        Some("image/png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else {
        None
    }
}

/// The size of a PNG or a JPEG, from its header.
pub fn image_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.starts_with(b"\x89PNG") && bytes.len() >= 24 {
        return Some((u32::from_be_bytes(bytes[16..20].try_into().ok()?), u32::from_be_bytes(bytes[20..24].try_into().ok()?)));
    }
    if bytes.starts_with(&[0xFF, 0xD8]) {
        let mut at = 2;
        while at + 4 <= bytes.len() {
            if bytes[at] != 0xFF {
                at += 1;
                continue;
            }
            let marker = bytes[at + 1];
            if marker == 0xFF {
                at += 1;
                continue;
            }
            if (0xD0..=0xD9).contains(&marker) || marker == 0x01 {
                at += 2;
                continue;
            }
            let len = usize::from(u16::from_be_bytes([bytes[at + 2], bytes[at + 3]]));
            if matches!(marker, 0xC0..=0xCF) && !matches!(marker, 0xC4 | 0xC8 | 0xCC) && at + 9 <= bytes.len() {
                return Some((u32::from(u16::from_be_bytes([bytes[at + 7], bytes[at + 8]])), u32::from(u16::from_be_bytes([bytes[at + 5], bytes[at + 6]]))));
            }
            at += 2 + len;
        }
    }
    None
}

/// The usual fields, by meaning.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Std {
    Title,
    Artist,
    Album,
    AlbumArtist,
    Date,
    Track,
    TrackTotal,
    Disc,
    DiscTotal,
    Genre,
    Composer,
    Comment,
    Lyrics,
    Bpm,
    Copyright,
    EncodedBy,
    Url,
    Publisher,
    Isrc,
    Software,
    TrackGain,
    TrackPeak,
    AlbumGain,
    AlbumPeak,
}

impl Std {
    pub const ALL: [Std; 24] = [
        Std::Title,
        Std::Artist,
        Std::Album,
        Std::AlbumArtist,
        Std::Date,
        Std::Track,
        Std::TrackTotal,
        Std::Disc,
        Std::DiscTotal,
        Std::Genre,
        Std::Composer,
        Std::Comment,
        Std::Lyrics,
        Std::Bpm,
        Std::Copyright,
        Std::EncodedBy,
        Std::Url,
        Std::Publisher,
        Std::Isrc,
        Std::Software,
        Std::TrackGain,
        Std::TrackPeak,
        Std::AlbumGain,
        Std::AlbumPeak,
    ];

    /// The name shown, in English (shown through `tr`).
    pub fn label(self) -> &'static str {
        match self {
            Std::Title => "Title",
            Std::Artist => "Artist",
            Std::Album => "Album",
            Std::AlbumArtist => "Album artist",
            Std::Date => "Date",
            Std::Track => "Track",
            Std::TrackTotal => "Tracks in all",
            Std::Disc => "Disc",
            Std::DiscTotal => "Discs in all",
            Std::Genre => "Genre",
            Std::Composer => "Composer",
            Std::Comment => "Comment",
            Std::Lyrics => "Lyrics",
            Std::Bpm => "BPM",
            Std::Copyright => "Copyright",
            Std::EncodedBy => "Encoded by",
            Std::Url => "URL",
            Std::Publisher => "Publisher",
            Std::Isrc => "ISRC",
            Std::Software => "Software",
            Std::TrackGain => "ReplayGain, track",
            Std::TrackPeak => "ReplayGain, track peak",
            Std::AlbumGain => "ReplayGain, album",
            Std::AlbumPeak => "ReplayGain, album peak",
        }
    }

    /// Whether a kind of file has a place for this field.
    pub fn offered(self, container: Container) -> bool {
        !self.ids(container).is_empty()
    }

    /// Whether the text goes in a box of several lines.
    pub fn long(self) -> bool {
        matches!(self, Std::Comment | Std::Lyrics)
    }

    /// The ids this is kept under in a kind of file, the one to write first. `TXXX:name` is an ID3 text frame with a
    /// description, `COMM:` a comment with none.
    fn ids(self, container: Container) -> Vec<&'static str> {
        let id3: &[&'static str] = match self {
            Std::Title => &["TIT2"],
            Std::Artist => &["TPE1"],
            Std::Album => &["TALB"],
            Std::AlbumArtist => &["TPE2"],
            Std::Date => &["TDRC"],
            Std::Track | Std::TrackTotal => &["TRCK"],
            Std::Disc | Std::DiscTotal => &["TPOS"],
            Std::Genre => &["TCON"],
            Std::Composer => &["TCOM"],
            Std::Comment => &["COMM:"],
            Std::Lyrics => &["USLT:"],
            Std::Bpm => &["TBPM"],
            Std::Copyright => &["TCOP"],
            Std::EncodedBy => &["TENC"],
            Std::Url => &["WXXX:", "WOAR", "WOAF", "WCOM", "WPUB", "WOAS"],
            Std::Publisher => &["TPUB"],
            Std::Isrc => &["TSRC"],
            Std::Software => &["TSSE"],
            Std::TrackGain => &["TXXX:REPLAYGAIN_TRACK_GAIN"],
            Std::TrackPeak => &["TXXX:REPLAYGAIN_TRACK_PEAK"],
            Std::AlbumGain => &["TXXX:REPLAYGAIN_ALBUM_GAIN"],
            Std::AlbumPeak => &["TXXX:REPLAYGAIN_ALBUM_PEAK"],
        };
        let xiph: &[&'static str] = match self {
            Std::Title => &["TITLE"],
            Std::Artist => &["ARTIST"],
            Std::Album => &["ALBUM"],
            Std::AlbumArtist => &["ALBUMARTIST", "ALBUM ARTIST"],
            Std::Date => &["DATE", "YEAR"],
            Std::Track => &["TRACKNUMBER"],
            Std::TrackTotal => &["TRACKTOTAL", "TOTALTRACKS"],
            Std::Disc => &["DISCNUMBER"],
            Std::DiscTotal => &["DISCTOTAL", "TOTALDISCS"],
            Std::Genre => &["GENRE"],
            Std::Composer => &["COMPOSER"],
            Std::Comment => &["COMMENT", "DESCRIPTION"],
            Std::Lyrics => &["LYRICS", "UNSYNCEDLYRICS"],
            Std::Bpm => &["BPM"],
            Std::Copyright => &["COPYRIGHT"],
            Std::EncodedBy => &["ENCODED-BY"],
            Std::Url => &["URL", "WEBSITE"],
            Std::Publisher => &["ORGANIZATION", "PUBLISHER", "LABEL"],
            Std::Isrc => &["ISRC"],
            Std::Software => &["ENCODER"],
            Std::TrackGain => &["REPLAYGAIN_TRACK_GAIN"],
            Std::TrackPeak => &["REPLAYGAIN_TRACK_PEAK"],
            Std::AlbumGain => &["REPLAYGAIN_ALBUM_GAIN"],
            Std::AlbumPeak => &["REPLAYGAIN_ALBUM_PEAK"],
        };
        let info: &[&'static str] = match self {
            Std::Title => &["INAM"],
            Std::Artist => &["IART"],
            Std::Album => &["IPRD"],
            Std::Date => &["ICRD"],
            Std::Track => &["ITRK"],
            Std::Genre => &["IGNR"],
            Std::Comment => &["ICMT"],
            Std::Copyright => &["ICOP"],
            Std::EncodedBy => &["ITCH"],
            Std::Software => &["ISFT"],
            Std::Isrc => &["ISRC"],
            _ => &[],
        };
        let iff: &[&'static str] = match self {
            Std::Title => &["NAME"],
            Std::Artist => &["AUTH"],
            Std::Copyright => &["(c) "],
            Std::Comment => &["ANNO"],
            _ => &[],
        };
        match container {
            Container::Mp3 => id3.to_vec(),
            Container::Flac | Container::Ogg => xiph.to_vec(),
            Container::Wav => [info, id3].concat(),
            Container::Aiff => [iff, id3].concat(),
            Container::Svx => iff.to_vec(),
        }
    }

    /// For the track and disc numbers, the ids that hold the number (and perhaps the total after a slash); for the
    /// totals, the ids that hold only the total, which some kinds of file have.
    pub fn is_total(self) -> bool {
        matches!(self, Std::TrackTotal | Std::DiscTotal)
    }

    fn total_std(self) -> Std {
        match self {
            Std::Track => Std::TrackTotal,
            _ => Std::DiscTotal,
        }
    }

    fn number_of(self) -> Std {
        match self {
            Std::TrackTotal => Std::Track,
            Std::DiscTotal => Std::Disc,
            other => other,
        }
    }
}

/// Everything a sound file's tags hold.
#[derive(Clone, Debug, PartialEq)]
pub struct Tags {
    pub container: Container,
    pub fields: Vec<Field>,
    pub pictures: Vec<Picture>,
    /// The ID3v2 version in the file (2, 3 or 4; 0 for none) and the one to write (3 or 4).
    pub id3_was: u8,
    pub id3_out: u8,
    /// An ID3v1 tag is at the end of the file, and is kept in step.
    pub had_v1: bool,
    /// An APEv2 tag is at the end of the file, and is kept (its fields have ids that begin `APE:`).
    pub had_ape: bool,
    /// The Vorbis comment's vendor string, kept as it was.
    pub vendor: String,
}

impl Tags {
    pub fn empty(container: Container) -> Tags {
        Tags { container, fields: Vec::new(), pictures: Vec::new(), id3_was: 0, id3_out: 4, had_v1: false, had_ape: false, vendor: String::new() }
    }

    /// Whether the file can hold a field under this id as it is.
    pub fn is_empty(&self) -> bool {
        self.fields.is_empty() && self.pictures.is_empty()
    }

    fn matches(id: &str, wanted: &str) -> bool {
        id.eq_ignore_ascii_case(wanted)
    }

    /// Where a usual field is kept: the first field whose id is one of its ids (a total, in a field of its own or
    /// else in the number's).
    pub fn find(&self, std: Std) -> Option<usize> {
        let first = |ids: Vec<&str>| ids.iter().find_map(|wanted| self.fields.iter().position(|f| Tags::matches(&f.id, wanted) && f.binary.is_none()));
        if std.is_total() {
            let number = std.number_of().ids(self.container);
            let own: Vec<&str> = std.ids(self.container).into_iter().filter(|id| !number.contains(id)).collect();
            return first(own).or_else(|| first(number));
        }
        first(std.ids(self.container))
    }

    /// The fields that the usual ones are, by index (the rest are shown under their own ids).
    pub fn claimed(&self) -> Vec<usize> {
        let mut out: Vec<usize> = Std::ALL.iter().filter_map(|s| self.find(*s)).collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// A usual field's text; empty when the file has none.
    pub fn get(&self, std: Std) -> String {
        let slash = |t: &str| -> (String, String) {
            match t.split_once('/') {
                Some((n, total)) => (n.trim().to_string(), total.trim().to_string()),
                None => (t.trim().to_string(), String::new()),
            }
        };
        if std.is_total() {
            // A field of its own, or the part after the slash in the number's.
            let own = std.ids(self.container).iter().filter(|id| !std.number_of().ids(self.container).contains(id)).find_map(|wanted| self.fields.iter().find(|f| Tags::matches(&f.id, wanted)));
            if let Some(f) = own {
                return f.value.trim().to_string();
            }
            return self.find(std.number_of()).map(|i| slash(&self.fields[i].value).1).unwrap_or_default();
        }
        let Some(i) = self.find(std) else { return String::new() };
        let value = &self.fields[i].value;
        match std {
            Std::Track | Std::Disc => slash(value).0,
            _ => value.clone(),
        }
    }

    /// Sets a usual field (an empty text takes it away), under each id of it the file already has, or the first id.
    pub fn set(&mut self, std: Std, value: &str) {
        let value = value.trim_end_matches(['\r', '\n']);
        let ids = std.ids(self.container);
        if std.is_total() || matches!(std, Std::Track | Std::Disc) {
            return self.set_number(std, value);
        }
        let mut done = false;
        let mut seen: Vec<&str> = Vec::new();
        for wanted in &ids {
            if seen.iter().any(|s| s.eq_ignore_ascii_case(wanted)) {
                continue;
            }
            seen.push(wanted);
            if let Some(i) = self.fields.iter().position(|f| Tags::matches(&f.id, wanted) && f.binary.is_none()) {
                if value.is_empty() {
                    self.fields.remove(i);
                } else {
                    self.fields[i].value = value.to_string();
                }
                done = true;
            }
        }
        if !done && !value.is_empty() {
            let mut f = Field::new(ids[0], value);
            if f.id.ends_with(':') && (f.id.starts_with("COMM") || f.id.starts_with("USLT")) {
                f.lang = "eng".into();
            }
            self.fields.push(f);
        }
    }

    fn set_number(&mut self, std: Std, value: &str) {
        let number = std.number_of();
        let (mut n, mut total) = (self.get(number), self.get(if number == Std::Track { Std::TrackTotal } else { Std::DiscTotal }));
        if std.is_total() {
            total = value.trim().to_string();
        } else {
            n = value.trim().to_string();
        }
        let total_id = number.total_std();
        let own_total: Vec<&str> = total_id.ids(self.container).into_iter().filter(|id| !number.ids(self.container).contains(id)).collect();
        // The number's field: "3", or "3/12" where the file keeps the total there too.
        let joined = if own_total.is_empty() && !total.is_empty() { format!("{n}/{total}") } else { n.clone() };
        let ids = number.ids(self.container);
        let mut done = false;
        for wanted in &ids {
            if let Some(i) = self.fields.iter().position(|f| Tags::matches(&f.id, wanted) && f.binary.is_none()) {
                if joined.is_empty() {
                    self.fields.remove(i);
                } else {
                    self.fields[i].value.clone_from(&joined);
                }
                done = true;
                break;
            }
        }
        if !done && !joined.is_empty() {
            self.fields.push(Field::new(ids[0], &joined));
        }
        if !own_total.is_empty() {
            let found = own_total.iter().find_map(|wanted| self.fields.iter().position(|f| Tags::matches(&f.id, wanted)));
            match (found, total.is_empty()) {
                (Some(i), true) => {
                    self.fields.remove(i);
                }
                (Some(i), false) => self.fields[i].value = total,
                (None, false) => self.fields.push(Field::new(own_total[0], &total)),
                (None, true) => {}
            }
        }
    }

    /// Fields carried across to another kind of file by meaning: the usual ones to their ids there, a custom one
    /// (`TXXX:name` or `NAME`) to the same name, and the pictures if the kind holds them.
    pub fn converted(&self, to: Container) -> Tags {
        let mut out = Tags::empty(to);
        out.vendor.clone_from(&self.vendor);
        if self.container == to {
            return self.clone();
        }
        for std in Std::ALL {
            if std.is_total() {
                continue;
            }
            let v = self.get(std);
            if !v.is_empty() && !std.ids(to).is_empty() {
                out.set(std, &v);
            }
        }
        for std in [Std::TrackTotal, Std::DiscTotal] {
            let v = self.get(std);
            if !v.is_empty() && !std.ids(to).is_empty() {
                out.set(std, &v);
            }
        }
        let claimed = self.claimed();
        let from_id3 = matches!(self.container, Container::Mp3);
        let to_id3 = matches!(to, Container::Mp3);
        for (i, f) in self.fields.iter().enumerate() {
            if claimed.contains(&i) || f.binary.is_some() || f.value.is_empty() {
                continue;
            }
            if from_id3 && !to_id3 && matches!(to, Container::Flac | Container::Ogg) {
                if let Some(name) = f.id.strip_prefix("TXXX:").filter(|n| !n.is_empty()) {
                    out.fields.push(Field::new(&name.to_ascii_uppercase(), &f.value));
                }
            } else if !from_id3 && to_id3 && matches!(self.container, Container::Flac | Container::Ogg) {
                out.fields.push(Field::new(&format!("TXXX:{}", f.id), &f.value));
            }
        }
        if to.pictures() && self.container.pictures() {
            out.pictures.clone_from(&self.pictures);
        }
        out
    }
}

/// A stretch of the file replaced: `remove` bytes at `at` become `insert`.
#[derive(Clone, Debug, PartialEq)]
pub struct Splice {
    pub at: usize,
    pub remove: usize,
    pub insert: Vec<u8>,
}

/// The tags in a file's bytes.
pub fn read(bytes: &[u8]) -> Result<Tags, String> {
    match Container::of_bytes(bytes) {
        Some(Container::Mp3) => Ok(id3::read_mp3(bytes)),
        Some(Container::Flac) => xiph::read_flac(bytes),
        Some(Container::Ogg) => xiph::read_ogg(bytes),
        Some(Container::Wav) => chunks::read_wav(bytes),
        Some(Container::Aiff) => chunks::read_form(bytes, Container::Aiff),
        Some(Container::Svx) => chunks::read_form(bytes, Container::Svx),
        None => Err(crate::i18n::tr("Limoniter can't edit the tags of this kind of sound file.").into()),
    }
}

/// What to replace in the file's bytes to give it these tags, which is nothing when they are what it has.
pub fn plan(bytes: &[u8], tags: &Tags) -> Result<Vec<Splice>, String> {
    let container = Container::of_bytes(bytes).ok_or_else(|| crate::i18n::tr("Limoniter can't edit the tags of this kind of sound file.").to_string())?;
    if container != tags.container {
        return Err(crate::i18n::tr("These tags are for another kind of file.").into());
    }
    if !container.pictures() && !tags.pictures.is_empty() {
        return Err(crate::i18n::tr("This kind of sound file can't hold pictures.").into());
    }
    let splices = match container {
        Container::Mp3 => id3::plan_mp3(bytes, tags)?,
        Container::Flac => xiph::plan_flac(bytes, tags)?,
        Container::Ogg => xiph::plan_ogg(bytes, tags)?,
        Container::Wav => chunks::plan_wav(bytes, tags)?,
        Container::Aiff | Container::Svx => chunks::plan_form(bytes, tags)?,
    };
    // A splice that puts back what's there is no change.
    Ok(splices.into_iter().filter(|s| bytes.get(s.at..s.at + s.remove) != Some(&s.insert[..])).collect())
}

/// The bytes with the splices made (they are in order along the file and don't overlap).
pub fn apply(bytes: &[u8], splices: &[Splice]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    for s in splices {
        out.extend_from_slice(&bytes[at..s.at]);
        out.extend_from_slice(&s.insert);
        at = s.at + s.remove;
    }
    out.extend_from_slice(&bytes[at.min(bytes.len())..]);
    out
}

/// The file's bytes with these tags and the sound as it was.
pub fn write(bytes: &[u8], tags: &Tags) -> Result<Vec<u8>, String> {
    Ok(apply(bytes, &plan(bytes, tags)?))
}

/// The same for a new file, as the sound editor writes one: its tags are put into what the encoder made.
pub fn embed(encoded: Vec<u8>, tags: &Tags) -> Vec<u8> {
    let Some(container) = Container::of_bytes(&encoded) else { return encoded };
    let tags = tags.converted(container);
    if tags.is_empty() {
        return encoded;
    }
    let mut tags = tags;
    // What the encoder wrote of its own (a vendor name) stays.
    if let Ok(had) = read(&encoded) {
        tags.vendor = had.vendor;
        tags.id3_was = had.id3_was;
        tags.had_v1 = had.had_v1;
    }
    write(&encoded, &tags).unwrap_or(encoded)
}

/// Rewrites a file's tags in place, safely: the whole file is read first, the new one is written beside it, and that
/// is put where the old one was.
pub fn write_file(path: &std::path::Path, tags: &Tags) -> Result<(), String> {
    let bytes = std::fs::read(path).map_err(|e| crate::i18n::tf!("The sound file couldn't be read ({e})."))?;
    // Tags from another kind of file are carried across by meaning.
    let tags = match Container::of_bytes(&bytes) {
        Some(container) if container != tags.container => {
            let mut converted = tags.converted(container);
            if let Ok(had) = read(&bytes) {
                converted.vendor = had.vendor;
                converted.id3_was = had.id3_was;
                converted.had_v1 = had.had_v1;
                converted.had_ape = had.had_ape;
            }
            converted
        }
        _ => tags.clone(),
    };
    let out = write(&bytes, &tags)?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let temporary = path.with_file_name(format!(".{name}.tags-new"));
    std::fs::write(&temporary, &out).map_err(|e| crate::i18n::tf!("Couldn't save {}: {e}", temporary.display()))?;
    if let Err(e) = std::fs::rename(&temporary, path) {
        let _ = std::fs::remove_file(&temporary);
        return Err(crate::i18n::tf!("Couldn't save {}: {e}", path.display()));
    }
    Ok(())
}

/// An id typed for a new field, made one the kind of file can keep: an ID3 frame's four letters or `TXXX:name`, a
/// comment's name in capitals, a RIFF INFO or IFF chunk's id.
pub fn normal_id(container: Container, typed: &str) -> String {
    let t = typed.trim();
    let id3 = |t: &str| -> String {
        if let Some((kind, desc)) = t.split_once(':') {
            let kind = kind.to_ascii_uppercase();
            return if matches!(kind.as_str(), "TXXX" | "WXXX" | "COMM" | "USLT") { format!("{kind}:{desc}") } else { format!("TXXX:{t}") };
        }
        let upper = t.to_ascii_uppercase();
        if upper.len() == 4 && upper.bytes().all(|b| b.is_ascii_alphanumeric()) && (upper.starts_with('T') || upper.starts_with('W')) && upper != "TXXX" && upper != "WXXX" {
            upper
        } else {
            format!("TXXX:{t}")
        }
    };
    match container {
        Container::Mp3 => id3(t),
        Container::Flac | Container::Ogg => t.replace('=', "").to_ascii_uppercase(),
        Container::Wav => {
            let upper = t.to_ascii_uppercase();
            if upper.len() == 4 && upper.starts_with('I') && upper != "IPLS" && upper.bytes().all(|b| b.is_ascii_alphanumeric()) { upper } else { id3(t) }
        }
        Container::Aiff | Container::Svx => {
            let upper = t.to_ascii_uppercase();
            let known = ["NAME", "AUTH", "ANNO"];
            if known.contains(&upper.as_str()) {
                upper
            } else if upper == "(C)" {
                "(c) ".to_string()
            } else if container == Container::Svx {
                "ANNO".to_string()
            } else {
                id3(t)
            }
        }
    }
}

/// Text read from bytes: UTF-8 if it is, else as Latin-1.
pub(crate) fn text_of(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => bytes.iter().map(|&b| b as char).collect(),
    }
}

/// How the unprintable separator of a field's several values is shown in a text box.
pub const NUL_SHOWN: char = '\u{2400}';

/// A field's text as the text box shows it.
pub fn shown(value: &str) -> String {
    value.replace('\0', &NUL_SHOWN.to_string())
}

/// The text box's text back as a field's.
pub fn unshown(text: &str) -> String {
    text.replace(NUL_SHOWN, "\0")
}

#[cfg(test)]
#[path = "sound_tags_tests.rs"]
mod tests;
