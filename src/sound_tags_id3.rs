//! ID3 tags (v1, and v2.2, v2.3 and v2.4 frames), and the APEv2 tag some MP3s carry at their end: read into fields
//! and pictures, and written back as ID3v2.3 or 2.4 with the old tag's size kept when the new one fits.

use super::{Container, Field, Picture, Splice, Tags};

/// ID3v1's list of genres, with the Winamp additions after it.
pub const GENRES: [&str; 148] = [
    "Blues", "Classic Rock", "Country", "Dance", "Disco", "Funk", "Grunge", "Hip-Hop", "Jazz", "Metal", "New Age", "Oldies", "Other", "Pop", "R&B", "Rap", "Reggae", "Rock", "Techno", "Industrial", "Alternative", "Ska", "Death Metal", "Pranks",
    "Soundtrack", "Euro-Techno", "Ambient", "Trip-Hop", "Vocal", "Jazz+Funk", "Fusion", "Trance", "Classical", "Instrumental", "Acid", "House", "Game", "Sound Clip", "Gospel", "Noise", "Alternative Rock", "Bass", "Soul", "Punk", "Space",
    "Meditative", "Instrumental Pop", "Instrumental Rock", "Ethnic", "Gothic", "Darkwave", "Techno-Industrial", "Electronic", "Pop-Folk", "Eurodance", "Dream", "Southern Rock", "Comedy", "Cult", "Gangsta", "Top 40", "Christian Rap",
    "Pop/Funk", "Jungle", "Native US", "Cabaret", "New Wave", "Psychedelic", "Rave", "Showtunes", "Trailer", "Lo-Fi", "Tribal", "Acid Punk", "Acid Jazz", "Polka", "Retro", "Musical", "Rock & Roll", "Hard Rock", "Folk", "Folk-Rock",
    "National Folk", "Swing", "Fast Fusion", "Bebop", "Latin", "Revival", "Celtic", "Bluegrass", "Avantgarde", "Gothic Rock", "Progressive Rock", "Psychedelic Rock", "Symphonic Rock", "Slow Rock", "Big Band", "Chorus", "Easy Listening",
    "Acoustic", "Humour", "Speech", "Chanson", "Opera", "Chamber Music", "Sonata", "Symphony", "Booty Bass", "Primus", "Porn Groove", "Satire", "Slow Jam", "Club", "Tango", "Samba", "Folklore", "Ballad", "Power Ballad", "Rhythmic Soul",
    "Freestyle", "Duet", "Punk Rock", "Drum Solo", "A cappella", "Euro-House", "Dance Hall", "Goa", "Drum & Bass", "Club-House", "Hardcore", "Terror", "Indie", "BritPop", "Afro-Punk", "Polsk Punk", "Beat", "Christian Gangsta Rap",
    "Heavy Metal", "Black Metal", "Crossover", "Contemporary Christian", "Christian Rock", "Merengue", "Salsa", "Thrash Metal", "Anime", "Jpop", "Synthpop",
];

fn synchsafe(b: &[u8]) -> usize {
    b.iter().take(4).fold(0usize, |n, &x| n << 7 | usize::from(x & 0x7F))
}

fn to_synchsafe(n: usize) -> [u8; 4] {
    [(n >> 21) as u8 & 0x7F, (n >> 14) as u8 & 0x7F, (n >> 7) as u8 & 0x7F, n as u8 & 0x7F]
}

/// Takes out the zero that unsynchronisation puts after each 0xFF.
fn deunsync(b: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        out.push(b[i]);
        if b[i] == 0xFF && b.get(i + 1) == Some(&0) {
            i += 1;
        }
        i += 1;
    }
    out
}

/// How long an ID3v2 tag at the start of the bytes is (with its header and footer), if there is one.
pub(super) fn v2_total(bytes: &[u8]) -> Option<usize> {
    if bytes.len() < 10 || !bytes.starts_with(b"ID3") || bytes[3] == 0xFF || bytes[3] < 2 || bytes[3] > 4 || bytes[6..10].iter().any(|b| b & 0x80 != 0) {
        return None;
    }
    let footer = if bytes[3] == 4 && bytes[5] & 0x10 != 0 { 10 } else { 0 };
    Some((10 + synchsafe(&bytes[6..10]) + footer).min(bytes.len()))
}

/// Whether a FLAC stream follows an ID3v2 tag.
pub(super) fn flac_after_tag(bytes: &[u8]) -> bool {
    v2_total(bytes).is_some_and(|n| bytes.get(n..n + 4) == Some(b"fLaC"))
}

fn decode(enc: u8, b: &[u8]) -> String {
    let s = match enc {
        1 | 2 => {
            let (big, b) = match b {
                [0xFE, 0xFF, rest @ ..] => (true, rest),
                [0xFF, 0xFE, rest @ ..] => (false, rest),
                _ => (enc == 2, b),
            };
            let units: Vec<u16> = b.as_chunks::<2>().0.iter().map(|p| if big { u16::from_be_bytes([p[0], p[1]]) } else { u16::from_le_bytes([p[0], p[1]]) }).collect();
            String::from_utf16_lossy(&units)
        }
        3 => String::from_utf8_lossy(b).into_owned(),
        _ => b.iter().map(|&c| c as char).collect(),
    };
    s.trim_end_matches('\0').to_string()
}

/// The bytes before the terminator that ends a string in this encoding, and those after it.
fn split_term(enc: u8, b: &[u8]) -> (&[u8], &[u8]) {
    if enc == 1 || enc == 2 {
        let mut i = 0;
        while i + 1 < b.len() {
            if b[i] == 0 && b[i + 1] == 0 {
                return (&b[..i], &b[i + 2..]);
            }
            i += 2;
        }
        (b, &[])
    } else {
        match b.iter().position(|&c| c == 0) {
            Some(i) => (&b[..i], &b[i + 1..]),
            None => (b, &[]),
        }
    }
}

fn latin1(b: &[u8]) -> String {
    b.iter().take_while(|&&c| c != 0).map(|&c| c as char).collect()
}

const V22: [(&str, &str); 45] = [
    ("TT1", "TIT1"), ("TT2", "TIT2"), ("TT3", "TIT3"), ("TP1", "TPE1"), ("TP2", "TPE2"), ("TP3", "TPE3"), ("TP4", "TPE4"), ("TAL", "TALB"), ("TRK", "TRCK"), ("TPA", "TPOS"), ("TYE", "TYER"), ("TDA", "TDAT"), ("TIM", "TIME"),
    ("TCO", "TCON"), ("TCM", "TCOM"), ("TCR", "TCOP"), ("TEN", "TENC"), ("TBP", "TBPM"), ("TLA", "TLAN"), ("TPB", "TPUB"), ("TSS", "TSSE"), ("TXT", "TEXT"), ("TOA", "TOPE"), ("TOT", "TOAL"), ("TOR", "TORY"), ("TRC", "TSRC"),
    ("TLE", "TLEN"), ("TKE", "TKEY"), ("TMT", "TMED"), ("WAF", "WOAF"), ("WAR", "WOAR"), ("WAS", "WOAS"), ("WCM", "WCOM"), ("WCP", "WCOP"), ("WPB", "WPUB"), ("UFI", "UFID"), ("MCI", "MCDI"), ("ETC", "ETCO"), ("SLT", "SYLT"),
    ("POP", "POPM"), ("CNT", "PCNT"), ("GEO", "GEOB"), ("IPL", "IPLS"), ("EQU", "EQUA"), ("REV", "RVRB"),
];

fn long_id(short: &str) -> String {
    V22.iter().find(|(a, _)| *a == short).map_or_else(|| short.to_string(), |(_, b)| (*b).to_string())
}

/// A genre as ID3 writes it, "(17)" or "(17)Rock" or "17", as its name.
pub(super) fn genre_text(raw: &str) -> String {
    let raw = raw.trim();
    let mut rest = raw;
    let mut first = None;
    while let Some(inner) = rest.strip_prefix('(') {
        let Some(end) = inner.find(')') else { break };
        let code = &inner[..end];
        if first.is_none() {
            first = Some(code.to_string());
        }
        rest = &inner[end + 1..];
        if rest.starts_with("((") {
            break;
        }
    }
    if !rest.is_empty() && first.is_some() {
        return rest.to_string();
    }
    let code = first.as_deref().unwrap_or(raw);
    if let Ok(n) = code.parse::<usize>()
        && let Some(name) = GENRES.get(n)
    {
        return (*name).to_string();
    }
    match code {
        "RX" => "Remix".into(),
        "CR" => "Cover".into(),
        _ => raw.to_string(),
    }
}

struct Frames {
    fields: Vec<Field>,
    pictures: Vec<Picture>,
}

/// A parsed ID3v2 tag.
pub(super) struct Parsed {
    pub version: u8,
    pub fields: Vec<Field>,
    pub pictures: Vec<Picture>,
}

pub(super) fn parse_v2(bytes: &[u8]) -> Option<Parsed> {
    let total = v2_total(bytes)?;
    let version = bytes[3];
    let flags = bytes[5];
    let size = synchsafe(&bytes[6..10]);
    let mut body_end = (10 + size).min(bytes.len());
    if version == 4 && flags & 0x10 != 0 && total >= 10 {
        body_end = body_end.min(total - 10);
    }
    let mut body: Vec<u8> = bytes[10..body_end].to_vec();
    if flags & 0x80 != 0 && version != 4 {
        body = deunsync(&body);
    }
    if flags & 0x40 != 0 {
        match version {
            3 if body.len() >= 4 => {
                let n = u32::from_be_bytes([body[0], body[1], body[2], body[3]]) as usize + 4;
                body.drain(..n.min(body.len()));
            }
            4 if body.len() >= 4 => {
                let n = synchsafe(&body[..4]);
                body.drain(..n.min(body.len()));
            }
            _ => {}
        }
    }
    let Frames { mut fields, pictures } = parse_frames(version, flags, &body);
    if version < 4 {
        merge_date(&mut fields);
    }
    for f in &mut fields {
        if f.id == "TCON" && f.binary.is_none() {
            f.value = genre_text(&f.value);
        }
    }
    Some(Parsed { version, fields, pictures })
}

fn parse_frames(version: u8, tag_flags: u8, body: &[u8]) -> Frames {
    let (id_len, head) = if version == 2 { (3, 6) } else { (4, 10) };
    let mut out = Frames { fields: Vec::new(), pictures: Vec::new() };
    let mut at = 0;
    while at + head <= body.len() {
        let id_bytes = &body[at..at + id_len];
        if id_bytes[0] == 0 || !id_bytes.iter().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()) {
            break;
        }
        let id = String::from_utf8_lossy(id_bytes).into_owned();
        let size = match version {
            2 => (usize::from(body[at + 3]) << 16) | (usize::from(body[at + 4]) << 8) | usize::from(body[at + 5]),
            3 => u32::from_be_bytes([body[at + 4], body[at + 5], body[at + 6], body[at + 7]]) as usize,
            _ => synchsafe(&body[at + 4..at + 8]),
        };
        let frame_flags = if version == 2 { 0 } else { u16::from_be_bytes([body[at + 8], body[at + 9]]) };
        let start = at + head;
        let end = start + size;
        if end > body.len() {
            break;
        }
        at = end;
        let mut data = body[start..end].to_vec();
        let id = if version == 2 { long_id(&id) } else { id };
        // The frame's own flags: what makes its bytes something other than the frame's content.
        let (compressed, encrypted, grouped, unsynced, has_length) = match version {
            3 => (frame_flags & 0x0080 != 0, frame_flags & 0x0040 != 0, frame_flags & 0x0020 != 0, false, false),
            4 => (frame_flags & 0x0008 != 0, frame_flags & 0x0004 != 0, frame_flags & 0x0040 != 0, frame_flags & 0x0002 != 0 || tag_flags & 0x80 != 0, frame_flags & 0x0001 != 0),
            _ => (false, false, false, false, false),
        };
        if compressed || encrypted {
            out.fields.push(Field { id, value: crate::i18n::tf!("(compressed or encrypted, {} bytes)", data.len()), binary: Some(data), flags: frame_flags, ..Field::default() });
            continue;
        }
        if grouped && !data.is_empty() {
            data.remove(0);
        }
        if has_length && data.len() >= 4 {
            data.drain(..4);
        }
        if unsynced {
            data = deunsync(&data);
        }
        parse_frame(&id, data, &mut out);
    }
    out
}

fn parse_frame(id: &str, d: Vec<u8>, out: &mut Frames) {
    let binary = |d: Vec<u8>, out: &mut Frames| {
        let value = crate::i18n::tf!("(binary, {} bytes)", d.len());
        out.fields.push(Field { id: id.to_string(), value, binary: Some(d), ..Field::default() });
    };
    match id {
        "TXXX" if !d.is_empty() => {
            let enc = d[0];
            let (desc, value) = split_term(enc, &d[1..]);
            out.fields.push(Field::new(&format!("TXXX:{}", decode(enc, desc)), &decode(enc, value)));
        }
        "WXXX" if !d.is_empty() => {
            let enc = d[0];
            let (desc, value) = split_term(enc, &d[1..]);
            out.fields.push(Field::new(&format!("WXXX:{}", decode(enc, desc)), &latin1(value)));
        }
        "COMM" | "USLT" if d.len() >= 4 => {
            let enc = d[0];
            let lang = latin1(&d[1..4]);
            let (desc, value) = split_term(enc, &d[4..]);
            out.fields.push(Field { id: format!("{id}:{}", decode(enc, desc)), value: decode(enc, value), lang, ..Field::default() });
        }
        "APIC" if d.len() >= 4 => {
            let enc = d[0];
            let (mime, rest) = split_term(0, &d[1..]);
            if rest.is_empty() {
                return binary(d, out);
            }
            let kind = rest[0];
            let (desc, data) = split_term(enc, &rest[1..]);
            let media = latin1(mime);
            let media_type = if media.eq_ignore_ascii_case("jpg") { "image/jpeg".to_string() } else { media };
            out.pictures.push(Picture { kind, media_type, description: decode(enc, desc), bytes: data.to_vec().into() });
        }
        "PIC" | "APIC2" => binary(d, out),
        _ if id.starts_with('T') && !d.is_empty() => out.fields.push(Field::new(id, &decode(d[0], &d[1..]))),
        _ if id.starts_with('W') => out.fields.push(Field::new(id, &latin1(&d))),
        _ => binary(d, out),
    }
}

/// ID3v2.2's picture frame, which has a three letter kind of picture where the others have a media type.
fn parse_v22_pictures(bytes: &[u8], pictures: &mut Vec<Picture>) {
    let Some(total) = v2_total(bytes) else { return };
    if bytes[3] != 2 {
        return;
    }
    let body = &bytes[10..total.min(bytes.len())];
    let mut at = 0;
    while at + 6 <= body.len() {
        let id = &body[at..at + 3];
        if id[0] == 0 {
            break;
        }
        let size = (usize::from(body[at + 3]) << 16) | (usize::from(body[at + 4]) << 8) | usize::from(body[at + 5]);
        let (start, end) = (at + 6, at + 6 + size);
        if end > body.len() {
            break;
        }
        at = end;
        if id == b"PIC" && size > 6 {
            let d = &body[start..end];
            let enc = d[0];
            let media_type = match &d[1..4] {
                b"PNG" => "image/png".to_string(),
                b"JPG" => "image/jpeg".to_string(),
                other => latin1(other),
            };
            let (desc, data) = split_term(enc, &d[5..]);
            pictures.push(Picture { kind: d[4], media_type, description: decode(enc, desc), bytes: data.to_vec().into() });
        }
    }
}

/// ID3v2.3's year, day and month and time, as v2.4's one date.
fn merge_date(fields: &mut Vec<Field>) {
    if fields.iter().any(|f| f.id == "TDRC") {
        return;
    }
    let take = |fields: &mut Vec<Field>, id: &str| fields.iter().position(|f| f.id == id).map(|i| fields.remove(i).value);
    let at = fields.iter().position(|f| f.id == "TYER").unwrap_or(0);
    let Some(year) = take(fields, "TYER") else {
        take(fields, "TDAT");
        take(fields, "TIME");
        return;
    };
    let mut date = year.trim().to_string();
    if let Some(dm) = take(fields, "TDAT").filter(|d| d.len() == 4 && d.bytes().all(|b| b.is_ascii_digit())) {
        date = format!("{date}-{}-{}", &dm[2..4], &dm[0..2]);
        if let Some(t) = take(fields, "TIME").filter(|t| t.len() == 4 && t.bytes().all(|b| b.is_ascii_digit())) {
            date = format!("{date}T{}:{}", &t[0..2], &t[2..4]);
        }
    } else {
        take(fields, "TIME");
    }
    fields.insert(at.min(fields.len()), Field::new("TDRC", &date));
}

/// What v2.3 keeps v2.4's date as.
fn split_date(fields: &mut Vec<Field>) {
    let Some(i) = fields.iter().position(|f| f.id == "TDRC" && f.binary.is_none()) else { return };
    let date = fields[i].value.clone();
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    let mut made = Vec::new();
    if date.len() >= 4 && digits(&date[..4]) {
        made.push(Field::new("TYER", &date[..4]));
        if date.len() >= 10 && date.as_bytes()[4] == b'-' && digits(&date[5..7]) && digits(&date[8..10]) {
            made.push(Field::new("TDAT", &format!("{}{}", &date[8..10], &date[5..7])));
            if date.len() >= 16 && date.as_bytes()[10] == b'T' && digits(&date[11..13]) && digits(&date[14..16]) {
                made.push(Field::new("TIME", &format!("{}{}", &date[11..13], &date[14..16])));
            }
        }
    }
    fields.remove(i);
    for (n, f) in made.into_iter().enumerate() {
        fields.insert(i + n, f);
    }
}

// ---------- Writing ----------

fn enc_for(version: u8, s: &str) -> u8 {
    if s.is_ascii() {
        0
    } else if version == 4 {
        3
    } else {
        1
    }
}

fn encode(enc: u8, s: &str) -> Vec<u8> {
    match enc {
        1 => {
            let mut out = vec![0xFF, 0xFE];
            out.extend(s.encode_utf16().flat_map(u16::to_le_bytes));
            out
        }
        3 => s.as_bytes().to_vec(),
        _ => s.chars().map(|c| if (c as u32) < 256 { c as u8 } else { b'?' }).collect(),
    }
}

fn term(enc: u8) -> &'static [u8] {
    if enc == 1 { &[0, 0] } else { &[0] }
}

fn frame(version: u8, id: &str, flags: u16, body: &[u8]) -> Vec<u8> {
    let mut out = id.as_bytes().to_vec();
    if version == 4 {
        out.extend_from_slice(&to_synchsafe(body.len()));
    } else {
        out.extend_from_slice(&(body.len() as u32).to_be_bytes());
    }
    out.extend_from_slice(&flags.to_be_bytes());
    out.extend_from_slice(body);
    out
}

fn valid_id(id: &str) -> bool {
    id.len() == 4 && id.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}

fn frame_of(f: &Field, version: u8, was: u8) -> Option<Vec<u8>> {
    if let Some(body) = &f.binary {
        let id = f.id.as_str();
        if !valid_id(id) {
            return None;
        }
        // A frame that couldn't be read keeps its own flags, which mean the same only in the version it came from.
        let flags = if f.flags != 0 { if was == version { f.flags } else { return None } } else { 0 };
        return Some(frame(version, id, flags, body));
    }
    let text_body = |value: &str| {
        let enc = enc_for(version, value);
        let mut body = vec![enc];
        body.extend(encode(enc, value));
        body
    };
    let (kind, desc) = match f.id.split_once(':') {
        Some((k, d)) => (k, Some(d)),
        None => (f.id.as_str(), None),
    };
    match (kind, desc) {
        ("TXXX", Some(d)) => {
            let enc = enc_for(version, &format!("{d}{}", f.value));
            let mut body = vec![enc];
            body.extend(encode(enc, d));
            body.extend_from_slice(term(enc));
            body.extend(encode(enc, &f.value));
            Some(frame(version, "TXXX", 0, &body))
        }
        ("WXXX", Some(d)) => {
            let enc = enc_for(version, d);
            let mut body = vec![enc];
            body.extend(encode(enc, d));
            body.extend_from_slice(term(enc));
            body.extend(encode(0, &f.value));
            Some(frame(version, "WXXX", 0, &body))
        }
        ("COMM" | "USLT", Some(d)) => {
            let enc = enc_for(version, &format!("{d}{}", f.value));
            let lang = if f.lang.len() == 3 && f.lang.is_ascii() { f.lang.clone() } else { "eng".to_string() };
            let mut body = vec![enc];
            body.extend_from_slice(lang.as_bytes());
            body.extend(encode(enc, d));
            body.extend_from_slice(term(enc));
            body.extend(encode(enc, &f.value));
            Some(frame(version, kind, 0, &body))
        }
        (id, None) if valid_id(id) && id.starts_with('T') => Some(frame(version, id, 0, &text_body(&f.value))),
        (id, None) if valid_id(id) && id.starts_with('W') => Some(frame(version, id, 0, &encode(0, &f.value))),
        _ => None,
    }
}

fn picture_frame(p: &Picture, version: u8) -> Vec<u8> {
    let enc = enc_for(version, &p.description);
    let mut body = vec![enc];
    body.extend(encode(0, &p.media_type));
    body.push(0);
    body.push(p.kind);
    body.extend(encode(enc, &p.description));
    body.extend_from_slice(term(enc));
    body.extend_from_slice(&p.bytes);
    frame(version, "APIC", 0, &body)
}

/// A whole ID3v2 tag for these fields and pictures, at the size `keep` if they fit in it, else with a little room to
/// grow. Nothing when there is nothing to hold.
pub(super) fn build_v2(fields: &[Field], pictures: &[Picture], version: u8, was: u8, keep: usize) -> Result<Vec<u8>, String> {
    let version = if version == 3 { 3 } else { 4 };
    let mut fields = fields.to_vec();
    if version == 3 {
        split_date(&mut fields);
    }
    let mut frames = Vec::new();
    for f in fields.iter().filter(|f| !f.id.starts_with("APE:")) {
        if let Some(b) = frame_of(f, version, was) {
            frames.extend(b);
        }
    }
    for p in pictures {
        frames.extend(picture_frame(p, version));
    }
    if frames.is_empty() {
        return Ok(Vec::new());
    }
    if frames.len() >= 0x0FFF_FFFF {
        return Err(crate::i18n::tr("The tags are too big for an ID3 tag.").into());
    }
    let total = if keep >= 10 + frames.len() { keep } else { 10 + frames.len() + 1024 };
    let mut out = b"ID3".to_vec();
    out.extend_from_slice(&[version, 0, 0]);
    out.extend_from_slice(&to_synchsafe(total - 10));
    out.extend(frames);
    out.resize(total, 0);
    Ok(out)
}

// ---------- ID3v1 ----------

fn v1_text(b: &[u8]) -> String {
    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    b[..end].iter().map(|&c| c as char).collect::<String>().trim_end().to_string()
}

fn read_v1(b: &[u8]) -> Vec<Field> {
    let mut fields = Vec::new();
    let mut add = |id: &str, v: String| {
        if !v.is_empty() {
            let mut f = Field::new(id, &v);
            if id == "COMM:" {
                f.lang = "eng".into();
            }
            fields.push(f);
        }
    };
    add("TIT2", v1_text(&b[3..33]));
    add("TPE1", v1_text(&b[33..63]));
    add("TALB", v1_text(&b[63..93]));
    add("TDRC", v1_text(&b[93..97]));
    if b[125] == 0 && b[126] != 0 {
        add("COMM:", v1_text(&b[97..125]));
        add("TRCK", b[126].to_string());
    } else {
        add("COMM:", v1_text(&b[97..127]));
    }
    add("TCON", GENRES.get(usize::from(b[127])).map(|g| (*g).to_string()).unwrap_or_default());
    fields
}

fn write_v1(tags: &Tags) -> Vec<u8> {
    let mut out = vec![0u8; 128];
    out[..3].copy_from_slice(b"TAG");
    let put = |out: &mut [u8], at: usize, len: usize, s: &str| {
        for (i, c) in s.chars().filter(|c| *c != '\0').take(len).enumerate() {
            out[at + i] = if (c as u32) < 256 { c as u8 } else { b'?' };
        }
    };
    put(&mut out, 3, 30, &tags.get(super::Std::Title));
    put(&mut out, 33, 30, &tags.get(super::Std::Artist));
    put(&mut out, 63, 30, &tags.get(super::Std::Album));
    put(&mut out, 93, 4, tags.get(super::Std::Date).get(..4).unwrap_or(""));
    let track = tags.get(super::Std::Track).parse::<u8>().unwrap_or(0);
    if track != 0 {
        put(&mut out, 97, 28, &tags.get(super::Std::Comment));
        out[126] = track;
    } else {
        put(&mut out, 97, 30, &tags.get(super::Std::Comment));
    }
    let genre = tags.get(super::Std::Genre);
    out[127] = GENRES.iter().position(|g| g.eq_ignore_ascii_case(genre.trim())).map_or(255, |i| i as u8);
    out
}

// ---------- APEv2 ----------

/// Where an APEv2 tag that ends at `end` begins, and whether it has a header.
fn ape_range(bytes: &[u8], end: usize, floor: usize) -> Option<(usize, bool)> {
    if end < 32 + floor || &bytes[end - 32..end - 24] != b"APETAGEX" {
        return None;
    }
    let f = &bytes[end - 32..end];
    let size = u32::from_le_bytes([f[12], f[13], f[14], f[15]]) as usize;
    let flags = u32::from_le_bytes([f[20], f[21], f[22], f[23]]);
    let header = flags & 0x8000_0000 != 0;
    let start = end.checked_sub(size + if header { 32 } else { 0 })?;
    (start >= floor && size >= 32).then_some((start, header))
}

fn read_ape(bytes: &[u8], start: usize, end: usize, header: bool) -> Vec<Field> {
    let mut fields = Vec::new();
    let mut at = start + if header { 32 } else { 0 };
    let stop = end - 32;
    while at + 8 < stop {
        let len = u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]) as usize;
        let flags = u32::from_le_bytes([bytes[at + 4], bytes[at + 5], bytes[at + 6], bytes[at + 7]]);
        let Some(key_end) = bytes[at + 8..stop].iter().position(|&c| c == 0) else { break };
        let key = String::from_utf8_lossy(&bytes[at + 8..at + 8 + key_end]).into_owned();
        let value_at = at + 8 + key_end + 1;
        if value_at + len > stop {
            break;
        }
        let value = &bytes[value_at..value_at + len];
        let id = format!("APE:{key}");
        if (flags >> 1) & 3 == 1 {
            fields.push(Field { id, value: crate::i18n::tf!("(binary, {} bytes)", value.len()), binary: Some(value.to_vec()), ..Field::default() });
        } else {
            fields.push(Field::new(&id, &String::from_utf8_lossy(value)));
        }
        at = value_at + len;
    }
    fields
}

fn build_ape(fields: &[Field], header: bool) -> Vec<u8> {
    let mut items = Vec::new();
    let mut count = 0u32;
    for f in fields.iter().filter(|f| f.id.starts_with("APE:")) {
        let key = &f.id[4..];
        let (kind, value): (u32, Vec<u8>) = match &f.binary {
            Some(b) => (1, b.clone()),
            None => (0, f.value.as_bytes().to_vec()),
        };
        items.extend_from_slice(&(value.len() as u32).to_le_bytes());
        items.extend_from_slice(&(kind << 1).to_le_bytes());
        items.extend_from_slice(key.as_bytes());
        items.push(0);
        items.extend(value);
        count += 1;
    }
    if count == 0 {
        return Vec::new();
    }
    let part = |flags: u32| {
        let mut p = b"APETAGEX".to_vec();
        p.extend_from_slice(&2000u32.to_le_bytes());
        p.extend_from_slice(&((items.len() + 32) as u32).to_le_bytes());
        p.extend_from_slice(&count.to_le_bytes());
        p.extend_from_slice(&flags.to_le_bytes());
        p.extend_from_slice(&[0; 8]);
        p
    };
    let mut out = Vec::new();
    if header {
        out.extend(part(0xA000_0000));
    }
    out.extend_from_slice(&items);
    out.extend(part(if header { 0x8000_0000 } else { 0 }));
    out
}

// ---------- MP3 ----------

/// Where the tags are in an MP3: the ID3v2 tag at the start, and the APEv2 and ID3v1 at the end.
struct Layout {
    head: usize,
    ape: Option<(usize, usize, bool)>,
    v1: Option<usize>,
}

fn layout(bytes: &[u8]) -> Layout {
    let head = v2_total(bytes).unwrap_or(0);
    let mut end = bytes.len();
    let v1 = (end >= head + 128 && &bytes[end - 128..end - 125] == b"TAG").then(|| end - 128);
    if let Some(at) = v1 {
        end = at;
    }
    let ape = ape_range(bytes, end, head).map(|(start, header)| (start, end, header));
    Layout { head, ape, v1 }
}

pub(super) fn read_mp3(bytes: &[u8]) -> Tags {
    let l = layout(bytes);
    let mut tags = Tags::empty(Container::Mp3);
    if let Some(p) = parse_v2(bytes) {
        tags.id3_was = p.version;
        tags.id3_out = if p.version == 3 { 3 } else { 4 };
        tags.fields = p.fields;
        tags.pictures = p.pictures;
        if p.version == 2 {
            parse_v22_pictures(bytes, &mut tags.pictures);
        }
    }
    if let Some(at) = l.v1 {
        tags.had_v1 = true;
        if tags.id3_was == 0 {
            tags.fields = read_v1(&bytes[at..at + 128]);
        }
    }
    if let Some((start, end, header)) = l.ape {
        tags.had_ape = true;
        tags.fields.extend(read_ape(bytes, start, end, header));
    }
    tags
}

pub(super) fn plan_mp3(bytes: &[u8], tags: &Tags) -> Result<Vec<Splice>, String> {
    let l = layout(bytes);
    let mut out = Vec::new();
    let fields: Vec<Field> = tags.fields.clone();
    let head = build_v2(&fields, &tags.pictures, tags.id3_out, tags.id3_was, l.head)?;
    out.push(Splice { at: 0, remove: l.head, insert: head });
    if let Some((start, end, header)) = l.ape {
        out.push(Splice { at: start, remove: end - start, insert: build_ape(&fields, header) });
    }
    if let Some(at) = l.v1 {
        out.push(Splice { at, remove: 128, insert: write_v1(tags) });
    }
    Ok(out)
}

/// The ID3v2 tag that is the start of a chunk's data (a WAV's or AIFF's ID3 chunk).
pub(super) fn read_chunk(data: &[u8]) -> (Vec<Field>, Vec<Picture>, u8) {
    match parse_v2(data) {
        Some(mut p) => {
            if p.version == 2 {
                parse_v22_pictures(data, &mut p.pictures);
            }
            (p.fields, p.pictures, p.version)
        }
        None => (Vec::new(), Vec::new(), 0),
    }
}
