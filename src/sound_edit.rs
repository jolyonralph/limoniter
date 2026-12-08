//! The sound editor's sound: samples as floats at their own rate (one channel or two), every edit as a change that can
//! be undone and redone (a splice of a stretch of samples, a whole new sound for what changes the rate or the
//! channels, or the loop and tuning that go with a tracker sample), and the editing itself: cut, copy, paste, gain,
//! normalise, fades, reverse, invert, DC offset, silence, drawing, smoothing, resampling, depth and channels.
//! Windows and playing are `sound_edit_screen` and `sound_edit_host`; the pitch work is `sound_pitch`.

use crate::audio_out::{self as ao, Dither};
use crate::i18n::tr;

/// One vector of samples for each channel.
pub type Chans = Vec<Vec<f32>>;

/// A sound.
#[derive(Clone, Debug, PartialEq)]
pub struct Wave {
    pub rate: f64,
    pub chans: Chans,
}

impl Wave {
    pub fn new(rate: f64, channels: usize, frames: usize) -> Wave {
        Wave { rate, chans: vec![vec![0.0; frames]; channels.clamp(1, 2)] }
    }

    pub fn len(&self) -> usize {
        self.chans.first().map_or(0, Vec::len)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn channels(&self) -> usize {
        self.chans.len()
    }

    pub fn seconds(&self) -> f64 {
        self.len() as f64 / self.rate.max(1.0)
    }

    /// The loudest sample, 0 to 1 and over.
    #[cfg(test)]
    pub fn peak(&self) -> f32 {
        self.chans.iter().flatten().fold(0.0f32, |m, v| m.max(v.abs()))
    }

    pub fn slice(&self, a: usize, b: usize) -> Chans {
        let b = b.min(self.len());
        let a = a.min(b);
        self.chans.iter().map(|c| c[a..b].to_vec()).collect()
    }

    /// The frames a to b as stereo frames, left then right (a mono sound twice), for the encoders.
    pub fn interleaved(&self, a: usize, b: usize) -> Vec<f32> {
        let b = b.min(self.len());
        let a = a.min(b);
        let mut out = Vec::with_capacity((b - a) * 2);
        for i in a..b {
            let l = self.chans[0][i];
            out.push(l);
            out.push(self.chans.get(1).map_or(l, |r| r[i]));
        }
        out
    }

    /// The frames a to b with the channels averaged into one.
    pub fn mixed(&self, a: usize, b: usize) -> Vec<f32> {
        let b = b.min(self.len());
        let a = a.min(b);
        if self.chans.len() == 1 {
            return self.chans[0][a..b].to_vec();
        }
        (a..b).map(|i| (self.chans[0][i] + self.chans[1][i]) * 0.5).collect()
    }
}

/// How a loop plays.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum LoopKind {
    #[default]
    Off,
    Forward,
    PingPong,
}

/// What belongs to a tracker sample rather than to the sound: its loop (in frames), and tuning.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Meta {
    pub kind: LoopKind,
    pub loop_start: usize,
    pub loop_end: usize,
    /// Impulse Tracker's sustain loop, played until the note is let go of.
    pub sus_kind: LoopKind,
    pub sus_start: usize,
    pub sus_end: usize,
    pub relative: i8,
    pub finetune: i8,
}

#[derive(Clone, Debug)]
enum Change {
    Splice { start: usize, old: Chans, new: Chans },
    Whole { old: Box<(Wave, Meta)>, new: Box<(Wave, Meta)> },
    Meta { old: Meta, new: Meta },
}

/// A sound and its undo and redo.
#[derive(Clone, Debug)]
pub struct Sound {
    pub wave: Wave,
    pub meta: Meta,
    undo: Vec<Change>,
    redo: Vec<Change>,
    clean: Option<usize>,
    /// Counts every change, undo and redo, so what's drawn from the sound knows to draw again.
    pub revision: u64,
}

fn len_of(c: &Chans) -> usize {
    c.first().map_or(0, Vec::len)
}

fn replace(wave: &mut Wave, start: usize, old_len: usize, with: &Chans) {
    for (c, new) in wave.chans.iter_mut().zip(with) {
        c.splice(start..start + old_len, new.iter().copied());
    }
}

impl Sound {
    pub fn new(wave: Wave) -> Sound {
        Sound { wave, meta: Meta::default(), undo: Vec::new(), redo: Vec::new(), clean: Some(0), revision: 0 }
    }

    pub fn is_modified(&self) -> bool {
        self.clean != Some(self.undo.len())
    }

    /// Counts as changed since it was saved (a sample made new in a song, not yet put in it).
    pub fn mark_dirty(&mut self) {
        self.clean = None;
    }

    pub fn mark_saved(&mut self) {
        self.clean = Some(self.undo.len());
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    fn push(&mut self, change: Change) {
        if self.clean.is_some_and(|c| c > self.undo.len()) {
            self.clean = None;
        }
        self.redo.clear();
        self.undo.push(change);
        self.revision += 1;
    }

    /// Changes the frames `a` to `b` (every channel) as `f` says, which may make them longer or shorter; returns
    /// the new end of the stretch. Nothing is recorded when nothing changed.
    pub fn edit(&mut self, a: usize, b: usize, f: impl FnOnce(&mut Chans)) -> usize {
        let b = b.min(self.wave.len());
        let a = a.min(b);
        let old = self.wave.slice(a, b);
        let mut new = old.clone();
        f(&mut new);
        let longest = len_of(&new).max(new.iter().map(Vec::len).max().unwrap_or(0));
        for c in &mut new {
            c.resize(longest, 0.0);
        }
        new.resize(self.wave.channels(), vec![0.0; longest]);
        let end = a + longest;
        if new == old {
            return end;
        }
        replace(&mut self.wave, a, b - a, &new);
        self.push(Change::Splice { start: a, old, new });
        end
    }

    /// The whole sound replaced (a new rate, other channels), the loop as it is.
    pub fn replace_whole(&mut self, wave: Wave) {
        let meta = self.meta;
        self.replace_whole_with(wave, meta);
    }

    pub fn replace_whole_with(&mut self, wave: Wave, meta: Meta) {
        if wave == self.wave && meta == self.meta {
            return;
        }
        let old = (std::mem::replace(&mut self.wave, wave.clone()), std::mem::replace(&mut self.meta, meta));
        self.push(Change::Whole { old: Box::new(old), new: Box::new((wave, meta)) });
    }

    pub fn set_meta(&mut self, meta: Meta) {
        if meta == self.meta {
            return;
        }
        let old = std::mem::replace(&mut self.meta, meta);
        // Turning a number round and round is one change, not hundreds.
        if self.redo.is_empty() && self.clean != Some(self.undo.len()) && let Some(Change::Meta { new, .. }) = self.undo.last_mut() {
            *new = meta;
            self.revision += 1;
            return;
        }
        self.push(Change::Meta { old, new: meta });
    }

    /// Takes back the last change; the stretch it touched, to select.
    pub fn undo(&mut self) -> Option<(usize, usize)> {
        let change = self.undo.pop()?;
        let touched = match &change {
            Change::Splice { start, old, new } => {
                replace(&mut self.wave, *start, len_of(new), old);
                Some((*start, *start + len_of(old)))
            }
            Change::Whole { old, .. } => {
                (self.wave, self.meta) = (**old).clone();
                None
            }
            Change::Meta { old, .. } => {
                self.meta = *old;
                None
            }
        };
        self.redo.push(change);
        self.revision += 1;
        touched.or(Some((0, 0)))
    }

    pub fn redo(&mut self) -> Option<(usize, usize)> {
        let change = self.redo.pop()?;
        let touched = match &change {
            Change::Splice { start, old, new } => {
                replace(&mut self.wave, *start, len_of(old), new);
                Some((*start, *start + len_of(new)))
            }
            Change::Whole { new, .. } => {
                (self.wave, self.meta) = (**new).clone();
                None
            }
            Change::Meta { new, .. } => {
                self.meta = *new;
                None
            }
        };
        self.undo.push(change);
        self.revision += 1;
        touched.or(Some((0, 0)))
    }

    // ---------- Editing a stretch ----------

    pub fn delete(&mut self, a: usize, b: usize) {
        self.edit(a, b, |c| c.iter_mut().for_each(Vec::clear));
    }

    /// Keeps only a to b.
    pub fn crop(&mut self, a: usize, b: usize) {
        let n = self.wave.len();
        let (a, b) = (a.min(n), b.min(n));
        self.edit(b, n, |c| c.iter_mut().for_each(Vec::clear));
        self.edit(0, a, |c| c.iter_mut().for_each(Vec::clear));
    }

    /// `clip` put in at `at` (its channels and rate made to fit); returns where it ends.
    pub fn paste(&mut self, at: usize, clip: &Clip) -> usize {
        let fitted = clip.fitted(self.wave.rate, self.wave.channels());
        self.edit(at, at, |c| {
            for (c, f) in c.iter_mut().zip(&fitted) {
                *c = f.clone();
            }
        })
    }

    /// `clip` added to what's there from `at`, at a level (1.0 is as it is); the sound grows if it runs past the end.
    pub fn mix_paste(&mut self, at: usize, clip: &Clip, level: f32) -> usize {
        let fitted = clip.fitted(self.wave.rate, self.wave.channels());
        let n = len_of(&fitted);
        let at = at.min(self.wave.len());
        let stop = (at + n).min(self.wave.len());
        let overlap = stop - at;
        self.edit(at, stop, |c| {
            for (ch, f) in c.iter_mut().zip(&fitted) {
                for (v, add) in ch.iter_mut().zip(f) {
                    *v += add * level;
                }
                ch.extend(f[overlap..].iter().map(|v| v * level));
            }
        });
        at + n
    }

    pub fn insert_silence(&mut self, at: usize, frames: usize) -> usize {
        self.edit(at, at, |c| c.iter_mut().for_each(|c| c.resize(frames, 0.0)))
    }

    pub fn gain(&mut self, a: usize, b: usize, db: f32) {
        let g = 10f32.powf(db / 20.0);
        self.edit(a, b, |c| c.iter_mut().flatten().for_each(|v| *v *= g));
    }

    /// Brings the loudest sample of a to b to `peak_db` (0 is full scale).
    pub fn normalise(&mut self, a: usize, b: usize, peak_db: f32) {
        let top = self.wave.slice(a, b).iter().flatten().fold(0.0f32, |m, v| m.max(v.abs()));
        if top < 1e-9 {
            return;
        }
        let g = 10f32.powf(peak_db / 20.0) / top;
        self.edit(a, b, |c| c.iter_mut().flatten().for_each(|v| *v *= g));
    }

    /// A fade in (the stretch rising from silence) or out, along a curve.
    #[cfg(test)]
    pub fn fade(&mut self, a: usize, b: usize, out: bool, curve: Curve) {
        self.edit(a, b, |c| {
            for ch in c.iter_mut() {
                let n = ch.len();
                for (i, v) in ch.iter_mut().enumerate() {
                    let t = if n > 1 { i as f32 / (n - 1) as f32 } else { 1.0 };
                    *v *= curve.at(if out { 1.0 - t } else { t });
                }
            }
        });
    }

    /// A fade of a chosen length, levels and envelope over a to b: one undo step.
    pub fn fade_with(&mut self, a: usize, b: usize, spec: &FadeSpec) {
        self.edit(a, b, |c| c.iter_mut().for_each(|ch| spec.apply(ch)));
    }

    pub fn reverse(&mut self, a: usize, b: usize) {
        self.edit(a, b, |c| c.iter_mut().for_each(|c| c.reverse()));
    }

    pub fn invert(&mut self, a: usize, b: usize) {
        self.edit(a, b, |c| c.iter_mut().flatten().for_each(|v| *v = -*v));
    }

    /// Takes each channel's average away, so the wave sits on the middle line.
    pub fn remove_dc(&mut self, a: usize, b: usize) {
        self.edit(a, b, |c| {
            for ch in c.iter_mut() {
                if ch.is_empty() {
                    continue;
                }
                let mean = ch.iter().map(|&v| f64::from(v)).sum::<f64>() / ch.len() as f64;
                ch.iter_mut().for_each(|v| *v -= mean as f32);
            }
        });
    }

    /// Sets the samples of one channel from `at` to the values (drawing).
    pub fn draw(&mut self, channel: usize, at: usize, values: &[f32]) {
        let end = (at + values.len()).min(self.wave.len());
        if at >= end {
            return;
        }
        self.edit(at, end, |c| {
            if let Some(ch) = c.get_mut(channel) {
                for (v, &new) in ch.iter_mut().zip(values) {
                    *v = new.clamp(-1.0, 1.0);
                }
            }
        });
    }

    /// Smooths a to b: each sample brought toward the mean of its neighbours, the ends left where they are.
    pub fn smooth(&mut self, a: usize, b: usize, strength: u32) {
        self.edit(a, b, |c| {
            for ch in c.iter_mut() {
                for _ in 0..strength.max(1) {
                    let old = ch.clone();
                    for i in 1..old.len().saturating_sub(1) {
                        ch[i] = (old[i - 1] + 2.0 * old[i] + old[i + 1]) * 0.25;
                    }
                }
            }
        });
    }

    // ---------- Changing the whole sound ----------

    /// The sound at another rate (the same sound, longer or shorter in samples; a loop moves with it).
    pub fn resample(&mut self, rate: f64) {
        if (rate - self.wave.rate).abs() < 1e-9 || rate < 1.0 {
            return;
        }
        let ratio = rate / self.wave.rate;
        let chans = self.wave.chans.iter().map(|c| ao::resample(c, self.wave.rate, rate)).collect();
        let mut meta = self.meta;
        meta.loop_start = (meta.loop_start as f64 * ratio).round() as usize;
        meta.loop_end = (meta.loop_end as f64 * ratio).round() as usize;
        meta.sus_start = (meta.sus_start as f64 * ratio).round() as usize;
        meta.sus_end = (meta.sus_end as f64 * ratio).round() as usize;
        self.replace_whole_with(Wave { rate, chans }, meta);
    }

    /// Reduces to `bits` (with dither) and brings the values back as they'd be read: 8, 16, 24 are rounded; 32 is as it is.
    pub fn change_depth(&mut self, a: usize, b: usize, bits: u8, dither: Dither) {
        if !(2..=24).contains(&bits) {
            return;
        }
        let scale = (1i64 << (bits - 1)) as f32;
        self.edit(a, b, |c| {
            let q = ao::quantise(c, bits, dither);
            for (ch, qc) in c.iter_mut().zip(q) {
                for (v, i) in ch.iter_mut().zip(qc) {
                    *v = i as f32 / scale;
                }
            }
        });
    }

    pub fn channels_to(&mut self, op: ChannelOp) {
        let w = &self.wave;
        let chans = match (op, w.channels()) {
            (ChannelOp::Mono, 2) => vec![w.mixed(0, w.len())],
            (ChannelOp::Left, 2) => vec![w.chans[0].clone()],
            (ChannelOp::Right, 2) => vec![w.chans[1].clone()],
            (ChannelOp::Stereo, 1) => vec![w.chans[0].clone(), w.chans[0].clone()],
            (ChannelOp::Swap, 2) => vec![w.chans[1].clone(), w.chans[0].clone()],
            _ => return,
        };
        let rate = w.rate;
        self.replace_whole(Wave { rate, chans });
    }

    /// The nearest place to `at` where the sound crosses zero (within about a hundredth of a second), or `at`.
    pub fn zero_crossing(&self, at: usize) -> usize {
        let n = self.wave.len();
        if n < 2 {
            return at.min(n);
        }
        let at = at.min(n - 1);
        let reach = (self.wave.rate / 100.0).max(4.0) as usize;
        let mix = |i: usize| -> f32 { self.wave.chans.iter().map(|c| c[i]).sum::<f32>() };
        let crossing = |i: usize| i + 1 < n && (mix(i) <= 0.0) != (mix(i + 1) <= 0.0);
        for d in 0..=reach {
            if at >= d && crossing(at - d) {
                return at - d + usize::from(mix(at - d).abs() > mix(at - d + 1).abs());
            }
            if at + d < n && crossing(at + d) {
                return at + d + usize::from(mix(at + d).abs() > mix(at + d + 1).abs());
            }
        }
        at
    }
}

/// What a fade's loudness does between its ends.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Curve {
    /// Even in decibels, so it sounds even (from 60 dB down, and silence at the very start).
    Log,
    Linear,
    /// Gentle at both ends (half a cosine wave).
    Smooth,
    /// Slow to start, fast at the end (the square).
    Slow,
    /// Fast to start, slow at the end (the square root).
    Fast,
}

impl Curve {
    pub const ALL: [Curve; 5] = [Curve::Linear, Curve::Smooth, Curve::Slow, Curve::Fast, Curve::Log];

    pub fn label(self) -> String {
        match self {
            Curve::Linear => tr("Straight line"),
            Curve::Smooth => tr("Smooth (S-curve)"),
            Curve::Slow => tr("Slow, then fast"),
            Curve::Fast => tr("Fast, then slow"),
            Curve::Log => tr("Logarithmic (even in decibels)"),
        }
        .into()
    }

    /// The gain at `t` through the fade, 0 to 1.
    pub fn at(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Curve::Linear => t,
            Curve::Smooth => (1.0 - (t * std::f32::consts::PI).cos()) * 0.5,
            Curve::Slow => t * t,
            Curve::Fast => t.sqrt(),
            Curve::Log if t <= 0.0 => 0.0,
            Curve::Log => 10f32.powf(-3.0 * (1.0 - t)),
        }
    }
}

/// The envelope of a fade: one of the shapes, or points dragged on a graph (x and y both 0 to 1, the first at x 0 and
/// the last at x 1), joined smoothly without overshooting.
#[derive(Clone, PartialEq, Debug)]
pub enum Envelope {
    Preset(Curve),
    Custom(Vec<(f32, f32)>),
}

impl Envelope {
    /// The shape's height (0 quiet, 1 loud) a fraction `t` of the way through.
    pub fn at(&self, t: f32) -> f32 {
        match self {
            Envelope::Preset(c) => c.at(t),
            Envelope::Custom(p) => monotone(p, t.clamp(0.0, 1.0)).clamp(0.0, 1.0),
        }
    }

    /// Points that draw the same shape (what Custom starts from).
    pub fn points(&self) -> Vec<(f32, f32)> {
        match self {
            Envelope::Custom(p) => p.clone(),
            Envelope::Preset(c) => (0..=4).map(|i| (i as f32 / 4.0, c.at(i as f32 / 4.0))).collect(),
        }
    }
}

/// A smooth curve through the points that never goes beyond its neighbours (Fritsch and Carlson's monotone cubic).
pub fn monotone(p: &[(f32, f32)], x: f32) -> f32 {
    match p.len() {
        0 => return x,
        1 => return p[0].1,
        _ => {}
    }
    if x <= p[0].0 {
        return p[0].1;
    }
    let last = p.len() - 1;
    if x >= p[last].0 {
        return p[last].1;
    }
    let d: Vec<f32> = p.windows(2).map(|w| (w[1].1 - w[0].1) / (w[1].0 - w[0].0).max(1e-6)).collect();
    let mut m = vec![0.0f32; p.len()];
    m[0] = d[0];
    m[last] = d[last - 1];
    for k in 1..last {
        m[k] = if d[k - 1] * d[k] <= 0.0 { 0.0 } else { (d[k - 1] + d[k]) * 0.5 };
    }
    for k in 0..last {
        if d[k] == 0.0 {
            m[k] = 0.0;
            m[k + 1] = 0.0;
        } else {
            let (al, be) = (m[k] / d[k], m[k + 1] / d[k]);
            let r = al * al + be * be;
            if r > 9.0 {
                let tau = 3.0 / r.sqrt();
                m[k] = tau * al * d[k];
                m[k + 1] = tau * be * d[k];
            }
        }
    }
    let k = p.partition_point(|q| q.0 <= x).clamp(1, last) - 1;
    let h = (p[k + 1].0 - p[k].0).max(1e-6);
    let t = (x - p[k].0) / h;
    let (t2, t3) = (t * t, t * t * t);
    (2.0 * t3 - 3.0 * t2 + 1.0) * p[k].1 + (t3 - 2.0 * t2 + t) * h * m[k] + (-2.0 * t3 + 3.0 * t2) * p[k + 1].1 + (t3 - t2) * h * m[k + 1]
}

/// What a fade does: a stretch at the start rising and one at the end falling (either may be 0), the levels at
/// its quiet and loud ends (fractions of the sound's own loudness) and the envelope between.
#[derive(Clone, PartialEq, Debug)]
pub struct FadeSpec {
    pub in_frames: usize,
    pub out_frames: usize,
    pub quiet: f32,
    pub loud: f32,
    pub envelope: Envelope,
}

impl FadeSpec {
    /// The gain `t` of the way from the fade's quiet end (0) to its loud end (1).
    pub fn gain(&self, t: f32) -> f32 {
        let (lo, hi) = (self.quiet.max(0.0), self.loud.max(0.0));
        if self.envelope == Envelope::Preset(Curve::Log) {
            // Even in decibels between the two levels (60 dB under the loud one if the quiet one is silence).
            if t <= 0.0 && lo <= 0.0 {
                return 0.0;
            }
            let lo = lo.max(hi * 0.001);
            return lo * (hi / lo).powf(t.clamp(0.0, 1.0));
        }
        lo + (hi - lo) * self.envelope.at(t)
    }

    /// Applies the fade to one channel's stretch (the fade in at its start, the fade out ending at its end; the
    /// stretches never overlap, the fade out giving way).
    pub fn apply(&self, ch: &mut [f32]) {
        let n = ch.len();
        let fin = self.in_frames.min(n);
        let fout = self.out_frames.min(n - fin);
        for (i, v) in ch[..fin].iter_mut().enumerate() {
            *v *= self.gain(if fin > 1 { i as f32 / (fin - 1) as f32 } else { 1.0 });
        }
        for (j, v) in ch[n - fout..].iter_mut().enumerate() {
            *v *= self.gain(if fout > 1 { 1.0 - j as f32 / (fout - 1) as f32 } else { 0.0 });
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ChannelOp {
    Mono,
    Left,
    Right,
    Stereo,
    Swap,
}

/// What Copy and Cut hold.
#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    pub rate: f64,
    pub chans: Chans,
}

impl Clip {
    pub fn len(&self) -> usize {
        len_of(&self.chans)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The clip with `channels` channels at `rate`.
    pub fn fitted(&self, rate: f64, channels: usize) -> Chans {
        let mut chans = self.chans.clone();
        if chans.len() == 2 && channels == 1 {
            let mixed = chans[0].iter().zip(&chans[1]).map(|(a, b)| (a + b) * 0.5).collect();
            chans = vec![mixed];
        } else if chans.len() == 1 && channels == 2 {
            chans.push(chans[0].clone());
        }
        if (self.rate - rate).abs() > 1e-9 {
            chans = chans.iter().map(|c| ao::resample(c, self.rate, rate)).collect();
        }
        chans
    }
}

/// The sound a stretch of `sound` makes as a clip.
pub fn clip_of(sound: &Sound, a: usize, b: usize) -> Clip {
    Clip { rate: sound.wave.rate, chans: sound.wave.slice(a, b) }
}

// ---------- Reading and writing files ----------

/// A file read: the sound, and what the file said of itself, to save it back the same way.
pub struct Loaded {
    pub wave: Wave,
    pub settings: ao::Settings,
    pub format_name: String,
}

/// Reads a sound file of any kind Limoniter plays whole.
pub fn load(bytes: &[u8], name: &str) -> Result<Loaded, String> {
    let info = crate::sound::info(bytes, name)?;
    let rate = info.rate.max(1000);
    let mut player = crate::sound::SoundPlayer::new(bytes.to_vec(), name, rate)?;
    let channels = info.channels.clamp(1, 2);
    let mut chans: Chans = vec![Vec::new(); channels];
    let mut frame = [0.0f32; 2];
    // A frame at a time, so the sound ends where it ends and not at the end of a block.
    while !player.ended() {
        player.render(&mut frame);
        chans[0].push(frame[0]);
        if channels == 2 {
            chans[1].push(frame[1]);
        }
    }
    if chans[0].is_empty() {
        return Err(tr("There's no sound in this file.").into());
    }
    let ending = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    let mut settings = ao::Settings { rate: f64::from(rate), channels: if channels == 1 { ao::Channels::Mono } else { ao::Channels::Stereo }, ..ao::Settings::default() };
    settings.format = match ending.as_str() {
        "aif" | "aiff" | "aifc" => ao::Format::Aiff,
        "8svx" | "iff" => ao::Format::Svx,
        "flac" => ao::Format::Flac,
        "mp3" | "mp2" => ao::Format::Mp3,
        "ogg" | "oga" => ao::Format::Vorbis,
        "au" | "snd" => ao::Format::Au,
        "voc" => ao::Format::Voc,
        "avr" => ao::Format::Avr,
        "raw" | "pcm" => ao::Format::Raw,
        _ => ao::Format::Wav,
    };
    settings.bits = info.bits.map_or(16, |b| b.min(32) as u8);
    settings.fix();
    let format_name = if info.codec.is_empty() { info.format.clone() } else { format!("{} ({})", info.format, info.codec) };
    Ok(Loaded { wave: Wave { rate: f64::from(rate), chans }, settings, format_name })
}

/// The file the settings make of frames a to b of a sound.
pub fn encode(wave: &Wave, a: usize, b: usize, settings: &ao::Settings) -> Result<ao::Encoded, String> {
    let mut s = settings.clone();
    if wave.channels() == 1 && s.channels == ao::Channels::Stereo {
        s.channels = ao::Channels::Mono;
    }
    if wave.channels() == 1 && s.channels == ao::Channels::Right {
        s.channels = ao::Channels::Left;
    }
    s.fix();
    ao::encode(&wave.interleaved(a, b), wave.rate.round().max(1.0) as u32, &s)
}

/// The sound as 16-bit stereo in a WAV for listening (what plays from a file's bytes).
#[cfg(test)]
pub fn listening_wav(wave: &Wave, a: usize, b: usize) -> Vec<u8> {
    let frames = wave.interleaved(a, b);
    let rate = wave.rate.round().max(1.0) as u32;
    let data = (frames.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + frames.len() * 2);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 4).to_le_bytes());
    out.extend_from_slice(&4u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data.to_le_bytes());
    for v in frames {
        out.extend_from_slice(&((v.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes());
    }
    out
}

/// A level in dB as text, with "silence" for nothing.
pub fn db_text(level: f32) -> String {
    if level < 1e-5 { crate::i18n::tr("silent").into() } else { format!("{:.1} dB", 20.0 * level.log10()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(n: usize, rate: f64) -> Wave {
        Wave { rate, chans: vec![(0..n).map(|i| ((i as f32) * 0.05).sin() * 0.5).collect()] }
    }

    fn stereo(n: usize) -> Wave {
        Wave { rate: 8000.0, chans: vec![(0..n).map(|i| i as f32 / n as f32).collect(), (0..n).map(|i| -(i as f32) / n as f32).collect()] }
    }

    #[test]
    fn every_edit_can_be_undone_and_redone_and_the_sound_knows_it_is_changed() {
        let original = stereo(1000);
        let mut s = Sound::new(original.clone());
        assert!(!s.is_modified());
        let clip = clip_of(&s, 100, 300);
        s.delete(100, 300);
        assert_eq!(s.wave.len(), 800);
        s.paste(50, &clip);
        assert_eq!(s.wave.len(), 1000);
        s.gain(0, 1000, -6.0);
        s.reverse(10, 500);
        s.fade(0, 200, false, Curve::Smooth);
        s.invert(0, 1000);
        s.remove_dc(0, 1000);
        s.insert_silence(5, 100);
        s.mix_paste(900, &clip, 0.5);
        s.smooth(0, 100, 2);
        s.draw(1, 20, &[0.5, 0.25, -0.5]);
        s.channels_to(ChannelOp::Mono);
        s.resample(4000.0);
        assert!(s.is_modified());
        let mut states = vec![s.wave.clone()];
        while s.undo().is_some() {
            states.push(s.wave.clone());
        }
        assert_eq!(s.wave, original);
        assert!(!s.is_modified());
        // Back up again through the same states.
        states.reverse();
        for state in &states[1..] {
            s.redo().unwrap();
            assert_eq!(&s.wave, state);
        }
        assert!(s.redo().is_none());
    }

    #[test]
    fn a_new_edit_after_undo_drops_the_redo_and_saving_marks_clean() {
        let mut s = Sound::new(tone(500, 8000.0));
        s.gain(0, 500, 3.0);
        s.mark_saved();
        assert!(!s.is_modified());
        s.undo();
        assert!(s.is_modified());
        s.redo();
        assert!(!s.is_modified());
        s.undo();
        s.reverse(0, 500);
        assert!(!s.can_redo() && s.is_modified());
        s.undo();
        assert!(s.is_modified(), "the saved state is gone for good");
    }

    #[test]
    fn nothing_that_changes_nothing_is_recorded() {
        let mut s = Sound::new(Wave::new(8000.0, 1, 100));
        s.gain(0, 100, 6.0);
        s.reverse(0, 100);
        s.invert(0, 100);
        s.delete(10, 10);
        assert!(!s.can_undo());
    }

    #[test]
    fn level_changes_and_fades_do_what_they_say() {
        let mut s = Sound::new(tone(2000, 8000.0));
        s.normalise(0, 2000, -1.0);
        assert!((s.wave.peak() - 10f32.powf(-1.0 / 20.0)).abs() < 1e-4);
        s.gain(0, 2000, 6.0206);
        assert!((s.wave.peak() - 10f32.powf(-1.0 / 20.0) * 2.0).abs() < 1e-3);
        let mut f = Sound::new(Wave { rate: 100.0, chans: vec![vec![1.0; 101]] });
        f.fade(0, 101, false, Curve::Linear);
        assert_eq!((f.wave.chans[0][0], f.wave.chans[0][100]), (0.0, 1.0));
        f.undo();
        f.fade(0, 101, true, Curve::Smooth);
        assert!((f.wave.chans[0][0] - 1.0).abs() < 1e-6 && f.wave.chans[0][100].abs() < 1e-6);
        assert!((f.wave.chans[0][50] - 0.5).abs() < 1e-5);
        for c in Curve::ALL {
            assert_eq!((c.at(0.0), c.at(1.0)), (0.0, 1.0), "{c:?}");
        }
        let mut d = Sound::new(Wave { rate: 100.0, chans: vec![vec![0.3, 0.5, 0.7, 0.5]] });
        d.remove_dc(0, 4);
        assert!(d.wave.chans[0].iter().sum::<f32>().abs() < 1e-6);
    }

    #[test]
    fn crop_and_paste_and_mix_paste_fit_the_sound() {
        let mut s = Sound::new(stereo(100));
        s.crop(10, 30);
        assert_eq!(s.wave.len(), 20);
        assert!((s.wave.chans[0][0] - 0.1).abs() < 1e-6);
        let mono_clip = Clip { rate: 8000.0, chans: vec![vec![1.0; 10]] };
        s.paste(5, &mono_clip);
        assert_eq!((s.wave.len(), s.wave.chans[1][5]), (30, 1.0));
        // A clip at another rate is resampled to this sound's.
        let slow = Clip { rate: 4000.0, chans: vec![vec![0.5; 100]] };
        let end = s.paste(0, &slow);
        assert!((195..=205).contains(&end), "{end}");
        // Mixing past the end makes it longer.
        let mut m = Sound::new(Wave { rate: 1000.0, chans: vec![vec![0.25; 10]] });
        let end = m.mix_paste(5, &Clip { rate: 1000.0, chans: vec![vec![0.5; 10]] }, 1.0);
        assert_eq!((end, m.wave.len()), (15, 15));
        assert_eq!((m.wave.chans[0][4], m.wave.chans[0][5], m.wave.chans[0][12]), (0.25, 0.75, 0.5));
        // A stereo clip into a mono sound is mixed down.
        let st = Clip { rate: 1000.0, chans: vec![vec![1.0; 4], vec![0.0; 4]] };
        assert_eq!(st.fitted(1000.0, 1)[0], vec![0.5; 4]);
    }

    #[test]
    fn resampling_keeps_the_loop_in_the_same_place_and_undoes_with_it() {
        let mut s = Sound::new(tone(8000, 8000.0));
        s.meta = Meta { kind: LoopKind::Forward, loop_start: 1000, loop_end: 2000, sus_kind: LoopKind::PingPong, sus_start: 100, sus_end: 200, relative: 0, finetune: 0 };
        s.resample(16_000.0);
        assert_eq!(s.wave.len(), 16_000);
        assert_eq!((s.meta.loop_start, s.meta.loop_end, s.meta.sus_start), (2000, 4000, 200));
        s.undo();
        assert_eq!((s.wave.rate, s.wave.len(), s.meta.loop_start), (8000.0, 8000, 1000));
        s.set_meta(Meta { finetune: 5, ..s.meta });
        assert_eq!(s.meta.finetune, 5);
        s.undo();
        assert_eq!(s.meta.finetune, 0);
    }

    #[test]
    fn reducing_the_depth_leaves_only_the_values_that_depth_holds() {
        let mut s = Sound::new(tone(1000, 8000.0));
        s.change_depth(0, 1000, 8, Dither::None);
        assert!(s.wave.chans[0].iter().all(|v| ((v * 128.0) - (v * 128.0).round()).abs() < 1e-4));
        let mut t = Sound::new(tone(1000, 8000.0));
        t.change_depth(0, 1000, 4, Dither::None);
        let levels: std::collections::BTreeSet<i32> = t.wave.chans[0].iter().map(|v| (v * 8.0).round() as i32).collect();
        assert!(levels.len() <= 16);
    }

    #[test]
    fn the_channels_can_be_mixed_taken_or_doubled() {
        let mut s = Sound::new(stereo(100));
        s.channels_to(ChannelOp::Swap);
        assert!(s.wave.chans[0][50] < 0.0);
        s.channels_to(ChannelOp::Right);
        assert_eq!(s.wave.channels(), 1);
        assert!(s.wave.chans[0][50] > 0.0);
        s.channels_to(ChannelOp::Stereo);
        assert_eq!(s.wave.chans[0], s.wave.chans[1]);
        s.channels_to(ChannelOp::Mono);
        assert_eq!(s.wave.channels(), 1);
        let mut m = Sound::new(stereo(100));
        m.channels_to(ChannelOp::Mono);
        assert!(m.wave.chans[0].iter().all(|v| v.abs() < 1e-6));
    }

    #[test]
    fn the_nearest_zero_crossing_is_found() {
        let s = Sound::new(Wave { rate: 800.0, chans: vec![vec![-0.5, -0.4, -0.1, 0.2, 0.6, 0.9, 0.5, 0.1, -0.3, -0.7]] });
        // Between index 2 and 3 the wave rises through zero, nearer to index 2's -0.1 than 3's 0.2.
        assert_eq!(s.zero_crossing(4), 2);
        assert_eq!(s.zero_crossing(6), 7);
        assert_eq!(Sound::new(Wave::new(800.0, 1, 50)).zero_crossing(20), 20);
    }

    #[test]
    fn drawn_values_are_clamped_and_smoothing_softens_a_spike() {
        let mut s = Sound::new(Wave::new(100.0, 1, 10));
        s.draw(0, 8, &[2.0, -3.0, 0.5, 0.5]);
        assert_eq!(&s.wave.chans[0][8..], &[1.0, -1.0]);
        let mut t = Sound::new(Wave { rate: 100.0, chans: vec![vec![0.0, 0.0, 1.0, 0.0, 0.0]] });
        t.smooth(0, 5, 1);
        assert_eq!(t.wave.chans[0][2], 0.5);
        assert_eq!(t.wave.chans[0][1], 0.25);
    }

    fn mean_error(a: &[f32], b: &[f32]) -> f32 {
        a.iter().zip(b).map(|(x, y)| (x - y).abs()).sum::<f32>() / a.len().min(b.len()).max(1) as f32
    }

    #[test]
    fn files_are_read_and_written_in_the_formats_limoniter_has() {
        let w = Wave { rate: 22_050.0, chans: vec![(0..4410).map(|i| ((i as f32) * 0.1).sin() * 0.6).collect(), (0..4410).map(|i| ((i as f32) * 0.07).cos() * 0.4).collect()] };
        for (format, bits, tolerance) in [(ao::Format::Wav, 16u8, 0.0005f32), (ao::Format::Wav, 24, 0.0005), (ao::Format::Wav, 32, 0.0005), (ao::Format::Flac, 16, 0.0005), (ao::Format::Aiff, 16, 0.0005), (ao::Format::Au, 16, 0.0005), (ao::Format::Wav, 8, 0.01)] {
            let s = ao::Settings { format, bits, rate: 22_050.0, channels: ao::Channels::Stereo, dither: Dither::None, ..ao::Settings::default() };
            let e = encode(&w, 0, w.len(), &s).unwrap();
            let name = format!("x.{}", s.ending());
            let back = load(&e.bytes, &name).unwrap_or_else(|why| panic!("{format:?}: {why}"));
            assert_eq!((back.wave.rate, back.wave.channels()), (22_050.0, 2), "{format:?}");
            assert!(back.wave.len() >= 4400, "{format:?} {}", back.wave.len());
            let err = mean_error(&w.chans[0], &back.wave.chans[0]);
            assert!(err <= tolerance, "{format:?} {bits}: {err}");
            assert_eq!(back.settings.format, format);
        }
    }

    #[test]
    fn a_file_is_converted_to_another_rate_depth_and_channels() {
        let w = Wave { rate: 44_100.0, chans: vec![(0..44_100).map(|i| ((i as f32) * 0.05).sin() * 0.5).collect(), (0..44_100).map(|i| ((i as f32) * 0.05).sin() * 0.25).collect()] };
        let src = encode(&w, 0, w.len(), &ao::Settings { format: ao::Format::Wav, bits: 24, ..ao::Settings::default() }).unwrap();
        let loaded = load(&src.bytes, "a.wav").unwrap();
        let s = ao::Settings { format: ao::Format::Svx, rate: 11_025.0, bits: 8, channels: ao::Channels::Mono, ..ao::Settings::default() };
        let out = encode(&loaded.wave, 0, loaded.wave.len(), &s).unwrap();
        let back = load(&out.bytes, "a.8svx").unwrap();
        assert_eq!((back.wave.rate, back.wave.channels()), (11_025.0, 1));
        assert!((back.wave.len() as f64 - 11_025.0).abs() < 4.0);
        // A mono sound saved as stereo is a mono file.
        let m = Wave { rate: 8000.0, chans: vec![vec![0.1; 800]] };
        let e = encode(&m, 0, 800, &ao::Settings { channels: ao::Channels::Stereo, ..ao::Settings::default() }).unwrap();
        assert_eq!(load(&e.bytes, "m.wav").unwrap().wave.channels(), 1);
    }

    #[test]
    fn an_mp3_and_an_ogg_are_read_whole() {
        let w = Wave { rate: 44_100.0, chans: vec![(0..44_100).map(|i| ((i as f32) * 0.06).sin() * 0.5).collect()] };
        for (format, name) in [(ao::Format::Mp3, "a.mp3"), (ao::Format::Vorbis, "a.ogg")] {
            let e = encode(&w, 0, w.len(), &ao::Settings { format, rate: 44_100.0, ..ao::Settings::default() }).unwrap();
            let back = load(&e.bytes, name).unwrap_or_else(|why| panic!("{name}: {why}"));
            assert!((back.wave.len() as i64 - 44_100).abs() < 4000, "{name} {}", back.wave.len());
            assert!(back.wave.peak() > 0.3 && back.wave.peak() < 0.8, "{name}");
        }
    }

    #[test]
    fn the_listening_wav_reads_back() {
        let w = tone(800, 8000.0);
        let b = load(&listening_wav(&w, 100, 700), "l.wav").unwrap();
        assert_eq!((b.wave.len(), b.wave.rate), (600, 8000.0));
        assert!((b.wave.chans[0][10] - w.chans[0][110]).abs() < 1e-3);
    }
}
