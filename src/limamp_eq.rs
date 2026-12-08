//! LimAmp's equaliser: a preamp and ten peaking filters (biquads) in the output path, at the centres Winamp's
//! equaliser has. Changes move the gains a little at a time, so a slider dragged or a preset chosen is heard as a
//! sweep and never as a click. No egui here: the window is `limamp_host.rs`.

/// The centre of each band, in hertz.
pub const BANDS: [f32; 10] = [60.0, 170.0, 310.0, 600.0, 1000.0, 3000.0, 6000.0, 12000.0, 14000.0, 16000.0];
/// How far a slider goes either way, in decibels.
pub const RANGE: f32 = 12.0;
/// How wide each peak is (a quality factor; about an octave).
const Q: f32 = 1.2;
/// Frames between each step of a gain towards its target.
const BLOCK: usize = 32;
/// How far a gain moves in one step, in decibels: twelve decibels take about 90 milliseconds at 44.1 kHz.
const STEP_DB: f32 = 0.15;

/// What the person has set.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub on: bool,
    /// Whether a preset is picked for each track by its name (kept; the window shows it).
    pub auto: bool,
    pub preamp: f32,
    pub gains: [f32; 10],
}

impl Default for Settings {
    fn default() -> Self {
        Settings { on: true, auto: false, preamp: 0.0, gains: [0.0; 10] }
    }
}

impl Settings {
    /// The levels the filters work to: all flat when it's off.
    fn targets(&self) -> [f32; 11] {
        let mut out = [0.0; 11];
        if self.on {
            out[0] = self.preamp.clamp(-RANGE, RANGE);
            for (o, g) in out[1..].iter_mut().zip(self.gains) {
                *o = g.clamp(-RANGE, RANGE);
            }
        }
        out
    }
}

/// A named set of levels.
#[derive(Clone, Debug, PartialEq)]
pub struct Preset {
    pub name: String,
    pub preamp: f32,
    pub gains: [f32; 10],
}

/// The ones that come with LimAmp.
pub fn builtin_presets() -> Vec<Preset> {
    let p = |name: &str, gains: [f32; 10]| Preset { name: name.to_string(), preamp: 0.0, gains };
    vec![
        p("Flat", [0.0; 10]),
        p("Bass boost", [8.0, 6.0, 4.0, 1.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
        p("Treble boost", [0.0, 0.0, 0.0, 0.0, 0.0, 1.5, 4.0, 6.0, 7.0, 8.0]),
        p("Rock", [5.0, 3.0, -4.0, -6.0, -2.0, 3.0, 6.0, 7.0, 7.0, 7.0]),
        p("Pop", [-2.0, 3.0, 5.0, 6.0, 4.0, 0.0, -2.0, -2.0, -2.0, -2.0]),
        p("Dance", [7.0, 5.0, 2.0, 0.0, 0.0, -4.0, -5.0, -5.0, 0.0, 0.0]),
        p("Vocal", [-3.0, -3.0, -2.0, 2.0, 5.0, 5.0, 4.0, 2.0, 0.0, -2.0]),
        p("Classical", [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -5.0, -5.0, -5.0, -7.0]),
    ]
}

/// A preset as a line: `name | preamp | ten gains`, in decibels.
pub fn preset_to_line(p: &Preset) -> String {
    let gains: Vec<String> = p.gains.iter().map(|g| format!("{g:.1}")).collect();
    format!("{} | {:.1} | {}", p.name.replace(['|', '\n', '\r'], " ").trim(), p.preamp, gains.join(" "))
}

pub fn preset_from_line(line: &str) -> Option<Preset> {
    let mut parts = line.split('|');
    let name = parts.next()?.trim().to_string();
    let preamp: f32 = parts.next()?.trim().parse().ok()?;
    let values: Vec<f32> = parts.next()?.split_whitespace().filter_map(|v| v.parse().ok()).collect();
    if name.is_empty() || values.len() != 10 {
        return None;
    }
    let mut gains = [0.0; 10];
    for (g, v) in gains.iter_mut().zip(values) {
        *g = v.clamp(-RANGE, RANGE);
    }
    Some(Preset { name, preamp: preamp.clamp(-RANGE, RANGE), gains })
}

#[derive(Clone, Copy, Default)]
struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
}

impl Biquad {
    /// A peaking filter (RBJ's cookbook) of `db` at `hz`.
    fn peaking(rate: f32, hz: f32, db: f32) -> Biquad {
        let a = 10f32.powf(db / 40.0);
        let w = std::f32::consts::TAU * hz / rate;
        let alpha = w.sin() / (2.0 * Q);
        let a0 = 1.0 + alpha / a;
        Biquad { b0: (1.0 + alpha * a) / a0, b1: -2.0 * w.cos() / a0, b2: (1.0 - alpha * a) / a0, a1: -2.0 * w.cos() / a0, a2: (1.0 - alpha / a) / a0 }
    }

    /// The gain in decibels at a frequency.
    fn response_db(&self, rate: f32, hz: f32) -> f32 {
        let w = std::f32::consts::TAU * hz / rate;
        let (c1, s1, c2, s2) = (w.cos(), w.sin(), (2.0 * w).cos(), (2.0 * w).sin());
        let (nr, ni) = (self.b0 + self.b1 * c1 + self.b2 * c2, -(self.b1 * s1 + self.b2 * s2));
        let (dr, di) = (1.0 + self.a1 * c1 + self.a2 * c2, -(self.a1 * s1 + self.a2 * s2));
        10.0 * ((nr * nr + ni * ni) / (dr * dr + di * di).max(1e-12)).max(1e-12).log10()
    }
}

/// The filters at work on a stream of stereo frames.
pub struct Equaliser {
    rate: f32,
    target: [f32; 11],
    now: [f32; 11],
    coefficients: [Biquad; 10],
    /// Each band's two delay values, for left and right.
    state: [[[f32; 2]; 2]; 10],
    preamp: f32,
    count: usize,
}

impl Equaliser {
    pub fn new(rate: u32) -> Equaliser {
        let mut e = Equaliser { rate: rate.max(8000) as f32, target: [0.0; 11], now: [0.0; 11], coefficients: [Biquad::default(); 10], state: [[[0.0; 2]; 2]; 10], preamp: 1.0, count: 0 };
        e.recompute();
        e
    }

    pub fn set_rate(&mut self, rate: u32) {
        self.rate = rate.max(8000) as f32;
        self.recompute();
    }

    pub fn set(&mut self, settings: &Settings) {
        self.target = settings.targets();
    }

    /// Whether the sound passes through unchanged now.
    pub fn is_flat(&self) -> bool {
        self.target.iter().chain(self.now.iter()).all(|g| g.abs() < 1e-4)
    }

    fn recompute(&mut self) {
        for i in 0..10 {
            self.coefficients[i] = if BANDS[i] < self.rate * 0.45 { Biquad::peaking(self.rate, BANDS[i], self.now[i + 1]) } else { Biquad { b0: 1.0, ..Biquad::default() } };
        }
        self.preamp = 10f32.powf(self.now[0] / 20.0);
    }

    /// Moves each gain a step towards its target; true if any moved.
    fn glide(&mut self) -> bool {
        let mut moved = false;
        for (n, t) in self.now.iter_mut().zip(self.target) {
            if (*n - t).abs() > 1e-5 {
                *n = if (t - *n).abs() <= STEP_DB { t } else { *n + STEP_DB * (t - *n).signum() };
                moved = true;
            }
        }
        if moved {
            self.recompute();
        }
        moved
    }

    /// One stereo frame through the preamp and the ten filters.
    pub fn process(&mut self, frame: [f32; 2]) -> [f32; 2] {
        self.count += 1;
        if self.count >= BLOCK {
            self.count = 0;
            self.glide();
        }
        if self.is_flat() {
            return frame;
        }
        let mut out = frame;
        for (ch, sample) in out.iter_mut().enumerate() {
            let mut x = *sample * self.preamp;
            for band in 0..10 {
                // Bands at nothing are left out (their filter is the identity, but costs).
                if self.now[band + 1].abs() < 1e-4 && self.target[band + 1].abs() < 1e-4 {
                    continue;
                }
                let c = self.coefficients[band];
                let z = &mut self.state[band][ch];
                let y = c.b0 * x + z[0];
                z[0] = c.b1 * x - c.a1 * y + z[1];
                z[1] = c.b2 * x - c.a2 * y;
                x = y;
            }
            *sample = x;
        }
        out
    }
}

/// The curve the sliders make, as decibels at `points` frequencies from 30 Hz to 18 kHz (the window draws it).
pub fn curve(settings: &Settings, rate: u32, points: usize) -> Vec<f32> {
    let g = settings.targets();
    let rate = rate.max(8000) as f32;
    (0..points)
        .map(|i| {
            let hz = 30.0 * (18000.0f32 / 30.0).powf(i as f32 / (points.max(2) - 1) as f32);
            (0..10).filter(|&b| BANDS[b] < rate * 0.45).map(|b| Biquad::peaking(rate, BANDS[b], g[b + 1]).response_db(rate, hz)).sum::<f32>() + g[0]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gain_at(settings: &Settings, hz: f32) -> f32 {
        let rate = 44_100;
        let mut e = Equaliser::new(rate);
        e.set(settings);
        // Let the gains arrive.
        for _ in 0..rate {
            e.process([0.0, 0.0]);
        }
        let mut peak = 0.0f32;
        for n in 0..rate / 2 {
            let x = (n as f32 / rate as f32 * hz * std::f32::consts::TAU).sin() * 0.1;
            let y = e.process([x, x])[0];
            if n > rate / 4 {
                peak = peak.max(y.abs());
            }
        }
        20.0 * (peak / 0.1).log10()
    }

    #[test]
    fn flat_passes_everything_unchanged() {
        let mut e = Equaliser::new(44_100);
        e.set(&Settings::default());
        assert!(e.is_flat());
        assert_eq!(e.process([0.3, -0.2]), [0.3, -0.2]);
    }

    #[test]
    fn a_band_lifts_its_own_centre_and_leaves_far_away_alone() {
        let mut s = Settings::default();
        s.gains[4] = 12.0;
        assert!((gain_at(&s, 1000.0) - 12.0).abs() < 0.6, "{}", gain_at(&s, 1000.0));
        assert!(gain_at(&s, 60.0).abs() < 1.5);
        s.gains[4] = -12.0;
        assert!((gain_at(&s, 1000.0) + 12.0).abs() < 0.6);
    }

    #[test]
    fn the_preamp_and_the_on_switch_work() {
        let mut s = Settings { preamp: 6.0, ..Settings::default() };
        assert!((gain_at(&s, 440.0) - 6.0).abs() < 0.3);
        s.on = false;
        assert!(gain_at(&s, 440.0).abs() < 0.05, "off is flat");
    }

    #[test]
    fn a_change_glides_rather_than_jumping() {
        let mut e = Equaliser::new(44_100);
        e.set(&Settings { preamp: 12.0, ..Settings::default() });
        let first = e.process([0.1, 0.1])[0];
        assert!((first - 0.1).abs() < 0.01, "the first frame is still near the old level: {first}");
        for _ in 0..44_100 {
            e.process([0.0, 0.0]);
        }
        assert!((e.process([0.1, 0.1])[0] - 0.1 * 3.98).abs() < 0.01);
    }

    #[test]
    fn the_curve_follows_the_sliders_and_presets_round_trip() {
        let mut s = Settings::default();
        s.gains[0] = 10.0;
        let c = curve(&s, 44_100, 100);
        assert!(c[11] > 8.0 && c[99].abs() < 1.0, "{c:?}");
        let p = builtin_presets().remove(3);
        assert_eq!(preset_from_line(&preset_to_line(&p)), Some(p));
        assert_eq!(preset_from_line("nonsense"), None);
    }
}
