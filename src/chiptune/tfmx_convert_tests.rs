//! TFMX songs made into ones to edit: what a macro comes to, and how near whole songs are to TFMX's own player.

use super::super::tests::{ONE_STEP, made};
use super::*;
use crate::tracker::play::ticks::{self, Sound};

fn file(pattern: &str, program: &str) -> Arc<TfmxFile> {
    let (music, samples) = made(ONE_STEP, pattern, program, false);
    Arc::new(TfmxFile::read(&joined(&music, &samples)).unwrap())
}

#[test]
fn a_macro_is_a_program() {
    let one = |text: &str| made_from(&file("f4000000", text), 0, 24, 10, 0.02).unwrap();
    // Struck once from its beginning to the end of what's played, then faded.
    let plain = one("00000000 02000010 03000020 0d000014 08fa0000 01000000 04000000 19000000 04000005 0f040100 07000000");
    assert_eq!(plain.program, [Do::Volume(50), Do::Note(-600), Do::From(0), Do::Wait(7), Do::Fade { to: 0, ticks: 26 }]);
    assert_eq!((plain.from, plain.to, plain.loudest, plain.silence), (16, 80, 50, false));
    // On to the part that goes round, which sweeps, held till the key goes up.
    let held = one("00000000 02000000 03000020 0e000040 08000000 01000000 04000000 18000020 11040004 14000000 0f010100 07000000");
    assert_eq!(held.program, [Do::Volume(64), Do::Note(0), Do::Part { start: 0, length: 64 }, Do::Wait(1), Do::Loop { start: 36, length: 32 }, Do::Move { by: 4, ticks: 4 }, Do::Hold(0), Do::Fade { to: 0, ticks: 128 }]);
    // Going round the same is a step to repeat, from the first round that nothing's struck in; changing each time, it's
    // written out. An added note waits for a tick, so the first is heard as the chip's DMA begins.
    let chord = one("00010000 02000000 03000020 0d000000 08000000 01000000 08040000 08070000 08000000 05000006 07000000");
    assert_eq!(chord.program[2..], [Do::Note(400), Do::Part { start: 0, length: 64 }, Do::Wait(1), Do::Note(700), Do::Wait(1), Do::Note(0), Do::Wait(1), Do::Note(400), Do::Wait(1), Do::Note(700), Do::Wait(1), Do::Note(0), Do::Wait(1), Do::Repeat { to: 9, times: 0 }]);
    let grows = one("00000000 02000000 03000008 0d000000 08000000 01000000 04000000 12000004 05020006 07000000");
    assert_eq!(grows.program.iter().filter(|step| matches!(step, Do::Loop { .. })).count(), 3);
    assert!(made_from(&file("f4000000", "00000000 07000000"), 0, 24, 10, 0.02).is_none());
}

#[test]
fn a_song_has_its_rows_and_its_notes() {
    // A note, two rows on another a semitone up and quieter, then a slide to it from there, and the end.
    let file = file("9800f001 1900a000 f3010000 dd018020 f3010000 f0000000", "00000000 02000000 03000020 0d000004 08000000 01000000 07000000");
    let (m, report) = module(&file, 0).unwrap();
    assert!(report.is_empty(), "{report:?}");
    assert_eq!((m.target, m.length, m.restart, m.patterns[0].rows, m.speed), (Target::Aaa, 1, 0, 6, 1));
    let rows: Vec<(u8, u8, u8, u8, u8)> = m.patterns[0].steps.iter().step_by(8).map(|s| (s.note, s.sample, s.volume, s.effect, s.param)).collect();
    assert_eq!((rows[0], rows[2]), ((49, 1, 0x50, 0, 0), (50, 1, 0x10 + 44, 0, 0)));
    assert_eq!((rows[4].0, rows[4].1, rows[4].3), (54, 0, 3));
    assert_eq!(m.instruments[0].samples[0].data.len(), 64);
}

/// The exact song on the emulated chips, beside TFMX's own player: one here, and others if there's a list.
#[test]
fn an_exact_song_sounds_the_same_on_the_chips() {
    use crate::tracker::aaa_tests::{compare, heard, machine};
    // Notes going round a part of the samples that isn't whole longwords, and one that begins between two.
    let (music, samples) = made(ONE_STEP, "9800f002 f3300000 9c00a002 f3300000 9500c002 f3300000 9f008002 f3300000 9800f001 f0000000", "00000000 02000006 0300000b 0d000010 08000000 01000000 04000003 0f020110 0c0a0008 07000000", false);
    let mut songs = vec![("made".to_string(), joined(&music, &samples), 0, 3.0)];
    if let Some(list) = std::env::var_os("LIMONITER_TFMX").filter(|list| !list.is_empty()) {
        for line in std::fs::read_to_string(list).unwrap().lines() {
            let [music, samples, song, ..] = line.split('|').collect::<Vec<_>>()[..] else { panic!("{line}") };
            let read = |path: &str| crate::amiga_crunch::contents(&std::fs::read(path).unwrap()).into_owned();
            let whole = joined(&read(music), &read(samples));
            let place = super::super::tests::place_of(&TfmxFile::read(&whole).unwrap(), song);
            songs.push((std::path::Path::new(music).file_name().unwrap().to_string_lossy().replace(' ', "_"), whole, place, 12.0));
        }
    }
    for part in songs.chunks(4) {
        std::thread::scope(|scope| {
            for (name, whole, song, seconds) in part {
                scope.spawn(move || {
                    let file = Arc::new(TfmxFile::read(whole).unwrap());
                    let packed = exact(&file, *song, aaa::Writer::Processor).unwrap();
                    println!("{name}: {} ticks, {} lists, {} KB and {} KB of samples, at most {} writes, {:.1} on average", packed.ticks, packed.lists, packed.song.len() / 1024, packed.samples.len() / 1024, packed.most, packed.average);
                    let sound = heard(&mut machine(&format!("tfmx-{name}"), &packed, None, false), seconds + 1.0);
                    let mut player = crate::chiptune::open(whole, "").unwrap().player(*song, 44_100, Default::default()).unwrap();
                    let mut meant = vec![0f32; (seconds * 44_100.0) as usize * 2];
                    player.render(&mut meant);
                    let meant: Vec<[f32; 2]> = meant.as_chunks::<8>().0.iter().map(|part| [0, 1].map(|side| part.iter().skip(side).step_by(2).sum::<f32>() / 4.0)).collect();
                    let (like, loud) = compare(name, &sound, &meant);
                    println!("{name}: {like:.3} alike, {loud:.3} as loud");
                    assert!(name != "made" || like > 0.9, "{like}");
                });
            }
        });
    }
}

/// Real songs beside TFMX's own way of playing them: the part of the time that a voice's pitch and volume agree. A list
/// as `tfmx_tests` has, in the file LIMONITER_TFMX names.
#[test]
#[ignore = "needs songs"]
fn songs_beside_their_conversions() {
    let list = std::fs::read_to_string(std::env::var("LIMONITER_TFMX").unwrap()).unwrap();
    for line in list.lines() {
        let [music, samples, song, _, out] = line.split('|').collect::<Vec<_>>()[..] else { panic!("{line}") };
        let read = |path: &str| crate::amiga_crunch::contents(&std::fs::read(path).unwrap()).into_owned();
        let file = Arc::new(TfmxFile::read(&joined(&read(music), &read(samples))).unwrap());
        let song = super::super::tests::place_of(&file, song);
        let name = std::path::Path::new(music).file_name().unwrap().to_string_lossy().into_owned();
        let (m, report) = match module(&file, song) {
            Ok(made) => made,
            Err(why) => {
                println!("{name} {song}: {why}");
                continue;
            }
        };
        let bytes = m.to_bytes();
        std::fs::write(format!("{out}.a8m"), &bytes).unwrap();
        let played = ticks::work_out(&m.to_song().unwrap());
        let mut sequencer = Sequencer::new(file.clone(), song);
        let mut real = Vec::new();
        while real.len() < played.ticks.len() + 8 && sequencer.tick(&mut Vec::new()).is_some() {
            real.push((sequencer.registers(), sequencer.voices.map(|voice| voice.at.map_or(0, |at| at.base))));
        }
        let mut said = String::new();
        for voice in 0..VOICES {
            // It's heard a tick or two after the row it's in.
            let score = |late: usize| {
                let (mut both, mut pitch, mut volume, mut sounding) = (0, 0, 0, 0);
                let mut wrong: HashMap<usize, usize> = HashMap::new();
                for (tick, (registers, macros)) in played.ticks.iter().zip(real.iter().skip(late)) {
                    let (registers, on) = registers[voice];
                    let ours = &tick.tracks[voice];
                    let theirs = on && registers.volume > 0 && registers.words > 2;
                    let mine = matches!(ours.sound, Sound::On | Sound::Struck { .. }) && ours.volume > 0.0;
                    if !theirs || !mine {
                        // One that has come to its end is silence either way.
                        sounding += usize::from(theirs);
                        continue;
                    }
                    sounding += 1;
                    both += 1;
                    let right = (cents(registers.period) - (ours.rate / RATE).log2() * 1_200.0).abs() < 30.0;
                    let loud = (f64::from(ours.volume) * 64.0 - f64::from(registers.volume.min(64))).abs() < 6.0;
                    pitch += usize::from(right);
                    volume += usize::from(loud);
                    if !right || !loud {
                        *wrong.entry(macros[voice]).or_default() += 1;
                    }
                }
                let mut wrong: Vec<_> = wrong.into_iter().collect();
                wrong.sort_by_key(|w| std::cmp::Reverse(w.1));
                (pitch, both, volume, sounding, late, wrong.into_iter().take(2).map(|(base, n)| {
                    let number = (0..128).find(|&number| sequencer.macro_at(number, 0).base == base).unwrap_or(255);
                    format!("{number:02X}x{n}")
                }).collect::<Vec<_>>().join(","))
            };
            let best = (0..5).map(score).max_by_key(|s| s.0 + s.2).unwrap();
            if best.3 > 20 {
                said += &format!(" | {voice}: {}/{}/{} of {} +{} {}", best.0 * 100 / best.1.max(1), best.2 * 100 / best.1.max(1), best.1 * 100 / best.3, best.3, best.4, best.5);
            }
        }
        println!("{name} {song}: {} ticks, theirs {}, {} patterns, {} KB, {report:?}{said}", played.ticks.len(), real.len(), m.patterns.len(), bytes.len() / 1024);
    }
}
