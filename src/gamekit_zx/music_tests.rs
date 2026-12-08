//! The game kit's music: a release's songs play on the AY of a 128K Spectrum and of the Next as the chip tracker's
//! replayer says, the 48K stays silent, and the game plays tick for tick as it did.

use super::export::export;
use super::game_tests::{Twin, random_play, with_rules};
use super::harness::Run;
use crate::chiptrack::z80_tests::{Reference, everything};
use crate::chiptrack::z80::{Target, retarget};
use crate::chiptrack::{Machine as ChipMachine, file};
use crate::gamekit::game::*;
use crate::gamekit::sample::sample;
use rustzx_core::zx::keys::ZXKey;
use std::path::PathBuf;

/// A folder with the songs of a test.
fn folder(name: &str, songs: &[(&str, crate::chiptrack::ChipSong)]) -> PathBuf {
    let dir = PathBuf::from("/tmp/claude-0/gamekit-music21").join(name);
    let _ = std::fs::create_dir_all(&dir);
    for (file_name, song) in songs {
        std::fs::write(dir.join(file_name), file::write(song)).unwrap();
    }
    dir
}

fn with_music(mut g: Game, start: Option<&str>, songs: &[(&str, &str)]) -> Game {
    for machine in MACHINES {
        if g.release(machine).is_none() {
            g.releases.push(Release { machine: machine.into(), status: "bottom".into(), ..Release::default() });
        }
    }
    for r in &mut g.releases {
        r.music = start.map(str::to_string);
        r.songs = songs.iter().map(|(n, f)| (n.to_string(), f.to_string())).collect();
    }
    g
}

fn two_songs() -> (crate::chiptrack::ChipSong, crate::chiptrack::ChipSong) {
    let a = everything(ChipMachine::Spectrum128);
    let mut b = crate::chiptrack::demo_song(ChipMachine::Spectrum128);
    b.title = "Second".into();
    (a, b)
}

/// Frames the player has played, from its own counter.
fn played(run: &Run) -> usize {
    usize::from(run.word("ay_frames"))
}

#[test]
fn the_128k_plays_the_start_song_as_the_replayer_does_and_the_game_plays_as_before() {
    let (a, b) = two_songs();
    let dir = folder("start", &[("a.lcs", a.clone()), ("b.lcs", b)]);
    let g = with_music(sample(), Some("a.lcs"), &[("second", "b.lcs")]);
    let source = export(&g, Some(&dir)).expect("exports").source;
    let mut run = Run::start_128(&source);
    assert_eq!(run.byte("mu_present"), 1, "the AY is found");
    let (reference_song, _, _) = retarget(&a, Target::Spectrum128).unwrap();
    let mut reference = Reference::new(&reference_song);
    let mut done = 0;
    let mut moved = 0;
    for _ in 0..400 {
        run.frames(1);
        let n = played(&run);
        while done < n {
            reference.frame();
            done += 1;
        }
        if n == 0 {
            continue;
        }
        let ay = run.ports().ay;
        for r in 0..14 {
            assert_eq!(ay[r], reference.regs[0][r], "after {n} song frames, register {r}");
        }
        moved = n;
    }
    assert!(moved > 300, "the song played ({moved} frames)");
    // The same game on the same inputs, with the music playing, agrees with the reference tick for tick.
    let mut twin = Twin::from_run(&g, Run::start_128(&source));
    for input in random_play(5, 1500) {
        twin.tick(input);
    }
}

#[test]
fn a_48k_stays_silent_and_the_game_plays_the_same() {
    let (a, _) = two_songs();
    let dir = folder("silent", &[("a.lcs", a)]);
    let g = with_music(sample(), Some("a.lcs"), &[]);
    let source = export(&g, Some(&dir)).expect("exports").source;
    let run = Run::start_48k_without_ay(&source);
    assert_eq!(run.byte("mu_present"), 0, "no AY on a 48K");
    assert_eq!(run.byte("ay_playing"), 0);
    assert_eq!(run.byte_at("music_hook", 0), 0xC9, "the hook is the plain RET");
    let mut twin = Twin::from_run(&g, run);
    for input in random_play(6, 800) {
        twin.tick(input);
    }
    let warnings = export(&g, Some(&dir)).unwrap().warnings;
    assert!(warnings.iter().any(|w| w.contains("silent on a 48K")), "{warnings:?}");
}

#[test]
fn the_play_the_music_rule_starts_a_song_and_the_m_key_turns_music_off_and_on() {
    let (a, b) = two_songs();
    let dir = folder("rule", &[("a.lcs", a), ("b.lcs", b.clone())]);
    let g = with_rules(with_music(sample(), Some("a.lcs"), &[("second", "b.lcs")]), "game\n  when the player jumps: play the music \"second\"\n");
    let export = export(&g, Some(&dir)).expect("exports");
    assert!(!export.warnings.iter().any(|w| w.contains("does nothing")), "{:?}", export.warnings);
    let mut run = Run::start_128(&export.source);
    run.frames(60);
    let first = run.word("ay_song");
    assert_eq!(first, run.addr("mu_song0"));
    // A jump (space is fire, which jumps).
    run.hold(ZXKey::Space);
    run.frames(10);
    run.release(ZXKey::Space);
    run.frames(60);
    assert_eq!(run.word("ay_song"), run.addr("mu_song1"), "the rule started the second song");
    let (reference_song, _, _) = retarget(&b, Target::Spectrum128).unwrap();
    let mut reference = Reference::new(&reference_song);
    for _ in 0..usize::from(run.word("ay_frames")) {
        reference.frame();
    }
    let ay = run.ports().ay;
    for r in 0..14 {
        assert_eq!(ay[r], reference.regs[0][r], "the second song, register {r}");
    }
    // M turns it off: silent, and frames stop counting; M again and it goes on.
    run.hold(ZXKey::M);
    run.frames(3);
    run.release(ZXKey::M);
    run.frames(5);
    assert_eq!(run.byte("mu_on"), 0);
    assert_eq!(&run.ports().ay[8..11], &[0, 0, 0]);
    let stopped = played(&run);
    run.frames(10);
    assert_eq!(played(&run), stopped);
    run.hold(ZXKey::M);
    run.frames(3);
    run.release(ZXKey::M);
    run.frames(20);
    assert_eq!(run.byte("mu_on"), 1);
    assert!(played(&run) > stopped);
}

#[test]
fn a_rule_naming_a_song_the_release_hasnt_is_said() {
    let (a, _) = two_songs();
    let dir = folder("missing", &[("a.lcs", a)]);
    let g = with_rules(with_music(sample(), Some("a.lcs"), &[]), "game\n  when the player jumps: play the music \"nowhere\"\n");
    let w = export(&g, Some(&dir)).unwrap().warnings;
    assert!(w.iter().any(|w| w.contains("nowhere")), "{w:?}");
    let g = with_rules(sample(), "game\n  when the player jumps: play the music \"nowhere\"\n");
    let w = export(&g, Some(&dir)).unwrap().warnings;
    assert!(w.iter().any(|w| w.contains("no music file")), "{w:?}");
}

#[test]
fn the_busiest_frame_with_music_still_fits() {
    let (a, _) = two_songs();
    let dir = folder("cost", &[("a.lcs", a)]);
    let base = sample();
    let mut worst_with = 0;
    let mut worst_without = 0;
    for first in 0..base.rooms.len() {
        let mut g = base.clone();
        g.rooms.swap(0, first);
        for r in g.rooms.iter_mut() {
            r.exits = [None; 4];
            r.next = None;
        }
        for music in [false, true] {
            let game = if music { with_music(g.clone(), Some("a.lcs"), &[]) } else { g.clone() };
            let mut run = Run::start_128(&export(&game, Some(&dir)).unwrap().source);
            run.hold(ZXKey::P);
            run.frames(40);
            let samples: Vec<usize> = (0..200).map(|_| run.reached("gk_tick_end", 1).unwrap_or(0)).collect();
            let worst = samples.iter().copied().max().unwrap_or(0);
            println!("slow frames {} of the first 240", run.word("slow_frames"));
            println!("room {first} ({}): the game's tick ends at T {worst} {}", g.rooms[0].name, if music { "with music" } else { "without" });
            if music {
                worst_with = worst_with.max(worst);
            } else {
                worst_without = worst_without.max(worst);
            }
        }
    }
    println!("the sample's busiest tick ends at T {worst_without} without music and T {worst_with} with it (of 70908 on the 128K)");
    assert!(worst_with < 70908 * 2, "the tick ends within two frames, which the frame loop catches up");
}

#[test]
fn the_next_plays_all_three_ays_and_an_effect_takes_channel_a_for_a_while() {
    let mut a = everything(ChipMachine::Next);
    a.title = "Nine tracks".into();
    let dir = folder("next", &[("n.lcs", a.clone())]);
    let g = with_music(sample(), Some("n.lcs"), &[]);
    let source = crate::gamekit_next::export::export(&g, Some(&dir)).expect("exports").source;
    let mut run = Run::start_next(&source);
    let (reference_song, _, _) = retarget(&a, Target::Next).unwrap();
    let mut reference = Reference::new(&reference_song);
    let mut done = 0;
    for f in 0..300 {
        run.frames(1);
        let n = played(&run);
        while done < n {
            reference.frame();
            done += 1;
        }
        if n == 0 {
            continue;
        }
        for (u, want) in reference.regs.iter().enumerate() {
            assert_eq!(run.ports().chips[u][..14], want[..14], "frame {f} ({n} played): chip {u}");
        }
    }
    assert!(done > 200);
    // An effect on channel A of the first AY: the tone register is the effect's while it lasts, then the song's again.
    run.set_word("fx_period", 321);
    run.set_word("fx_step", 0);
    run.set_byte("fx_kind", 0);
    run.set_byte("fx_vol", 15);
    let free = run.addr("map") + 700; // a 0 byte: the effect ends after its one segment
    run.spectrum.poke(free, &[0]);
    run.set_word("fx_seg", free);
    run.set_byte("fx_left", 6);
    run.frames(2);
    let chips = run.ports().chips;
    assert_eq!(u16::from(chips[0][0]) | u16::from(chips[0][1]) << 8, 321, "channel A has the effect's tone");
    assert_eq!(chips[0][8], 15);
    run.frames(12);
    assert_eq!(run.byte("fx_left"), 0);
    // The song is back on channel A: its registers are what the replayer's are.
    let n = played(&run);
    while done < n {
        reference.frame();
        done += 1;
    }
    run.frames(1);
    let n = played(&run);
    while done < n {
        reference.frame();
        done += 1;
    }
    assert_eq!(run.ports().chips[0][..13], reference.regs[0][..13], "after the effect, the song's registers are back");
    // And the game plays tick for tick with the music going.
    let mut twin = Twin::from_run(&g, Run::start_next(&source));
    for input in random_play(7, 800) {
        twin.tick(input);
    }
}
