//! Restoring 8-bit samples to 16 bits, as well as can be done without guessing at what was never there.
//!
//! Dequantising by projections onto convex sets: the samples are scaled to 16 bits, then, again and again, band-
//! limited (an FFT low-pass at the frequency the sample's own spectrum says it carries) and put back inside the
//! 8-bit step each value came from (plus or minus half a step). What it settles on is smooth, agrees with every
//! original value, and has less quantisation noise in the band. Transients stay, because the clamp holds them.
//! After that comes an optional spectral gate on what's left of the noise, windowed-sinc (Kaiser) interpolation by
//! 2 or 4, and normalising. A looping sample is unrolled over its loop a few times, so the loop stays seamless.
//!
//! No egui, no other crates: the FFT is here. The window's side is `sample_restore_host.rs`.

use crate::i18n::tr;
use std::f64::consts::PI;

/// What to do to a sample.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    /// 1, 2 or 4: the sample made at that many times its rate (band-limited), the pitch kept by `note_shift`.
    pub upsample: u32,
    /// Dequantise: the smoothest signal that stays inside each 8-bit step (see below).
    pub dequantise: bool,
    /// 0.0 to 1.0: how much of the hiss left to take away (0 = none).
    pub denoise: f32,
    /// Use the 16-bit range: scale up quiet samples; `gain_db` says by how much, so a module can lower its volume.
    pub normalise: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options { upsample: 2, dequantise: true, denoise: 0.3, normalise: true }
    }
}

/// A restored sample.
#[derive(Clone, Debug, PartialEq)]
pub struct Restored {
    pub data: Vec<i16>,
    /// The loop in the new sample's frames (start, length), if the sample loops.
    pub looped: Option<(usize, usize)>,
    /// Semitones to add to the instrument's relative note to keep the pitch (12 per doubling).
    pub note_shift: i32,
    /// How much louder the sample was made (dB); lower the instrument's volume by this to keep the mix.
    pub gain_db: f32,
}

/// The size of an 8-bit step in 16-bit units.
const STEP: f64 = 256.0;
/// Where normalising puts the peak: about -1 dBFS.
const TARGET: f64 = 29_204.0;

// ---------------------------------------------------------------------------------------------------------------
// The FFT.

/// A radix-2 FFT of one size (a power of two); anything else is padded to one.
pub struct Fft {
    n: usize,
    rev: Vec<u32>,
    cos: Vec<f64>,
    sin: Vec<f64>,
}

impl Fft {
    pub fn new(n: usize) -> Fft {
        assert!(n.is_power_of_two());
        let bits = n.trailing_zeros();
        let rev = (0..n as u32).map(|i| if bits == 0 { 0 } else { i.reverse_bits() >> (32 - bits) }).collect();
        let cos = (0..n / 2).map(|k| (2.0 * PI * k as f64 / n as f64).cos()).collect();
        let sin = (0..n / 2).map(|k| (2.0 * PI * k as f64 / n as f64).sin()).collect();
        Fft { n, rev, cos, sin }
    }

    /// In place; the inverse is scaled by 1/n.
    pub fn run(&self, re: &mut [f64], im: &mut [f64], inverse: bool) {
        let n = self.n;
        debug_assert!(re.len() == n && im.len() == n);
        for (i, &r) in self.rev.iter().enumerate() {
            let j = r as usize;
            if j > i {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        let sign = if inverse { 1.0 } else { -1.0 };
        let mut size = 2;
        while size <= n {
            let half = size / 2;
            let stride = n / size;
            for start in (0..n).step_by(size) {
                for k in 0..half {
                    let (wr, wi) = (self.cos[k * stride], sign * self.sin[k * stride]);
                    let (a, b) = (start + k, start + k + half);
                    let tr_ = re[b] * wr - im[b] * wi;
                    let ti = re[b] * wi + im[b] * wr;
                    re[b] = re[a] - tr_;
                    im[b] = im[a] - ti;
                    re[a] += tr_;
                    im[a] += ti;
                }
            }
            size <<= 1;
        }
        if inverse {
            let s = 1.0 / n as f64;
            re.iter_mut().for_each(|v| *v *= s);
            im.iter_mut().for_each(|v| *v *= s);
        }
    }
}

/// A power-of-two size at least `n` (and at least 8).
fn pad_size(n: usize) -> usize {
    n.max(8).next_power_of_two()
}

/// The signal, then its mirror image, then (up to a power of two) its first value held: no jump at either end,
/// so an FFT of it doesn't smear the ends over the spectrum.
fn mirrored(x: &[f64]) -> Vec<f64> {
    let n = x.len();
    let size = pad_size(2 * n);
    let mut out = Vec::with_capacity(size);
    out.extend_from_slice(x);
    out.extend(x.iter().rev());
    out.resize(size, x[0]);
    out
}

// ---------------------------------------------------------------------------------------------------------------
// How far up the sample's own spectrum goes.

/// What the sample's spectrum says about itself.
struct Analysis {
    /// For each bin from 0 to the middle of the transform: 1 where there's sound, 0 where there's only what the
    /// 8-bit steps would make anyway, and between where it's hard to say.
    keep: Vec<f64>,
    /// The highest bin that's kept, as a fraction of Nyquist (0 to 1).
    top: f64,
}

/// Which parts of the spectrum are sound. Above a cutoff (found from the energy up there: the lowest bin with no
/// more above it than a share of all the noise 8-bit steps make) nothing is kept; below it, a bin is kept if it
/// stands well clear of the white noise a step makes, and a bin or two round it. (A quantised sine has its error
/// in lines of distortion all up the band, no more than the noise's share, so they aren't taken for sound.)
fn analyse(centres: &[f64]) -> Analysis {
    let n = centres.len();
    let mut re = mirrored(centres);
    let size = re.len();
    let mut im = vec![0.0; size];
    let fft = Fft::new(size);
    let mean = re.iter().sum::<f64>() / size as f64;
    re.iter_mut().for_each(|v| *v -= mean);
    fft.run(&mut re, &mut im, false);
    let bins = size / 2;
    // What white noise of one step makes in a bin: n samples of it, mirrored, so 2n of them in the transform.
    let noise = 2.0 * n as f64 * STEP * STEP / 12.0;
    let power: Vec<f64> = (0..bins).map(|k| re[k] * re[k] + im[k] * im[k]).collect();
    let allowed = ABOVE * noise * bins as f64;
    let (mut above, mut cut) = (0.0, bins);
    for k in (0..bins).rev() {
        above += power[k];
        if above > allowed {
            cut = k;
            break;
        }
    }
    let cut = (cut + bins / 50).min(bins);
    let clear: Vec<f64> = power
        .iter()
        .map(|&p| {
            let r = p / noise;
            if r <= SURE_NOT { 0.0 } else if r >= SURE { 1.0 } else { (r.ln() - SURE_NOT.ln()) / (SURE.ln() - SURE_NOT.ln()) }
        })
        .collect();
    let mut keep = vec![0.0f64; bins];
    for (k, kept) in keep.iter_mut().enumerate().take(cut) {
        let near = k.saturating_sub(NEAR)..(k + NEAR + 1).min(bins);
        *kept = if k < 4 { 1.0 } else { clear[near].iter().fold(0.0f64, |m, &v| m.max(v)) };
    }
    let top = keep.iter().rposition(|&g| g > 0.5).map_or(0.0, |k| (k as f64 + 1.0) / bins as f64);
    Analysis { keep, top }
}

/// How far up the sample's own spectrum goes, as a fraction of Nyquist.
fn band_limit_of(centres: &[f64]) -> f64 {
    if centres.len() < 32 { 1.0 } else { analyse(centres).top }
}

/// The most rounds of band-limiting and clamping, and how little the clamp has to move a value for it to be done.
const ITER: usize = 12;
const TOL: f64 = 0.05;
/// How much of half a step a value may be moved: a little less than all of it, as the middle of a step is likelier.
const HALF: f64 = 0.7;
/// How much energy the spectrum above the cutoff may hold, as a share of all the noise 8-bit steps make.
const ABOVE: f64 = 2.0;
/// How many times the noise in a bin a bin has to be to be kept for certain, and how few to be dropped for certain.
const SURE: f64 = 8.0;
const SURE_NOT: f64 = 3.0;
/// The bins either side of a kept one that are kept too.
const NEAR: usize = 2;

/// The fraction of Nyquist a sample's own spectrum says it carries (loops unrolled as `restore` does).
pub fn band_limit(data: &[i8], looped: Option<(usize, usize)>) -> f32 {
    if data.is_empty() {
        return 1.0;
    }
    let (unrolled, ..) = unroll(data, looped);
    band_limit_of(&unrolled.iter().map(|&v| f64::from(v) * STEP).collect::<Vec<_>>()) as f32
}

// ---------------------------------------------------------------------------------------------------------------
// Dequantising.

/// Repeats the band-limit and the clamp until nothing moves more than a fraction of a step.
fn dequantise(centres: &[f64]) -> Vec<f64> {
    let n = centres.len();
    if n < 32 {
        return centres.to_vec();
    }
    let analysis = analyse(centres);
    if analysis.top >= 0.97 {
        // The spectrum fills the band: there's nothing to take away.
        return centres.to_vec();
    }
    let mut re = mirrored(centres);
    let size = re.len();
    let mut im = vec![0.0; size];
    let fft = Fft::new(size);
    let mask: Vec<f64> = (0..size).map(|k| analysis.keep[k.min(size - k).min(size / 2 - 1)]).collect();
    // How far each value may move: half a step, but not at all inside a run of silence.
    let mut room = vec![STEP / 2.0 * HALF; n];
    let mut i = 0;
    while i < n {
        if centres[i] == 0.0 {
            let end = (i..n).find(|&j| centres[j] != 0.0).unwrap_or(n);
            if end - i >= 32 {
                room[i..end].fill(0.0);
            }
            i = end;
        } else {
            i += 1;
        }
    }
    for _ in 0..ITER {
        im.iter_mut().for_each(|v| *v = 0.0);
        fft.run(&mut re, &mut im, false);
        for k in 0..size {
            re[k] *= mask[k];
            im[k] *= mask[k];
        }
        fft.run(&mut re, &mut im, true);
        let mut moved = 0.0f64;
        for (i, value) in re.iter_mut().enumerate().take(2 * n) {
            let j = if i < n { i } else { 2 * n - 1 - i };
            let (c, half) = (centres[j], room[j]);
            let v = value.clamp(c - half, c + half);
            moved = moved.max((v - *value).abs());
            *value = v;
        }
        if moved < TOL {
            break;
        }
    }
    re.truncate(n);
    re
}

// ---------------------------------------------------------------------------------------------------------------
// Denoising: a gentle spectral gate.

fn denoise(x: &[f64], amount: f64, noise_variance: f64) -> Vec<f64> {
    let len = x.len();
    if amount <= 0.0 || len < 128 {
        return x.to_vec();
    }
    let mut w = 1024usize;
    while w > 64 && w * 2 > len {
        w /= 2;
    }
    let hop = w / 2;
    // Periodic Hann, square-rooted for both sides: they overlap-add to one at half overlap.
    let win: Vec<f64> = (0..w).map(|i| (0.5 - 0.5 * (2.0 * PI * i as f64 / w as f64).cos()).sqrt()).collect();
    let fft = Fft::new(w);
    // A window's worth of mirrored context at each end.
    let at = |i: isize| -> f64 {
        let n = len as isize;
        let mut j = i;
        if j < 0 {
            j = -j - 1;
        }
        if j >= n {
            j = 2 * n - 1 - j;
        }
        x[j.clamp(0, n - 1) as usize]
    };
    let total = len + 2 * w;
    let frames = total.div_ceil(hop);
    let mut out = vec![0.0; frames * hop + w];
    let floor_gain = 1.0 - 0.85 * amount;
    let n0 = noise_variance * (w as f64) / 2.0;
    let (mut re, mut im) = (vec![0.0; w], vec![0.0; w]);
    for f in 0..frames {
        let start = f * hop;
        for i in 0..w {
            re[i] = at(start as isize + i as isize - w as isize) * win[i];
            im[i] = 0.0;
        }
        fft.run(&mut re, &mut im, false);
        for k in 0..w {
            let p = re[k] * re[k] + im[k] * im[k];
            let g = if p <= 0.0 { floor_gain } else { (1.0 - 2.0 * amount * n0 / p).clamp(floor_gain, 1.0) };
            re[k] *= g;
            im[k] *= g;
        }
        fft.run(&mut re, &mut im, true);
        for i in 0..w {
            out[start + i] += re[i] * win[i];
        }
    }
    out[w..w + len].to_vec()
}

// ---------------------------------------------------------------------------------------------------------------
// Upsampling.

fn bessel_i0(x: f64) -> f64 {
    let (mut sum, mut term) = (1.0, 1.0);
    for k in 1..60 {
        term *= (x / (2.0 * k as f64)).powi(2);
        sum += term;
        if term < sum * 1e-16 {
            break;
        }
    }
    sum
}

/// The signal at `l` times the rate: windowed-sinc interpolation, the original values left exactly as they are.
fn upsample(x: &[f64], l: usize) -> Vec<f64> {
    let n = x.len();
    if l <= 1 || n == 0 {
        return x.to_vec();
    }
    const HALF: isize = 32;
    const BETA: f64 = 9.0;
    let norm = bessel_i0(BETA);
    // The weights for each phase: taps at -HALF+1 ..= HALF around the sample before the new point.
    let kernels: Vec<Vec<f64>> = (1..l)
        .map(|p| {
            let d = p as f64 / l as f64;
            let mut ws: Vec<f64> = (-HALF + 1..=HALF)
                .map(|k| {
                    let t = d - k as f64;
                    let sinc = (PI * t).sin() / (PI * t);
                    let r = t / HALF as f64;
                    sinc * bessel_i0(BETA * (1.0 - r * r).max(0.0).sqrt()) / norm
                })
                .collect();
            let sum: f64 = ws.iter().sum();
            ws.iter_mut().for_each(|w| *w /= sum);
            ws
        })
        .collect();
    let at = |i: isize| -> f64 {
        let nn = n as isize;
        let mut j = i;
        if j < 0 {
            j = -j - 1;
        }
        if j >= nn {
            j = 2 * nn - 1 - j;
        }
        x[j.clamp(0, nn - 1) as usize]
    };
    let mut out = vec![0.0; n * l];
    for i in 0..n {
        out[i * l] = x[i];
        for (p, ws) in kernels.iter().enumerate() {
            let mut acc = 0.0;
            for (j, w) in ws.iter().enumerate() {
                acc += w * at(i as isize + j as isize - HALF + 1);
            }
            out[i * l + p + 1] = acc;
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------------------------
// The whole of it.

/// The sample with its loop repeated enough times to be treated as running on for ever: the part before the loop,
/// then the loop `reps` times. Returns it, the start and length of the loop, and which repeat to take.
fn unroll(data: &[i8], looped: Option<(usize, usize)>) -> (Vec<i8>, usize, usize, usize) {
    let n = data.len();
    match looped.filter(|&(s, l)| l > 0 && s < n) {
        Some((s, l)) => {
            let l = l.min(n - s);
            let reps = (4096usize.div_ceil(l) + 2).max(3) | 1;
            let mut out = data[..s].to_vec();
            for _ in 0..reps {
                out.extend_from_slice(&data[s..s + l]);
            }
            (out, s, l, reps / 2)
        }
        None => (data.to_vec(), n, 0, 0),
    }
}

/// How many times the rate: 1, 2 or 4.
pub fn factor(upsample: u32) -> usize {
    match upsample {
        0 | 1 => 1,
        2 | 3 => 2,
        _ => 4,
    }
}

/// An 8-bit signed sample (as MOD keeps them) restored to 16 bits. `looped` is the loop (start, length) in frames.
pub fn restore(data: &[i8], looped: Option<(usize, usize)>, options: &Options) -> Restored {
    let up = factor(options.upsample);
    let note_shift = 12 * up.trailing_zeros() as i32;
    if data.is_empty() {
        return Restored { data: Vec::new(), looped: None, note_shift, gain_db: 0.0 };
    }
    let (unrolled, start, length, mid) = unroll(data, looped);
    let centres: Vec<f64> = unrolled.iter().map(|&v| f64::from(v) * STEP).collect();
    let mut x = if options.dequantise { dequantise(&centres) } else { centres };
    if options.denoise > 0.0 {
        let variance = if options.dequantise { STEP * STEP / 12.0 * band_limit_of(&x).min(1.0) } else { STEP * STEP / 12.0 };
        x = denoise(&x, f64::from(options.denoise.clamp(0.0, 1.0)), variance);
    }
    x = upsample(&x, up);
    let (mut out, kept) = if length > 0 {
        // The part before the loop, then one repeat from the middle, far from the ends of the unrolled signal.
        let first = start * up;
        let from = (start + mid * length) * up;
        let mut v = x[..first].to_vec();
        v.extend_from_slice(&x[from..from + length * up]);
        (v, Some((first, length * up)))
    } else {
        (x, None)
    };
    let mut gain_db = 0.0f32;
    if options.normalise {
        // The mean of the loop if it loops (which a loop sounds as), else of everything.
        let around = match kept {
            Some((s, l)) => &out[s..s + l],
            None => &out[..],
        };
        let mean = around.iter().sum::<f64>() / around.len() as f64;
        out.iter_mut().for_each(|v| *v -= mean);
        let peak = out.iter().fold(0.0f64, |m, v| m.max(v.abs()));
        if peak > 1.0 {
            let gain = (TARGET / peak).max(1.0).min(32_767.0 / peak);
            out.iter_mut().for_each(|v| *v *= gain);
            gain_db = (20.0 * gain.log10()) as f32;
        }
    }
    let data = out.iter().map(|v| v.round().clamp(-32_768.0, 32_767.0) as i16).collect();
    Restored { data, looped: kept, note_shift, gain_db }
}

/// What the module's samples need: the restored samples of a whole module's worth, each as its own job.
pub fn restore_all(samples: &[(Vec<i8>, Option<(usize, usize)>)], options: &Options) -> Vec<Restored> {
    let jobs = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, 8);
    let mut results: Vec<Option<Restored>> = vec![None; samples.len()];
    let next = std::sync::atomic::AtomicUsize::new(0);
    let slots = std::sync::Mutex::new(&mut results);
    std::thread::scope(|scope| {
        for _ in 0..jobs {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some((data, looped)) = samples.get(i) else { break };
                    let r = restore(data, *looped, options);
                    slots.lock().unwrap_or_else(|e| e.into_inner())[i] = Some(r);
                }
            });
        }
    });
    results.into_iter().map(|r| r.unwrap_or(Restored { data: Vec::new(), looped: None, note_shift: 0, gain_db: 0.0 })).collect()
}

// ---------------------------------------------------------------------------------------------------------------
// Looking at it, and reading and writing the files the tool uses.

/// A spectrum in dB (relative to a full-scale sine), `bins` of it from 0 to Nyquist: Hann-windowed frames averaged.
pub fn spectrum(samples: &[f32], bins: usize) -> Vec<f32> {
    let bins = bins.max(1);
    if samples.is_empty() {
        return vec![-120.0; bins];
    }
    let mut w = 2048usize;
    while w > 64 && w > samples.len() {
        w /= 2;
    }
    let fft = Fft::new(w);
    let win: Vec<f64> = (0..w).map(|i| 0.5 - 0.5 * (2.0 * PI * i as f64 / w as f64).cos()).collect();
    let gain: f64 = win.iter().sum::<f64>() / 2.0;
    let mut power = vec![0.0f64; w / 2];
    let mut count = 0;
    let hop = (w / 2).max(1);
    let mut start = 0;
    loop {
        let (mut re, mut im) = (vec![0.0; w], vec![0.0; w]);
        for i in 0..w {
            re[i] = f64::from(samples.get(start + i).copied().unwrap_or(0.0)) * win[i];
        }
        fft.run(&mut re, &mut im, false);
        for k in 0..w / 2 {
            power[k] += (re[k] * re[k] + im[k] * im[k]) / (gain * gain);
        }
        count += 1;
        start += hop;
        if start + w > samples.len() {
            break;
        }
    }
    (0..bins)
        .map(|b| {
            let (a, z) = (b * (w / 2) / bins, ((b + 1) * (w / 2)).div_ceil(bins).max(b * (w / 2) / bins + 1));
            let m = power[a..z.min(w / 2)].iter().sum::<f64>() / (z.min(w / 2) - a).max(1) as f64 / f64::from(count);
            (10.0 * m.max(1e-14).log10()) as f32
        })
        .collect()
}

/// A mono signed 8-bit sound read from a file: its samples, its loop if it has one, and its rate.
pub struct Loaded {
    pub data: Vec<i8>,
    pub looped: Option<(usize, usize)>,
    pub rate: u32,
    pub name: String,
}

fn le16(b: &[u8], at: usize) -> u16 {
    b.get(at..at + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]))
}

fn le32(b: &[u8], at: usize) -> u32 {
    b.get(at..at + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn be32(b: &[u8], at: usize) -> u32 {
    b.get(at..at + 4).map_or(0, |b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

/// An 8-bit PCM WAV (unsigned, as WAV keeps them; the first channel of several).
pub fn read_wav8(bytes: &[u8]) -> Result<Loaded, String> {
    if !(bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WAVE")) {
        return Err(tr("This isn't a WAV file.").into());
    }
    let (mut at, mut format, mut body) = (12, None, None);
    while at + 8 <= bytes.len() {
        let size = le32(bytes, at + 4) as usize;
        let data = &bytes[at + 8..(at + 8 + size).min(bytes.len())];
        match &bytes[at..at + 4] {
            b"fmt " if data.len() >= 16 => format = Some((le16(data, 0), le16(data, 2) as usize, le32(data, 4), le16(data, 14))),
            b"data" => body = Some(data),
            _ => {}
        }
        at += 8 + size + (size & 1);
    }
    let (tag, channels, rate, bits) = format.ok_or(tr("The WAV file has no format chunk."))?;
    let body = body.ok_or(tr("The WAV file has no sound data."))?;
    if tag != 1 || bits != 8 || channels == 0 {
        return Err(tr("Only 8-bit PCM WAV files can be restored.").into());
    }
    let data = body.chunks(channels).map(|f| (i16::from(f[0]) - 128) as i8).collect();
    Ok(Loaded { data, looped: None, rate: rate.max(1), name: String::new() })
}

/// An Amiga IFF 8SVX sample, the loop from the VHDR's one-shot and repeat parts.
pub fn read_8svx8(bytes: &[u8]) -> Result<Loaded, String> {
    if !(bytes.starts_with(b"FORM") && bytes.get(8..12) == Some(b"8SVX")) {
        return Err(tr("This isn't an IFF 8SVX sound.").into());
    }
    let (mut at, mut vhdr, mut body, mut name) = (12, None, None, String::new());
    while at + 8 <= bytes.len() {
        let size = be32(bytes, at + 4) as usize;
        let data = &bytes[at + 8..(at + 8 + size).min(bytes.len())];
        match &bytes[at..at + 4] {
            b"VHDR" if data.len() >= 16 => vhdr = Some((be32(data, 0) as usize, be32(data, 4) as usize, u32::from(u16::from_be_bytes([data[12], data[13]])), data[15])),
            b"BODY" => body = Some(data),
            b"NAME" => name = data.iter().take_while(|&&b| b != 0).map(|&b| b as char).collect(),
            _ => {}
        }
        at += 8 + size + (size & 1);
    }
    let (one_shot, repeat, rate, compression) = vhdr.ok_or(tr("The 8SVX file has no VHDR."))?;
    if compression != 0 {
        return Err(tr("Packed 8SVX files can't be restored; they hold less than 8 bits.").into());
    }
    let body = body.ok_or(tr("The 8SVX file has no BODY of samples."))?;
    let data: Vec<i8> = body.iter().map(|&b| b as i8).collect();
    let looped = (repeat > 2 && one_shot + repeat <= data.len()).then_some((one_shot, repeat));
    Ok(Loaded { data, looped, rate: rate.max(1), name })
}

/// A file's bytes as 16-bit mono WAV.
pub fn wav16(data: &[i16], rate: u32) -> Vec<u8> {
    let bytes = data.len() as u32 * 2;
    let mut out = Vec::with_capacity(44 + bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + bytes).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&bytes.to_le_bytes());
    for s in data {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

/// A module's samples with their loops, from a ProTracker module's bytes: (name, data, loop, finetune, volume).
pub fn module_samples(bytes: &[u8], name: &str) -> Result<Vec<Loaded>, String> {
    let module = crate::protracker::read(bytes, name)?;
    let header = if module.samples.len() == 15 { 600 } else { 1084 };
    let mut at = header + module.patterns * 64 * 4 * module.channels;
    let mut out = Vec::new();
    for s in &module.samples {
        let end = (at + s.length as usize).min(bytes.len());
        let data: Vec<i8> = bytes.get(at.min(end)..end).unwrap_or(&[]).iter().map(|&b| b as i8).collect();
        at += s.length as usize;
        let looped = s.loops().then_some((s.loop_start as usize, s.loop_length as usize)).filter(|&(a, l)| a + l <= data.len());
        out.push(Loaded { data, looped, rate: 8363, name: s.name.clone() });
    }
    Ok(out)
}

#[cfg(test)]
#[path = "sample_restore_tests.rs"]
mod tests;
