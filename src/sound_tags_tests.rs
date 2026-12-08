use super::*;
use crate::audio_out as ao;

/// Stereo frames of a tone, to be encoded.
fn frames(seconds: f32) -> Vec<f32> {
    let n = (seconds * 22_050.0) as usize;
    (0..n).flat_map(|i| [((i as f32) * 0.05).sin() * 0.4, ((i as f32) * 0.03).sin() * 0.3]).collect()
}

/// A short sound file of a kind, made by Limoniter's own encoders (an MP3 by hand: forty silent frames).
fn file(container: Container) -> Vec<u8> {
    let format = match container {
        Container::Mp3 => return mp3(),
        Container::Flac => ao::Format::Flac,
        Container::Ogg => ao::Format::Vorbis,
        Container::Wav => ao::Format::Wav,
        Container::Aiff => ao::Format::Aiff,
        Container::Svx => ao::Format::Svx,
    };
    let mut settings = ao::Settings { format, rate: 22_050.0, ..ao::Settings::default() };
    settings.fix();
    ao::encode(&frames(0.6), 22_050, &settings).unwrap().bytes
}

fn mp3() -> Vec<u8> {
    let mut out = Vec::new();
    for _ in 0..40 {
        let mut f = vec![0u8; 417];
        f[..4].copy_from_slice(&[0xFF, 0xFB, 0x90, 0x00]);
        out.extend(f);
    }
    out
}

const ALL: [Container; 6] = [Container::Mp3, Container::Flac, Container::Ogg, Container::Wav, Container::Aiff, Container::Svx];

fn png() -> Vec<u8> {
    crate::cover_art::tests::png_of(8, 6)
}

/// The sound of a file, tags and all the rest taken away: what must come out of a rewrite the same.
fn sound_of(container: Container, bytes: &[u8]) -> Vec<u8> {
    match container {
        Container::Mp3 => {
            let head = id3::v2_total(bytes).unwrap_or(0);
            let mut end = bytes.len();
            if end >= head + 128 && &bytes[end - 128..end - 125] == b"TAG" {
                end -= 128;
            }
            bytes[head..end].to_vec()
        }
        Container::Flac => {
            let mut at = 4;
            loop {
                let last = bytes[at] & 0x80 != 0;
                at += 4 + ((usize::from(bytes[at + 1]) << 16) | (usize::from(bytes[at + 2]) << 8) | usize::from(bytes[at + 3]));
                if last {
                    break;
                }
            }
            bytes[at..].to_vec()
        }
        Container::Ogg => {
            // The pages after the three header packets: each one's granule position and body.
            let mut at = 0;
            let mut packets = 0;
            let mut out = Vec::new();
            while at < bytes.len() {
                let segments = usize::from(bytes[at + 26]);
                let lacing = &bytes[at + 27..at + 27 + segments];
                let body: usize = lacing.iter().map(|&l| usize::from(l)).sum();
                let end = at + 27 + segments + body;
                if packets >= 3 {
                    out.extend_from_slice(&bytes[at + 6..at + 14]);
                    out.extend_from_slice(&bytes[at + 26..end]);
                }
                packets += lacing.iter().filter(|&&l| l < 255).count();
                at = end;
            }
            out
        }
        Container::Wav | Container::Aiff | Container::Svx => {
            let big = container != Container::Wav;
            let mut at = 12;
            let mut out = Vec::new();
            while at + 8 <= bytes.len() {
                let size_bytes = [bytes[at + 4], bytes[at + 5], bytes[at + 6], bytes[at + 7]];
                let size = if big { u32::from_be_bytes(size_bytes) } else { u32::from_le_bytes(size_bytes) } as usize;
                if matches!(&bytes[at..at + 4], b"data" | b"SSND" | b"BODY" | b"fmt " | b"COMM" | b"VHDR" | b"CHAN") {
                    out.extend_from_slice(&bytes[at..at + 8 + size]);
                }
                at += 8 + size + (size & 1);
            }
            out
        }
    }
}

/// Every Ogg page's checksum and number are as they should be.
fn pages_are_sound(bytes: &[u8]) {
    let table = xiph::crc_table_for_tests();
    let (mut at, mut seq) = (0, 0u32);
    while at < bytes.len() {
        assert_eq!(&bytes[at..at + 4], b"OggS");
        let segments = usize::from(bytes[at + 26]);
        let body: usize = bytes[at + 27..at + 27 + segments].iter().map(|&l| usize::from(l)).sum();
        let end = at + 27 + segments + body;
        let mut copy = bytes[at..end].to_vec();
        let stored = u32::from_le_bytes([copy[22], copy[23], copy[24], copy[25]]);
        copy[22..26].fill(0);
        let c = copy.iter().fold(0u32, |c, &b| (c << 8) ^ table[((c >> 24) as u8 ^ b) as usize]);
        assert_eq!(c, stored, "checksum of the page at {at}");
        assert_eq!(u32::from_le_bytes([bytes[at + 18], bytes[at + 19], bytes[at + 20], bytes[at + 21]]), seq, "number of the page at {at}");
        seq += 1;
        at = end;
    }
}

fn decoded(bytes: &[u8], name: &str) -> Vec<f32> {
    let loaded = crate::sound_edit::load(bytes, name).unwrap();
    loaded.wave.interleaved(0, loaded.wave.len())
}

fn name_of(container: Container) -> &'static str {
    match container {
        Container::Mp3 => "x.mp3",
        Container::Flac => "x.flac",
        Container::Ogg => "x.ogg",
        Container::Wav => "x.wav",
        Container::Aiff => "x.aiff",
        Container::Svx => "x.8svx",
    }
}

#[test]
fn every_kind_of_file_takes_tags_and_gives_them_back_with_the_sound_unchanged() {
    for container in ALL {
        let original = file(container);
        let before = read(&original).unwrap();
        assert_eq!(before.container, container);
        let mut tags = before.clone();
        tags.set(Std::Title, "Bells of Dawn");
        tags.set(Std::Artist, "The Ringers");
        tags.set(Std::Copyright, "(c) 2026");
        if container != Container::Svx {
            tags.set(Std::Album, "Mornings");
            tags.set(Std::Date, "1999");
            tags.set(Std::Track, "3");
            tags.set(Std::TrackTotal, "12");
            tags.set(Std::Genre, "Rock");
            tags.set(Std::Comment, "Rung twice \u{e9}\u{4e16}");
        }
        let written = write(&original, &tags).unwrap();
        // For checking with other programs (ffprobe, ffmpeg): LIMONITER_TAGS_OUT=folder cargo test sound_tags
        if let Some(folder) = std::env::var_os("LIMONITER_TAGS_OUT") {
            let mut with_picture = tags.clone();
            if container.pictures() {
                with_picture.pictures.push(Picture::from_bytes(3, png()).unwrap());
            }
            let _ = std::fs::write(std::path::Path::new(&folder).join(name_of(container)), write(&original, &with_picture).unwrap());
        }
        let back = read(&written).unwrap();
        for std in [Std::Title, Std::Artist, Std::Copyright] {
            assert_eq!(back.get(std), tags.get(std), "{container:?} {std:?}");
        }
        if container != Container::Svx {
            for std in [Std::Album, Std::Track, Std::TrackTotal, Std::Genre, Std::Comment] {
                assert_eq!(back.get(std), tags.get(std), "{container:?} {std:?}");
            }
            assert_eq!(back.get(Std::Track), "3", "{container:?}");
            assert_eq!(back.get(Std::TrackTotal), "12", "{container:?}");
            assert!(back.get(Std::Date).starts_with("1999"), "{container:?}: {}", back.get(Std::Date));
        }
        assert_eq!(sound_of(container, &written), sound_of(container, &original), "{container:?}: the sound is untouched");
        if container == Container::Ogg {
            pages_are_sound(&written);
        }
        if container != Container::Mp3 {
            assert_eq!(decoded(&written, name_of(container)), decoded(&original, name_of(container)), "{container:?}: decodes the same");
        }
        // The tags as read are what is written: nothing more to change.
        assert!(plan(&written, &back).unwrap().is_empty(), "{container:?}: {:?}", plan(&written, &back).unwrap().iter().map(|s| (s.at, s.remove, s.insert.len())).collect::<Vec<_>>());
        // Taking every field away gives the sound back with no tags.
        let mut bare = back.clone();
        bare.fields.clear();
        bare.pictures.clear();
        let stripped = write(&written, &bare).unwrap();
        assert!(read(&stripped).unwrap().fields.is_empty(), "{container:?}");
        assert_eq!(sound_of(container, &stripped), sound_of(container, &original), "{container:?}");
    }
}

#[test]
fn pictures_are_added_changed_and_removed_in_the_kinds_that_hold_them() {
    for container in ALL.into_iter().filter(|c| c.pictures()) {
        let original = file(container);
        let mut tags = read(&original).unwrap();
        tags.set(Std::Title, "With a picture");
        let mut cover = Picture::from_bytes(3, png()).unwrap();
        cover.description = "The front".into();
        let mut back = Picture::from_bytes(4, png()).unwrap();
        back.description = "\u{4e16}\u{754c}".into();
        tags.pictures = vec![cover.clone(), back.clone()];
        let written = write(&original, &tags).unwrap();
        let again = read(&written).unwrap();
        assert_eq!(again.pictures, vec![cover.clone(), back.clone()], "{container:?}");
        assert_eq!(again.pictures[0].size(), Some((8, 6)));
        assert_eq!(again.get(Std::Title), "With a picture");
        assert_eq!(sound_of(container, &written), sound_of(container, &original), "{container:?}");
        if container == Container::Ogg {
            pages_are_sound(&written);
        }
        // One taken away, the other's kind changed.
        let mut tags = again;
        tags.pictures.remove(0);
        tags.pictures[0].kind = 8;
        let written = write(&written, &tags).unwrap();
        let again = read(&written).unwrap();
        assert_eq!(again.pictures.len(), 1, "{container:?}");
        assert_eq!(again.pictures[0].kind, 8);
        assert_eq!(&again.pictures[0].bytes[..], &png()[..]);
        assert_eq!(sound_of(container, &written), sound_of(container, &original), "{container:?}");
        tags.pictures.clear();
        let written = write(&written, &tags).unwrap();
        assert!(read(&written).unwrap().pictures.is_empty(), "{container:?}");
    }
    // 8SVX has nowhere for a picture and says so.
    let svx = file(Container::Svx);
    let mut tags = read(&svx).unwrap();
    tags.pictures.push(Picture::from_bytes(3, png()).unwrap());
    assert!(write(&svx, &tags).is_err());
}

#[test]
fn the_cover_the_player_shows_is_the_one_just_put_in_the_tags() {
    let original = [crate::sound::tests::tagged_mp3("Bells", "The Ringers", None)].concat();
    let mut tags = read(&original).unwrap();
    assert_eq!(tags.get(Std::Title), "Bells");
    tags.pictures.push(Picture::from_bytes(3, png()).unwrap());
    tags.set(Std::Title, "Rung");
    let written = write(&original, &tags).unwrap();
    let info = crate::sound::info(&written, "bells.mp3").unwrap();
    assert!(info.tags.contains(&("Title".to_string(), "Rung".to_string())), "{:?}", info.tags);
    assert_eq!(info.cover.map(|c| c.bytes.len()), Some(png().len()));
}

#[test]
fn a_picture_too_big_for_one_ogg_page_moves_the_sound_to_later_pages_that_are_numbered_again() {
    let original = file(Container::Ogg);
    let mut tags = read(&original).unwrap();
    // A PNG header and 150 000 bytes after it: a picture as far as the tags care.
    let mut big = png();
    big.extend(std::iter::repeat_n(7u8, 150_000));
    tags.pictures.push(Picture::from_bytes(3, big.clone()).unwrap());
    let written = write(&original, &tags).unwrap();
    pages_are_sound(&written);
    assert_eq!(read(&written).unwrap().pictures[0].bytes.len(), big.len());
    assert_eq!(sound_of(Container::Ogg, &written), sound_of(Container::Ogg, &original));
    assert_eq!(decoded(&written, "x.ogg"), decoded(&original, "x.ogg"));
    // And back to none: the numbering follows.
    tags.pictures.clear();
    let small = write(&written, &tags).unwrap();
    pages_are_sound(&small);
    assert_eq!(decoded(&small, "x.ogg"), decoded(&original, "x.ogg"));
}

#[test]
fn flac_uses_its_padding_so_that_the_sound_does_not_move() {
    let original = file(Container::Flac);
    let mut tags = read(&original).unwrap();
    tags.set(Std::Title, "First");
    let first = write(&original, &tags).unwrap();
    // The encoder left no room, so the first change makes some.
    assert!(first.len() > original.len());
    let mut tags = read(&first).unwrap();
    tags.set(Std::Title, "A somewhat longer title than the first one");
    tags.set(Std::Artist, "And an artist");
    let second = write(&first, &tags).unwrap();
    assert_eq!(second.len(), first.len(), "the padding took the change");
    let splices = plan(&first, &tags).unwrap();
    assert_eq!(splices.len(), 1);
    assert_eq!(splices[0].at + splices[0].remove, first.len() - sound_of(Container::Flac, &first).len(), "only the metadata is replaced");
    // A change that doesn't fit makes more room.
    tags.set(Std::Comment, &"long ".repeat(2000));
    let third = write(&second, &tags).unwrap();
    assert!(third.len() > second.len());
    assert_eq!(sound_of(Container::Flac, &third), sound_of(Container::Flac, &original));
    assert_eq!(decoded(&third, "x.flac"), decoded(&original, "x.flac"));
}

/// An ID3v2 tag from frames, as a version of the format has them.
fn id3_tag(version: u8, frames: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut body = Vec::new();
    for (id, data) in frames {
        body.extend_from_slice(id.as_bytes());
        match version {
            2 => body.extend_from_slice(&(data.len() as u32).to_be_bytes()[1..]),
            3 => {
                body.extend_from_slice(&(data.len() as u32).to_be_bytes());
                body.extend_from_slice(&[0, 0]);
            }
            _ => {
                let n = data.len();
                body.extend_from_slice(&[(n >> 21) as u8 & 0x7F, (n >> 14) as u8 & 0x7F, (n >> 7) as u8 & 0x7F, n as u8 & 0x7F]);
                body.extend_from_slice(&[0, 0]);
            }
        }
        body.extend_from_slice(data);
    }
    body.extend_from_slice(&[0; 200]);
    let n = body.len();
    let mut out = b"ID3".to_vec();
    out.extend_from_slice(&[version, 0, 0, (n >> 21) as u8 & 0x7F, (n >> 14) as u8 & 0x7F, (n >> 7) as u8 & 0x7F, n as u8 & 0x7F]);
    out.extend(body);
    out
}

fn text(enc: u8, s: &str) -> Vec<u8> {
    let mut v = vec![enc];
    match enc {
        1 => {
            v.extend_from_slice(&[0xFF, 0xFE]);
            v.extend(s.encode_utf16().flat_map(u16::to_le_bytes));
        }
        _ => v.extend_from_slice(s.as_bytes()),
    }
    v
}

#[test]
fn id3_of_each_version_is_read_with_its_own_frames() {
    let audio = mp3();
    // 2.2: three letter ids and a PIC frame.
    let mut pic = vec![0u8];
    pic.extend_from_slice(b"PNG");
    pic.push(3);
    pic.extend_from_slice(b"cover\0");
    pic.extend(png());
    let v22 = [id3_tag(2, &[("TT2", text(0, "Old title")), ("TP1", text(0, "Old artist")), ("TCO", text(0, "(17)")), ("TRK", text(0, "4/9")), ("PIC", pic)]), audio.clone()].concat();
    let t = read(&v22).unwrap();
    assert_eq!((t.id3_was, t.id3_out), (2, 4));
    assert_eq!((t.get(Std::Title).as_str(), t.get(Std::Artist).as_str(), t.get(Std::Genre).as_str()), ("Old title", "Old artist", "Rock"));
    assert_eq!((t.get(Std::Track).as_str(), t.get(Std::TrackTotal).as_str()), ("4", "9"));
    assert_eq!(t.pictures.len(), 1);
    assert_eq!((t.pictures[0].kind, t.pictures[0].media_type.as_str(), t.pictures[0].description.as_str()), (3, "image/png", "cover"));
    // Written, it is v2.4 and its sound is the same.
    let written = write(&v22, &t).unwrap();
    assert_eq!(read(&written).unwrap().id3_was, 4);
    assert_eq!(sound_of(Container::Mp3, &written), audio);
    assert_eq!(read(&written).unwrap().pictures, t.pictures);

    // 2.3: the year, day and month and time are one date; UTF-16 text; a custom frame; a frame nobody here knows.
    let mut txxx = text(1, "Mood");
    txxx.extend_from_slice(&[0, 0]);
    txxx.extend_from_slice(&[0xFF, 0xFE]);
    txxx.extend("calm \u{263a}".encode_utf16().flat_map(u16::to_le_bytes));
    let v23 = [id3_tag(3, &[("TIT2", text(1, "Titel \u{e4}")), ("TYER", text(0, "2001")), ("TDAT", text(0, "0507")), ("TIME", text(0, "1830")), ("TXXX", txxx), ("PRIV", b"me\0secret".to_vec())]), audio.clone()].concat();
    let t = read(&v23).unwrap();
    assert_eq!(t.id3_out, 3);
    assert_eq!(t.get(Std::Title), "Titel \u{e4}");
    assert_eq!(t.get(Std::Date), "2001-07-05T18:30");
    assert!(t.fields.iter().any(|f| f.id == "TXXX:Mood" && f.value == "calm \u{263a}"), "{:?}", t.fields);
    let private = t.fields.iter().find(|f| f.id == "PRIV").unwrap();
    assert_eq!(private.binary.as_deref(), Some(&b"me\0secret"[..]));
    // Kept as 2.3, with the date split again, and the frame nobody knows kept as it was.
    let written = write(&v23, &t).unwrap();
    assert_eq!(written[3], 3);
    let again = read(&written).unwrap();
    assert_eq!(again.get(Std::Date), "2001-07-05T18:30");
    assert_eq!(again.fields.iter().find(|f| f.id == "PRIV").unwrap().binary.as_deref(), Some(&b"me\0secret"[..]));
    assert_eq!(sound_of(Container::Mp3, &written), audio);
    // Chosen as 2.4 instead.
    let mut chosen = t.clone();
    chosen.id3_out = 4;
    let w4 = write(&v23, &chosen).unwrap();
    assert_eq!(w4[3], 4);
    assert_eq!(read(&w4).unwrap().get(Std::Date), "2001-07-05T18:30");

    // 2.4: UTF-8, several values in one frame, a comment with a description and a language, a link.
    let mut comm = vec![3u8];
    comm.extend_from_slice(b"fra");
    comm.extend_from_slice("note\0Bonne \u{e9}coute".as_bytes());
    let v24 = [id3_tag(4, &[("TPE1", text(3, "One\0Two")), ("COMM", comm), ("TDRC", text(3, "2020-02-02")), ("WOAR", b"https://example.org/".to_vec())]), audio.clone()].concat();
    let t = read(&v24).unwrap();
    assert_eq!(t.get(Std::Artist), "One\0Two");
    assert_eq!(shown(&t.get(Std::Artist)), format!("One{NUL_SHOWN}Two"));
    assert_eq!(unshown(&shown(&t.get(Std::Artist))), "One\0Two");
    let comment = t.fields.iter().find(|f| f.id == "COMM:note").unwrap();
    assert_eq!((comment.lang.as_str(), comment.value.as_str()), ("fra", "Bonne \u{e9}coute"));
    assert_eq!(t.get(Std::Url), "https://example.org/");
    let written = write(&v24, &t).unwrap();
    let again = read(&written).unwrap();
    assert_eq!(again.fields.iter().find(|f| f.id == "COMM:note").unwrap().lang, "fra");
    assert_eq!(again.get(Std::Artist), "One\0Two");
    // The old tag's size is kept when the change fits: the file is as long as before.
    assert_eq!(written.len(), v24.len());
}

#[test]
fn an_id3v1_tag_is_read_and_kept_in_step_and_an_ape_tag_is_kept() {
    let audio = mp3();
    let mut v1 = vec![0u8; 128];
    v1[..3].copy_from_slice(b"TAG");
    v1[3..8].copy_from_slice(b"Short");
    v1[33..37].copy_from_slice(b"Band");
    v1[93..97].copy_from_slice(b"1987");
    v1[97..102].copy_from_slice(b"hello");
    v1[126] = 7;
    v1[127] = 17;
    let only_v1 = [audio.clone(), v1.clone()].concat();
    let t = read(&only_v1).unwrap();
    assert!(t.had_v1);
    assert_eq!((t.get(Std::Title).as_str(), t.get(Std::Artist).as_str(), t.get(Std::Date).as_str(), t.get(Std::Comment).as_str(), t.get(Std::Track).as_str(), t.get(Std::Genre).as_str()), ("Short", "Band", "1987", "hello", "7", "Rock"));
    // Changed, the v2 tag is made and the v1 follows it.
    let mut tags = t;
    tags.set(Std::Title, "Not so short at all, really, no no no");
    tags.set(Std::Genre, "Jazz");
    let written = write(&only_v1, &tags).unwrap();
    assert!(written.starts_with(b"ID3"));
    let end = &written[written.len() - 128..];
    assert_eq!(&end[..3], b"TAG");
    assert_eq!(&end[3..33], b"Not so short at all, really, n");
    assert_eq!(end[127], 8);
    assert_eq!(end[126], 7);
    assert_eq!(read(&written).unwrap().get(Std::Title), "Not so short at all, really, no no no");
    assert_eq!(sound_of(Container::Mp3, &written), audio);

    // An APEv2 tag: its items are fields with ids that begin APE:, written back.
    let mut items = Vec::new();
    for (k, v) in [("Title", "From APE"), ("Year", "1999")] {
        items.extend_from_slice(&(v.len() as u32).to_le_bytes());
        items.extend_from_slice(&0u32.to_le_bytes());
        items.extend_from_slice(k.as_bytes());
        items.push(0);
        items.extend_from_slice(v.as_bytes());
    }
    let mut footer = b"APETAGEX".to_vec();
    footer.extend_from_slice(&2000u32.to_le_bytes());
    footer.extend_from_slice(&((items.len() + 32) as u32).to_le_bytes());
    footer.extend_from_slice(&2u32.to_le_bytes());
    footer.extend_from_slice(&0u32.to_le_bytes());
    footer.extend_from_slice(&[0; 8]);
    let with_ape = [audio.clone(), items, footer].concat();
    let t = read(&with_ape).unwrap();
    assert!(t.had_ape);
    assert_eq!(t.fields.iter().find(|f| f.id == "APE:Title").unwrap().value, "From APE");
    let mut tags = t;
    tags.set(Std::Title, "Also in ID3");
    tags.fields.iter_mut().find(|f| f.id == "APE:Year").unwrap().value = "2001".into();
    let written = write(&with_ape, &tags).unwrap();
    let again = read(&written).unwrap();
    assert_eq!(again.fields.iter().find(|f| f.id == "APE:Year").unwrap().value, "2001");
    assert_eq!(again.get(Std::Title), "Also in ID3");
    let head = id3::v2_total(&written).unwrap();
    assert!(written[head..].starts_with(&audio));
}

#[test]
fn genres_are_names_whichever_way_they_were_written() {
    assert_eq!(id3::genre_text("(17)"), "Rock");
    assert_eq!(id3::genre_text("(17)Rock"), "Rock");
    assert_eq!(id3::genre_text("17"), "Rock");
    assert_eq!(id3::genre_text("(RX)"), "Remix");
    assert_eq!(id3::genre_text("Trip-Hop"), "Trip-Hop");
    assert_eq!(id3::genre_text("(17)(18)"), "Rock");
    assert_eq!(GENRES[17], "Rock");
}

#[test]
fn the_usual_fields_are_found_by_meaning_in_each_kind_and_carried_across() {
    let mut flac = Tags::empty(Container::Flac);
    flac.set(Std::Title, "Song");
    flac.set(Std::Artist, "Singer");
    flac.set(Std::Track, "2");
    flac.set(Std::TrackTotal, "10");
    flac.set(Std::Disc, "1");
    flac.set(Std::TrackGain, "-6.5 dB");
    flac.fields.push(Field::new("MOOD", "calm"));
    flac.pictures.push(Picture::from_bytes(3, png()).unwrap());
    assert!(flac.fields.iter().any(|f| f.id == "TRACKTOTAL" && f.value == "10"));
    assert_eq!(flac.claimed().len(), 6);
    let mp3 = flac.converted(Container::Mp3);
    assert_eq!(mp3.get(Std::Title), "Song");
    assert_eq!((mp3.get(Std::Track).as_str(), mp3.get(Std::TrackTotal).as_str()), ("2", "10"));
    assert!(mp3.fields.iter().any(|f| f.id == "TRCK" && f.value == "2/10"), "{:?}", mp3.fields);
    assert!(mp3.fields.iter().any(|f| f.id == "TXXX:REPLAYGAIN_TRACK_GAIN" && f.value == "-6.5 dB"));
    assert!(mp3.fields.iter().any(|f| f.id == "TXXX:MOOD"));
    assert_eq!(mp3.pictures.len(), 1);
    let wav = mp3.converted(Container::Wav);
    assert!(wav.fields.iter().any(|f| f.id == "INAM" && f.value == "Song"));
    assert!(wav.fields.iter().any(|f| f.id == "IART"));
    let svx = wav.converted(Container::Svx);
    assert_eq!(svx.get(Std::Title), "Song");
    assert!(svx.pictures.is_empty());
    assert!(svx.fields.iter().any(|f| f.id == "NAME"));
    let back = mp3.converted(Container::Ogg);
    assert_eq!(back.get(Std::TrackTotal), "10");
    assert!(back.fields.iter().any(|f| f.id == "MOOD"));
    // Taking a field away by setting it empty.
    let mut t = back;
    t.set(Std::TrackTotal, "");
    assert_eq!(t.get(Std::TrackTotal), "");
    assert_eq!(t.get(Std::Track), "2");
}

#[test]
fn tags_are_embedded_in_a_file_the_encoder_made() {
    let mut tags = Tags::empty(Container::Flac);
    tags.set(Std::Title, "Carried");
    tags.set(Std::Artist, "Along");
    tags.pictures.push(Picture::from_bytes(3, png()).unwrap());
    for container in ALL {
        let original = file(container);
        let carried = embed(original.clone(), &tags);
        let t = read(&carried).unwrap();
        assert_eq!(t.get(Std::Title), "Carried", "{container:?}");
        assert_eq!(t.pictures.len(), usize::from(container.pictures()), "{container:?}");
        assert_eq!(sound_of(container, &carried), sound_of(container, &original), "{container:?}");
    }
}

#[test]
fn a_file_is_written_safely_beside_itself_and_a_file_of_another_kind_says_so() {
    let folder = std::env::temp_dir().join(format!("limoniter-soundtags-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("song.flac");
    let original = file(Container::Flac);
    std::fs::write(&path, &original).unwrap();
    let mut tags = read(&original).unwrap();
    tags.set(Std::Title, "On disk");
    write_file(&path, &tags).unwrap();
    let on_disk = std::fs::read(&path).unwrap();
    assert_eq!(read(&on_disk).unwrap().get(Std::Title), "On disk");
    assert_eq!(sound_of(Container::Flac, &on_disk), sound_of(Container::Flac, &original));
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1, "no half-written file is left");
    // A file of a kind that has no tags to edit leaves the old one alone.
    let au = folder.join("x.au");
    let au_bytes = b".snd\0\0\0\x18\0\0\0\x03\0\0\0\x01\0\0\x1f\x40\0\0\0\x01\xff\x80".to_vec();
    std::fs::write(&au, &au_bytes).unwrap();
    assert!(write_file(&au, &Tags::empty(Container::Mp3)).is_err());
    assert_eq!(std::fs::read(&au).unwrap(), au_bytes);
    assert!(read(b".snd\0\0\0\x18").is_err());
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn the_ids_of_added_fields_keep_to_each_kind() {
    assert_eq!(normal_id(Container::Mp3, "mood"), "TXXX:mood");
    assert_eq!(normal_id(Container::Mp3, "tit3"), "TIT3");
    assert_eq!(normal_id(Container::Mp3, "TXXX:feel"), "TXXX:feel");
    assert_eq!(normal_id(Container::Flac, "mood"), "MOOD");
    assert_eq!(normal_id(Container::Ogg, "a=b"), "AB");
    assert_eq!(normal_id(Container::Wav, "icmt"), "ICMT");
    assert_eq!(normal_id(Container::Wav, "xyz"), "TXXX:xyz");
    assert_eq!(normal_id(Container::Aiff, "anno"), "ANNO");
}
