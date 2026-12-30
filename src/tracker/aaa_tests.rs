//! Songs for the AAA Amiga: what's saved comes back, and the replayer on the emulated chips sounds as the tracker's own
//! player does and takes no longer than is said of it.

use super::aaa::{Clock, Packed, Setup, Writer, files, notes_of, pack, rate_of};
use super::convert::{Convert, convert};
use super::doc::{Module, Slot, Step, Target};
use super::play::Player;
use limoniter_amiga::aaa::machine::Machine;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Eight tracks of made sounds: long, looped, back and forth and struck once, of 8 and 16 bits, sliding and fading.
fn made(tempo: u8) -> Module {
    let mut m = Module::new(Target::Aaa);
    let wave = |length: usize, each: f64, fall: f64| -> Vec<i16> {
        (0..length).map(|n| ((n as f64 * std::f64::consts::TAU / each).sin() * 24_000.0 * (-(n as f64) * fall).exp()) as i16).collect()
    };
    let slot = |data: Vec<i16>, wide: bool, kind: u8, start: usize, len: usize, rate: u32| {
        let data = if wide { data } else { data.into_iter().map(|v| v & !0xFF).collect() };
        let mut slot = Slot { data, wide, volume: 64, kind, loop_start: start, loop_len: len, ..Slot::empty() };
        slot.set_rate(rate);
        slot
    };
    m.put_slot(1, slot(wave(8_000, 32.0, 0.0006), true, 0, 0, 0, 22_050));
    m.put_slot(2, slot(wave(4_096, 64.0, 0.0), false, 1, 1_024, 3_072, 16_000));
    m.put_slot(3, slot(wave(2_001, 40.0, 0.0), true, 2, 1_001, 1_000, 11_025));
    m.put_slot(4, slot(wave(9_000, 24.0, 0.0004), false, 0, 0, 0, 12_345));
    m.put_slot(5, slot(wave(90_000, 50.0, 0.00002), true, 0, 0, 0, 32_000));
    m.tempo = tempo;
    m.speed = 6;
    let channels = m.channels();
    let rows = m.patterns[0].rows;
    for row in 0..rows {
        for track in 0..channels {
            let step = &mut m.patterns[0].steps[row * channels + track];
            if (row + track * 3) % 16 == 0 {
                *step = Step { note: 37 + ((row / 4 + track * 5) % 24) as u8, sample: 1 + ((row / 16 + track) % 5) as u8, ..Step::default() };
            } else if track == 1 {
                (step.effect, step.param) = (4, 0x45);
            } else if track == 2 && row % 16 > 10 {
                (step.effect, step.param) = (1, 3);
            } else if track == 3 && row % 16 > 8 {
                (step.effect, step.param) = (10, 4);
            } else if track == 4 && row % 32 == 20 {
                step.note = super::doc::KEY_OFF;
            }
        }
    }
    (m.patterns[0].steps[8 * channels].effect, m.patterns[0].steps[8 * channels].param) = (14, 0x85);
    m
}

fn packed(m: &Module) -> (super::Song, Packed) {
    let song = m.to_song().unwrap();
    let packed = pack(&song, Clock::Pal, Writer::Processor).unwrap();
    (song, packed)
}

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The exported program, or another in its place, on the emulated machine.
pub(crate) fn machine(name: &str, packed: &Packed, source: Option<&str>, a5000: bool) -> Machine {
    let folder = Folder(std::env::temp_dir().join(format!("limoniter-aaa-{}-{name}", std::process::id())));
    std::fs::create_dir_all(&folder.0).unwrap();
    for (file, bytes) in files(packed, "song", Clock::Pal, true) {
        std::fs::write(folder.0.join(file), bytes).unwrap();
    }
    let path = folder.0.join("song.s");
    if let Some(source) = source {
        std::fs::write(&path, source).unwrap();
    }
    let program = crate::cli_assemble::assemble(&path, &std::fs::read_to_string(&path).unwrap()).unwrap_or_else(|problems| panic!("{problems:?}"));
    crate::aaa_manual::tests::start_program(name, &program, a5000)
}

const RATE: f64 = 11_025.0;

/// What the machine plays, both sides, at 11,025 a second.
pub(crate) fn heard(machine: &mut Machine, seconds: f64) -> Vec<[f32; 2]> {
    let mut out = Vec::new();
    let (mut at, mut sum, mut count) = (0.0, [0.0f64; 2], 0.0);
    machine.hardware.sound = Some(Vec::new());
    while (out.len() as f64) < seconds * RATE {
        machine.frame();
        for pair in machine.hardware.sound.as_mut().unwrap().drain(..) {
            (0..2).for_each(|side| sum[side] += f64::from(pair[side]) / 16_384.0);
            count += 1.0;
            at += RATE / Clock::Pal.hertz();
            if at >= 1.0 {
                at -= 1.0;
                out.push(sum.map(|sum| (sum / count) as f32));
                (sum, count) = ([0.0; 2], 0.0);
            }
        }
    }
    out
}

pub(crate) fn meant(song: &super::Song, seconds: f64) -> Vec<[f32; 2]> {
    let mut player = Player::new(Arc::new(song.clone()), 44_100);
    let mut out = vec![0.0; (seconds * 44_100.0) as usize * 2];
    player.render(&mut out);
    out.as_chunks::<8>().0.iter().map(|part| [0, 1].map(|side| part.iter().skip(side).step_by(2).sum::<f32>() / 4.0)).collect()
}

/// How alike two sounds are, from -1 to 1, and how loud the first is beside the second.
fn alike(a: &[[f32; 2]], b: &[[f32; 2]]) -> (f64, f64) {
    let dot = |a: &[[f32; 2]], b: &[[f32; 2]]| a.as_flattened().iter().zip(b.as_flattened()).map(|(a, b)| f64::from(a * b)).sum::<f64>();
    let (aa, bb) = (dot(a, a), dot(b, b));
    (dot(a, b) / (aa * bb).sqrt().max(1e-9), (aa / bb.max(1e-9)).sqrt())
}

/// Each quarter of a second against the player's: the machine starts a little late, and
/// its frames aren't quite 60 to the second.
pub(crate) fn compare(name: &str, heard: &[[f32; 2]], meant: &[[f32; 2]]) -> (f64, f64) {
    let part = (RATE / 4.0) as usize;
    if let Some(folder) = std::env::var_os("LIMONITER_AAA_SOUNDS") {
        for (which, sound) in [("heard", heard), ("meant", meant)] {
            let bytes: Vec<u8> = sound.as_flattened().iter().flat_map(|v| v.to_le_bytes()).collect();
            std::fs::write(Path::new(&folder).join(format!("{name}-{which}.f32")), bytes).unwrap();
        }
    }
    let first = &meant[..part * 12];
    let late = (0..part * 2).max_by(|&a, &b| alike(&heard[a..a + first.len()], first).0.total_cmp(&alike(&heard[b..b + first.len()], first).0)).unwrap();
    let mut found = Vec::new();
    for (n, want) in meant.chunks_exact(part).enumerate() {
        let from = late + n * part;
        if from + part + 150 > heard.len() || alike(want, want).1.is_nan() || want.as_flattened().iter().all(|v| v.abs() < 0.003) {
            continue;
        }
        found.push((from.saturating_sub(150)..from + 150).map(|from| alike(&heard[from..from + part], want)).max_by(|a, b| a.0.total_cmp(&b.0)).unwrap());
    }
    assert!(found.len() > 4, "{name}: there's something to hear");
    let loud = found.iter().map(|f| f.1).sum::<f64>() / found.len() as f64;
    let mut all: Vec<f64> = found.iter().map(|f| f.0).collect();
    println!("{name}: {late} late, loudness {loud:.3}, {}", all.iter().map(|a| format!("{a:.2}")).collect::<Vec<_>>().join(" "));
    all.sort_by(f64::total_cmp);
    (all[all.len() / 2], loud)
}

/// How alike each quarter of a second's spectrum is, which a pitch that's a hair away for some seconds leaves alone
/// where it shifts one wave against the other: the middle one of them all.
pub(crate) fn same_colour(name: &str, heard: &[[f32; 2]], meant: &[[f32; 2]]) -> f64 {
    let part = (RATE / 4.0) as usize;
    let first = &meant[..part * 2];
    let late = (0..part * 2).max_by(|&a, &b| alike(&heard[a..a + first.len()], first).0.total_cmp(&alike(&heard[b..b + first.len()], first).0)).unwrap();
    let spectrum = |sound: &[[f32; 2]], side: usize| -> Vec<f64> {
        // Every other bin up to 4,000 Hz: Goertzel's way, with a window.
        (4..part * 4 / 11).step_by(2).map(|bin| {
            let turn = 2.0 * (std::f64::consts::TAU * bin as f64 / part as f64).cos();
            let (mut a, mut b) = (0.0, 0.0);
            for (n, pair) in sound.iter().enumerate() {
                let window = 0.5 - 0.5 * (std::f64::consts::TAU * n as f64 / part as f64).cos();
                (a, b) = (f64::from(pair[side]) * window + turn * a - b, a);
            }
            (a * a + b * b - turn * a * b).max(0.0).sqrt()
        }).collect()
    };
    let mut all = Vec::new();
    for (n, want) in meant.chunks_exact(part).enumerate() {
        let Some(got) = heard.get(late + n * part..late + (n + 1) * part) else { break };
        if want.as_flattened().iter().all(|v| v.abs() < 0.003) {
            continue;
        }
        let (mut dot, mut one, mut other) = (0.0, 0.0, 0.0);
        for side in 0..2 {
            for (a, b) in spectrum(got, side).into_iter().zip(spectrum(want, side)) {
                (dot, one, other) = (dot + a * b, one + a * a, other + b * b);
            }
        }
        all.push(dot / (one * other).sqrt().max(1e-9));
    }
    println!("{name}, by colour: {}", all.iter().map(|a| format!("{a:.2}")).collect::<Vec<_>>().join(" "));
    all.sort_by(f64::total_cmp);
    all[all.len() / 2]
}

#[test]
fn a_song_comes_back_as_it_was_saved() {
    let mut m = made(125);
    let setup = m.aaa.as_mut().unwrap();
    setup.put_on(0, 5);
    (setup.tracks[2].left, setup.tracks[3].volume, setup.divide) = (true, 40, 2);
    let bytes = m.to_bytes();
    let (back, said) = Module::open(&bytes, "song.a8m").unwrap();
    assert_eq!((back.target, said), (Target::Aaa, None));
    assert_eq!((&back.aaa, back.to_bytes()), (&m.aaa, bytes.clone()));
    assert_eq!((back.aaa.as_ref().unwrap().tracks[0].channel, back.aaa.as_ref().unwrap().tracks[5].channel), (5, 0));
    assert_eq!(back.slot(4).unwrap().rate(), 12_345);
    // The player has the same of it, and the mark.
    let song = m.to_song().unwrap();
    assert_eq!((&song.aaa, song.samples[3].base_rate), (&m.aaa, 12_345.0));
    // Without the block it's an .xm like any other, of the nearest rates.
    let at = bytes.windows(8).position(|w| w == b"LimAAA8\x1A").unwrap();
    let plain = Module::open(&bytes[..at], "song.xm").unwrap().0;
    assert_eq!(plain.target, Target::Pc(8));
    assert!(plain.slot(4).unwrap().rate().abs_diff(12_345) < 5);
}

#[test]
fn rates_are_notes_and_back() {
    assert_eq!((rate_of(0, 0), notes_of(8363)), (8363, (0, 0)));
    for rate in [1_000, 8_000, 11_025, 22_050, 44_100, 48_000] {
        let (relative, fine) = notes_of(rate);
        assert!((f64::from(rate_of(relative, fine)) / f64::from(rate) - 1.0).abs() < 0.0005, "{rate}");
    }
    // A block that has two tracks on a channel isn't believed.
    let mut setup = Setup::default();
    setup.tracks[1].channel = 0;
    assert_eq!(Setup::read(&setup.to_bytes(&[], &[])).unwrap().setup.tracks[1].channel, 1);
}

#[test]
fn the_chips_play_what_the_tracker_does() {
    // Two at a time: by the timer, and by the frames.
    std::thread::scope(|scope| {
        for (name, tempo) in [("timer", 125), ("frames", 150)] {
            scope.spawn(move || {
                let (song, packed) = packed(&made(tempo));
                assert_eq!(packed.frames_a_second, Some(f64::from(tempo) * 0.4));
                let heard = heard(&mut machine(name, &packed, None, false), 9.0);
                let (like, loud) = compare(name, &heard, &meant(&song, 8.0));
                assert!(like > 0.93 && (0.93..1.07).contains(&loud), "{name}: {like:.3}, {loud:.3} as loud");
            });
        }
    });
}

/// A program that keeps where the beam was before and after each tick.
fn measuring(tick: &str, volume: u32) -> String {
    format!("LEAVE\tequ\t1\n\tinclude\t\"aaa.i\"\n\tinclude\t\"start.i\"\nInit:\tlea\tSong,a0\n\tlea\tSamples,a1\n\tbsr\tLT_Init\n\tmoveq\t#0,d0\n\tbsr\tLT_Play\n\
        \tmove.w\t#{volume},d0\n\tbsr\tLT_Volume\n\tlea\tList,a0\n\tmove.w\t#HIRES|ENBPLCN3,d0\n\tmove.w\t#CLOCK28,d1\n\tbsr\tTop\n\tCEND\n\tmove.l\t#List,COP1LCX(a5)\n\trts\n\
        Frame:\tmove.l\tVHPOSRX(a5),d2\n\tbsr\t{tick}\n\tmove.l\tVHPOSRX(a5),d3\n\tlea\t$07C00100,a0\n\tmove.l\td2,(a0)+\n\tmove.l\td3,(a0)\n\trts\n\
        Nothing: rts\nLeave:\trts\n\tinclude\t\"replay.i\"\n\tSECTION\tsong,DATA\n\tCNOP\t0,4\nSong:\tincbin\t\"song.lta\"\n\
        \tSECTION\tsamples,DATA_C\n\tCNOP\t0,4\nSamples:\tincbin\t\"song.smp\"\n\tSECTION\tlist,BSS_C\nList:\tds.l\t64\n")
}

/// The lines each tick takes on the 31 kHz screen, average and worst, with the time to measure it taken off.
fn lines(name: &str, packed: &Packed, tick: &str, volume: u32, a5000: bool) -> (f64, f64) {
    let mut machine = machine(name, packed, Some(&measuring(tick, volume)), a5000);
    let mut took = Vec::new();
    for frame in 0..packed.ticks.min(1_500) + 10 {
        machine.frame();
        let [from, to] = [0x07C0_0100, 0x07C0_0104].map(|at| machine.hardware.peek(at)).map(|at| f64::from(at >> 16) + f64::from(at & 0xFFFF) / 910.0);
        if frame > 10 {
            took.push(to - from);
        }
    }
    (took.iter().sum::<f64>() / took.len() as f64, took.iter().copied().fold(0.0, f64::max))
}

#[test]
fn a_tick_takes_no_longer_than_the_manual_says() {
    let (_, packed) = packed(&made(150));
    let measured: Vec<(f64, f64)> = std::thread::scope(|scope| {
        let packed = &packed;
        let all: Vec<_> = [("nothing", "Nothing", 256, false), ("tick", "LT_Tick", 256, false), ("quieter", "LT_Tick", 128, false)]
            .map(|(name, tick, volume, a5000)| scope.spawn(move || lines(name, packed, tick, volume, a5000))).into_iter().collect();
        all.into_iter().map(|one| one.join().unwrap()).collect()
    });
    println!("made: {} ticks, {} lists, at most {} writes and {:.1} on average; lines average and worst: nothing, tick, quieter {measured:.2?}", packed.ticks, packed.lists, packed.most, packed.average);
    let [nothing, tick, quieter] = measured[..] else { unreachable!() };
    assert!(tick.0 > nothing.0 && tick.1 - nothing.0 < 1.5, "a tick's worst");
    assert!(tick.0 - nothing.0 < 0.3, "a tick's average");
    assert!(quieter.0 > tick.0 && quieter.1 < 3.0);
}

#[test]
fn the_copper_plays_it_the_same_and_it_can_be_turned_down() {
    let song = made(150).to_song().unwrap();
    let copper = pack(&song, Clock::Pal, Writer::Copper).unwrap();
    let packed = pack(&song, Clock::Pal, Writer::Processor).unwrap();
    std::thread::scope(|scope| {
        for (name, packed, source, volume) in [("copper", &copper, None, 1.0), ("half", &packed, Some(measuring("LT_Tick", 128)), 0.5)] {
            let song = &song;
            scope.spawn(move || {
                let heard = heard(&mut machine(name, packed, source.as_deref(), false), 5.0);
                let (like, loud) = compare(name, &heard, &meant(song, 4.0));
                assert!(like > 0.93 && (0.93..1.07).contains(&(loud / volume)), "{name}: {like:.3}, {loud:.3} as loud");
            });
        }
    });
}

/// Real modules, if they're there: their sound and their cost. Every one with eight channels or fewer.
#[test]
#[ignore = "takes a minute, and prints what it measures"]
fn real_modules_on_the_chips() {
    let folder = Path::new("/mnt/h/Limoniter/testmedia/trackers");
    let Ok(all) = std::fs::read_dir(folder) else { return };
    let mut songs: Vec<(String, Module)> = all.flatten().filter_map(|file| {
        let name = file.file_name().to_string_lossy().into_owned();
        let (module, _) = Module::open(&std::fs::read(file.path()).ok()?, &name).ok()?;
        (module.channels() <= 8).then_some((name, module))
    }).collect();
    songs.sort_by(|a, b| a.0.cmp(&b.0));
    for part in songs.chunks(4) {
        std::thread::scope(|scope| {
            for (name, module) in part {
                scope.spawn(move || {
                    let module = convert(module, Target::Aaa, &Convert { restore: false, ..Convert::default() }).module;
                    let (song, packed) = packed(&module);
                    println!("{name}: {} ticks, {} lists, {} bytes and {} of samples, at most {} writes, {:.1} on average", packed.ticks, packed.lists, packed.song.len(), packed.samples.len(), packed.most, packed.average);
                    if packed.samples.len() > 3_900_000 || packed.song.len() > 2_500_000 {
                        println!("{name}: too long for the machine");
                        return;
                    }
                    println!("{name}: lines {:.2?}", lines(&format!("{name}-lines"), &packed, "LT_Tick", 256, false));
                    let heard = heard(&mut machine(&format!("{name}-heard"), &packed, None, false), 21.0);
                    compare(name, &heard, &meant(&song, 20.0));
                });
            }
        });
    }
}
