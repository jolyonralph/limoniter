//! The piano roll in the window: opened, saved, opened again, closed with changes, and silent when it isn't in front.

use super::super::tests::{app_with, command, draw};
use super::*;
use crate::midi_doc::setup::Instrument;
use crate::one_sound::Kind;

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-roll-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn a_note(app: &mut Limoniter) {
    let tab = app.roll_tab().unwrap();
    tab.paste("Limoniter notes 480\n0 note 1 C4 96 480 64\n");
}

#[test]
fn a_new_song_is_written_undone_and_kept_in_both_kinds_of_file() {
    let dir = folder("save");
    let (mut app, ctx) = app_with("");
    command(&mut app, &ctx, Command::NewMidiSong);
    draw(&mut app, &ctx, vec![]);
    assert!(app.roll_front() && !app.docs[app.active].is_modified() && !app.can(Command::Undo));
    app.roll_tab().unwrap().add_track(true);
    draw(&mut app, &ctx, vec![]);
    assert!(app.docs[app.active].is_modified() && app.can(Command::Undo));
    command(&mut app, &ctx, Command::Undo);
    assert!(!app.docs[app.active].is_modified());
    command(&mut app, &ctx, Command::Redo);
    let midi = dir.join("Song.mid");
    assert!(app.roll_ask_or_write(app.active, &midi));
    assert!(!app.docs[app.active].is_modified() && app.docs[app.active].name() == "Song.mid");
    // An instrument a MIDI file can't hold is asked about, and goes in a .limsong.
    let tab = app.roll_tab().unwrap();
    let t = tab.tracks_shown()[0];
    tab.set_instrument(t, Instrument::Made(40));
    let before = std::fs::read(&midi).unwrap();
    command(&mut app, &ctx, Command::Save);
    draw(&mut app, &ctx, vec![]);
    assert!(app.roll_tab().unwrap().asks.is_some() && app.docs[app.active].is_modified(), "nothing's saved until it's answered");
    assert_eq!(std::fs::read(&midi).unwrap(), before);
    let own = dir.join("Song.limsong");
    assert!(app.roll_ask_or_write(app.active, &own) && app.roll_tab().unwrap().asks.is_none());
    command(&mut app, &ctx, Command::CloseTab);
    assert!(!app.roll_front());
    assert!(app.open_path(&own) && app.roll_front());
    let tab = app.roll_tab().unwrap();
    assert_eq!((tab.instrument(t).clone(), tab.is_modified()), (Instrument::Made(40), false));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn saving_the_midi_file_anyway_leaves_the_instruments_out() {
    let dir = folder("anyway");
    let path = dir.join("a.mid");
    let (mut app, ctx) = app_with("");
    command(&mut app, &ctx, Command::NewMidiSong);
    let tab = app.roll_tab().unwrap();
    let t = tab.tracks_shown()[0];
    tab.set_instrument(t, Instrument::Made(40));
    let index = app.active;
    assert!(!app.roll_ask_or_write(index, &path) && !path.exists());
    app.roll_act(index, Act::SaveAnyway);
    assert!(path.exists() && app.docs[index].name() == "a.mid");
    let read = MidiSong::open(&path).unwrap();
    assert_eq!(read.tracks[t].setup.instrument, Instrument::Song);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_midi_file_opens_in_its_preview_and_then_in_the_roll() {
    let dir = folder("midi");
    let path = dir.join("tune.mid");
    let mut song = MidiSong::new();
    song.save(&path).unwrap();
    let (mut app, ctx) = app_with("");
    assert!(app.open_path(&path));
    draw(&mut app, &ctx, vec![]);
    assert!(!app.roll_front() && app.can(Command::EditInRoll));
    command(&mut app, &ctx, Command::EditInRoll);
    assert!(app.roll_front() && app.docs[app.active].path.as_deref() == Some(path.as_path()));
    assert!(!app.can(Command::EditInRoll), "it's there already");
    a_note(&mut app);
    assert!(app.docs[app.active].is_modified());
    let original = std::fs::read(&path).unwrap();
    assert!(app.roll_save(app.active) && std::fs::read(&path).unwrap() != original);
    let reopened = app.reopened(app.active, &path).unwrap();
    assert!(reopened.roll.is_some());
    std::fs::write(dir.join("not.limsong"), [0xFF, 0, 1, 2]).unwrap();
    assert!(!app.open_path(&dir.join("not.limsong")), "a file that isn't a song says so");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn changes_are_asked_about_before_it_closes() {
    let (mut app, ctx) = app_with("");
    command(&mut app, &ctx, Command::NewMidiSong);
    a_note(&mut app);
    command(&mut app, &ctx, Command::CloseTab);
    draw(&mut app, &ctx, vec![]);
    // A test's answer to every question is Cancel.
    assert!(app.docs.iter().any(|d| d.roll.is_some()), "it's still there");
}

#[test]
fn the_songs_own_playing_is_music_and_the_keyboard_is_not() {
    let (mut app, ctx) = app_with("");
    command(&mut app, &ctx, Command::NewMidiSong);
    a_note(&mut app);
    draw(&mut app, &ctx, vec![]);
    app.roll_tab().unwrap().press(crate::synth::Held::Mouse, 60, 100);
    assert!(app.sounds_heard_for_test().is_empty(), "an instrument plays along with anything");
    app.roll_tab().unwrap().play();
    assert_eq!(app.sounds_heard_for_test(), [Kind::PianoRoll]);
    app.silence(Kind::PianoRoll);
    assert!(app.sounds_heard_for_test().is_empty() && !app.roll_tab().unwrap().is_playing());
    // Behind another tab it has nothing.
    app.roll_tab().unwrap().play();
    draw(&mut app, &ctx, vec![]);
    assert!(app.roll_tab().unwrap().playing.is_holding());
    command(&mut app, &ctx, Command::New);
    draw(&mut app, &ctx, vec![]);
    draw(&mut app, &ctx, vec![]);
    assert!(app.docs.iter().filter_map(|d| d.roll.as_ref()).all(|t| !t.playing.is_holding() && !t.is_playing()));
}
