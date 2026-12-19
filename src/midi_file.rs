//! Standard MIDI Files (types 0, 1 and 2, and the RIFF-wrapped .rmi): the header, the tracks, delta times, running
//! status, the meta events (tempo, time signature, key, names, text) and the channel events. A damaged file gives what
//! was read before the damage, and says where it stopped.

/// What a file's time division says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Division {
    /// Ticks to a quarter note.
    Ticks(u16),
    /// Frames a second and ticks to a frame: time doesn't follow the tempo.
    Smpte { fps: f64, ticks: u8 },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    NoteOff { ch: u8, key: u8, vel: u8 },
    NoteOn { ch: u8, key: u8, vel: u8 },
    PolyPressure { ch: u8, key: u8, pressure: u8 },
    Controller { ch: u8, controller: u8, value: u8 },
    Program { ch: u8, program: u8 },
    ChannelPressure { ch: u8, pressure: u8 },
    /// -8192 to 8191.
    PitchBend { ch: u8, value: i16 },
    /// Microseconds to a quarter note.
    Tempo(u32),
    TimeSignature { numerator: u8, denominator: u32 },
    KeySignature { sharps: i8, minor: bool },
    /// Meta events 1 to 9: text, copyright, track name, instrument name, lyric, marker, cue, program name, device.
    Text { kind: u8, text: String },
    EndOfTrack,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    /// Ticks from the start of the track.
    pub tick: u64,
    pub kind: Kind,
}

#[derive(Clone, Debug, Default)]
pub struct Track {
    pub name: String,
    pub instrument: String,
    pub events: Vec<Event>,
}

#[derive(Clone, Debug)]
pub struct MidiFile {
    pub format: u16,
    pub division: Division,
    pub tracks: Vec<Track>,
    /// What went wrong, where the file was damaged: what was read before is kept.
    pub problems: Vec<String>,
}

/// Whether the bytes start as a MIDI file, plain or in a RIFF wrapper.
pub fn looks_like(head: &[u8]) -> bool {
    head.starts_with(b"MThd") || (head.starts_with(b"RIFF") && head.get(8..12) == Some(b"RMID"))
}

pub fn named_as_midi(name: &str) -> bool {
    let lower = name.rsplit(['/', '\\']).next().unwrap_or(name).to_ascii_lowercase();
    [".mid", ".midi", ".kar", ".rmi"].iter().any(|e| lower.ends_with(e))
}

pub fn text_of(bytes: &[u8]) -> String {
    let s = match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => bytes.iter().map(|&b| b as char).collect(),
    };
    s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>().trim().to_string()
}

pub fn be16(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*b.get(at)?, *b.get(at + 1)?]))
}

pub fn be32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes([*b.get(at)?, *b.get(at + 1)?, *b.get(at + 2)?, *b.get(at + 3)?]))
}

/// A variable-length number: seven bits at a time, the top bit saying there's more (at most four bytes).
pub fn vlq(b: &[u8], at: &mut usize) -> Option<u32> {
    let mut v = 0u32;
    for _ in 0..4 {
        let byte = *b.get(*at)?;
        *at += 1;
        v = (v << 7) | u32::from(byte & 0x7F);
        if byte & 0x80 == 0 {
            return Some(v);
        }
    }
    None
}

/// Reads one track's events; returns what was read and, if it stopped early, why.
fn read_track(b: &[u8], number: usize) -> (Track, Option<String>) {
    let mut track = Track::default();
    let (mut at, mut tick, mut running) = (0usize, 0u64, 0u8);
    let stop = |at: usize, why: &str| Some(crate::i18n::tf!("Track {} stopped at byte {}: {}", number + 1, at, why));
    while at < b.len() {
        let Some(delta) = vlq(b, &mut at) else { return (track, stop(at, crate::i18n::tr("the time before an event is cut short"))) };
        tick += u64::from(delta);
        let Some(&first) = b.get(at) else { return (track, stop(at, crate::i18n::tr("the file ends inside an event"))) };
        let status = if first & 0x80 != 0 {
            at += 1;
            first
        } else if running != 0 {
            running
        } else {
            return (track, stop(at, crate::i18n::tr("a data byte comes with no status before it")));
        };
        match status {
            0xFF => {
                let Some(&kind) = b.get(at) else { return (track, stop(at, crate::i18n::tr("the file ends inside a meta event"))) };
                at += 1;
                let Some(len) = vlq(b, &mut at) else { return (track, stop(at, crate::i18n::tr("a meta event's length is cut short"))) };
                let len = len as usize;
                let Some(data) = b.get(at..at + len) else { return (track, stop(at, crate::i18n::tr("a meta event runs past the end"))) };
                at += len;
                let event = match kind {
                    0x01..=0x09 => {
                        let text = text_of(data);
                        match kind {
                            3 if track.name.is_empty() => track.name = text.clone(),
                            4 if track.instrument.is_empty() => track.instrument = text.clone(),
                            _ => {}
                        }
                        Some(Kind::Text { kind, text })
                    }
                    0x2F => Some(Kind::EndOfTrack),
                    0x51 if len >= 3 => Some(Kind::Tempo((u32::from(data[0]) << 16) | (u32::from(data[1]) << 8) | u32::from(data[2]))),
                    0x58 if len >= 2 => Some(Kind::TimeSignature { numerator: data[0], denominator: 1u32 << data[1].min(8) }),
                    0x59 if len >= 2 => Some(Kind::KeySignature { sharps: data[0] as i8, minor: data[1] != 0 }),
                    _ => None,
                };
                if let Some(kind) = event {
                    let end = kind == Kind::EndOfTrack;
                    track.events.push(Event { tick, kind });
                    if end {
                        return (track, None);
                    }
                }
            }
            0xF0 | 0xF7 => {
                let Some(len) = vlq(b, &mut at) else { return (track, stop(at, crate::i18n::tr("a system exclusive message's length is cut short"))) };
                if at + len as usize > b.len() {
                    return (track, stop(at, crate::i18n::tr("a system exclusive message runs past the end")));
                }
                at += len as usize;
                running = 0;
            }
            0xF1..=0xFE => running = 0,
            _ => {
                running = status;
                let ch = status & 15;
                let two = !matches!(status >> 4, 0xC | 0xD);
                let Some(&d1) = b.get(at) else { return (track, stop(at, crate::i18n::tr("the file ends inside an event"))) };
                let d2 = if two {
                    match b.get(at + 1) {
                        Some(&d) => d,
                        None => return (track, stop(at, crate::i18n::tr("the file ends inside an event"))),
                    }
                } else {
                    0
                };
                if d1 & 0x80 != 0 || d2 & 0x80 != 0 {
                    return (track, stop(at, crate::i18n::tr("a data byte has its top bit set")));
                }
                at += if two { 2 } else { 1 };
                let kind = match status >> 4 {
                    0x8 => Kind::NoteOff { ch, key: d1, vel: d2 },
                    0x9 if d2 == 0 => Kind::NoteOff { ch, key: d1, vel: 0 },
                    0x9 => Kind::NoteOn { ch, key: d1, vel: d2 },
                    0xA => Kind::PolyPressure { ch, key: d1, pressure: d2 },
                    0xB => Kind::Controller { ch, controller: d1, value: d2 },
                    0xC => Kind::Program { ch, program: d1 },
                    0xD => Kind::ChannelPressure { ch, pressure: d1 },
                    _ => Kind::PitchBend { ch, value: ((i16::from(d2) << 7) | i16::from(d1)) - 8192 },
                };
                track.events.push(Event { tick, kind });
            }
        }
    }
    (track, None)
}

pub fn read(bytes: &[u8]) -> Result<MidiFile, String> {
    let mut at = 0usize;
    if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"RMID") {
        // Chunks of the RIFF: the one called "data" holds the MIDI file.
        let mut p = 12;
        let mut found = None;
        while let (Some(id), Some(size)) = (bytes.get(p..p + 4), be32_le(bytes, p + 4)) {
            if id == b"data" {
                found = Some(p + 8);
                break;
            }
            p += 8 + size as usize + (size as usize & 1);
        }
        at = found.ok_or_else(|| crate::i18n::tr("This RIFF file has no MIDI data in it.").to_string())?;
    }
    let body = &bytes[at.min(bytes.len())..];
    if !body.starts_with(b"MThd") {
        return Err(crate::i18n::tr("This isn't a MIDI file: it doesn't start \u{201C}MThd\u{201D}.").into());
    }
    let header_len = be32(body, 4).unwrap_or(0) as usize;
    let (Some(format), Some(count), Some(division)) = (be16(body, 8), be16(body, 10), be16(body, 12)) else {
        return Err(crate::i18n::tr("The MIDI file's header is cut short.").into());
    };
    let division = if division & 0x8000 != 0 {
        let fps = match (division >> 8) as u8 as i8 {
            -24 => 24.0,
            -25 => 25.0,
            -29 => 29.97,
            _ => 30.0,
        };
        let ticks = (division & 0xFF) as u8;
        if ticks == 0 {
            return Err(crate::i18n::tr("The MIDI file's time division is zero.").into());
        }
        Division::Smpte { fps, ticks }
    } else if division == 0 {
        return Err(crate::i18n::tr("The MIDI file's time division is zero.").into());
    } else {
        Division::Ticks(division)
    };
    let mut file = MidiFile { format, division, tracks: Vec::new(), problems: Vec::new() };
    let mut p = 8 + header_len.max(6);
    while file.tracks.len() < usize::from(count) && p + 8 <= body.len() {
        let size = be32(body, p + 4).unwrap_or(0) as usize;
        let start = p + 8;
        let end = start.saturating_add(size).min(body.len());
        if &body[p..p + 4] == b"MTrk" {
            if start + size > body.len() {
                file.problems.push(crate::i18n::tf!("Track {} is cut short: the file ends {} bytes early.", file.tracks.len() + 1, start + size - body.len()));
            }
            let (track, why) = read_track(&body[start..end], file.tracks.len());
            file.problems.extend(why);
            file.tracks.push(track);
        }
        p = end;
    }
    if file.tracks.len() < usize::from(count) {
        file.problems.push(crate::i18n::tf!("The header says {} tracks; {} were found.", count, file.tracks.len()));
    }
    if file.tracks.is_empty() {
        return Err(crate::i18n::tr("The MIDI file has no tracks.").into());
    }
    Ok(file)
}

pub fn be32_le(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes([*b.get(at)?, *b.get(at + 1)?, *b.get(at + 2)?, *b.get(at + 3)?]))
}

/// Every event of every track in time order, with the track it came from. A type 2 file's tracks are separate
/// songs, played one after the other. At one time, notes end first, then the controllers, then notes begin.
pub fn merged(file: &MidiFile) -> Vec<(u64, usize, &Kind)> {
    let mut out = Vec::new();
    let mut offset = 0u64;
    for (t, track) in file.tracks.iter().enumerate() {
        for e in &track.events {
            out.push((e.tick + offset, t, &e.kind));
        }
        if file.format == 2 {
            offset += track.events.last().map_or(0, |e| e.tick);
        }
    }
    let rank = |k: &Kind| match k {
        Kind::NoteOff { .. } => 0,
        Kind::NoteOn { .. } => 2,
        _ => 1,
    };
    out.sort_by_key(|&(tick, _, k)| (tick, rank(k)));
    out
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn vlq_bytes(mut v: u32) -> Vec<u8> {
        let mut out = vec![(v & 0x7F) as u8];
        v >>= 7;
        while v > 0 {
            out.push(((v & 0x7F) as u8) | 0x80);
            v >>= 7;
        }
        out.reverse();
        out
    }

    /// A track of (delta, bytes) events, ended.
    pub fn track(events: &[(u32, Vec<u8>)]) -> Vec<u8> {
        let mut body = Vec::new();
        for (d, e) in events {
            body.extend(vlq_bytes(*d));
            body.extend(e);
        }
        body.extend([0, 0xFF, 0x2F, 0]);
        let mut out = b"MTrk".to_vec();
        out.extend((body.len() as u32).to_be_bytes());
        out.extend(body);
        out
    }

    pub fn file(format: u16, division: u16, tracks: &[Vec<u8>]) -> Vec<u8> {
        let mut out = b"MThd".to_vec();
        out.extend(6u32.to_be_bytes());
        out.extend(format.to_be_bytes());
        out.extend((tracks.len() as u16).to_be_bytes());
        out.extend(division.to_be_bytes());
        for t in tracks {
            out.extend(t);
        }
        out
    }

    pub fn tempo(us: u32) -> Vec<u8> {
        vec![0xFF, 0x51, 3, (us >> 16) as u8, (us >> 8) as u8, us as u8]
    }

    #[test]
    fn reads_a_header_notes_and_running_status() {
        // A note on, then a second note on by running status, and a note on with velocity 0 as off.
        let t = track(&[(0, tempo(500_000)), (0, vec![0x90, 60, 100]), (0, vec![62, 90]), (96, vec![60, 0]), (0, vec![62, 0])]);
        let f = read(&file(0, 96, &[t])).unwrap();
        assert_eq!(f.format, 0);
        assert_eq!(f.division, Division::Ticks(96));
        let kinds: Vec<_> = f.tracks[0].events.iter().map(|e| (e.tick, e.kind.clone())).collect();
        assert_eq!(kinds[0], (0, Kind::Tempo(500_000)));
        assert_eq!(kinds[2], (0, Kind::NoteOn { ch: 0, key: 62, vel: 90 }));
        assert_eq!(kinds[3], (96, Kind::NoteOff { ch: 0, key: 60, vel: 0 }));
        assert!(f.problems.is_empty());
    }

    #[test]
    fn reads_names_text_and_skips_sysex() {
        let mut name = vec![0xFF, 3, 5];
        name.extend(b"Bassy");
        let t = track(&[(0, name), (0, vec![0xF0, 3, 1, 2, 0xF7]), (0, vec![0xFF, 0x58, 4, 3, 2, 24, 8]), (0, vec![0xFF, 0x59, 2, 0xFE, 1]), (0, vec![0xC2, 33]), (0, vec![0xE1, 0, 0x40]), (0, vec![0xB0, 7, 100])]);
        let f = read(&file(1, 480, &[t])).unwrap();
        assert_eq!(f.tracks[0].name, "Bassy");
        let kinds: Vec<_> = f.tracks[0].events.iter().map(|e| e.kind.clone()).collect();
        assert!(kinds.contains(&Kind::TimeSignature { numerator: 3, denominator: 4 }));
        assert!(kinds.contains(&Kind::KeySignature { sharps: -2, minor: true }));
        assert!(kinds.contains(&Kind::Program { ch: 2, program: 33 }));
        assert!(kinds.contains(&Kind::PitchBend { ch: 1, value: 0 }));
        assert!(kinds.contains(&Kind::Controller { ch: 0, controller: 7, value: 100 }));
    }

    #[test]
    fn a_damaged_file_gives_what_was_read() {
        let t = track(&[(0, vec![0x90, 60, 100]), (10, vec![0x80, 60, 0]), (0, vec![0x90, 64, 100])]);
        let mut bytes = file(0, 96, &[t]);
        bytes.truncate(bytes.len() - 5);
        let f = read(&bytes).unwrap();
        assert!(f.tracks[0].events.len() >= 2);
        assert!(!f.problems.is_empty());
        // Garbage inside a track stops that track, not the file.
        let t2 = {
            let mut t = track(&[(0, vec![0x90, 60, 100])]);
            t.splice(8 + 4..8 + 4, [0x00, 0x90, 0xFF]);
            t
        };
        let f = read(&file(1, 96, &[t2, track(&[(0, vec![0x90, 70, 80])])])).unwrap();
        assert!(!f.tracks.is_empty());
        assert!(!f.problems.is_empty());
        assert!(read(b"MThd").is_err());
        assert!(read(b"nothing").is_err());
        // Nothing panics on any cut.
        let whole = file(1, 96, &[track(&[(0, tempo(400_000)), (0, vec![0x90, 60, 100]), (50, vec![0x80, 60, 0])])]);
        for n in 0..whole.len() {
            let _ = read(&whole[..n]);
        }
    }

    #[test]
    fn reads_an_rmi_and_smpte_division() {
        let inner = file(0, 0xE728, &[track(&[(0, vec![0x90, 60, 100])])]);
        let mut rmi = b"RIFF".to_vec();
        rmi.extend((inner.len() as u32 + 12).to_le_bytes());
        rmi.extend(b"RMIDdata");
        rmi.extend((inner.len() as u32).to_le_bytes());
        rmi.extend(&inner);
        assert!(looks_like(&rmi));
        let f = read(&rmi).unwrap();
        assert_eq!(f.division, Division::Smpte { fps: 25.0, ticks: 0x28 });
    }

    #[test]
    fn type_2_tracks_follow_one_another() {
        let a = track(&[(0, vec![0x90, 60, 100]), (100, vec![0x80, 60, 0])]);
        let b = track(&[(0, vec![0x90, 62, 100])]);
        let f = read(&file(2, 96, &[a, b])).unwrap();
        let m = merged(&f);
        let second = m.iter().find(|(_, t, k)| *t == 1 && matches!(k, Kind::NoteOn { .. })).unwrap();
        assert!(second.0 >= 100);
    }
}
