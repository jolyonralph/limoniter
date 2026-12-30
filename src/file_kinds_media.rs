//! File properties for sound files, music modules and animations (`file_kinds`): what each says about itself, as
//! summary rows, sections and tables. Sound files are in `file_kinds_media_sound`, FLI/FLC and IFF ANIM in
//! `file_kinds_media_anim`; music modules (ProTracker, S3M, XM, IT), SID tunes and Atari ST music are here, read by
//! the same parsers the players use.

use crate::image_format::{row, section, t, table};
use crate::image_meta::{Report, Section};
use crate::media::InfoSection;
use std::io::Read;
use std::path::Path;

/// The biggest file read whole (a module, a tune): beyond it, the report says so.
const MOST_WHOLE: u64 = 64 << 20;

pub fn report(path: &Path, name: &str) -> Option<Report> {
    let mut file = std::fs::File::open(path).ok()?;
    let size = file.metadata().ok()?.len();
    let mut head = Vec::new();
    (&mut file).take(2048).read_to_end(&mut head).ok()?;
    drop(file);
    report_of(&head, name, size, &|| std::fs::File::open(path).ok().map(|f| Box::new(f) as Box<dyn symphonia::core::io::MediaSource>))
}

fn whole(open: crate::file_kinds_media_sound::Open) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    open()?.take(MOST_WHOLE).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

/// The report for a file whose start, name and size are known; `open` gives its bytes afresh each call.
pub fn report_of(head: &[u8], name: &str, size: u64, open: crate::file_kinds_media_sound::Open) -> Option<Report> {
    use crate::file_kinds_media_anim as anim;
    use crate::file_kinds_media_sound as sound;
    if anim::looks_like_fli(head) && (name.to_ascii_lowercase().ends_with(".fli") || name.to_ascii_lowercase().ends_with(".flc") || size >= 128) {
        let mut f = open()?;
        return Some(anim::fli_report(&mut *f, size));
    }
    if anim::looks_like_anim(head) {
        let mut f = open()?;
        return Some(anim::anim_report(&mut *f, size));
    }
    if sound::looks_like(head, name) {
        return Some(sound::report(open, name, size));
    }
    if crate::st_music::recognised(head, name) {
        return Some(match whole(open).map(|b| crate::st_music::read(&b, name)) {
            Some(Ok(m)) => from_sections("Atari ST music", m.sections()),
            Some(Err(e)) => unread("Atari ST music", &e),
            None => unread("Atari ST music", &t("The file couldn't be read.")),
        });
    }
    if crate::chiptune::is_vgm_ay_or_tfmx(head, name) {
        return Some(match whole(open).map(|b| crate::chiptune::open(&b, name)) {
            Some(Ok(file)) => from_sections("Chip music", file.info.sections()),
            Some(Err(e)) => unread("Chip music", &e),
            None => unread("Chip music", &t("The file couldn't be read.")),
        });
    }
    if crate::sid::looks_like(head) || crate::sid::named_as_sid(name) {
        return Some(match whole(open).map(|b| crate::sid::read(&b)) {
            Some(Ok(tune)) => from_sections("SID tune", tune.sections()),
            Some(Err(e)) => unread("SID tune", &e),
            None => unread("SID tune", &t("The file couldn't be read.")),
        });
    }
    let by_name = crate::protracker::named_as_module(name) || crate::tracker::named_as_pc_module(name) || crate::midi_file::named_as_midi(name);
    if by_name || crate::midi_file::looks_like(head) || crate::tracker::pc_format(head).is_some() || crate::protracker::has_module_tag(head) {
        if size > MOST_WHOLE {
            return Some(unread("Music module", &t("The file is too big to read as a module.")));
        }
        return Some(match whole(open) {
            Some(bytes) => module_report(&bytes, name),
            None => unread("Music module", &t("The file couldn't be read.")),
        });
    }
    None
}

/// What was read and where it stopped, for a file of a kind that didn't read.
fn unread(kind: &str, why: &str) -> Report {
    let mut sec = section("Not read");
    row(&mut sec, "Kind", t(kind));
    row(&mut sec, "Stopped because", why.to_string());
    Report { summary: vec![(t("Kind"), t(kind)), (t("Stopped because"), why.to_string())], sections: vec![sec], ..Report::default() }
}

/// A parser's own sections as a report: the first one's rows are the summary.
fn from_sections(kind: &str, parts: Vec<InfoSection>) -> Report {
    let mut sections: Vec<Section> = parts.into_iter().map(|p| Section { title: t(&p.title), rows: p.rows.into_iter().map(|(k, v)| (t(&k), v)).collect(), tables: Vec::new() }).collect();
    let summary: Vec<(String, String)> = sections.first().map(|s| s.rows.iter().filter(|(k, _)| !k.is_empty()).take(10).cloned().collect()).unwrap_or_default();
    // The songs of a SID tune read better as a table than as rows.
    for s in sections.iter_mut().skip(1) {
        if s.rows.len() > 1 && s.rows.iter().all(|(k, _)| !k.is_empty()) {
            let mut tb = table(&s.title.clone(), &["Name", "Value"]);
            tb.rows = s.rows.drain(..).map(|(k, v)| vec![k, v]).collect();
            s.tables.push(tb);
        }
    }
    let _ = kind;
    Report { summary, sections, ..Report::default() }
}

fn minutes(seconds: f64) -> String {
    crate::file_kinds_media_sound::seconds_text(seconds)
}

pub fn module_report(bytes: &[u8], name: &str) -> Report {
    use crate::tracker::{Format, Loop};
    let song = match crate::tracker::load(bytes, name) {
        Ok(s) => s,
        Err(e) => {
            // Say what the header did tell, then where it stopped.
            let mut r = unread("Music module", &e);
            if let Ok(m) = crate::protracker::read(bytes, name) {
                r.summary.insert(0, (t("Title"), m.title));
            }
            return r;
        }
    };
    let song = std::sync::Arc::new(song);
    let seconds = crate::tracker::play::Player::duration(&song);
    let positions = song.orders.iter().filter(|&&p| p < 254).count();
    let mut summary = vec![(t("Title"), if song.title.trim().is_empty() { t("(none)") } else { song.title.clone() }), (t("Format"), t(song.format.name()))];
    if !song.tracker.is_empty() {
        summary.push((t("Made with"), song.tracker.clone()));
    }
    summary.push((t("Channels"), song.channels.to_string()));
    summary.push((t("Patterns"), song.patterns.len().to_string()));
    summary.push((t("Song length"), crate::i18n::tf!("{} positions (orders)", positions)));
    summary.push((t("Play time"), match seconds {
        Some(s) => minutes(s),
        None => t("does not end"),
    }));
    summary.push((t("Speed and tempo"), crate::i18n::tf!("{} ticks a row at {} BPM", song.speed, song.tempo)));
    let used = song.samples.iter().filter(|s| !s.data.is_empty()).count();
    summary.push((t("Samples"), used.to_string()));
    if !song.instruments.is_empty() {
        summary.push((t("Instruments"), song.instruments.len().to_string()));
    }

    let mut details = section("Module details");
    row(&mut details, "Pitch", t(if song.linear { "Linear" } else { "Amiga periods" }));
    row(&mut details, "Restart position", song.restart.to_string());
    row(&mut details, "Global volume", format!("{} / 128", song.global_volume));
    let rows: usize = song.patterns.iter().map(|p| p.rows).sum();
    row(&mut details, "Rows in all patterns", rows.to_string());
    if song.channels > 0 && !song.pans.is_empty() {
        row(&mut details, "Muted channels", song.muted.iter().filter(|&&m| m).count().to_string());
    }
    if let Some(s) = seconds {
        row(&mut details, "Play time (seconds)", format!("{s:.1}"));
    }
    if !song.message.trim().is_empty() {
        row(&mut details, "Message", song.message.clone());
    }
    let order = song.orders.iter().map(|&p| if p == 254 { "++".to_string() } else if p == 255 { "--".to_string() } else { format!("{p:02X}") }).collect::<Vec<_>>().join(" ");
    row(&mut details, "Song order", order);

    let mut sections = vec![details];
    if !song.instruments.is_empty() {
        let mut tb = table("Instruments", &["No.", "Name", "Samples used", "Fade out", "Volume envelope", "Panning envelope"]);
        for (n, i) in song.instruments.iter().enumerate() {
            let mut used: Vec<u16> = i.keymap.iter().map(|k| k.1).filter(|&s| s > 0).collect();
            used.sort_unstable();
            used.dedup();
            let env = |e: &crate::tracker::Envelope| if e.on { crate::i18n::tf!("{} points", e.points.len()) } else { t("off") };
            tb.rows.push(vec![(n + 1).to_string(), i.name.clone(), used.len().to_string(), format!("{:.4}", i.fadeout), env(&i.volume), env(&i.panning)]);
        }
        sections.push(Section { title: t("Instruments"), rows: Vec::new(), tables: vec![tb] });
    }
    let mut tb = table("Samples", &["No.", "Name", "Length", "Loop start", "Loop length", "Volume", "Finetune", "Bits", "Loop"]);
    let amiga = if song.format == Format::Mod { crate::protracker::read(bytes, name).ok() } else { None };
    if let Some(m) = &amiga {
        for (n, s) in m.samples.iter().enumerate().filter(|(_, s)| s.length > 0 || !s.name.is_empty()) {
            tb.rows.push(vec![(n + 1).to_string(), s.name.clone(), s.length.to_string(), s.loop_start.to_string(), s.loop_length.to_string(), s.volume.to_string(), s.finetune.to_string(), "8".into(), t(if s.loops() { "loops" } else { "no loop" })]);
        }
    } else {
        for (n, s) in song.samples.iter().enumerate().filter(|(_, s)| !s.data.is_empty() || !s.name.is_empty()) {
            let (kind, start, length) = match s.loop_kind {
                Loop::None => ("no loop", 0, 0),
                Loop::Forward => ("loops", s.loop_start, s.loop_end.saturating_sub(s.loop_start)),
                Loop::PingPong => ("loops back and forth", s.loop_start, s.loop_end.saturating_sub(s.loop_start)),
            };
            tb.rows.push(vec![(n + 1).to_string(), s.name.clone(), s.data.len().to_string(), start.to_string(), length.to_string(), s.volume.to_string(), s.finetune.to_string(), s.bits.to_string(), t(kind)]);
        }
    }
    if !tb.rows.is_empty() {
        sections.push(Section { title: t("Samples"), rows: Vec::new(), tables: vec![tb] });
    }
    Report { summary, sections, ..Report::default() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cursor(bytes: Vec<u8>) -> impl Fn() -> Option<Box<dyn symphonia::core::io::MediaSource>> {
        move || Some(Box::new(std::io::Cursor::new(bytes.clone())) as Box<dyn symphonia::core::io::MediaSource>)
    }

    fn of(name: &str, bytes: Vec<u8>) -> Option<Report> {
        let head = bytes[..bytes.len().min(2048)].to_vec();
        report_of(&head, name, bytes.len() as u64, &cursor(bytes))
    }

    fn value<'a>(r: &'a Report, key: &str) -> Option<&'a str> {
        r.summary.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }

    fn testmedia(path: &str) -> Option<std::path::PathBuf> {
        let roots = [std::env::var_os("LIMONITER_TESTMEDIA").map(std::path::PathBuf::from), Some("../testmedia".into()), Some("/mnt/h/Limoniter/testmedia".into())];
        roots.into_iter().flatten().map(|r| r.join(path)).find(|p| p.is_file())
    }

    fn wav(extra: &[u8]) -> Vec<u8> {
        let rate = 8000u32;
        let data = vec![128u8; 8000];
        let mut body = b"WAVE".to_vec();
        body.extend_from_slice(b"fmt ");
        body.extend_from_slice(&16u32.to_le_bytes());
        for v in [1u16, 1] {
            body.extend_from_slice(&v.to_le_bytes());
        }
        body.extend_from_slice(&rate.to_le_bytes());
        body.extend_from_slice(&rate.to_le_bytes());
        body.extend_from_slice(&1u16.to_le_bytes());
        body.extend_from_slice(&8u16.to_le_bytes());
        body.extend_from_slice(extra);
        body.extend_from_slice(b"data");
        body.extend_from_slice(&(data.len() as u32).to_le_bytes());
        body.extend_from_slice(&data);
        let mut out = b"RIFF".to_vec();
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(&body);
        out
    }

    #[test]
    fn a_wav_says_its_length_and_cues_and_loops() {
        let mut cue = b"cue ".to_vec();
        cue.extend_from_slice(&28u32.to_le_bytes());
        cue.extend_from_slice(&1u32.to_le_bytes());
        for v in [7u32, 100] {
            cue.extend_from_slice(&v.to_le_bytes());
        }
        cue.extend_from_slice(b"data");
        for v in [0u32, 0, 100] {
            cue.extend_from_slice(&v.to_le_bytes());
        }
        let mut smpl = b"smpl".to_vec();
        smpl.extend_from_slice(&60u32.to_le_bytes());
        for v in [0u32, 0, 125_000, 60, 0, 0, 0, 1, 0, 0, 0, 10, 99, 0, 0] {
            smpl.extend_from_slice(&v.to_le_bytes());
        }
        let mut list = b"LIST".to_vec();
        list.extend_from_slice(&26u32.to_le_bytes());
        list.extend_from_slice(b"INFOINAM");
        list.extend_from_slice(&6u32.to_le_bytes());
        list.extend_from_slice(b"Tone\0\0");
        list.extend_from_slice(b"ISFT\x00\x00\x00\x00");
        let mut extra = cue;
        extra.extend_from_slice(&smpl);
        extra.extend_from_slice(&list);
        let r = of("tone.wav", wav(&extra)).expect("a sound file");
        assert_eq!(value(&r, "Format"), Some("WAV"), "{:?}", r.summary);
        assert_eq!(value(&r, "Length"), Some("0:01.000"), "{:?}", r.summary);
        assert_eq!(value(&r, "Sample rate"), Some("8000 Hz"));
        let tables: Vec<&crate::image_meta::Table> = r.sections.iter().flat_map(|s| &s.tables).collect();
        let cues = tables.iter().find(|t| t.title == "Cue points").expect("cue table");
        assert_eq!(cues.rows[0][0], "7");
        assert_eq!(cues.rows[0][1], "100");
        let loops = tables.iter().find(|t| t.title == "Sample loops").expect("loop table");
        assert_eq!((loops.rows[0][2].as_str(), loops.rows[0][3].as_str(), loops.rows[0][5].as_str()), ("10", "99", "Forever"));
        let info = tables.iter().find(|t| t.title == "Text (INFO)").expect("INFO table");
        assert_eq!(info.rows[0][1], "Title");
        assert_eq!(info.rows[0][2], "Tone");
    }

    #[test]
    fn a_wav_cut_short_says_where_it_stopped() {
        let mut bytes = wav(&[]);
        bytes.truncate(bytes.len() - 4000);
        let r = of("cut.wav", bytes).expect("still a sound file");
        let text = format!("{:?}", r.sections);
        assert!(text.contains("Stopped reading"), "{text}");
    }

    #[test]
    fn garbage_with_a_sound_name_does_not_panic() {
        let r = of("noise.mp3", vec![0x55; 3000]).expect("a report for the name");
        assert!(format!("{r:?}").contains("Not read") || !r.summary.is_empty());
        assert!(of("empty.wav", Vec::new()).is_some());
        assert!(of("random.dat", vec![1, 2, 3, 4]).is_none());
    }

    #[test]
    fn mp3_header_gives_bit_rate_and_vbr() {
        // MPEG 1 layer 3, 128 kbit/s, 44.1 kHz, stereo, with a Xing header holding 100 frames.
        let mut frame = vec![0xFF, 0xFB, 0x90, 0x00];
        frame.resize(4 + 32, 0);
        frame.extend_from_slice(b"Xing");
        frame.extend_from_slice(&1u32.to_be_bytes());
        frame.extend_from_slice(&100u32.to_be_bytes());
        frame.resize(417, 0);
        let h = super::super::file_kinds_media_sound::report(&cursor(frame.repeat(3)), "x.mp3", 1251);
        let bit_rate = h.sections.iter().flat_map(|s| &s.rows).find(|(k, _)| k == "Bit rate");
        assert!(bit_rate.is_some_and(|(_, v)| v.contains("VBR")), "{:?}", h.sections);
        let frames = h.sections.iter().flat_map(|s| &s.rows).find(|(k, _)| k == "Frames");
        assert_eq!(frames.map(|(_, v)| v.as_str()), Some("100"));
    }

    fn mod_bytes() -> Vec<u8> {
        let mut b = vec![0u8; 1084 + 1024];
        b[..8].copy_from_slice(b"Test mod");
        b[20..24].copy_from_slice(b"lead");
        b[42] = 0;
        b[43] = 16; // 16 words = 32 bytes
        b[44] = 3;
        b[45] = 64;
        b[46] = 0;
        b[47] = 2; // loop start 2 words
        b[48] = 0;
        b[49] = 4; // loop length 4 words
        b[950] = 1;
        b[1080..1084].copy_from_slice(b"M.K.");
        b.extend(vec![0u8; 32]);
        b
    }

    #[test]
    fn a_module_gives_its_title_play_time_and_samples() {
        let r = of("test.mod", mod_bytes()).expect("a module");
        assert_eq!(value(&r, "Title"), Some("Test mod"), "{:?}", r.summary);
        assert_eq!(value(&r, "Channels"), Some("4"));
        assert!(value(&r, "Play time").is_some_and(|v| v.contains(':')), "{:?}", r.summary);
        let samples = r.sections.iter().flat_map(|s| &s.tables).find(|t| t.title == "Samples").expect("samples table");
        assert_eq!(samples.rows[0][1], "lead");
        assert_eq!(samples.rows[0][2], "32");
        assert_eq!(samples.rows[0][3], "4");
        assert_eq!(samples.rows[0][4], "8");
        assert_eq!(samples.rows[0][5], "64");
        assert_eq!(samples.rows[0][6], "3");
    }

    #[test]
    fn a_broken_module_says_what_stopped_it() {
        let r = of("broken.xm", b"Extended Module: broken".to_vec()).expect("named as a module");
        assert!(r.summary.iter().any(|(k, _)| k == "Stopped because"), "{:?}", r.summary);
    }

    #[test]
    fn fli_gives_frames_speed_and_total() {
        let mut h = vec![0u8; 128];
        h[4..6].copy_from_slice(&0xAF11u16.to_le_bytes());
        h[6..8].copy_from_slice(&2u16.to_le_bytes());
        h[8..10].copy_from_slice(&320u16.to_le_bytes());
        h[10..12].copy_from_slice(&200u16.to_le_bytes());
        h[12..14].copy_from_slice(&8u16.to_le_bytes());
        h[16..18].copy_from_slice(&7u16.to_le_bytes()); // 7/70 s = 100 ms
        let mut out = h;
        for _ in 0..3 {
            // a frame: 16-byte header and one COLOR_256 chunk of 6 bytes
            out.extend_from_slice(&22u32.to_le_bytes());
            out.extend_from_slice(&0xF1FAu16.to_le_bytes());
            out.extend_from_slice(&1u16.to_le_bytes());
            out.extend_from_slice(&[0; 8]);
            out.extend_from_slice(&6u32.to_le_bytes());
            out.extend_from_slice(&4u16.to_le_bytes());
        }
        let n = out.len() as u32;
        out[..4].copy_from_slice(&n.to_le_bytes());
        let r = of("demo.fli", out).expect("an animation");
        assert_eq!(value(&r, "Frames"), Some("2"));
        assert_eq!(value(&r, "Total time"), Some("0.20 s"), "{:?}", r.summary);
        assert_eq!(value(&r, "Picture size"), Some("320 x 200"));
    }

    fn chunk(id: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut o = id.to_vec();
        o.extend_from_slice(&(data.len() as u32).to_be_bytes());
        o.extend_from_slice(data);
        if data.len() & 1 == 1 {
            o.push(0);
        }
        o
    }

    #[test]
    fn anim_gives_frames_methods_and_time() {
        let mut bmhd = vec![0u8; 20];
        bmhd[..2].copy_from_slice(&320u16.to_be_bytes());
        bmhd[2..4].copy_from_slice(&200u16.to_be_bytes());
        bmhd[8] = 5;
        let form = |parts: Vec<Vec<u8>>| {
            let mut body = b"ILBM".to_vec();
            parts.into_iter().for_each(|p| body.extend(p));
            chunk(b"FORM", &body)
        };
        let mut anhd = vec![0u8; 24];
        anhd[0] = 5;
        anhd[14..18].copy_from_slice(&3u32.to_be_bytes());
        anhd[18] = 2;
        let mut body = b"ANIM".to_vec();
        body.extend(form(vec![chunk(b"BMHD", &bmhd), chunk(b"CMAP", &[0; 96]), chunk(b"BODY", &[0; 8])]));
        body.extend(form(vec![chunk(b"ANHD", &anhd), chunk(b"DLTA", &[0; 12])]));
        body.extend(form(vec![chunk(b"ANHD", &anhd), chunk(b"DLTA", &[0; 12])]));
        let r = of("clip.anim", chunk(b"FORM", &body)).expect("an animation");
        assert_eq!(value(&r, "Frames"), Some("3"), "{:?}", r.summary);
        assert!(value(&r, "Total time").is_some_and(|v| v.starts_with("0.10 s")), "{:?}", r.summary);
        let frames = r.sections.iter().flat_map(|s| &s.tables).find(|t| t.title == "Frames").expect("frames");
        assert_eq!(frames.rows.len(), 3);
        assert_eq!(frames.rows[1][2], "Byte vertical runs (Eric Graham)");
    }

    #[test]
    fn sid_and_st_music_use_their_own_readers() {
        let mut sid = vec![0u8; 0x7C];
        sid[..4].copy_from_slice(b"PSID");
        sid[4..6].copy_from_slice(&2u16.to_be_bytes());
        sid[6..8].copy_from_slice(&0x7Cu16.to_be_bytes());
        sid[14..16].copy_from_slice(&1u16.to_be_bytes());
        sid[16..16 + 4].copy_from_slice(&1u16.to_be_bytes().repeat(2));
        sid[0x16..0x16 + 4].copy_from_slice(b"Tune");
        sid.extend_from_slice(&[0x00, 0x10, 0x60]);
        let r = of("t.sid", sid).expect("a tune");
        assert!(r.summary.iter().any(|(_, v)| v == "Tune"), "{:?}", r.summary);
    }

    #[test]
    fn files_in_testmedia() {
        for name in ["sounds/tone.mp3", "sounds/tone.flac", "sounds/tone.ogg", "sounds/tone.aiff", "sounds/tone-adpcm.wav"] {
            let Some(path) = testmedia(name) else { continue };
            let r = report(&path, name.rsplit('/').next().unwrap()).unwrap_or_else(|| panic!("{name}"));
            assert!(value(&r, "Length").is_some_and(|l| l.starts_with("0:03") || l.starts_with("0:02")), "{name}: {:?}", r.summary);
            assert!(value(&r, "Sample rate").is_some(), "{name}");
        }
        for name in ["trackers/cool.mod", "trackers/94_h.xm", "trackers/2nd_pm.s3m", "trackers/heroes.it"] {
            let Some(path) = testmedia(name) else { continue };
            let r = report(&path, name.rsplit('/').next().unwrap()).unwrap_or_else(|| panic!("{name}"));
            assert!(value(&r, "Play time").is_some(), "{name}: {:?}", r.summary);
            assert!(r.sections.iter().any(|s| s.tables.iter().any(|t| t.title == "Samples")), "{name}");
        }
    }
}
