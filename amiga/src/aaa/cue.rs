//! A CUE sheet: which files a disc's tracks are in, and where. The files themselves are for whoever has them.

use super::cdrom::{Kind, Track};

/// A file a sheet names, by its place in the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    pub name: String,
    /// A WAVE file, whose samples are somewhere inside it, rather than the disc's bytes alone.
    pub wave: bool,
}

/// What's wrong with a sheet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wrong {
    /// It names no file, or a track before one, or nothing's in it.
    Empty,
    /// A kind of file or of track that isn't one of these.
    Kind(String),
    /// A line with a time or a number that can't be.
    Line(String),
    /// A file isn't there, or is too short for its tracks.
    File(String),
}

struct Entry {
    file: usize,
    kind: Kind,
    /// Its frames in the file, from its first index and from where it's said to begin; and any that's silent before it.
    zero: Option<u32>,
    one: Option<u32>,
    before: u32,
}

/// Bytes to a block, as they lie in the file.
fn step(kind: Kind) -> u64 {
    match kind {
        Kind::Data { step, .. } => step,
        Kind::Sound { .. } => 2352,
    }
}

fn word(text: &str) -> (&str, &str) {
    let text = text.trim();
    text.split_once(char::is_whitespace).map_or((text, ""), |(word, rest)| (word, rest.trim()))
}

/// Minutes, seconds and frames, 75 a second.
fn time(text: &str) -> Option<u32> {
    let parts: Vec<u32> = text.split(':').map(|part| part.parse().ok()).collect::<Option<_>>()?;
    let &[minutes, seconds, frames] = parts.as_slice() else { return None };
    (minutes < 100 && seconds < 60 && frames < 75).then_some((minutes * 60 + seconds) * 75 + frames)
}

/// The files, and the tracks in them. `inside` is asked where a file's bytes begin, and how many there are.
pub fn read(sheet: &str, mut inside: impl FnMut(&Named) -> Option<(u64, u64)>) -> Result<(Vec<Named>, Vec<Track>), Wrong> {
    let mut files: Vec<(Named, bool)> = Vec::new();
    let mut entries: Vec<Entry> = Vec::new();
    for line in sheet.trim_start_matches('\u{FEFF}').lines() {
        let (what, rest) = word(line);
        let bad = || Wrong::Line(line.trim().to_string());
        match what.to_ascii_uppercase().as_str() {
            "FILE" => {
                let (name, kind) = match rest.strip_prefix('"') {
                    Some(rest) => rest.split_once('"').ok_or_else(bad)?,
                    None => rest.rsplit_once(char::is_whitespace).ok_or_else(bad)?,
                };
                let kind = kind.trim().to_ascii_uppercase();
                if !["BINARY", "MOTOROLA", "WAVE"].contains(&kind.as_str()) {
                    return Err(Wrong::Kind(kind));
                }
                files.push((Named { name: name.into(), wave: kind == "WAVE" }, kind == "MOTOROLA"));
            }
            "TRACK" => {
                let (_, kind) = word(rest);
                let high_first = files.last().ok_or(Wrong::Empty)?.1;
                let kind = match kind.to_ascii_uppercase().as_str() {
                    "AUDIO" => Kind::Sound { high_first },
                    "MODE1/2048" => Kind::Data { step: 2048, first: 0 },
                    "MODE1/2352" => Kind::Data { step: 2352, first: 16 },
                    "MODE2/2352" | "CDI/2352" => Kind::Data { step: 2352, first: 24 },
                    "MODE2/2336" | "CDI/2336" => Kind::Data { step: 2336, first: 8 },
                    other => return Err(Wrong::Kind(other.into())),
                };
                entries.push(Entry { file: files.len() - 1, kind, zero: None, one: None, before: 0 });
            }
            "INDEX" => {
                let entry = entries.last_mut().ok_or(Wrong::Empty)?;
                let (number, at) = word(rest);
                let at = time(at).ok_or_else(bad)?;
                match number.parse::<u32>().map_err(|_| bad())? {
                    0 => entry.zero = Some(at),
                    1 => entry.one = Some(at),
                    _ => {}
                }
            }
            "PREGAP" => entries.last_mut().ok_or(Wrong::Empty)?.before = time(rest).ok_or_else(bad)?,
            _ => {}
        }
    }
    if entries.is_empty() {
        return Err(Wrong::Empty);
    }
    let mut tracks: Vec<Track> = Vec::new();
    // The next free block on the disc.
    let mut block = 0;
    for (n, (named, _)) in files.iter().enumerate() {
        let here: Vec<&Entry> = entries.iter().filter(|entry| entry.file == n).collect();
        let lost = || Wrong::File(named.name.clone());
        let (start, length) = inside(named).ok_or_else(lost)?;
        // Where in the file the frames counted so far end: tracks of different kinds have blocks of different lengths.
        let (mut frame, mut byte) = (0, 0u64);
        for (i, entry) in here.iter().enumerate() {
            let one = entry.one.ok_or(Wrong::Empty)?;
            let zero = entry.zero.unwrap_or(one);
            // The gap before a track lies in the file as that track's own.
            if one < frame || one < zero {
                return Err(lost());
            }
            byte += u64::from(one - frame) * step(entry.kind);
            block += entry.before + (one - frame);
            frame = one;
            let next = here.get(i + 1);
            let end = match next {
                // Sound runs on through the gap into the next; anything else stops short of it.
                Some(next) if matches!((entry.kind, next.kind), (Kind::Sound { .. }, Kind::Sound { .. })) => next.one.ok_or(Wrong::Empty)?,
                Some(next) => next.zero.or(next.one).ok_or(Wrong::Empty)?,
                None => {
                    let left = length.checked_sub(byte).ok_or_else(lost)?;
                    // A last block may be cut short after what it holds, or a little before its last sample.
                    frame + u32::try_from((left + step(entry.kind) - 1 - if matches!(entry.kind, Kind::Data { .. }) { step(entry.kind) - 1 } else { 0 }) / step(entry.kind)).map_err(|_| lost())?
                }
            };
            if end <= frame || byte + u64::from(end - frame - 1) * step(entry.kind) > length {
                return Err(lost());
            }
            tracks.push(Track { block, blocks: end - frame, kind: entry.kind, image: n, at: start + byte });
            block += end - frame;
            byte += u64::from(end - frame) * step(entry.kind);
            frame = end;
        }
    }
    Ok((files.into_iter().map(|(named, _)| named).collect(), tracks))
}

/// Where a WAVE file's samples are, from its first bytes, and how many bytes there are of them. None if it isn't a CD's
/// kind of sound: 16 bits, left and right, 44,100 a second.
pub fn wave(head: &[u8]) -> Option<(u64, u64)> {
    let long = |at: usize| head.get(at..at + 4).map(|bytes| u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]));
    if head.get(..4)? != b"RIFF" || head.get(8..12)? != b"WAVE" {
        return None;
    }
    let mut at = 12;
    let mut good = false;
    loop {
        let length = long(at + 4)?;
        match head.get(at..at + 4)? {
            b"fmt " => {
                let plain = matches!(long(at + 8)? & 0xFFFF, 1 | 0xFFFE);
                good = plain && long(at + 8)? >> 16 == 2 && long(at + 12)? == 44_100 && long(at + 20)? >> 16 == 16;
            }
            b"data" => return good.then_some((at as u64 + 8, u64::from(length))),
            _ => {}
        }
        at = at.checked_add(8 + length as usize + (length as usize & 1))?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOUND: Kind = Kind::Sound { high_first: false };

    /// A track: its first block, how many, what it is, whose file and where in it.
    type Row = (u32, u32, Kind, usize, u64);

    fn read_with(sheet: &str, lengths: &[u64]) -> Result<Vec<Row>, Wrong> {
        let mut lengths = lengths.iter();
        read(sheet, |named| lengths.next().map(|&length| if named.wave { (44, length) } else { (0, length) })).map(|(_, tracks)| tracks.iter().map(|t| (t.block, t.blocks, t.kind, t.image, t.at)).collect())
    }

    #[test]
    fn a_whole_disc_in_one_file() {
        let sheet = "\u{FEFF}REM GENRE Dance\r\nPERFORMER \"Somebody\"\r\nFILE \"a disc.bin\" BINARY\r\n  TRACK 01 AUDIO\r\n    TITLE \"One\"\r\n    INDEX 01 00:00:00\r\n  TRACK 02 AUDIO\r\n    INDEX 00 00:01:70\r\n    INDEX 01 00:02:00\r\n";
        assert_eq!(read_with(sheet, &[200 * 2352]).unwrap(), [(0, 150, SOUND, 0, 0), (150, 50, SOUND, 0, 150 * 2352)]);
    }

    #[test]
    fn data_and_then_sound_in_the_same_file_and_in_others() {
        let data = Kind::Data { step: 2048, first: 0 };
        let sheet = "FILE mixed.bin BINARY\nTRACK 01 MODE1/2048\nINDEX 01 00:00:00\nTRACK 02 AUDIO\nINDEX 00 00:04:00\nINDEX 01 00:06:00\n";
        // The gap is sound, and belongs to neither.
        assert_eq!(read_with(sheet, &[300 * 2048 + 200 * 2352]).unwrap(), [(0, 300, data, 0, 0), (450, 50, SOUND, 0, 300 * 2048 + 150 * 2352)]);
        let sheet = "FILE \"1.bin\" MOTOROLA\nTRACK 01 MODE1/2352\nINDEX 01 00:00:00\nFILE \"2.wav\" WAVE\nTRACK 02 AUDIO\nPREGAP 00:02:00\nINDEX 01 00:00:00\nFILE \"3.bin\" MOTOROLA\nTRACK 03 AUDIO\nINDEX 00 00:00:00\nINDEX 01 00:00:10";
        assert_eq!(
            read_with(sheet, &[100 * 2352, 20 * 2352 + 8, 30 * 2352]).unwrap(),
            [(0, 100, Kind::Data { step: 2352, first: 16 }, 0, 0), (250, 21, SOUND, 1, 44), (281, 20, Kind::Sound { high_first: true }, 2, 10 * 2352)]
        );
    }

    #[test]
    fn what_is_not_right_is_said() {
        let one = "FILE a BINARY\nTRACK 01 AUDIO\nINDEX 01 ";
        assert_eq!(read_with("", &[]), Err(Wrong::Empty));
        assert_eq!(read_with("TRACK 01 AUDIO", &[]), Err(Wrong::Empty));
        assert_eq!(read_with("FILE a.mp3 MP3", &[]), Err(Wrong::Kind("MP3".into())));
        assert_eq!(read_with(&format!("{one}00:61:00"), &[9999]), Err(Wrong::Line("INDEX 01 00:61:00".into())));
        assert_eq!(read_with(&format!("{one}00:00:00"), &[]), Err(Wrong::File("a".into())));
        assert_eq!(read_with(&format!("{one}00:10:00"), &[2352]), Err(Wrong::File("a".into())));
        assert_eq!(read_with(&format!("{one}00:00:00\nTRACK 02 AUDIO\nINDEX 01 00:10:00"), &[2352]), Err(Wrong::File("a".into())));
    }

    #[test]
    fn a_wave_files_samples_are_found() {
        let mut file = b"RIFF\0\0\0\0WAVELIST\x03\0\0\0abc\0fmt \x10\0\0\0\x01\0\x02\0\x44\xAC\0\0\x10\xB1\x02\0\x04\0\x10\0data\x40\x01\0\0".to_vec();
        assert_eq!(wave(&file), Some((56, 320)));
        file[36] = 1;
        assert_eq!(wave(&file[..34]), None);
        file[34] = 1;
        assert_eq!(wave(&file), None, "one side only");
        assert_eq!(wave(b"RIFF"), None);
    }
}
