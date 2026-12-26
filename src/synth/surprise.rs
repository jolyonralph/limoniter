//! *Surprise me*: a sound made by chance, within what tends to be worth hearing, and then listened to. One that's
//! silent, out of tune, harsh or far too loud is thrown away and another made.

use super::arrange;
use crate::engine::instrument::Part;
use crate::engine::remote::engine;
use crate::fm::patch::*;
use crate::fm::{Fm, Quality};
use crate::limamp_vis::fft;

const RATE: u32 = 48_000;
/// How many are tried before one of the sounds that come with the synthesizer is changed a little instead.
const TRIES: usize = 60;
/// How loud a held note is made, so that one surprise isn't much louder than another.
const LOUDNESS: f32 = 0.05;

/// Numbers by chance, the same for the same seed.
struct Chance(u64);

impl Chance {
    fn part(&mut self) -> f32 {
        // SplitMix64, which takes any seed.
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 40) as f32 / (1u64 << 24) as f32
    }

    fn between(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * self.part()
    }

    /// The same, but by multiplying, as suits times.
    fn ratio(&mut self, low: f32, high: f32) -> f32 {
        low * (high / low).powf(self.part())
    }

    fn one_of<T: Copy>(&mut self, of: &[T]) -> T {
        of[((self.part() * of.len() as f32) as usize).min(of.len() - 1)]
    }

    fn likely(&mut self, chance: f32) -> bool {
        self.part() < chance
    }
}

/// What sort of sound it's to be: how its notes come and go.
#[derive(Clone, Copy, PartialEq)]
enum Sort {
    Struck,
    Plucked,
    Held,
    Blown,
    Slow,
}

fn draw(c: &mut Chance) -> Patch {
    let sort = c.one_of(&[Sort::Struck, Sort::Struck, Sort::Plucked, Sort::Held, Sort::Blown, Sort::Slow]);
    let mut p = Patch::usual();
    let arrangement = (c.part() * 31.99) as usize;
    let heard = arrange::ALL[arrangement].heard;
    for i in 0..OPS {
        let mut set = |s, v| p.set(op(i, s), v);
        let is_heard = heard.contains(&(i as u8 + 1));
        // The one that's heard first says what the note is; the others are in tune with it.
        let ratio = if i == 0 { 1.0 } else if is_heard { c.one_of(&[0.5, 1.0, 1.0, 1.0, 2.0, 2.0, 3.0, 4.0]) } else { c.one_of(&[0.5, 1.0, 1.0, 1.0, 1.0, 2.0, 2.0, 3.0, 3.0, 4.0, 5.0, 7.0, 9.0, 14.0]) };
        set(RATIO, ratio);
        set(FINE, if c.likely(0.5) { c.between(-5.0, 5.0).round() } else { 0.0 });
        set(LEVEL, if i == 0 { 0.9 } else if is_heard { c.between(0.3, 0.8) / ratio.max(1.0).sqrt() } else { c.between(0.4, 1.0) });
        set(TOUCH, if is_heard { c.between(0.1, 0.4) } else { c.between(0.2, 0.7) });
        set(PAN, if is_heard && i > 0 && c.likely(0.4) { c.between(-0.5, 0.5) } else { 0.0 });
        // Higher keys are kept from being shrill.
        set(KEY_ABOVE, if is_heard { 0.0 } else { -c.between(2.0, 8.0) });
        set(KEY_SPEED, if matches!(sort, Sort::Struck | Sort::Plucked) { 0.35 } else { 0.0 });
        if c.likely(0.12) {
            set(WAVE, c.one_of(&[Wave::Half, Wave::Humps, Wave::Triangle, Wave::Double, Wave::Saw]) as usize as f32);
        }
        let [attack, decay, sustain, release] = match sort {
            Sort::Struck => [0.0, c.ratio(0.5, 4.0), c.between(0.0, 0.15), c.ratio(0.15, 0.8)],
            Sort::Plucked => [0.0, c.ratio(0.25, 1.5), 0.0, c.ratio(0.08, 0.4)],
            Sort::Held => [c.ratio(0.002, 0.02), c.ratio(0.1, 1.0), c.between(0.6, 1.0), c.ratio(0.05, 0.3)],
            Sort::Blown => [c.ratio(0.02, 0.12), c.ratio(0.2, 1.0), c.between(0.6, 0.95), c.ratio(0.08, 0.35)],
            Sort::Slow => [c.ratio(0.2, 0.9), c.ratio(1.0, 4.0), c.between(0.6, 0.95), c.ratio(0.6, 2.5)],
        };
        // What pushes mostly dies away sooner than what's heard, so the note mellows.
        let soon = if is_heard { 1.0 } else { c.between(0.25, 1.1) };
        for (s, v) in [(ATTACK, attack * if is_heard { 1.0 } else { c.between(0.5, 1.6) }), (DECAY, decay * soon), (SUSTAIN, if is_heard { sustain } else { sustain * c.between(0.4, 1.0) }), (RELEASE, release)] {
            p.set(op_envelope(i, s), v);
        }
    }
    arrange::apply(&mut p, arrangement);
    for (from, to) in arrange::ALL[arrangement].joins {
        let (from, to) = (usize::from(*from) - 1, usize::from(*to) - 1);
        p.set(joins(from, to), if from < to { 0.0 } else if from == to { c.between(0.0, 0.8) } else { c.ratio(0.3, 3.2) });
    }
    if c.likely(0.35) {
        p.set(FILTER, 1.0);
        p.set(CUTOFF, c.ratio(700.0, 6000.0));
        p.set(RESONANCE, c.between(0.0, 0.45));
        p.set(FOLLOW, 0.6);
        p.set(FILTER_DEPTH, c.between(0.0, 3.0));
        for (s, v) in [(ATTACK, if sort == Sort::Slow { 0.8 } else { 0.005 }), (DECAY, c.ratio(0.15, 1.5)), (SUSTAIN, c.between(0.1, 0.6)), (RELEASE, 0.4)] {
            p.set(filter_envelope(s), v);
        }
    }
    if c.likely(if matches!(sort, Sort::Held | Sort::Slow) { 0.6 } else { 0.2 }) {
        p.set(UNISON, c.one_of(&[2.0, 2.0, 3.0]));
        p.set(DETUNE, c.between(4.0, 12.0));
    }
    for (effect, chance, most) in [(CHORUS, 0.5, 0.5), (REVERB, 0.8, 0.5), (ECHO, 0.25, 0.3), (DRIVE, 0.15, 0.25)] {
        if c.likely(chance) {
            p.set(effect, c.between(0.05, most));
        }
    }
    // The wheel brings in vibrato, as a player expects, and now and then something moves by itself.
    for (s, v) in [(FROM, Source::Lfo1), (BY, Source::Wheel)] {
        p.set(route(7, s), v as usize as f32);
    }
    p.set(route(7, TO), TUNE as f32);
    p.set(route(7, AMOUNT), 0.5 / 96.0);
    if matches!(sort, Sort::Held | Sort::Slow) && c.likely(0.5) {
        p.set(lfo(1, LFO_RATE), c.ratio(0.1, 3.0));
        p.set(route(0, FROM), Source::Lfo2 as usize as f32);
        let join = arrange::ALL[arrangement].joins[0];
        p.set(route(0, TO), joins(usize::from(join.0) - 1, usize::from(join.1) - 1) as f32);
        p.set(route(0, AMOUNT), c.between(0.005, 0.03));
    }
    p
}

/// The same for the analogue synthesizer.
fn draw_analogue(c: &mut Chance) -> Patch {
    let sort = c.one_of(&[Sort::Plucked, Sort::Plucked, Sort::Held, Sort::Held, Sort::Blown, Sort::Slow]);
    let mut p = Patch::usual();
    p.set(SYNTH, Synth::Analogue as usize as f32);
    for i in 0..OSCS {
        if i > 0 && !c.likely(0.7) {
            continue;
        }
        let shape = c.one_of(&[Shape::Saw, Shape::Saw, Shape::Pulse, Shape::Pulse, Shape::Shark, Shape::Triangle]);
        // The first says what the note is.
        let semitones = if i == 0 { 0.0 } else { c.one_of(&[0.0, 0.0, 0.0, -12.0, -12.0, 12.0]) };
        let level = if i == 0 { 0.9 } else { c.between(0.3, 0.8) };
        for (s, v) in [(O_WAVE, shape as usize as f32), (O_SEMITONES, semitones), (O_FINE, if i == 0 { 0.0 } else { c.between(-9.0, 9.0).round() }), (O_LEVEL, level), (O_PULSE, c.between(0.2, 0.5))] {
            p.set(osc(i, s), v);
        }
    }
    if c.likely(0.15) {
        p.set(NOISE, c.between(0.02, 0.1));
        p.set(NOISE_SOFT, c.part());
    }
    p.set(DRIFT, c.between(0.05, 0.4));
    let [attack, decay, sustain, release] = match sort {
        Sort::Slow => [c.ratio(0.2, 0.9), c.ratio(1.0, 4.0), c.between(0.6, 0.95), c.ratio(0.6, 2.5)],
        Sort::Blown => [c.ratio(0.02, 0.1), c.ratio(0.2, 1.0), c.between(0.7, 0.95), c.ratio(0.08, 0.35)],
        Sort::Held => [c.ratio(0.002, 0.02), c.ratio(0.3, 1.5), c.between(0.6, 0.95), c.ratio(0.05, 0.3)],
        _ => [0.0, c.ratio(0.4, 2.0), c.between(0.0, 0.2), c.ratio(0.1, 0.5)],
    };
    for (s, v) in [(ATTACK, attack), (DECAY, decay), (SUSTAIN, sustain), (RELEASE, release)] {
        p.set(amp_envelope(s), v);
    }
    // The filter is most of what makes it what it is.
    let depth = c.between(0.8, 4.0);
    for (s, v) in [
        (CUTOFF, c.ratio(200.0, 1600.0)),
        (RESONANCE, if c.likely(0.3) { c.between(0.4, 0.75) } else { c.between(0.0, 0.35) }),
        (FOLLOW, c.between(0.3, 0.8)),
        (FILTER_DEPTH, depth),
        (filter_envelope(ATTACK), attack * c.between(0.8, 2.5)),
        (filter_envelope(DECAY), c.ratio(0.15, 1.5)),
        (filter_envelope(SUSTAIN), if sort == Sort::Plucked { 0.0 } else { c.between(0.1, 0.7) }),
        (filter_envelope(RELEASE), release),
    ] {
        p.set(s, v);
    }
    if matches!(sort, Sort::Slow) || c.likely(0.2) {
        p.set(UNISON, c.one_of(&[2.0, 2.0, 3.0]));
        p.set(DETUNE, c.between(4.0, 10.0));
    } else if c.likely(0.35) {
        p.set(MONO, 1.0);
        p.set(GLIDE, c.ratio(0.03, 0.12));
    }
    for (effect, chance, most) in [(CHORUS, 0.4, 0.5), (REVERB, 0.8, 0.4), (ECHO, 0.3, 0.3), (DRIVE, 0.3, 0.3)] {
        if c.likely(chance) {
            p.set(effect, c.between(0.05, most));
        }
    }
    for (s, v) in [(FROM, Source::Lfo1), (BY, Source::Wheel)] {
        p.set(route(7, s), v as usize as f32);
    }
    p.set(route(7, TO), TUNE as f32);
    p.set(route(7, AMOUNT), 0.5 / 96.0);
    if c.likely(0.4) {
        // A pulse that moves, or the filter.
        p.set(lfo(1, LFO_RATE), c.ratio(0.15, 3.0));
        let (to, amount) = if p.get(osc(0, O_WAVE)) as usize == Shape::Pulse as usize { (osc(0, O_PULSE), c.between(0.05, 0.2)) } else { (CUTOFF, c.between(0.02, 0.1)) };
        for (s, v) in [(FROM, Source::Lfo2 as usize as f32), (TO, to as f32), (AMOUNT, amount)] {
            p.set(route(0, s), v);
        }
    }
    p
}

/// What's heard of one note, held for most of a second.
#[derive(Debug)]
pub struct Heard {
    pub loud: f32,
    /// The loudest moment.
    pub peak: f32,
    /// How far from the key played, in semitones, leaving out whole octaves.
    pub out_of_tune: Option<f64>,
    /// How much of the sound is over 5 kHz.
    pub shrill: f32,
}

/// The first 40,960 samples of a note, left and right.
pub fn play(patch: &Patch, key: u8) -> (Vec<f32>, Vec<f32>) {
    let (mut engine, mut remote) = engine(vec![Part::new(Fm::new([patch.clone()].into(), Quality::Live))], RATE);
    let (mut left, mut right) = (vec![0.0; 40_960], vec![0.0; 40_960]);
    remote.note_on(0, key, 100);
    engine.render(&mut left, &mut right);
    (left, right)
}

pub fn listen(patch: &Patch, key: u8) -> Heard {
    let (left, right) = play(patch, key);
    let sound: Vec<f32> = left.iter().zip(&right).map(|(l, r)| (l + r) * 0.5).collect();
    // The loudest tenth of a second: a plucked note is mostly quiet, and no less good for it.
    let loud = sound.chunks(4800).map(|c| c.iter().map(|s| s * s).sum::<f32>() / c.len() as f32).fold(0.0, f32::max).sqrt();
    let peak = left.iter().chain(&right).fold(0.0f32, |most, s| most.max(s.abs()));
    let hertz = 440.0 * ((f64::from(key) - 69.0) / 12.0).exp2();
    let out_of_tune = crate::sound_pitch::detect(&sound, f64::from(RATE)).filter(|p| p.clarity > 0.75).map(|p| {
        let semitones = (p.hz / hertz).log2() * 12.0;
        semitones - (semitones / 12.0).round() * 12.0
    });
    let (mut high, mut all) = (0.0f32, 1e-12f32);
    for piece in sound.as_chunks::<4096>().0 {
        let mut re: Vec<f32> = piece.iter().enumerate().map(|(i, s)| s * (0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / 4096.0).cos())).collect();
        let mut im = vec![0.0; 4096];
        fft(&mut re, &mut im);
        for (i, (re, im)) in re.iter().zip(&im).enumerate().take(2048).skip(1) {
            let much = re * re + im * im;
            all += much;
            if i as f32 * RATE as f32 / 4096.0 > 5000.0 {
                high += much;
            }
        }
    }
    Heard { loud, peak, out_of_tune, shrill: high / all }
}

/// Whether it can be played: in tune and heard all over the keyboard, and harsh nowhere.
pub fn playable(patch: &Patch) -> bool {
    let middle = listen(patch, 60);
    if middle.loud < 0.01 || middle.out_of_tune.is_none_or(|by| by.abs() > 0.3) || middle.shrill > 0.06 || middle.peak > 0.9 {
        return false;
    }
    [(36, 0.06), (84, 0.25)].into_iter().all(|(key, most)| {
        let heard = listen(patch, key);
        heard.loud > 0.004 && heard.shrill < most && heard.peak < 0.95
    })
}

/// Turns it up or down to be as loud as the rest.
fn level(patch: &mut Patch) {
    let heard = listen(patch, 60);
    let to = (LOUDNESS / heard.loud.max(1e-4)).min(0.5 / heard.peak.max(1e-4));
    patch.set(VOLUME, (patch.get(VOLUME) * to * 100.0).round() / 100.0);
}

pub fn make(synth: Synth, seed: u64) -> Patch {
    let mut c = Chance(seed);
    for _ in 0..TRIES {
        let mut patch = if synth == Synth::Analogue { draw_analogue(&mut c) } else { draw(&mut c) };
        level(&mut patch);
        if playable(&patch) {
            return patch;
        }
    }
    // Never yet, but a button that did nothing would be worse.
    let ours: Vec<usize> = crate::fm::sounds::of(synth).collect();
    let mut patch = crate::fm::sounds::patches()[c.one_of(&ours)].clone();
    for place in [BRIGHTNESS, BITE, WIDTH, SPACE] {
        patch.set(place, c.between(0.35, 0.65));
    }
    patch
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_surprise_can_be_played() {
        std::thread::scope(|scope| {
            for synth in Synth::ALL {
                scope.spawn(move || every_one_can(synth));
            }
        });
    }

    fn every_one_can(synth: Synth) {
        let mut first_go = 0;
        for seed in 0..60 {
            let patch = make(synth, seed);
            assert!(patch.synth() == synth && playable(&patch), "{synth:?} {seed}");
            let heard = listen(&patch, 60);
            assert!((0.012..0.2).contains(&heard.loud), "{seed}: {heard:?}");
            assert_eq!(patch, make(synth, seed), "the same for the same seed");
            let mut once = if synth == Synth::Analogue { draw_analogue(&mut Chance(seed)) } else { draw(&mut Chance(seed)) };
            level(&mut once);
            first_go += usize::from(playable(&once));
        }
        assert!(first_go > 12, "{synth:?}: few are thrown away: {first_go} of 60 were right at once");
        assert!((0..20).any(|s| make(synth, s) != make(synth, s + 20)));
    }

    #[test]
    fn what_cant_be_played_is_told_apart() {
        let mut noise = Patch::default();
        noise.set(op(0, WAVE), Wave::Noise as usize as f32);
        let mut away = Patch::default();
        away.set(op(0, FINE), 50.0);
        let mut harsh = Patch::default();
        harsh.set(op(1, RATIO), 9.0);
        harsh.set(joins(1, 0), 10.0);
        for (what, patch) in [("silent", Patch::usual()), ("noise", noise), ("out of tune", away), ("harsh", harsh)] {
            assert!(!playable(&patch), "{what}");
        }
        assert!(playable(&crate::fm::sounds::patches()[0]));
    }
}
