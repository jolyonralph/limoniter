//! LimAmp's visualiser: what is being played, as a spectrum of bars (an FFT of our own) or as a scope. The mixer
//! leaves the latest sound in a [`Tap`]; the window reads it and draws what's made here. No egui.

use std::collections::VecDeque;

/// How much sound the tap keeps, in frames.
pub const TAP_FRAMES: usize = 4096;
/// The FFT's size.
const SIZE: usize = 1024;
/// The bars of the analyser, and the points of the scope: Winamp's 19 bars of three pixels and a gap, 75 across.
pub const BARS: usize = 19;
pub const SCOPE_POINTS: usize = 75;
/// How tall the visualiser is, in pixels.
pub const HEIGHT: usize = 16;

/// The classic players' visualiser colours, in the order a skin's `viscolor.txt` lists them: 0 the background, 1 its
/// grid of dots, 2 to 17 the analyser's rows from the top (red, through orange and yellow, to green at the foot), 18
/// to 22 the scope's from its middle outwards, and 23 the analyser's peaks. The Decade slider's 1990s look draws in
/// these, as LimAmp draws in its skin's.
pub const CLASSIC_COLOURS: [[u8; 3]; 24] = [
    [0, 0, 0],
    [24, 33, 41],
    [239, 49, 16],
    [206, 41, 16],
    [214, 90, 0],
    [214, 102, 0],
    [214, 115, 0],
    [198, 123, 8],
    [222, 165, 24],
    [214, 181, 33],
    [189, 222, 41],
    [148, 222, 33],
    [41, 206, 16],
    [50, 190, 16],
    [57, 181, 16],
    [49, 156, 8],
    [41, 148, 0],
    [24, 132, 8],
    [255, 255, 255],
    [214, 214, 222],
    [181, 189, 189],
    [160, 170, 175],
    [148, 156, 165],
    [150, 150, 150],
];

/// The latest sound played, the two channels kept apart, for the visualiser to look at.
#[derive(Default)]
pub struct Tap {
    samples: VecDeque<[f32; 2]>,
    pub rate: u32,
}

impl Tap {
    pub fn push(&mut self, frame: [f32; 2]) {
        if self.samples.len() >= TAP_FRAMES {
            self.samples.pop_front();
        }
        self.samples.push_back(frame);
    }

    /// The last `n` samples of left and right (fewer, with zeros before, if there haven't been so many).
    pub fn latest_stereo(&self, n: usize) -> (Vec<f32>, Vec<f32>) {
        let have = self.samples.len().min(n);
        let mut left = vec![0.0; n - have];
        let mut right = left.clone();
        for frame in self.samples.iter().skip(self.samples.len() - have) {
            left.push(frame[0]);
            right.push(frame[1]);
        }
        (left, right)
    }

    /// The last `n` samples, left and right added (fewer, with zeros before, if there haven't been so many).
    pub fn latest(&self, n: usize) -> Vec<f32> {
        let (left, right) = self.latest_stereo(n);
        left.iter().zip(&right).map(|(l, r)| (l + r) * 0.5).collect()
    }

    #[cfg(test)]
    pub fn clear(&mut self) {
        self.samples.clear();
    }
}

/// What the visualiser shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Analyser,
    Scope,
    Off,
}

impl Mode {
    /// A click goes to the next: the analyser, the scope, nothing.
    pub fn next(self) -> Mode {
        match self {
            Mode::Analyser => Mode::Scope,
            Mode::Scope => Mode::Off,
            Mode::Off => Mode::Analyser,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Mode::Analyser => "analyser",
            Mode::Scope => "scope",
            Mode::Off => "off",
        }
    }

    pub fn from_id(id: &str) -> Mode {
        match id {
            "scope" => Mode::Scope,
            "off" => Mode::Off,
            _ => Mode::Analyser,
        }
    }
}

/// An in-place radix-2 FFT of `re` and `im` (a power of two long).
pub fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    debug_assert!(n.is_power_of_two() && im.len() == n);
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let angle = -std::f32::consts::TAU / len as f32;
        let (wr, wi) = (angle.cos(), angle.sin());
        for start in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0f32, 0.0f32);
            for k in 0..len / 2 {
                let (a, b) = (start + k, start + k + len / 2);
                let (tr, ti) = (re[b] * cr - im[b] * ci, re[b] * ci + im[b] * cr);
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
                let next = cr * wr - ci * wi;
                ci = cr * wi + ci * wr;
                cr = next;
            }
        }
        len <<= 1;
    }
}

/// The strength of each frequency up to the Nyquist, from `SIZE` samples (Hann-windowed), 0 to about 1 for a full-scale tone.
pub fn spectrum(samples: &[f32]) -> Vec<f32> {
    let mut re = vec![0.0f32; SIZE];
    let mut im = vec![0.0f32; SIZE];
    for (i, r) in re.iter_mut().enumerate() {
        let w = 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / (SIZE - 1) as f32).cos();
        *r = samples.get(i).copied().unwrap_or(0.0) * w;
    }
    fft(&mut re, &mut im);
    (0..SIZE / 2).map(|k| (re[k] * re[k] + im[k] * im[k]).sqrt() / (SIZE as f32 / 4.0)).collect()
}

/// The analyser: bars that rise at once and fall slowly, with a peak mark that hangs a moment.
#[derive(Clone, Debug)]
pub struct Analyser {
    pub bars: [f32; BARS],
    pub peaks: [f32; BARS],
    hang: [u8; BARS],
}

impl Default for Analyser {
    fn default() -> Self {
        Analyser { bars: [0.0; BARS], peaks: [0.0; BARS], hang: [0; BARS] }
    }
}

impl Analyser {
    /// Takes up the latest sound at `rate`: bars are on a log scale from 50 Hz to 16 kHz, in pixels (0 to 16).
    pub fn update(&mut self, samples: &[f32], rate: u32) {
        let spec = spectrum(samples);
        let bin_hz = rate.max(8000) as f32 / SIZE as f32;
        let (lo, hi) = (50.0f32, (16000.0f32).min(rate as f32 * 0.45));
        for b in 0..BARS {
            let from = lo * (hi / lo).powf(b as f32 / BARS as f32);
            let to = lo * (hi / lo).powf((b + 1) as f32 / BARS as f32);
            let (i0, i1) = (((from / bin_hz) as usize).min(SIZE / 2 - 1), ((to / bin_hz).ceil() as usize).clamp(1, SIZE / 2));
            let top = spec[i0..i1.max(i0 + 1).min(SIZE / 2)].iter().copied().fold(0.0f32, f32::max);
            // Decibels from -60 up to 0 across the bar's height; a little tilt so the highs aren't always low.
            let db = 20.0 * top.max(1e-6).log10() + 3.0 * b as f32 / BARS as f32 * 3.0;
            let height = ((db + 54.0) / 54.0 * HEIGHT as f32).clamp(0.0, HEIGHT as f32);
            self.bars[b] = if height > self.bars[b] { height } else { (self.bars[b] - 0.8).max(height).max(0.0) };
            if self.bars[b] >= self.peaks[b] {
                self.peaks[b] = self.bars[b];
                self.hang[b] = 12;
            } else if self.hang[b] > 0 {
                self.hang[b] -= 1;
            } else {
                self.peaks[b] = (self.peaks[b] - 0.4).max(self.bars[b]);
            }
        }
    }

    /// Lets the bars fall with nothing playing.
    pub fn fall(&mut self) {
        self.update(&[], 44_100);
    }

    pub fn is_still(&self) -> bool {
        self.bars.iter().chain(self.peaks.iter()).all(|b| *b <= 0.0)
    }
}

/// The scope: `SCOPE_POINTS` rows (0 to 15) of the wave, starting where it rises through zero so it holds still.
pub fn scope(samples: &[f32]) -> [u8; SCOPE_POINTS] {
    let start = samples.windows(2).take(samples.len().saturating_sub(SCOPE_POINTS * 2)).position(|w| w[0] <= 0.0 && w[1] > 0.0).unwrap_or(0);
    let mut out = [HEIGHT as u8 / 2; SCOPE_POINTS];
    for (i, o) in out.iter_mut().enumerate() {
        let v = samples.get(start + i * 2).copied().unwrap_or(0.0).clamp(-1.0, 1.0);
        *o = ((1.0 - v) * 0.5 * (HEIGHT as f32 - 1.0)).round().clamp(0.0, HEIGHT as f32 - 1.0) as u8;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f32, rate: u32, n: usize, level: f32) -> Vec<f32> {
        (0..n).map(|i| (i as f32 / rate as f32 * hz * std::f32::consts::TAU).sin() * level).collect()
    }

    #[test]
    fn the_fft_finds_a_tones_frequency() {
        let rate = 44_100;
        let spec = spectrum(&tone(2756.25, rate, SIZE, 1.0)); // bin 64 exactly
        let top = spec.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).unwrap().0;
        assert_eq!(top, 64);
        assert!(spec[64] > 0.8 && spec[64] < 1.3, "{}", spec[64]);
        assert!(spec[200] < 0.01);
    }

    #[test]
    fn the_analyser_lights_the_bar_of_the_tone_and_falls_after() {
        let mut a = Analyser::default();
        a.update(&tone(1000.0, 44_100, SIZE, 0.8), 44_100);
        let loud = (0..BARS).max_by(|&x, &y| a.bars[x].total_cmp(&a.bars[y])).unwrap();
        // 1 kHz is a little under halfway on 50 Hz to 16 kHz, on a log scale: bar 10 or so.
        assert!((8..=12).contains(&loud), "{loud}");
        assert!(a.bars[loud] > 8.0 && a.bars[0] < 3.0 && a.bars[BARS - 1] < 3.0);
        let before = a.bars[loud];
        a.fall();
        assert!(a.bars[loud] < before && a.peaks[loud] >= a.bars[loud]);
        for _ in 0..100 {
            a.fall();
        }
        assert!(a.is_still());
    }

    #[test]
    fn the_scope_follows_the_wave_and_starts_at_a_rising_zero() {
        let wave = tone(441.0, 44_100, 1024, 1.0);
        let rows = scope(&wave);
        assert!(rows.iter().any(|&r| r <= 1) && rows.iter().any(|&r| r >= 14));
        assert_eq!(scope(&[0.0; 200]), [8u8; SCOPE_POINTS]);
    }

    #[test]
    fn the_tap_keeps_the_latest_and_pads_before() {
        let mut tap = Tap::default();
        for i in 0..5000 {
            tap.push([i as f32, i as f32]);
        }
        let last = tap.latest(3);
        assert_eq!(last, vec![4997.0, 4998.0, 4999.0]);
        tap.clear();
        assert_eq!(tap.latest(2), vec![0.0, 0.0]);
        assert_eq!(Mode::Off.next(), Mode::Analyser);
    }
}
