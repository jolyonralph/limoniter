//! 2020s, spatial audio: luminous, iridescent ribbons floating in smoked glass, one for each part of the spectrum
//! (bass, low mids, high mids, presence and air). Each swells, thickens and glows with its own part; a beat in it
//! sends a bright pulse travelling along it and a brief bloom through the glass; treble shimmers along the edges and
//! throws off sparkles; stereo spreads the ribbons apart, near and far and to either side, and mono draws them
//! together; and their colours drift with the brightness of the music. In the corner, one label of great
//! self-importance, and along the top a row of options in the same style.
//!
//! The glass answers the mouse (see `field`): the pointer is a gravity well the ribbons bend towards, a quick
//! movement leaves a wake of ripples, a click sends out a shockwave, a drag turns the whole field in 3D (the ribbons
//! have real depth, and are drawn in perspective), and the scroll wheel pushes them deeper or brings them forward.

use super::field::{Field, View};
use super::{Action, Controls, Inputs, Shown, ease, ribbon_strip};
use eframe::egui::{self, Color32, CursorIcon, Id, Painter, Pos2, Rect, Sense, Stroke, Ui, Vec2, ecolor::Hsva, pos2, vec2};

/// The look's own label, part of the joke: kept in English capitals, never translated (as are its options' names).
const LABEL: &str = "SPATIAL ENGINE";

/// How hard everything reacts: the ribbons' swing, the size of a beat's pulse, and how many sparks fly.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Energy {
    Calm,
    #[default]
    Balanced,
    Energetic,
}

impl Energy {
    pub fn id(self) -> &'static str {
        match self {
            Energy::Calm => "calm",
            Energy::Balanced => "balanced",
            Energy::Energetic => "energetic",
        }
    }

    pub fn from_id(id: &str) -> Option<Energy> {
        [Energy::Calm, Energy::Balanced, Energy::Energetic].into_iter().find(|e| e.id() == id.trim())
    }

    /// The next, round and round, as the pill is clicked.
    pub fn next(self) -> Energy {
        match self {
            Energy::Calm => Energy::Balanced,
            Energy::Balanced => Energy::Energetic,
            Energy::Energetic => Energy::Calm,
        }
    }

    /// Its pill's name, in the look's English capitals.
    fn label(self) -> &'static str {
        match self {
            Energy::Calm => "CALM",
            Energy::Balanced => "BALANCED",
            Energy::Energetic => "ENERGETIC",
        }
    }

    /// How much the ribbons' swing and thickness are made of their levels.
    pub fn gain(self) -> f32 {
        match self {
            Energy::Calm => 0.6,
            Energy::Balanced => 1.0,
            Energy::Energetic => 1.5,
        }
    }

    /// How big a beat's pulse and bloom are.
    pub fn pulse(self) -> f32 {
        match self {
            Energy::Calm => 0.6,
            Energy::Balanced => 1.0,
            Energy::Energetic => 1.6,
        }
    }

    /// How many sparks fly, against the balanced number.
    pub fn sparks(self) -> f32 {
        match self {
            Energy::Calm => 0.4,
            Energy::Balanced => 1.0,
            Energy::Energetic => 2.2,
        }
    }
}

/// The look's options, chosen on its pills and kept in the settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SpatialPrefs {
    /// The field leans towards the pointer even without a drag, as if following the listener's head.
    pub head_tracking: bool,
    /// Eight ribbons rather than five, a wider field, and motes drifting through the glass.
    pub immersive: bool,
    /// The colours taken from the cover, when there is one.
    pub adaptive: bool,
    pub energy: Energy,
    /// The ribbons hang as curtains of light rather than flowing across.
    pub aurora: bool,
}

impl SpatialPrefs {
    pub fn to_settings(self) -> String {
        format!("spatial_head_tracking={}\nspatial_immersive={}\nspatial_adaptive={}\nspatial_energy={}\nspatial_aurora={}\n", self.head_tracking, self.immersive, self.adaptive, self.energy.id(), self.aurora)
    }

    /// Takes in one line of the settings if it's one of these; false if it isn't.
    pub fn read(&mut self, name: &str, value: &str) -> bool {
        match name {
            "spatial_head_tracking" => self.head_tracking = value.parse().unwrap_or(self.head_tracking),
            "spatial_immersive" => self.immersive = value.parse().unwrap_or(self.immersive),
            "spatial_adaptive" => self.adaptive = value.parse().unwrap_or(self.adaptive),
            "spatial_energy" => self.energy = Energy::from_id(value).unwrap_or(self.energy),
            "spatial_aurora" => self.aurora = value.parse().unwrap_or(self.aurora),
            _ => return false,
        }
        true
    }

    /// How many ribbons there are.
    pub fn ribbons(self) -> usize {
        if self.immersive { IMMERSIVE_RIBBONS } else { RIBBONS }
    }
}

/// How far apart the two channels are, from 0 (the same sound: mono, or silence) to 1 (wide stereo, or one channel
/// alone): the side's share of the sound (its difference) against the mid's (what they share), eased at both ends so
/// the strands part and merge smoothly.
pub fn separation(left: &[f32], right: &[f32]) -> f32 {
    let (mut mid, mut side) = (0.0f64, 0.0f64);
    for (l, r) in left.iter().zip(right) {
        let (m, s) = (f64::from(l + r) * 0.5, f64::from(l - r) * 0.5);
        mid += m * m;
        side += s * s;
    }
    if side <= 1e-12 || mid + side <= 1e-9 {
        return 0.0;
    }
    // One channel alone, or two unrelated, have as much side as mid: a ratio of about 0.7, which counts as wide.
    let ratio = ((side / (mid + side)).sqrt() / 0.55).min(1.0) as f32;
    ratio * ratio * (3.0 - 2.0 * ratio)
}

/// The ribbons, one for each part of the spectrum; eight when immersive.
pub const RIBBONS: usize = 5;
pub const IMMERSIVE_RIBBONS: usize = 8;
/// Where each ribbon's part begins and ends, as fractions of the bands (spaced evenly on a log scale from 60 Hz to
/// 12 kHz): bass to 150 Hz, low mids to 600 Hz, high mids to 2.4 kHz, presence to 6 kHz, and air above. Immersive
/// splits them finer: sub-bass to 90 Hz, bass, low mids to 300 Hz and to 600 Hz, mids to 1.2 kHz, upper mids,
/// presence and air.
const SPLITS: [f32; RIBBONS + 1] = [0.0, 0.173, 0.435, 0.696, 0.869, 1.0];
const SPLITS_IMMERSIVE: [f32; IMMERSIVE_RIBBONS + 1] = [0.0, 0.0765, 0.173, 0.304, 0.435, 0.565, 0.696, 0.869, 1.0];
/// Each ribbon's waves along its length, how fast they travel, and where they start.
const WAVES: [f32; IMMERSIVE_RIBBONS] = [0.7, 1.05, 1.5, 2.1, 2.8, 1.25, 1.8, 3.3];
const SPEEDS: [f32; IMMERSIVE_RIBBONS] = [0.9, 1.25, 1.7, 2.3, 3.0, 1.45, 2.0, 3.5];
const PHASES: [f32; IMMERSIVE_RIBBONS] = [0.0, 1.9, 3.7, 5.1, 2.6, 4.4, 0.9, 6.0];
/// With the sound in stereo, how far each ribbon moves up or down, and how near (1) or far (-1) it comes; and where
/// in the glass's depth each sits anyway.
const SPREAD: [f32; IMMERSIVE_RIBBONS] = [0.0, -0.55, 0.55, -1.0, 1.0, -0.3, 0.3, 0.8];
const DEPTH: [f32; IMMERSIVE_RIBBONS] = [0.5, -0.4, 0.25, -0.9, 0.85, -0.15, 0.6, -0.7];
const LAYER: [f32; IMMERSIVE_RIBBONS] = [0.0, -0.35, 0.3, -0.6, 0.55, -0.15, 0.15, 0.7];
/// How a beat is told: a band's level jumping by this much in a frame, to this much above its own recent average;
/// and how soon after one beat another can come, in seconds.
pub const ONSET_JUMP: f32 = 0.08;
pub const ONSET_ABOVE: f32 = 0.1;
pub const ONSET_GAP: f32 = 0.12;
/// How fast a beat's pulse runs along a ribbon (lengths a second), and how long a sparkle lasts.
const PULSE_SPEED: f32 = 1.5;
const SPARK_LIFE: f32 = 0.6;
const MOST_SPARKS: f32 = 32.0;
/// The motes drifting through the glass when immersive, and the number that places them.
const MOTES: u32 = 28;
const MOTE_SEED: u32 = 7;

/// Each ribbon's level, for `count` ribbons (five or eight): the average of the bands in its part of the spectrum.
pub fn band_energies(levels: &[f32], count: usize) -> Vec<f32> {
    let splits: &[f32] = if count == IMMERSIVE_RIBBONS { &SPLITS_IMMERSIVE } else { &SPLITS };
    let len = levels.len();
    (0..splits.len() - 1)
        .map(|i| {
            if len == 0 {
                return 0.0;
            }
            let from = ((splits[i] * len as f32).round() as usize).min(len - 1);
            let to = ((splits[i + 1] * len as f32).round() as usize).clamp(from + 1, len);
            levels[from..to].iter().sum::<f32>() / (to - from) as f32
        })
        .collect()
}

/// Where the music's weight is across the bands, from 0 (all bass) to 1 (all treble); the middle for silence.
pub fn centroid(levels: &[f32]) -> f32 {
    let total: f32 = levels.iter().sum();
    if total < 1e-4 || levels.len() < 2 {
        return 0.5;
    }
    levels.iter().enumerate().map(|(i, l)| i as f32 * l).sum::<f32>() / total / (levels.len() - 1) as f32
}

/// The cover's dominant colours, for the adaptive palette: its pixels' hues gathered in twelve, weighted by how vivid
/// each is, and the strongest few (up to three) taken, each the average of its pixels. A grey cover has none.
pub fn dominant_colours(rgba: &[u8]) -> Vec<Hsva> {
    let mut bins = [(0.0f32, [0.0f32; 3]); 12];
    let mut total = 0.0;
    for p in rgba.as_chunks::<4>().0 {
        let colour = Hsva::from(Color32::from_rgb(p[0], p[1], p[2]));
        if colour.s < 0.25 || colour.v < 0.2 {
            continue;
        }
        let weight = colour.s * colour.v;
        let bin = ((colour.h.rem_euclid(1.0) * 12.0) as usize).min(11);
        bins[bin].0 += weight;
        for (sum, c) in bins[bin].1.iter_mut().zip([p[0], p[1], p[2]]) {
            *sum += f32::from(c) * weight;
        }
        total += weight;
    }
    let mut order: Vec<usize> = (0..12).filter(|b| bins[*b].0 > 0.0 && bins[*b].0 >= total * 0.08).collect();
    order.sort_by(|a, b| bins[*b].0.total_cmp(&bins[*a].0));
    order
        .into_iter()
        .take(3)
        .map(|b| {
            let (weight, sum) = bins[b];
            let mean = Hsva::from(Color32::from_rgb((sum[0] / weight) as u8, (sum[1] / weight) as u8, (sum[2] / weight) as u8));
            Hsva::new(mean.h, mean.s.max(0.55), 1.0, 1.0)
        })
        .collect()
}

/// The colours the ribbons are drawn in: the cover's, when adaptive and it has some; otherwise none, for the
/// iridescent colours of their own.
pub fn palette(prefs: SpatialPrefs, cover: Option<&[Hsva]>) -> Option<&[Hsva]> {
    cover.filter(|c| prefs.adaptive && !c.is_empty())
}

/// Beats, told apart in each part of the spectrum: a sudden jump in its level, well above where it has lately been,
/// and not too soon after the last.
#[derive(Clone, Debug, Default)]
pub struct Onsets {
    slow: Vec<f32>,
    last: Vec<f32>,
    since: Vec<f32>,
}

impl Onsets {
    /// Takes the parts' levels a frame `dt` seconds after the last; says which have a beat.
    pub fn feed(&mut self, levels: &[f32], dt: f32) -> Vec<bool> {
        if self.slow.len() != levels.len() {
            self.slow = vec![0.0; levels.len()];
            self.last = vec![0.0; levels.len()];
            self.since = vec![1.0; levels.len()];
        }
        (0..levels.len())
            .map(|i| {
                self.since[i] += dt;
                let beat = levels[i] - self.last[i] > ONSET_JUMP && levels[i] > self.slow[i] + ONSET_ABOVE && self.since[i] >= ONSET_GAP;
                if beat {
                    self.since[i] = 0.0;
                }
                self.last[i] = levels[i];
                ease(&mut self.slow[i], levels[i], 0.4, dt);
                beat
            })
            .collect()
    }
}

/// One ribbon: its level (eased, quick to rise and a little slower to fall), where it sits between left and right,
/// its bloom after a beat, and the pulses running along it (how far along each has got).
#[derive(Clone, Debug, Default)]
pub struct Strand {
    pub level: f32,
    pub pan: f32,
    pub bloom: f32,
    pub pulses: Vec<f32>,
}

/// A sparkle thrown off a ribbon's edge by the treble.
#[derive(Clone, Copy, Debug)]
struct Spark {
    ribbon: usize,
    along: f32,
    above: bool,
    life: f32,
}

/// A point of a ribbon on the screen.
#[derive(Clone, Copy, Debug)]
struct Point {
    at: Pos2,
    /// Half its thickness there, as drawn.
    thick: f32,
    twist: f32,
    /// Lit by a passing pulse.
    lit: f32,
    /// How bright it is along its length (an aurora's curtains fade upwards).
    fade: f32,
    /// Lit by the pointer's nearness and by shockwaves.
    touched: f32,
}

/// The ribbons, what moves them, and the glass under the mouse.
#[derive(Debug)]
pub struct Ribbons {
    pub strands: Vec<Strand>,
    pub separation: f32,
    pub treble: f32,
    /// The colours' starting hue, drifting with the music's brightness.
    pub hue: f32,
    /// How hard they react, from the options.
    pub energy: Energy,
    pub field: Field,
    targets: Vec<f32>,
    target_separation: f32,
    target_hue: f32,
    target_treble: f32,
    onsets: Onsets,
    sparks: Vec<Spark>,
    seed: u64,
    head_tracking: bool,
    /// Seconds of playing: what moves the ribbons along. They stand still when nothing plays.
    time: f32,
}

impl Ribbons {
    pub fn new(seed: u64) -> Ribbons {
        Ribbons {
            strands: vec![Strand::default(); RIBBONS],
            separation: 0.0,
            treble: 0.0,
            hue: 0.55,
            energy: Energy::Balanced,
            field: Field::default(),
            targets: vec![0.0; RIBBONS],
            target_separation: 0.0,
            target_hue: 0.55,
            target_treble: 0.0,
            onsets: Onsets::default(),
            sparks: Vec::new(),
            seed: (seed ^ 0xD1B5_4A32_D192_ED03).max(1),
            head_tracking: false,
            time: 0.0,
        }
    }

    fn unit(&mut self) -> f32 {
        let mut x = self.seed;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.seed = x;
        (x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40) as f32 / (1u64 << 24) as f32
    }

    pub fn advance(&mut self, inputs: &Inputs, prefs: SpatialPrefs, dt: f32) {
        let count = prefs.ribbons();
        self.energy = prefs.energy;
        self.head_tracking = prefs.head_tracking;
        self.strands.resize_with(count, Strand::default);
        let playing = inputs.playing;
        let (left, right) = if playing { (band_energies(&inputs.bands[0].levels, count), band_energies(&inputs.bands[1].levels, count)) } else { (vec![0.0; count], vec![0.0; count]) };
        let levels: Vec<f32> = left.iter().zip(&right).map(|(l, r)| (l + r) * 0.5).collect();
        self.targets.clone_from(&levels);
        let beats = if playing { self.onsets.feed(&levels, dt) } else { vec![false; count] };
        let pulse = prefs.energy.pulse();
        for (i, strand) in self.strands.iter_mut().enumerate() {
            let quick = if levels[i] > strand.level { 0.03 } else { 0.15 };
            ease(&mut strand.level, levels[i], quick, dt);
            let pan = if left[i] + right[i] > 0.02 { (right[i] - left[i]) / (left[i] + right[i]) } else { 0.0 };
            ease(&mut strand.pan, pan, 0.25, dt);
            if beats[i] {
                strand.pulses.push(0.0);
                if strand.pulses.len() > 4 {
                    strand.pulses.remove(0);
                }
                strand.bloom = pulse;
            }
            for p in &mut strand.pulses {
                *p += dt * PULSE_SPEED;
            }
            strand.pulses.retain(|p| *p < 1.15);
            strand.bloom = if strand.bloom > 0.01 { strand.bloom * (-dt / 0.2).exp() } else { 0.0 };
        }
        self.target_separation = if playing {
            let n = (inputs.rate as usize / 20).max(64);
            let tail = |s: &[f32]| s[s.len().saturating_sub(n)..].to_vec();
            separation(&tail(inputs.samples[0]), &tail(inputs.samples[1]))
        } else {
            0.0
        };
        ease(&mut self.separation, self.target_separation, 0.25, dt);
        // The treble: the top two parts of the spectrum.
        self.target_treble = (levels[count - 2] + levels[count - 1]) * 0.5;
        let quick = if self.target_treble > self.treble { 0.05 } else { 0.2 };
        ease(&mut self.treble, self.target_treble, quick, dt);
        if playing && levels.iter().sum::<f32>() > 0.05 {
            let all: Vec<f32> = inputs.bands[0].levels.iter().zip(&inputs.bands[1].levels).map(|(l, r)| (l + r) * 0.5).collect();
            self.target_hue = 0.62 - 0.5 * centroid(&all);
        }
        ease(&mut self.hue, self.target_hue, 1.5, dt);
        for spark in &mut self.sparks {
            spark.life -= dt;
        }
        self.sparks.retain(|s| s.life > 0.0 && s.ribbon < count);
        if playing {
            // Sparkles come with the treble, a few a second, off the upper ribbons' edges.
            let most = (MOST_SPARKS * prefs.energy.sparks()) as usize;
            let mut due = self.treble * 40.0 * prefs.energy.sparks() * dt;
            while due > 0.0 && self.sparks.len() < most {
                if self.unit() < due {
                    let ribbon = count / 2 + (self.unit() * (count - count / 2) as f32) as usize;
                    let along = 0.08 + self.unit() * 0.84;
                    let above = self.unit() < 0.5;
                    self.sparks.push(Spark { ribbon: ribbon.min(count - 1), along, above, life: SPARK_LIFE });
                }
                due -= 1.0;
            }
            self.time += dt;
        }
        self.field.advance(dt, prefs.head_tracking);
    }

    pub fn settling(&self) -> bool {
        let near = |a: f32, b: f32| (a - b).abs() <= 0.003;
        self.strands.iter().zip(&self.targets).any(|(s, t)| !near(s.level, *t) || !s.pulses.is_empty() || s.bloom > 0.0) || !near(self.separation, self.target_separation) || !near(self.treble, self.target_treble) || !near(self.hue, self.target_hue) || !self.sparks.is_empty() || self.field.settling(self.head_tracking)
    }

    /// How many sparkles are flying.
    #[cfg(test)]
    pub fn sparkles(&self) -> usize {
        self.sparks.len()
    }

    /// How far ribbon `i` swings either way, as a share of the strip's height: more with its part's level (as hard as
    /// the energy option says), and more again in a bloom.
    pub fn amplitude(&self, i: usize) -> f32 {
        let s = &self.strands[i];
        (0.035 + 0.26 * s.level * self.energy.gain()) * (1.0 + 0.45 * s.bloom)
    }

    /// Ribbon `i` at `u` along it (0 to 1), in the field's own space (points from its middle: across, down, into the
    /// glass): its middle, half its thickness, its twist, how lit it is by a passing pulse, and how bright it is along
    /// its length.
    fn at(&self, i: usize, u: f32, size: Vec2, prefs: SpatialPrefs, ray: i32) -> ([f32; 3], f32, f32, f32, f32) {
        let s = &self.strands[i];
        let n = self.strands.len();
        let (w, h, t, tau) = (size.x, size.y, self.time, std::f32::consts::TAU);
        let wide = if prefs.immersive { 1.3 } else { 1.0 };
        let z = (LAYER[i] * 0.5 + DEPTH[i] * self.separation * 0.8) * h * wide;
        let swing = self.amplitude(i) * (tau * WAVES[i] * u + SPEEDS[i] * t + PHASES[i]).sin();
        let drift = 0.03 * (tau * WAVES[i] * 2.1 * u - 0.7 * t + i as f32).sin();
        let twist = (tau * (0.7 * u + i as f32 * 0.21) + 0.5 * t).cos();
        let lit = s.pulses.iter().map(|p| (-((u - p) / 0.07).powi(2)).exp()).sum::<f32>().min(1.0) * self.energy.pulse().min(1.2);
        let level = s.level * self.energy.gain();
        if prefs.aurora {
            // A curtain of a few thin rays hanging from the top, brightest at their feet, swaying across with its part
            // of the music: a gentle sway, less than one wave down the height, so they hang rather than zigzag.
            let across = w * if prefs.immersive { 0.96 } else { 0.86 };
            let gap = across / n as f32;
            let phase = PHASES[i] + ray as f32 * 1.3;
            let sway = self.amplitude(i) * (tau * WAVES[i] * 0.35 * u + SPEEDS[i] * 0.6 * t + phase).sin();
            let x = ((i as f32 + 0.5) / n as f32 - 0.5) * across + ray as f32 * gap * 0.16 + s.pan * self.separation * w * 0.04 + (sway * 0.8 + drift * 0.5) * h;
            let y = (u - 0.5) * h * 0.92;
            let thick = gap * (0.02 + 0.06 * level) * (0.7 + 0.3 * twist.abs()) * (1.0 + 0.6 * lit) + 0.7;
            return ([x, y, z], thick, twist, lit, 0.04 + 0.96 * u.powf(1.3));
        }
        let taper = (u * std::f32::consts::PI).sin().max(0.0).powf(0.7);
        let across = w * if prefs.immersive { 1.04 } else { 1.0 };
        let x = (u - 0.5) * across + s.pan * self.separation * w * 0.06;
        let y = SPREAD[i] * self.separation * h * 0.26 * wide + taper * h * (swing + drift);
        let thick = taper * h * (0.012 + 0.065 * level) * (0.25 + 0.75 * twist.abs()) * (1.0 + 0.9 * lit) + 0.4;
        ([x, y, z], thick, twist, lit, 1.0)
    }

    /// One point of a ribbon on the screen, seen in the field's turn and depth, with the mouse's pull, the
    /// shockwaves and the wakes on it.
    fn screen(&self, i: usize, u: f32, area: Rect, view: &View, prefs: SpatialPrefs, ray: i32) -> Point {
        let (world, thick, twist, lit, fade) = self.at(i, u, area.size(), prefs, ray);
        let (mut at, scale) = view.project(world);
        let here = view.to_field(at);
        let (pull, glow) = self.field.pull(here);
        let (shove, shocked) = self.field.shove(here);
        let ripple = self.field.ripple(here);
        let across = if prefs.aurora { vec2(ripple, 0.0) } else { vec2(0.0, ripple) };
        at += (pull + shove + across) * view.height;
        Point { at, thick: thick * scale, twist, lit, fade, touched: (glow + shocked).min(1.0) }
    }

    /// Ribbon `i`'s middle line on the screen in `area`: for the tests.
    #[cfg(test)]
    pub fn centre_line(&self, i: usize, area: Rect, prefs: SpatialPrefs, samples: usize) -> Vec<Pos2> {
        let view = View::new(area.center(), area.width(), area.height(), &self.field);
        (0..=samples).map(|k| self.screen(i, k as f32 / samples as f32, area, &view, prefs, 0).at).collect()
    }
}

/// Where the options' pills were last drawn, for the tests to click on, in the order of [`OPTIONS`].
pub const PILL_RECTS: &str = "test-decade-spatial-pills";

/// The options, in the order of their pills.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pill {
    HeadTracking,
    Immersive,
    Adaptive,
    Energy,
    Aurora,
}

pub const OPTIONS: [Pill; 5] = [Pill::HeadTracking, Pill::Immersive, Pill::Adaptive, Pill::Energy, Pill::Aurora];

impl Pill {
    fn label(self, prefs: SpatialPrefs) -> &'static str {
        match self {
            Pill::HeadTracking => "HEAD TRACKING",
            Pill::Immersive => "IMMERSIVE",
            Pill::Adaptive => "ADAPTIVE",
            Pill::Energy => prefs.energy.label(),
            Pill::Aurora => "AURORA",
        }
    }

    fn on(self, prefs: SpatialPrefs) -> bool {
        match self {
            Pill::HeadTracking => prefs.head_tracking,
            Pill::Immersive => prefs.immersive,
            Pill::Adaptive => prefs.adaptive,
            Pill::Energy => prefs.energy != Energy::Balanced,
            Pill::Aurora => prefs.aurora,
        }
    }

    /// The options after a click on this pill.
    pub fn toggled(self, mut prefs: SpatialPrefs) -> SpatialPrefs {
        match self {
            Pill::HeadTracking => prefs.head_tracking = !prefs.head_tracking,
            Pill::Immersive => prefs.immersive = !prefs.immersive,
            Pill::Adaptive => prefs.adaptive = !prefs.adaptive,
            Pill::Energy => prefs.energy = prefs.energy.next(),
            Pill::Aurora => prefs.aurora = !prefs.aurora,
        }
        prefs
    }

    fn tip(self, has_cover: bool) -> &'static str {
        match self {
            Pill::HeadTracking => crate::i18n::tr("Head tracking: the field leans towards the pointer, as if following your head"),
            Pill::Immersive => crate::i18n::tr("Immersive: eight ribbons, a wider field, and motes drifting through the glass"),
            Pill::Adaptive if has_cover => crate::i18n::tr("Adaptive colour: the ribbons take their colours from the cover"),
            Pill::Adaptive => crate::i18n::tr("Adaptive colour: the ribbons take their colours from the cover. This file has none, so they keep their own"),
            Pill::Energy => crate::i18n::tr("How hard everything reacts, calm, balanced or energetic: the swing, the pulses and the sparks. Click for the next"),
            Pill::Aurora => crate::i18n::tr("Aurora: the ribbons hang as curtains of light, waving with the music"),
        }
    }
}

/// Draws the glass and works its mouse and its options.
#[allow(clippy::too_many_arguments)]
pub fn show(ui: &mut Ui, id: Id, rect: Rect, ribbons: &mut Ribbons, controls: &Controls, cover: Option<&[Hsva]>, has_cover: bool, playing: bool, shown: &mut Shown, display_only: bool) {
    let prefs = controls.spatial;
    let radius = (rect.height() * 0.2).min(12.0);
    // For looking at only: the glass and its label, with no pills, and no mouse to turn, pull or push the ribbons.
    if display_only {
        let painter = ui.painter_at(rect);
        paint(&painter, rect, ribbons, prefs, palette(prefs, cover));
        let font = egui::FontId::proportional((rect.height() * 0.12).clamp(6.5, 8.5));
        label(&painter, rect, radius, &font, playing, ribbons, true);
        return;
    }
    // The mouse on the glass: a well where it is, a shockwave where it clicks, a turn as it drags, depth as it scrolls.
    let cursor = if ribbons.field.dragging { CursorIcon::Grabbing } else { CursorIcon::Crosshair };
    let response = ui.interact(rect, id.with("glass"), Sense::click_and_drag()).on_hover_cursor(cursor);
    shown.over_control |= response.hovered();
    let area = field_area(rect, prefs);
    let view = View::new(area.center(), area.width(), area.height(), &ribbons.field);
    let pinned = ribbons.field.pinned.map(|f| view.to_field(rect.min + f * rect.size()));
    let pointer = response.hover_pos().or_else(|| response.interact_pointer_pos().filter(|_| response.dragged())).map(|p| view.to_field(p)).or(pinned);
    ribbons.field.point(pointer);
    if response.dragged() {
        let delta = response.drag_delta();
        ribbons.field.drag(delta.x / rect.width().max(1.0) * 2.4, delta.y / rect.height().max(1.0) * 0.9);
    }
    if response.drag_stopped() {
        ribbons.field.release();
    }
    if response.clicked()
        && let Some(at) = response.interact_pointer_pos()
    {
        ribbons.field.click(view.to_field(at));
    }
    if response.hovered() {
        let mut notches = 0.0;
        ui.input_mut(|i| {
            for event in &i.events {
                if let egui::Event::MouseWheel { unit, delta, .. } = event {
                    notches += match unit {
                        egui::MouseWheelUnit::Point => delta.y / 40.0,
                        egui::MouseWheelUnit::Line | egui::MouseWheelUnit::Page => delta.y,
                    };
                }
            }
            if notches != 0.0 {
                // The wheel moves the strands, not the panel the glass is in.
                i.smooth_scroll_delta = egui::Vec2::ZERO;
            }
        });
        if notches != 0.0 {
            ribbons.field.scroll(notches);
        }
    }
    let painter = ui.painter_at(rect);
    paint(&painter, rect, ribbons, prefs, palette(prefs, cover));
    // The options: glass pills along the top edge, right of the label.
    let font = egui::FontId::proportional((rect.height() * 0.12).clamp(6.5, 8.5));
    let tall = font.size + 5.0;
    let top = rect.top() + 4.0;
    let mut x = rect.right() - radius - 6.0;
    let mut pills = Vec::with_capacity(OPTIONS.len());
    for pill in OPTIONS.iter().rev() {
        let galley = painter.layout_no_wrap(pill.label(prefs).to_string(), font.clone(), Color32::WHITE);
        let width = galley.size().x + 12.0;
        pills.push((*pill, Rect::from_min_size(pos2(x - width, top), vec2(width, tall)), galley));
        x -= width + 4.0;
    }
    pills.reverse();
    let label_end = rect.left() + radius + 18.0 + label_width(&painter, &font);
    let room = pills.first().is_none_or(|(_, place, _)| place.left() > label_end);
    label(&painter, rect, radius, &font, playing, ribbons, room);
    let mut rects = Vec::with_capacity(pills.len());
    for (pill, place, galley) in pills {
        let response = ui.interact(place, id.with(("pill", pill as u8)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(pill.tip(has_cover));
        shown.over_control |= response.hovered();
        let on = pill.on(prefs);
        // Adaptive with no cover to take colours from is shown waiting, not lit.
        let idle = pill == Pill::Adaptive && on && !has_cover;
        let (fill, edge, ink) = match (on && !idle, response.hovered()) {
            (true, _) => (Color32::from_rgba_unmultiplied(110, 230, 255, 46), Color32::from_rgba_unmultiplied(140, 235, 255, 190), Color32::from_rgb(220, 250, 255)),
            (false, true) => (Color32::from_rgba_unmultiplied(255, 255, 255, 22), Color32::from_rgba_unmultiplied(220, 230, 255, 120), Color32::from_rgba_unmultiplied(230, 235, 250, 220)),
            (false, false) => (Color32::from_rgba_unmultiplied(255, 255, 255, 10), Color32::from_rgba_unmultiplied(200, 210, 255, if idle { 90 } else { 60 }), Color32::from_rgba_unmultiplied(225, 230, 245, if idle { 160 } else { 120 })),
        };
        // Smoked behind, so the ribbons passing under it don't wash its name out.
        painter.rect_filled(place, place.height() / 2.0, Color32::from_rgba_unmultiplied(10, 11, 16, 170));
        painter.rect(place, place.height() / 2.0, fill, Stroke::new(0.8, edge), egui::StrokeKind::Inside);
        painter.galley(pos2(place.center().x - galley.size().x / 2.0, place.center().y - galley.size().y / 2.0), galley, ink);
        if response.clicked() {
            shown.actions.push(Action::Spatial(pill.toggled(prefs)));
        }
        rects.push(place);
    }
    ui.ctx().data_mut(|d| d.insert_temp(Id::unique(PILL_RECTS), rects));
}

/// The part of the glass the ribbons fill: all but the rounded ends (a little more of it when immersive).
fn field_area(rect: Rect, prefs: SpatialPrefs) -> Rect {
    let radius = (rect.height() * 0.2).min(12.0);
    let pad = if prefs.immersive { radius * 0.5 } else { radius + 4.0 };
    Rect::from_min_max(pos2(rect.left() + pad, rect.top()), pos2(rect.right() - pad, rect.bottom()))
}

fn label_width(painter: &Painter, font: &egui::FontId) -> f32 {
    LABEL.chars().map(|c| painter.layout_no_wrap(c.to_string(), font.clone(), Color32::WHITE).size().x + font.size * 0.32).sum()
}

/// The label, spaced out, with its dot lit while it plays and brighter on a beat; left out when the pills need the
/// room.
fn label(painter: &Painter, rect: Rect, radius: f32, font: &egui::FontId, playing: bool, ribbons: &Ribbons, room: bool) {
    let bloom = ribbons.strands.iter().map(|s| s.bloom).fold(0.0, f32::max).min(1.0);
    let mut at = pos2(rect.left() + radius + 10.0, rect.top() + 4.0 + (font.size + 5.0) / 2.0);
    let dot = if playing { Color32::from_rgb(110, 230, 255) } else { Color32::from_rgb(90, 96, 110) };
    if playing {
        painter.circle_filled(at, 4.0 + 2.0 * bloom, Color32::from_rgba_unmultiplied(110, 230, 255, (40.0 + 80.0 * bloom) as u8));
    }
    painter.circle_filled(at, 1.8, dot);
    if !room {
        return;
    }
    at.x += 8.0;
    for ch in LABEL.chars() {
        let galley = painter.layout_no_wrap(ch.to_string(), font.clone(), Color32::from_rgba_unmultiplied(225, 230, 245, 150));
        let w = galley.size().x;
        painter.galley(pos2(at.x, at.y - galley.size().y / 2.0), galley, Color32::PLACEHOLDER);
        at.x += w + font.size * 0.32;
    }
}

/// The glass, the pointer's well, the bloom, the motes, the ribbons in perspective (far ones first), the sparkles and
/// the shockwaves' rings.
pub fn paint(painter: &Painter, rect: Rect, ribbons: &Ribbons, prefs: SpatialPrefs, colours: Option<&[Hsva]>) {
    let radius = (rect.height() * 0.2).min(12.0);
    // Smoked glass: nearly black, a little lighter at the top, with a fine rim of light.
    painter.rect_filled(rect, radius, Color32::from_rgb(10, 11, 16));
    let mut haze = egui::Mesh::default();
    super::gradient(&mut haze, Rect::from_min_max(rect.min + vec2(radius, 1.0), pos2(rect.right() - radius, rect.center().y)), Color32::from_rgba_unmultiplied(120, 130, 170, 22), Color32::from_rgba_unmultiplied(120, 130, 170, 0));
    painter.add(haze);
    let h = rect.height();
    let t = ribbons.time;
    let field = &ribbons.field;
    let area = field_area(rect, prefs);
    let view = View::new(area.center(), area.width(), area.height(), field);
    // The pointer's well glows faintly in the glass.
    if field.presence > 0.0 {
        let at = view.to_screen(field.well);
        painter.circle_filled(at, h * 0.5, Color32::from_rgba_unmultiplied(140, 200, 255, (10.0 * field.presence) as u8));
        painter.circle_filled(at, h * 0.2, Color32::from_rgba_unmultiplied(170, 220, 255, (16.0 * field.presence) as u8));
    }
    // A beat's bloom lights the glass for a moment.
    let bloom = ribbons.strands.iter().map(|s| s.bloom).fold(0.0, f32::max).min(1.0);
    if bloom > 0.01 {
        let tint = Color32::from(Hsva::new(ribbons.hue.rem_euclid(1.0), 0.6, 1.0, 0.16 * bloom));
        let mut glow = egui::Mesh::default();
        let mid = rect.center().y;
        super::gradient(&mut glow, Rect::from_min_max(pos2(rect.left() + radius, rect.top() + 2.0), pos2(rect.right() - radius, mid)), Color32::TRANSPARENT, tint);
        super::gradient(&mut glow, Rect::from_min_max(pos2(rect.left() + radius, mid), pos2(rect.right() - radius, rect.bottom() - 2.0)), tint, Color32::TRANSPARENT);
        painter.add(glow);
    }
    if prefs.immersive {
        motes(painter, area, &view, t);
    }
    let samples = if prefs.aurora { 40 } else { ((area.width() / 6.0) as usize).clamp(30, 150) };
    let n = ribbons.strands.len();
    // Far ones first, so near ones are drawn over them.
    let mut order: Vec<(usize, f32)> = (0..n).map(|i| (i, ribbons.at(i, 0.5, area.size(), prefs, 0).0[2])).collect();
    order.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut glow = egui::Mesh::default();
    let mut core = egui::Mesh::default();
    let tau = std::f32::consts::TAU;
    // An aurora's curtain is three rays; a ribbon is one.
    let rays: &[i32] = if prefs.aurora { &[-1, 0, 1] } else { &[0] };
    for (i, ray) in order.into_iter().flat_map(|(i, _)| rays.iter().map(move |r| (i, *r))) {
        let strand = &ribbons.strands[i];
        let points: Vec<Point> = (0..=samples).map(|k| ribbons.screen(i, k as f32 / samples as f32, area, &view, prefs, ray)).collect();
        let mut glow_out = Vec::with_capacity(samples + 1);
        let mut glow_in = Vec::with_capacity(samples + 1);
        let mut core_edges = Vec::with_capacity(samples + 1);
        let mut over = Vec::with_capacity(samples + 1);
        let mut under = Vec::with_capacity(samples + 1);
        for (k, p) in points.iter().enumerate() {
            let u = k as f32 / samples as f32;
            // Across the ribbon: square to the way it runs on the screen (a curtain's edges are its sides).
            let along = (points[(k + 1).min(samples)].at - points[k.saturating_sub(1)].at).normalized();
            let normal = if prefs.aurora {
                vec2(1.0, 0.0)
            } else if along.length() > 0.0 {
                vec2(-along.y, along.x)
            } else {
                vec2(0.0, 1.0)
            };
            let taper = if prefs.aurora { 1.0 } else { (u * std::f32::consts::PI).sin().max(0.0) };
            // The treble's shimmer: fine ripples running along each edge.
            let ripple = |waves: f32, speed: f32, phase: f32| ribbons.treble * ribbons.energy.gain().min(1.3) * h * 0.03 * taper * (tau * waves * u - speed * t + phase).sin();
            let near = (p.thick + ripple(19.0, 11.0, i as f32)).max(0.3);
            let far = (p.thick + ripple(23.0, 13.0, 2.0 * i as f32)).max(0.3);
            let shine = 1.0 - p.twist.abs();
            let whiten = (p.lit + p.touched * 0.8).min(1.0);
            let colour = |a: f32, shift: f32| -> Color32 {
                let alpha = (a * p.fade * (0.8 + 0.2 * DEPTH[i] * ribbons.separation) * (1.0 + 0.6 * p.touched)).min(1.0);
                let (hue, saturation) = match colours {
                    Some(palette) => {
                        let base = palette[i % palette.len()];
                        (base.h + 0.03 * p.twist + 0.02 * u + shift * 0.3, base.s * (0.6 + 0.4 * shine))
                    }
                    // Aurora green at the foot, through teal, to violet at the top.
                    None if prefs.aurora => (0.36 + 0.42 * (1.0 - u) + i as f32 * 0.015 + shift * 0.3, 0.6 + 0.3 * shine),
                    None => (ribbons.hue + i as f32 * 0.075 + 0.07 * u + 0.05 * p.twist + shift, 0.5 + 0.4 * shine),
                };
                Color32::from(Hsva::new(hue.rem_euclid(1.0), saturation * (1.0 - 0.7 * whiten), 1.0, alpha))
            };
            let (top, bottom) = (p.at - normal * near, p.at + normal * far);
            core_edges.push((top, bottom, colour(0.95, 0.0), colour(0.82, 0.08)));
            // A pixel's feather either side, so the edges are smooth rather than stepped.
            over.push((top - normal, top, colour(0.0, 0.0), colour(0.95, 0.0)));
            under.push((bottom, bottom + normal, colour(0.82, 0.08), colour(0.0, 0.08)));
            let spread = p.thick * if prefs.aurora { 4.0 } else { 1.8 } + h * (0.025 + 0.05 * strand.level + 0.07 * strand.bloom + 0.06 * p.touched);
            let glow_alpha = 0.14 + 0.18 * strand.level + 0.3 * strand.bloom + 0.3 * p.lit + 0.35 * p.touched;
            glow_out.push((p.at - normal * spread, p.at, colour(0.0, 0.0), colour(glow_alpha, 0.02)));
            glow_in.push((p.at, p.at + normal * spread, colour(glow_alpha, 0.02), colour(0.0, 0.05)));
        }
        ribbon_strip(&mut glow, &glow_out);
        ribbon_strip(&mut glow, &glow_in);
        ribbon_strip(&mut core, &core_edges);
        ribbon_strip(&mut core, &over);
        ribbon_strip(&mut core, &under);
    }
    painter.add(glow);
    painter.add(core);
    // The sparkles: small four-pointed stars at the edges, fading.
    for spark in ribbons.sparks.iter().filter(|s| s.ribbon < n) {
        let p = ribbons.screen(spark.ribbon, spark.along, area, &view, prefs, 0);
        let off = if prefs.aurora { vec2(p.thick + 2.0, 0.0) } else { vec2(0.0, p.thick + 2.0) };
        let at = if spark.above { p.at - off } else { p.at + off };
        let fade = (spark.life / SPARK_LIFE).clamp(0.0, 1.0);
        let colour = Color32::from_rgba_unmultiplied(255, 255, 255, (230.0 * fade) as u8);
        let arm = 1.0 + 2.5 * fade;
        painter.line_segment([at - vec2(arm, 0.0), at + vec2(arm, 0.0)], Stroke::new(0.8, colour));
        painter.line_segment([at - vec2(0.0, arm), at + vec2(0.0, arm)], Stroke::new(0.8, colour));
        painter.circle_filled(at, 0.9, colour);
    }
    // The shockwaves' rings, spreading and fading.
    for shock in &field.shocks {
        let fade = (-shock.age / 0.4).exp();
        let ring = super::field::shock_radius(shock.age) * view.height;
        painter.circle_stroke(view.to_screen(shock.origin), ring, Stroke::new(1.0 + 1.5 * fade, Color32::from_rgba_unmultiplied(200, 235, 255, (150.0 * fade) as u8)));
    }
    painter.rect_stroke(rect, radius, Stroke::new(1.0, Color32::from_rgba_unmultiplied(200, 210, 255, 34)), egui::StrokeKind::Inside);
}

/// Motes drifting slowly through the glass, near and far, in the field's perspective.
fn motes(painter: &Painter, area: Rect, view: &View, time: f32) {
    let (w, h) = (area.width(), area.height());
    for k in 0..MOTES {
        let r = |salt: u32| (super::hash(MOTE_SEED.wrapping_mul(31).wrapping_add(k * 11 + salt)) % 10_000) as f32 / 10_000.0;
        let speed = 0.004 + 0.012 * r(1);
        let x = ((r(2) + time * speed).fract() - 0.5) * w * 1.05;
        let y = (r(3) - 0.5) * h * 0.9 + (time * (0.2 + r(4)) + r(5) * 6.0).sin() * h * 0.04;
        let z = (r(6) - 0.5) * h * 1.4;
        let (at, scale) = view.project([x, y, z]);
        let alpha = ((40.0 + 80.0 * r(7)) * scale.clamp(0.4, 1.4)).min(150.0);
        painter.circle_filled(at, (0.6 + 1.2 * r(8)) * scale, Color32::from_rgba_unmultiplied(200, 225, 255, alpha as u8));
    }
}
