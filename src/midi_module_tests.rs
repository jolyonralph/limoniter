use super::*;
use crate::fm::sounds;
use crate::midi_arrange::Target as To;
use crate::midi_doc::edit::{Edit, NewNote};
use crate::tracker::play::Player;
use crate::tracker::play::notes::to_roll;

fn no_font() -> Fonts {
    let mut fonts = Fonts::default();
    fonts.chosen = || None;
    fonts
}

fn tone(period: f64) -> Arc<Sampled> {
    let mut m = Module::new(Target::Pc(4));
    let mut slot = Slot { data: (0..6400).map(|i| ((f64::from(i) / period * std::f64::consts::TAU).sin() * 20_000.0) as i16).collect(), wide: true, kind: 16, volume: 64, pan: 128, ..Slot::empty() };
    slot.set_loop(false, 3200, 3200);
    slot.set_name("Tone");
    m.put_slot(1, slot);
    Arc::new(Sampled::of_module(&m, 1, "Tone", false).unwrap())
}

/// A song with these tracks, each with its instrument and the keys it plays a crotchet long, one after another.
fn song(tracks: &[(Instrument, &[u8])]) -> MidiSong {
    let mut song = MidiSong::new();
    let first = song.tracks.len();
    for (instrument, keys) in tracks {
        let t = song.add_track(song.tracks.len(), false);
        let channel = song.tracks[t].channel().unwrap();
        let notes: Vec<Edit> = keys.iter().enumerate().map(|(i, key)| Edit::AddNote(t, NewNote { channel, key: *key, velocity: 100, start: i as u64 * 480, length: Some(360), release: 64 })).collect();
        song.edit(&notes).unwrap();
        song.tracks[t].setup.instrument = instrument.clone();
    }
    // The empty ones it came with.
    (1..first).for_each(|_| assert!(song.remove_track(1)));
    song
}

fn options(target: To) -> Options {
    Options { target, ..Options::default() }
}

fn made(song: &MidiSong, options: &Options) -> (Look, Module) {
    let look = Look::new(song, options, &mut no_font(), None);
    let module = look.make("song", &AtomicBool::new(false)).unwrap().unwrap();
    (look, module)
}

fn loud(sound: &[f32]) -> f32 {
    (sound.iter().map(|s| s * s).sum::<f32>() / sound.len() as f32).sqrt()
}

/// Both sides together, as the tracker plays it and as the piano roll does.
fn both(song: &MidiSong, module: &Module, seconds: usize) -> (Vec<f32>, Vec<f32>) {
    let mut player = Player::new(Arc::new(module.to_song().unwrap()), RATE);
    let mut out = vec![0.0; seconds * RATE as usize * 2];
    player.render(&mut out);
    let layout = Layout::new(song);
    let mut parts = studio::parts(&layout.seats, &mut no_font(), None).0;
    for (part, t) in parts.iter_mut().zip(&layout.tracks) {
        (part.level, part.pan) = (song.tracks[*t].setup.level, song.tracks[*t].setup.pan);
    }
    let (left, right) = crate::engine::remote::render(&layout.data(song, &|_| false), parts, RATE);
    let mut own: Vec<f32> = left.iter().zip(&right).map(|(l, r)| l + r).collect();
    own.resize(seconds * RATE as usize, 0.0);
    (out.chunks(2).map(|f| f[0] + f[1]).collect(), own)
}

#[test]
fn each_tracks_own_instrument_is_in_it_as_loud_and_as_high() {
    let bell = sounds::ALL.iter().position(|s| s.name() == "Marimba").unwrap();
    let organ = sounds::ALL.iter().position(|s| s.name() != "Marimba" && s.name().contains("rgan")).unwrap_or(0);
    let fm = |i: usize| Instrument::Fm(Arc::new(FmSound { name: sounds::ALL[i].name().into(), patch: sounds::patches()[i].clone(), rest: Vec::new() }));
    for target in [To::Pc16, To::Amiga4] {
        // One at a time, so that each can be measured, and with the ones before it silent.
        let mut all = song(&[(Instrument::Sampled(tone(32.0)), &[60, 64, 67, 72]), (fm(organ), &[48, 60, 64]), (fm(bell), &[60, 72]), (Instrument::Made(0), &[60, 62])]);
        let (look, whole) = made(&all, &options(target));
        assert_eq!((look.instruments(), whole.target.is_amiga()), (4, target.amiga()));
        assert!(!look.lost.is_empty());
        let mut first = None;
        for t in 1..5 {
            (1..5).for_each(|i| all.tracks[i].mute = i != t);
            let mut one = whole.clone();
            one.patterns[0].steps.iter_mut().filter(|s| usize::from(s.sample) != t).for_each(|s| if s.sample > 0 { *s = Step::default() });
            let (a, b) = both(&all, &one, 2);
            let share = loud(&a[..48_000]) / loud(&b[..48_000]);
            let first = *first.get_or_insert(share);
            assert!((share / first).log2().abs() < 0.5, "{target:?} track {t}: {share} against {first}");
            // As high, in the middle of the first note.
            let pitch = |sound: &[f32]| crate::sound_pitch::detect(&sound[2400..16_000], RATE.into()).unwrap().hz;
            let (x, y) = (pitch(&a), pitch(&b));
            assert!((x / y - 1.0).abs() < 0.01, "{target:?} track {t}: {x} {y}");
        }
    }
}

#[test]
fn levels_pans_and_mutes_are_kept() {
    let mut song = song(&[(Instrument::Sampled(tone(32.0)), &[60]), (Instrument::Sampled(tone(40.0)), &[60]), (Instrument::Sampled(tone(50.0)), &[60])]);
    (song.tracks[1].setup.level, song.tracks[1].setup.pan) = (1.0, -1.0);
    (song.tracks[2].setup.level, song.tracks[2].setup.pan) = (0.5, 0.5);
    song.tracks[3].mute = true;
    let (look, m) = made(&song, &options(To::Pc16));
    assert_eq!(look.instruments(), 2);
    assert!(look.lost.iter().any(|l| l.contains("muted")), "{:?}", look.lost);
    let steps: Vec<&Step> = m.patterns[0].steps.iter().filter(|s| s.sample > 0).collect();
    // The mixer keeps a sound's power wherever it's put, and a module only turns down the further side: so one that's all
    // to one side is made louder by 1.41, and one half way there by 1.26.
    assert_eq!(steps.iter().map(|s| s.volume - 0x10).collect::<Vec<_>>(), [64, 29]);
    assert_eq!(m.instruments.iter().map(|i| i.samples[0].pan).collect::<Vec<_>>(), [1, 192]);
    // One track alone.
    song.tracks[3].solo = true;
    assert_eq!(made(&song, &options(To::Pc16)).0.instruments(), 1);
    // And none at all.
    (song.tracks[3].solo, song.tracks[1].mute, song.tracks[2].mute) = (false, true, true);
    let look = Look::new(&song, &options(To::Pc16), &mut no_font(), None);
    assert!(look.is_empty() && look.make("x", &AtomicBool::new(false)).is_err());
}

#[test]
fn a_module_comes_back_from_the_roll_as_it_was() {
    use crate::tracker::play::notes::tests::{module, put, step};
    for target in [Target::Amiga(4), Target::Pc(8)] {
        let c = if target.is_amiga() { 13 } else { 49 };
        let mut m = module(target, 64);
        for (row, up) in [(0, 0), (4, 4), (8, 7), (12, 12), (20, 5)] {
            put(&mut m, row, 0, step(c + up, 1, 0xC, 64 - up));
            put(&mut m, row + 2, 1, step(c + up, 2, 0xC, 32));
        }
        put(&mut m, 30, 0, step(0, 0, 0xC, 0));
        let (song, _) = to_roll(&m, "song").unwrap();
        let (_, back) = made(&song, &options(if target.is_amiga() { To::Amiga4 } else { To::Pc8 }));
        let notes = |m: &Module| -> Vec<(usize, u8, u8, i32)> {
            let channels = m.channels();
            let volume = |s: &Step| if s.effect == 0xC { i32::from(s.param) } else if s.volume > 0 { i32::from(s.volume) - 0x10 } else { 64 };
            let mut all: Vec<_> = m.patterns[0].steps.iter().enumerate().filter(|(_, s)| s.sample > 0).map(|(i, s)| (i / channels, s.note, s.sample, volume(s))).collect();
            all.sort_unstable();
            all
        };
        let (was, is) = (notes(&m), notes(&back));
        assert_eq!(was.len(), is.len(), "{target:?}");
        assert!(was.iter().zip(&is).all(|(a, b)| (a.0, a.1, a.2) == (b.0, b.1, b.2) && (a.3 - b.3).abs() <= 1), "{target:?}: {was:?} {is:?}");
        assert_eq!((back.speed, back.tempo), (6, 125));
        // The instruments are the module's own.
        let data = |m: &Module, n: usize| m.slot(n).unwrap().data.clone();
        assert_eq!((data(&back, 1), data(&back, 2)), (data(&m, 1), data(&m, 2)), "{target:?}");
        assert!(MidiSong::read_text(&song.text()).unwrap().damage.is_empty());
    }
}

#[test]
fn what_wont_fit_is_said_first() {
    let mut song = song(&[(Instrument::Sampled(tone(32.0)), &[24, 60, 108]), (Instrument::Made(40), &[60, 61])]);
    let channel = song.tracks[1].channel().unwrap();
    let t = 2;
    let many: Vec<Edit> = (0..8).map(|i| Edit::AddNote(t, NewNote { channel: song.tracks[t].channel().unwrap(), key: 50 + i, velocity: 80, start: 1000 + u64::from(i), length: Some(2000), release: 64 })).collect();
    song.edit(&many).unwrap();
    song.edit(&[Edit::AddPoint(1, 100, What::Control { channel, control: Control::Controller(1, 90) }), Edit::AddPoint(1, 100, What::Control { channel, control: Control::Bend(3000) })]).unwrap();
    let said = Look::new(&song, &options(To::Amiga4), &mut no_font(), None).lost.join("\n");
    for part in ["don't fit on 4 tracks", "moved to the nearest", "by octaves", "slides between semitones", "modulation wheel", "8 bits"] {
        assert!(said.contains(part), "{part} isn't in:\n{said}");
    }
    let told = Look::new(&song, &Options { quantise: 0.5, ..options(To::Pc32) }, &mut no_font(), None).lost.join("\n");
    assert!(told.contains("note delays") && !told.contains("8 bits"), "{told}");
    // It's told to stop.
    let look = Look::new(&song, &options(To::Pc32), &mut no_font(), None);
    assert!(look.make("x", &AtomicBool::new(true)).unwrap().is_none());
}

/// By hand: LIMONITER_MODULES names modules, with `|` between. Each goes to the piano roll and back, for each machine.
#[test]
#[ignore = "reads modules the person names"]
fn by_hand_real_modules() {
    for path in std::env::var("LIMONITER_MODULES").unwrap().split('|') {
        let (m, _) = Module::open(&std::fs::read(path).unwrap(), path).unwrap();
        let (song, _) = to_roll(&m, "song").unwrap();
        for target in To::ALL {
            let began = std::time::Instant::now();
            let look = Look::new(&song, &options(target), &mut no_font(), None);
            let looked = began.elapsed();
            let back = look.make("song", &AtomicBool::new(false)).unwrap().unwrap();
            println!("{path} {target:?}: looked at in {looked:?}, made in {:?}, {} bytes", began.elapsed() - looked, back.to_bytes().len());
            look.lost.iter().for_each(|l| println!("    {l}"));
        }
    }
}
