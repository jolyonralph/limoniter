//! Made sounds for the Auto DJ tests: chords, scales and whole little songs in a key, with drums and sections of
//! different energy, and an opener that plays them as if they were files. Nothing here touches anyone's music.

use std::path::Path;

pub const RATE: u32 = 44100;
const TAU: f64 = std::f64::consts::TAU;

/// How the notes sound: a few soft harmonics, or a bright many-harmonic one with the root an octave below.
#[derive(Clone, Copy, Debug)]
pub enum Timbre {
    Soft,
    Bright,
}

fn hz(midi: f64) -> f64 {
    440.0 * 2f64.powf((midi - 69.0) / 12.0)
}

/// Adds a note into `x` from `at` seconds for `length` seconds, with a short fade at each end.
pub fn note(x: &mut [f32], at: f64, length: f64, midi: f64, level: f32, timbre: Timbre) {
    let rate = f64::from(RATE);
    let (start, n) = ((at * rate) as usize, (length * rate) as usize);
    let harmonics = match timbre {
        Timbre::Soft => 6,
        Timbre::Bright => 14,
    };
    let f = hz(midi);
    for i in 0..n {
        let Some(slot) = x.get_mut(start + i) else { break };
        let t = i as f64 / rate;
        let edge = (t / 0.02).min(((length - t) / 0.03).max(0.0)).min(1.0);
        let mut v = 0.0;
        for h in 1..=harmonics {
            let hf = f * f64::from(h);
            if hf > 9000.0 {
                break;
            }
            v += (TAU * hf * t).sin() / f64::from(h);
        }
        *slot += (f64::from(level) * edge * v) as f32;
    }
}

/// The triad on a scale degree of a key (0 is the key's tonic), as midi notes, from `octave` (midi 48 is C3).
fn triad(tonic: usize, minor: bool, degree: usize, octave: f64) -> [f64; 3] {
    let scale: [usize; 7] = if minor { [0, 2, 3, 5, 7, 8, 10] } else { [0, 2, 4, 5, 7, 9, 11] };
    let at = |d: usize| f64::from((scale[d % 7] + 12 * (d / 7)) as u32);
    let mut chord = [at(degree), at(degree + 2), at(degree + 4)];
    // The fifth of a minor key's dominant chord is raised, as in the harmonic minor.
    if minor && degree == 4 {
        chord[1] += 1.0;
    }
    chord.map(|n| octave + tonic as f64 + n)
}

/// A chord progression in a key (I, IV, V, I: four chords) of `seconds` in all, a chord a bar of `bar` seconds.
pub fn progression(tonic: usize, minor: bool, seconds: f64, bar: f64, timbre: Timbre) -> Vec<f32> {
    let mut x = vec![0.0f32; (seconds * f64::from(RATE)) as usize];
    let mut bar_at = 0.0;
    let mut i = 0;
    while bar_at < seconds {
        let degree = [0, 3, 4, 0][i % 4];
        for midi in triad(tonic, minor, degree, 48.0) {
            note(&mut x, bar_at, bar, midi, 0.1, timbre);
        }
        if matches!(timbre, Timbre::Bright) {
            note(&mut x, bar_at, bar, triad(tonic, minor, degree, 36.0)[0], 0.12, timbre);
        }
        bar_at += bar;
        i += 1;
    }
    x
}

/// A scale up and down, each note a quarter of a second, ending on a held tonic chord.
pub fn scale(tonic: usize, minor: bool, seconds: f64, timbre: Timbre) -> Vec<f32> {
    let mut x = vec![0.0f32; (seconds * f64::from(RATE)) as usize];
    let steps: [usize; 7] = if minor { [0, 2, 3, 5, 7, 8, 10] } else { [0, 2, 4, 5, 7, 9, 11] };
    let mut at = 0.0;
    while at + 3.0 < seconds {
        for _ in 0..2 {
            for step in steps.iter().chain(steps.iter().rev()) {
                note(&mut x, at, 0.25, 60.0 + (tonic + step) as f64, 0.2, timbre);
                at += 0.25;
            }
        }
        // The cadence: the tonic chord with its bass, held.
        for midi in triad(tonic, minor, 0, 48.0) {
            note(&mut x, at, 3.0, midi, 0.1, timbre);
        }
        note(&mut x, at, 3.0, triad(tonic, minor, 0, 36.0)[0], 0.12, timbre);
        at += 3.0;
    }
    x
}

/// A little kick drum and hi-hat, noise from a fixed sequence so every run is the same.
pub fn kick(x: &mut [f32], at: f64, level: f32) {
    let rate = f64::from(RATE);
    let start = (at * rate) as usize;
    for k in 0..(0.12 * rate) as usize {
        let t = k as f64 / rate;
        let f = 50.0 + 90.0 * (-t * 40.0).exp();
        if let Some(v) = x.get_mut(start + k) {
            *v += (f64::from(level) * (-t * 25.0).exp() * (TAU * f * t).sin()) as f32;
        }
    }
}

pub fn hat(x: &mut [f32], at: f64, level: f32, seed: &mut u32) {
    let rate = f64::from(RATE);
    let start = (at * rate) as usize;
    for k in 0..(0.04 * rate) as usize {
        *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let noise = (*seed >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0;
        let t = k as f64 / rate;
        if let Some(v) = x.get_mut(start + k) {
            *v += level * noise * (-t * 90.0).exp() as f32;
        }
    }
}

/// A made song: drums on every beat, a bass note and chords on every bar, in sections that each last a number of
/// bars at an energy from 0 (almost nothing) to 1 (everything).
#[derive(Clone, Debug)]
pub struct Song {
    pub bpm: f64,
    pub tonic: usize,
    pub minor: bool,
    /// Bars and energy of each section, in order.
    pub sections: Vec<(usize, f32)>,
    /// Seconds of nothing before the first beat.
    pub lead_in: f64,
}

impl Song {
    pub fn seconds(&self) -> f64 {
        self.lead_in + self.sections.iter().map(|s| s.0).sum::<usize>() as f64 * 4.0 * 60.0 / self.bpm
    }

    /// Where each bar begins, in seconds.
    pub fn bars(&self) -> Vec<f64> {
        let bar = 4.0 * 60.0 / self.bpm;
        (0..self.sections.iter().map(|s| s.0).sum::<usize>()).map(|b| self.lead_in + b as f64 * bar).collect()
    }

    pub fn render(&self) -> Vec<f32> {
        let mut x = vec![0.0f32; (self.seconds() * f64::from(RATE)) as usize];
        let beat = 60.0 / self.bpm;
        let mut seed = 12345u32;
        let mut bar_index = 0usize;
        for &(bars, energy) in &self.sections {
            for _ in 0..bars {
                let at = self.lead_in + bar_index as f64 * 4.0 * beat;
                let degree = [0, 3, 4, 0][bar_index % 4];
                for midi in triad(self.tonic, self.minor, degree, 48.0) {
                    note(&mut x, at, 4.0 * beat, midi, 0.05 + 0.15 * energy, Timbre::Soft);
                }
                note(&mut x, at, 4.0 * beat, triad(self.tonic, self.minor, degree, 36.0)[0], 0.15 * energy, Timbre::Soft);
                for k in 0..4 {
                    // The first beat of each bar hit hardest, as dance music does.
                    let level = (if k == 0 { 1.0 } else { 0.4 }) * (0.25 + 0.75 * energy);
                    kick(&mut x, at + f64::from(k) * beat, level);
                    if energy > 0.3 {
                        hat(&mut x, at + (f64::from(k) + 0.5) * beat, 0.25 * energy, &mut seed);
                    }
                }
                bar_index += 1;
            }
        }
        x
    }
}

/// Writes a made sound as a WAV file (the rate the tests play at, left and right the same) and gives its path, for the
/// real analyser and the real opener to read.
pub fn wav_file(dir: &Path, name: &str, x: &[f32]) -> String {
    let frames: Vec<f32> = x.iter().flat_map(|v| [*v, *v]).collect();
    let path = dir.join(name);
    std::fs::write(&path, crate::music_export::wav(&frames, RATE)).expect("the test folder can be written");
    path.to_string_lossy().into_owned()
}

/// The same, heard on one side only (`side` is the left and right level), so that a mix of two can be pulled apart.
pub fn wav_file_on(dir: &Path, name: &str, x: &[f32], side: [f32; 2]) -> String {
    let frames: Vec<f32> = x.iter().flat_map(|v| [*v * side[0], *v * side[1]]).collect();
    let path = dir.join(name);
    std::fs::write(&path, crate::music_export::wav(&frames, RATE)).expect("the test folder can be written");
    path.to_string_lossy().into_owned()
}

/// What the analyser makes of a made sound, as the real analysis does it (every part).
pub fn analysed(dir: &Path, name: &str, x: &[f32]) -> crate::autodj_store::Analysis {
    analysed_file(&wav_file(dir, name, x))
}

/// What the analyser makes of a file already written.
pub fn analysed_file(file: &str) -> crate::autodj_store::Analysis {
    crate::autodj_store::Shelf::new(None).analyse(file, &crate::theme_audio::real_opener(), RATE, &|| false).expect("analysed")
}

/// A folder of the test's own, under the system's temporary folder, made empty.
pub fn folder(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-test-data-djkey-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the test folder is made");
    dir
}

#[cfg(test)]
#[path = "autodj_tune_tests.rs"]
mod tune;
