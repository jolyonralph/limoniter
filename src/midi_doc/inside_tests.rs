use super::super::setup::{FontSound, Instrument, Setup};
use super::*;
use crate::midi_play::studio::{self, Layout};
use crate::soundfont::player::tests::{varied, sound_alike};

/// A folder of its own, gone afterwards.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let path = std::env::temp_dir().join(format!("limoniter-inside-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Folder(path)
    }

    fn at(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A song whose one track has a sound of a SoundFont in the folder.
fn song(folder: &Folder, keep: Keep) -> MidiSong {
    std::fs::write(folder.at("Rich.sf2"), varied()).unwrap();
    let mut song = MidiSong::new();
    let instrument = Instrument::Font(Arc::new(FontSound { path: folder.at("Rich.sf2"), bank: 0, program: 5, name: "Sound 0 5".into() }));
    song.set_up(1, Setup { instrument, ..Setup::default() }, false);
    song.set_keep(keep);
    song
}

fn wants(song: &MidiSong, inside: &Inside) -> Vec<Want> {
    let all = studio::asked(song, &Layout::new(song), None);
    all.into_iter().map(|(path, sounds)| Want { sounds, file: Some(path.clone()).filter(|p| p.is_file()), kept: inside.find(&path).cloned(), bank: None, path }).collect()
}

fn job(song: &MidiSong, path: &Path, inside: &Inside, filed: Option<Arc<Filed>>) -> Job {
    song.save_with_fonts(path, wants(song, inside), None, inside, filed).unwrap()
}

fn real() -> Arc<Bank> {
    ready(Arc::new(SoundFont::read(&varied()).unwrap()))
}

fn loaded(opened: &Opened) -> Vec<Arc<Whole>> {
    opened.inside.fonts().iter().map(|k| k.wait(&Watch::default()).unwrap()).collect()
}

#[test]
fn a_song_takes_its_soundfonts_with_it() {
    for keep in [Keep::Used, Keep::Whole] {
        let folder = Folder::new(if keep == Keep::Used { "used" } else { "whole" });
        let song = song(&folder, keep);
        let path = folder.at("Song.limsong");
        job(&song, &path, &Inside::default(), None).run(&Watch::default()).unwrap();
        assert!(looks_like(&std::fs::read(&path).unwrap()));
        // It's gone, and it's still heard.
        std::fs::remove_file(folder.at("Rich.sf2")).unwrap();
        let opened = open(&path).unwrap();
        assert_eq!((opened.song.keep, &opened.song.damage), (keep, &Vec::new()));
        assert_eq!(opened.song.tracks[1].setup, song.tracks[1].setup);
        assert_eq!(opened.song.unknown_lines(), 0);
        let whole = loaded(&opened).remove(0);
        assert!(sound_alike(&real(), &ready(whole.font.clone()), (0, 5)));
        let kept = &opened.inside.fonts()[0];
        assert_eq!((kept.name(), kept.trouble(), kept.about.sounds.is_some()), ("Rich.sf2".to_string(), None, keep == Keep::Used));
        // As a file again: just as it was, or a smaller one that's as good.
        write_font(kept, &folder.at("Back.sf2"), &Watch::default()).unwrap();
        let back = std::fs::read(folder.at("Back.sf2")).unwrap();
        assert_eq!(back == varied(), keep == Keep::Whole);
        assert!(sound_alike(&real(), &ready(Arc::new(SoundFont::read(&back).unwrap())), (0, 5)));
        // Saved again with nothing here but what's in it, it's the same to the last byte.
        let again = folder.at("Again.limsong");
        let written = job(&opened.song, &again, &opened.inside, opened.filed.clone()).run(&Watch::default()).unwrap();
        assert!(written.missing.is_empty() && std::fs::read(&again).unwrap() == std::fs::read(&path).unwrap());
        // And so it is if it has to be packed again.
        job(&opened.song, &again, &opened.inside, None).run(&Watch::default()).unwrap();
        assert!(std::fs::read(&again).unwrap() == std::fs::read(&path).unwrap());
    }
}

#[test]
fn more_of_one_that_is_here_is_taken_from_it() {
    let folder = Folder::new("more");
    let mut song = song(&folder, Keep::Used);
    let path = folder.at("Song.limsong");
    job(&song, &path, &Inside::default(), None).run(&Watch::default()).unwrap();
    let opened = open(&path).unwrap();
    song = opened.song.clone();
    let instrument = Instrument::Font(Arc::new(FontSound { path: folder.at("Rich.sf2"), bank: 128, program: 0, name: "Kit".into() }));
    let t = song.add_track(2, true);
    song.set_up(t, Setup { instrument, ..Setup::default() }, false);
    job(&song, &path, &opened.inside, opened.filed.clone()).run(&Watch::default()).unwrap();
    let more = open(&path).unwrap();
    assert_eq!(more.inside.fonts()[0].about.sounds, Some(Sounds::from([(0, 5), (128, 0)])));
    let bank = ready(loaded(&more)[0].font.clone());
    assert!(sound_alike(&real(), &bank, (128, 0)) && sound_alike(&real(), &bank, (0, 5)));
    // Without it, what there is of it stays.
    std::fs::remove_file(folder.at("Rich.sf2")).unwrap();
    let written = job(&more.song, &path, &opened.inside, None).run(&Watch::default()).unwrap();
    assert!(written.missing.is_empty());
    assert!(ready(loaded(&open(&path).unwrap())[0].font.clone()).find(0, 5).is_some());
}

#[test]
fn a_song_with_none_of_them_is_the_text_it_was() {
    let folder = Folder::new("text");
    let mut song = song(&folder, Keep::No);
    let path = folder.at("Song.limsong");
    song.save_text(&path).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.starts_with("Limoniter song 1\n") && !text.contains("soundfonts ="));
    let opened = open(&path).unwrap();
    assert!(opened.inside.fonts().is_empty() && opened.filed.is_none() && opened.song.text() == text);
    // The choice is remembered, and can be undone.
    song.set_keep(Keep::Whole);
    assert!(!song.unchanged() && song.text().contains("\nsoundfonts = whole\n"));
    assert_eq!(MidiSong::read_text(&song.text()).unwrap().keep, Keep::Whole);
    song.undo();
    assert!(song.unchanged() && song.keep == Keep::No);
    // One that's nowhere is told of, and the song's saved without it.
    std::fs::remove_file(folder.at("Rich.sf2")).unwrap();
    song.set_keep(Keep::Whole);
    let written = job(&song, &path, &Inside::default(), None).run(&Watch::default()).unwrap();
    assert_eq!(written.missing, ["Rich.sf2"]);
    let first = String::from_utf8_lossy(&std::fs::read(&path).unwrap()[..400]).into_owned();
    assert!(first.contains("Limoniter song 1\n# The SoundFonts it plays are in this file too. Limoniter 0.25"), "{first}");
}

#[test]
fn a_damaged_one_gives_the_rest() {
    let folder = Folder::new("damaged");
    let song = song(&folder, Keep::Whole);
    let path = folder.at("Song.limsong");
    job(&song, &path, &Inside::default(), None).run(&Watch::default()).unwrap();
    let good = std::fs::read(&path).unwrap();
    // Cut short, it has no list of what's in it.
    std::fs::write(&path, &good[..good.len() - 60]).unwrap();
    let opened = open(&path).unwrap();
    assert!(!opened.song.damage.is_empty() && opened.song.tracks.len() == song.tracks.len());
    assert_eq!(loaded(&opened).len(), 1);
    let why = opened.song.save_with_fonts(&path, Vec::new(), None, &opened.inside, None).err().unwrap();
    assert!(why.contains("damaged"), "{why}");
    std::fs::write(&path, &good[..good.len() / 2]).unwrap();
    let half = open(&path).unwrap();
    assert!(half.inside.fonts().is_empty() && half.song.tracks.len() == song.tracks.len() && half.song.damage.len() >= 2, "{:?}", half.song.damage);
    // A sample that's wrong is named.
    let mut bad = good.clone();
    let at = bad.windows(5).position(|w| w == b".flac").unwrap() + 400;
    bad[at] ^= 4;
    std::fs::write(&path, &bad).unwrap();
    let opened = open(&path).unwrap();
    loaded(&opened);
    assert!(opened.inside.fonts()[0].trouble().unwrap().contains("wav"));
    // Whatever's wrong with it, it either opens or says why.
    for i in (0..good.len()).step_by(211) {
        let mut bad = good.clone();
        bad[i] ^= 0xFF;
        std::fs::write(&path, &bad).unwrap();
        if let Ok(opened) = open(&path) {
            opened.inside.fonts().iter().for_each(|k| _ = k.wait(&Watch::default()));
        }
    }
}

#[test]
fn one_that_is_stopped_or_fails_leaves_what_there_was() {
    let folder = Folder::new("stopped");
    let mut song = song(&folder, Keep::No);
    let path = folder.at("Song.limsong");
    song.save_text(&path).unwrap();
    let before = std::fs::read(&path).unwrap();
    song.set_keep(Keep::Whole);
    let watch = Watch::default();
    watch.stop();
    assert!(matches!(job(&song, &path, &Inside::default(), None).run(&watch), Err(Fail::Stopped)));
    std::fs::write(folder.at("Rich.sf2"), b"not one at all").unwrap();
    assert!(matches!(job(&song, &path, &Inside::default(), None).run(&Watch::default()), Err(Fail::Wrong(_))));
    assert_eq!(std::fs::read(&path).unwrap(), before);
    assert_eq!(std::fs::read_dir(&folder.0).unwrap().count(), 2, "something's left beside it");
}
