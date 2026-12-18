//! The deck side of Auto DJ's beatmatching (phase 2): a track played through the streaming stretcher so that its
//! tempo can be matched to another's, the lock that keeps its beats on the other track's while they play together,
//! and the easing of its tempo back to its own afterwards. No threads and no sound device: the feeder in
//! `theme_audio` uses these as it mixes.

use crate::autodj_beats::Grid;
use crate::sound_stretch::{Stretcher, Way};
use crate::theme_audio::{About, Source};

/// How many frames of the track are taken in at a time.
const FEED: usize = 2048;

/// A track played at a different speed from its own, in the way chosen for the join. Its speed can be changed as it plays;
/// `place` says where in the track the sound being given out is from, so the track's beat grid still reads true.
pub struct Stretched {
    inner: Box<dyn Source>,
    stretcher: Stretcher,
    rate: f64,
    /// Where in the track the stretcher's input began, in seconds.
    origin: f64,
    speed: f64,
    /// The track has given everything it has.
    drained: bool,
    block: Vec<f32>,
}

impl Stretched {
    /// Plays `inner` from where it is now, at `speed` times its own (1.05 is 5% faster), changed in the way given.
    pub fn new(inner: Box<dyn Source>, rate: u32, speed: f64, way: Way) -> Stretched {
        let origin = inner.place().0;
        let mut stretcher = Stretcher::new(way, 2, f64::from(rate));
        stretcher.set_speed(speed);
        Stretched { inner, stretcher, rate: f64::from(rate), origin, speed, drained: false, block: Vec::new() }
    }
}

impl Source for Stretched {
    fn render(&mut self, out: &mut [f32]) {
        let mut done = 0;
        while done < out.len() {
            let n = self.stretcher.pull(&mut out[done..]);
            done += n * 2;
            if done >= out.len() {
                break;
            }
            if self.drained {
                break;
            }
            self.block.clear();
            self.block.resize(FEED * 2, 0.0);
            self.inner.render(&mut self.block);
            self.stretcher.push(&self.block);
            if self.inner.ended() {
                self.stretcher.finish_input();
                self.drained = true;
            }
        }
        // What can't be filled (the track has gone) is silence, as an ended track's is.
        let from = done.min(out.len());
        out[from..].fill(0.0);
    }

    fn place(&self) -> (f64, usize, usize) {
        let (_, order, row) = self.inner.place();
        (self.origin + self.stretcher.position() / self.rate, order, row)
    }

    fn ended(&self) -> bool {
        self.drained && self.stretcher.done()
    }

    fn title(&self) -> String {
        self.inner.title()
    }

    fn about(&self) -> About {
        self.inner.about()
    }

    fn seek(&mut self, seconds: f64) {
        self.inner.seek(seconds);
        self.stretcher.reset();
        self.stretcher.set_speed(self.speed);
        self.origin = self.inner.place().0;
        self.drained = false;
    }

    fn loop_by_itself(&mut self, on: bool) {
        self.inner.loop_by_itself(on);
    }

    fn set_speed(&mut self, speed: f64) {
        self.speed = speed;
        self.stretcher.set_speed(speed);
    }

    fn speed(&self) -> f64 {
        self.speed
    }
}

/// How a track's speed eases back to its own after a transition: a smooth move from where it was to 1, slow enough
/// that the change of tempo isn't heard as one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Morph {
    from: f64,
    length: f64,
    elapsed: f64,
}

/// The seconds an easing takes for each percent of tempo to give back, and its shortest and longest.
const SECONDS_PER_PERCENT: f64 = 4.0;
const SHORTEST: f64 = 6.0;
const LONGEST: f64 = 40.0;

impl Morph {
    /// An easing from `speed` back to 1; None when the speed is already as good as 1.
    pub fn from(speed: f64) -> Option<Morph> {
        let away = (speed - 1.0).abs() * 100.0;
        (away > 0.05).then(|| Morph { from: speed, length: (away * SECONDS_PER_PERCENT).clamp(SHORTEST, LONGEST), elapsed: 0.0 })
    }

    /// The speed after `extra` more heard seconds.
    pub fn speed_after(&self, extra: f64) -> f64 {
        let q = ((self.elapsed + extra.max(0.0)) / self.length).clamp(0.0, 1.0);
        let smooth = q * q * (3.0 - 2.0 * q);
        1.0 + (self.from - 1.0) * (1.0 - smooth)
    }

    pub fn speed(&self) -> f64 {
        self.speed_after(0.0)
    }

    pub fn advance(&mut self, seconds: f64) {
        self.elapsed += seconds;
    }

    pub fn done(&self) -> bool {
        self.elapsed >= self.length
    }
}

/// What keeps an incoming track's beats on the outgoing track's during a transition: the two grids and the beat
/// each started on, so that how far the incoming is ahead or behind (in beats) can be read at any moment.
pub struct Lock {
    pub out: Grid,
    pub inc: Grid,
    pub out_start: f64,
    pub inc_start: f64,
}

/// How hard the lock corrects an error (a fraction of speed for each beat of error) and the most it may.
const PULL: f64 = 0.25;
const MOST_PULL: f64 = 0.03;

impl Lock {
    /// A lock for a transition from the outgoing track's beat at `out_at` to the incoming track's at `in_at` (both
    /// in seconds in their tracks, near a beat each).
    pub fn new(out: Grid, inc: Grid, out_at: f64, in_at: f64) -> Lock {
        let (out_start, inc_start) = (out.beat_at(out_at).round(), inc.beat_at(in_at).round());
        Lock { out, inc, out_start, inc_start }
    }

    /// How many beats the incoming track is ahead of the outgoing one, `out_at` and `in_at` being where each has got
    /// to in its own track.
    pub fn ahead(&self, out_at: f64, in_at: f64) -> f64 {
        (self.inc.beat_at(in_at) - self.inc_start) - (self.out.beat_at(out_at) - self.out_start)
    }

    /// The speed the incoming track should play at now: the one that makes its beats as long as the outgoing's are
    /// heard (the outgoing playing at `out_speed`), pulled a little to bring back any error in where they fall.
    pub fn speed(&self, out_at: f64, in_at: f64, out_speed: f64) -> f64 {
        let (p_out, p_in) = (self.out.period_at(out_at), self.inc.period_at(in_at));
        if p_out <= 0.0 || p_in <= 0.0 {
            return 1.0;
        }
        let base = p_in * out_speed / p_out;
        let pull = (PULL * self.ahead(out_at, in_at)).clamp(-MOST_PULL, MOST_PULL);
        base * (1.0 - pull)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 44_100;

    /// A source that plays a made sound (mono, as both sides) and knows where it is.
    pub(crate) struct Played {
        pub x: Vec<f32>,
        pub at: usize,
    }

    impl Source for Played {
        fn render(&mut self, out: &mut [f32]) {
            for f in out.as_chunks_mut::<2>().0 {
                let v = self.x.get(self.at).copied().unwrap_or(0.0);
                f[0] = v;
                f[1] = v;
                self.at += 1;
            }
        }
        fn place(&self) -> (f64, usize, usize) {
            (self.at as f64 / f64::from(RATE), 0, 0)
        }
        fn ended(&self) -> bool {
            self.at >= self.x.len()
        }
        fn title(&self) -> String {
            "made".into()
        }
        fn seek(&mut self, seconds: f64) {
            self.at = (seconds * f64::from(RATE)) as usize;
        }
    }

    fn sine(hz: f64, seconds: f64) -> Vec<f32> {
        (0..(f64::from(RATE) * seconds) as usize).map(|i| (std::f64::consts::TAU * hz * i as f64 / f64::from(RATE)).sin() as f32 * 0.5).collect()
    }

    #[test]
    fn a_stretched_track_plays_at_its_speed_with_its_pitch_and_says_where_it_is() {
        let x = sine(330.0, 20.0);
        let mut s = Stretched::new(Box::new(Played { x, at: 0 }), RATE, 1.05, Way::Steady);
        let mut out = vec![0.0f32; 2 * 10 * RATE as usize];
        for block in out.chunks_mut(2048) {
            s.render(block);
        }
        // Ten seconds heard at 5% faster is 10.5 seconds of the track.
        let (at, _, _) = s.place();
        assert!((at - 10.5).abs() < 0.03, "{at}");
        assert!(!s.ended());
        let mono: Vec<f32> = out.as_chunks::<2>().0.iter().map(|f| f[0]).collect();
        let pitch = crate::sound_pitch::detect(&mono[44_100..44_100 + 22_050], f64::from(RATE)).unwrap();
        assert!((pitch.hz - 330.0).abs() < 2.0, "{}", pitch.hz);
    }

    #[test]
    fn a_track_at_its_own_speed_comes_through_unchanged_and_ends_when_it_does() {
        let x = sine(220.0, 3.0);
        let mut s = Stretched::new(Box::new(Played { x: x.clone(), at: 0 }), RATE, 1.0, Way::Steady);
        let mut got = Vec::new();
        let mut block = vec![0.0f32; 2048];
        while !s.ended() && got.len() < x.len() + 44_100 {
            s.render(&mut block);
            got.extend(block.as_chunks::<2>().0.iter().map(|f| f[0]));
        }
        assert!(s.ended());
        assert!(got.len() >= x.len());
        let worst = x.iter().zip(&got).skip(10).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        assert!(worst < 1e-4, "{worst}");
    }

    #[test]
    fn the_speed_can_change_as_it_plays_with_no_click_and_the_place_follows() {
        let x = sine(180.0, 30.0);
        let mut s = Stretched::new(Box::new(Played { x, at: 0 }), RATE, 1.04, Way::Steady);
        let mut got = Vec::new();
        let mut block = vec![0.0f32; 1024];
        // Eight seconds at 1.04, then eased to 1.0 over ten.
        let mut heard = 0.0;
        let mut expected = 0.0;
        while heard < 18.0 {
            let speed = if heard < 8.0 { 1.04 } else { 1.04 - 0.04 * ((heard - 8.0) / 10.0f64).min(1.0) };
            s.set_speed(speed);
            s.render(&mut block);
            got.extend(block.as_chunks::<2>().0.iter().map(|f| f[0]));
            heard += 512.0 / f64::from(RATE);
            expected += speed * 512.0 / f64::from(RATE);
        }
        let (at, _, _) = s.place();
        assert!((at - expected).abs() < 0.05, "at {at}, expected {expected}");
        // A steady sine stretched should stay a smooth sine: no step much bigger than its own steepest.
        let steepest = 0.5 * std::f32::consts::TAU * 180.0 / RATE as f32;
        let worst = got.windows(2).skip(2000).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
        assert!(worst < steepest * 3.0, "step {worst}, a sine's own steepest is {steepest}");
    }

    #[test]
    fn a_seek_goes_to_the_new_place_and_starts_afresh() {
        let x = sine(250.0, 20.0);
        let mut s = Stretched::new(Box::new(Played { x, at: 0 }), RATE, 0.95, Way::Steady);
        let mut block = vec![0.0f32; 4096];
        s.render(&mut block);
        s.seek(12.0);
        s.render(&mut block);
        let (at, _, _) = s.place();
        assert!((at - (12.0 + 2048.0 * 0.95 / f64::from(RATE))).abs() < 0.03, "{at}");
    }

    #[test]
    fn the_tempo_eases_back_smoothly_from_where_it_was() {
        let m = Morph::from(1.05).unwrap();
        assert!((m.speed() - 1.05).abs() < 1e-12);
        assert!((m.speed_after(1000.0) - 1.0).abs() < 1e-12);
        // Never a jump, and always on the way.
        let mut last = m.speed();
        let mut m = m;
        let mut steps = 0;
        while !m.done() {
            m.advance(0.1);
            let s = m.speed();
            assert!(s <= last + 1e-12 && last - s < 0.002, "{last} to {s}");
            last = s;
            steps += 1;
        }
        // A fifth of a percent of tempo takes the shortest time; five percent is slow.
        assert!(steps as f64 * 0.1 >= 19.0 && steps as f64 * 0.1 <= 21.0, "{steps} steps");
        assert!(Morph::from(1.0003).is_none());
        assert!(Morph::from(0.97).unwrap().speed() < 1.0);
    }

    #[test]
    fn the_lock_reads_how_far_ahead_the_incoming_track_is_and_pulls_back() {
        let beats = |bpm: f64, first: f64| Grid { beats: (0..200).map(|i| first + i as f64 * 60.0 / bpm).collect(), confidence: 95, bpm, bpm_confidence: 95, ..Grid::default() };
        let (out, inc) = (beats(120.0, 1.0), beats(114.0, 0.4));
        let lock = Lock::new(out, inc, 31.0, 0.4);
        // At the start, level.
        assert!(lock.ahead(31.0, 0.4).abs() < 1e-9);
        // The incoming at its own beat 4 (0.4 + 4 * 60/114 s) when the outgoing is at its beat 60 + 4: level too.
        assert!(lock.ahead(33.0, 0.4 + 4.0 * 60.0 / 114.0).abs() < 1e-9);
        // The incoming a quarter of a beat ahead is slowed a little; behind, it is quickened.
        let level_at = 0.4 + 4.0 * 60.0 / 114.0;
        let level = lock.speed(33.0, level_at, 1.0);
        assert!((level - 120.0 / 114.0).abs() < 1e-9, "{level}");
        assert!(lock.speed(33.0, level_at + 0.25 * 60.0 / 114.0, 1.0) < level);
        assert!(lock.speed(33.0, level_at - 0.3, 1.0) > level);
        // The outgoing track playing 3% fast is followed.
        assert!((lock.speed(33.0, level_at, 1.03) - 1.03 * 120.0 / 114.0).abs() < 1e-9);
    }
}
