//! A spectrum drawn in text: four rows of characters that rise and fall with the sound, in the preview's pattern view
//! (eight bands under each channel's number) and over the other music (split into left and right when the sound is
//! in stereo). The bands come from LimAmp's FFT. Each band is a column; from the bottom the rows are green, green,
//! orange and red, a row is full (`#`) where the level is above it, and where the level ends inside a row, the
//! row's character says how far up it reaches. A peak holds a moment and falls slowly. No egui.

use crate::limamp_vis::spectrum;

/// A channel's spectrum is this many characters wide.
pub const CHANNEL_BANDS: usize = 8;
/// The characters across the spectrum over other music until the preview's width is known; after that it is as wide
/// as the position bar above it (see [`widths`]).
pub const WIDE_BANDS: usize = 35;
/// Between the left and right spectra.
pub const GAP: &str = " | ";
/// The rows.
pub const ROWS: usize = 4;
/// What colour each row is, from the top: red, orange, green, green (indexes of the theme's tag colours).
pub const ROW_COLOURS: [u8; ROWS] = [0, 1, 3, 3];
/// How far up inside a row a level reaches, from just in to nearly full; a full row is `#`.
const RAMP: [char; 6] = ['.', ':', '-', '=', '+', '*'];
const FULL: char = '#';
/// A peak that has risen above its bar.
const PEAK: char = '^';
/// What silence in a band shows on the bottom row, so the spectrum has a floor.
const FLOOR: char = '_';
/// The lowest and highest sound shown, in Hz.
const LOW: f32 = 60.0;
const HIGH: f32 = 12_000.0;

/// `bands` levels (0 to 1) of `samples`, spaced evenly on a log scale from 60 Hz to 12 kHz (or what the rate allows).
pub fn bands(samples: &[f32], rate: u32, bands: usize) -> Vec<f32> {
    let spec = spectrum(samples);
    let size = spec.len() * 2;
    let bin_hz = rate.max(8000) as f32 / size as f32;
    let high = HIGH.min(rate as f32 * 0.45);
    (0..bands)
        .map(|b| {
            let from = LOW * (high / LOW).powf(b as f32 / bands as f32);
            let to = LOW * (high / LOW).powf((b + 1) as f32 / bands as f32);
            let i0 = ((from / bin_hz).round() as usize).clamp(1, spec.len() - 1);
            let i1 = ((to / bin_hz).round() as usize).clamp(i0 + 1, spec.len());
            // A band narrower than the FFT's bins (the low ones, in a wide spectrum) reads between the bins at its
            // middle, so neighbours differ rather than repeating one bin.
            let top = if to - from < bin_hz {
                let at = ((from * to).sqrt() / bin_hz).clamp(1.0, (spec.len() - 1) as f32);
                let (k, t) = (at.floor() as usize, at.fract());
                spec[k] * (1.0 - t) + spec[(k + 1).min(spec.len() - 1)] * t
            } else {
                spec[i0..i1].iter().copied().fold(0.0f32, f32::max)
            };
            // Decibels from -66 (nothing) to -6 (a loud channel), tilted up (12 dB across) a little towards the highs.
            let db = 20.0 * top.max(1e-6).log10() + 12.0 * b as f32 / bands as f32;
            ((db + 66.0) / 60.0).clamp(0.0, 1.0)
        })
        .collect()
}

/// Whether two channels are the same sound (so the spectrum isn't split). Silence on both counts as the same.
pub fn is_mono(left: &[f32], right: &[f32]) -> bool {
    left.iter().zip(right).all(|(l, r)| (l - r).abs() < 1e-4)
}

/// How long a peak holds, in updates (about 30 ms each).
const HOLD: u8 = 12;

/// The levels as they're shown: they rise at once and fall away slowly, and each has a peak that holds and then
/// falls more slowly still.
#[derive(Clone, Debug, Default)]
pub struct Smoothed {
    pub levels: Vec<f32>,
    pub peaks: Vec<f32>,
    held: Vec<u8>,
}

impl Smoothed {
    /// Takes up new levels (an empty slice lets everything fall).
    pub fn update(&mut self, now: &[f32], count: usize) {
        self.levels.resize(count, 0.0);
        self.peaks.resize(count, 0.0);
        self.held.resize(count, 0);
        for (i, level) in self.levels.iter_mut().enumerate() {
            let target = now.get(i).copied().unwrap_or(0.0);
            *level = if target > *level { *level + (target - *level) * 0.8 } else { (*level - 0.07).max(target).max(0.0) };
            if *level >= self.peaks[i] {
                self.peaks[i] = *level;
                self.held[i] = HOLD;
            } else if self.held[i] > 0 {
                self.held[i] -= 1;
            } else {
                self.peaks[i] = (self.peaks[i] - 0.03).max(*level);
            }
        }
    }

    pub fn is_still(&self) -> bool {
        self.levels.iter().all(|l| *l <= 0.0) && self.peaks.iter().all(|p| *p <= 0.0)
    }
}

/// The character for a row `row` (0 at the bottom) of a bar of this level, with the peak.
fn cell(level: f32, peak: f32, row: usize) -> char {
    let up = level.clamp(0.0, 1.0) * ROWS as f32 - row as f32;
    if up >= 0.999 {
        FULL
    } else if up > 0.0 && (level >= 0.04 || row > 0) {
        RAMP[((up * RAMP.len() as f32) as usize).min(RAMP.len() - 1)]
    } else if peak >= 0.04 && (peak.clamp(0.0, 1.0) * ROWS as f32 - 0.001) as usize == row {
        PEAK
    } else if row == 0 {
        FLOOR
    } else {
        ' '
    }
}

/// The rows of text for some levels and their peaks, the top row first (see [`ROW_COLOURS`]).
pub fn rows(levels: &[f32], peaks: &[f32]) -> [String; ROWS] {
    std::array::from_fn(|r| {
        let row = ROWS - 1 - r;
        levels.iter().enumerate().map(|(i, &l)| cell(l, peaks.get(i).copied().unwrap_or(0.0), row)).collect()
    })
}

/// How many bands fit in `columns` characters: for a mono sound, and for each side of a stereo one (the two sides and
/// the gap between them take no more than `columns`).
pub fn widths(columns: usize) -> (usize, usize) {
    let mono = columns.max(CHANNEL_BANDS);
    let side = (columns.saturating_sub(GAP.len()) / 2).max(CHANNEL_BANDS / 2);
    (mono, side)
}

/// A stereo sound's rows: the left channel's, the gap and the right's.
pub fn stereo_rows(left: &Smoothed, right: &Smoothed) -> [String; ROWS] {
    let (l, r) = (rows(&left.levels, &left.peaks), rows(&right.levels, &right.peaks));
    std::array::from_fn(|i| format!("{}{GAP}{}", l[i], r[i]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f32, rate: u32, level: f32) -> Vec<f32> {
        (0..1024).map(|i| (i as f32 / rate as f32 * hz * std::f32::consts::TAU).sin() * level).collect()
    }

    fn shown(levels: &[f32]) -> Vec<String> {
        rows(levels, &[]).to_vec()
    }

    #[test]
    fn silence_is_a_floor() {
        let levels = bands(&[0.0; 1024], 44_100, CHANNEL_BANDS);
        assert_eq!(shown(&levels), ["        ", "        ", "        ", "________"]);
        assert_eq!(shown(&[]), ["", "", "", ""]);
    }

    #[test]
    fn a_tone_lights_its_band() {
        let low = bands(&tone(80.0, 44_100, 0.3), 44_100, CHANNEL_BANDS);
        let high = bands(&tone(6000.0, 44_100, 0.3), 44_100, CHANNEL_BANDS);
        let top = |l: &[f32]| l.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).unwrap().0;
        assert_eq!(top(&low), 0);
        assert_eq!(top(&high), 6);
        // The FFT's bins are 43 Hz apart, so the lowest bands are coarse: the tone's band leads and the highs are dark.
        assert!(low[0] > 0.6 && low.iter().skip(3).all(|l| *l < 0.1), "{low:?}");
        assert!(high[6] > 0.6 && high.iter().take(4).all(|l| *l < 0.1), "{high:?}");
        let text = shown(&high);
        assert_eq!(text[3].chars().nth(6), Some('#'), "{text:?}");
        assert_eq!(text[3].chars().next(), Some('_'));
    }

    #[test]
    fn rows_fill_from_the_bottom() {
        // Full, most of the way up (a bit of the top row), half a row, a sliver, nothing.
        let text = shown(&[1.0, 0.8, 0.125, 0.05, 0.0]);
        assert_eq!(text[0], "#:   ");
        assert_eq!(text[1], "##   ");
        assert_eq!(text[2], "##   ");
        assert_eq!(text[3], "##=:_");
        assert_eq!(ROW_COLOURS, [0, 1, 3, 3], "red, orange, green, green from the top");
    }

    #[test]
    fn the_ramp_reads_by_how_far_up_a_row_goes() {
        let chars: Vec<char> = (0..=24).map(|i| cell(0.04 + 0.21 * i as f32 / 25.0, 0.0, 0)).collect();
        assert_eq!(chars[0], '.');
        let order = |c: char| RAMP.iter().position(|r| *r == c).unwrap();
        assert!(chars.windows(2).all(|w| order(w[0]) <= order(w[1])), "{chars:?}");
        assert_eq!(*chars.last().unwrap(), '*');
        assert_eq!(cell(1.0, 0.0, 3), '#');
        assert_eq!(cell(0.5, 0.0, 2), ' ');
    }

    #[test]
    fn a_peak_shows_above_its_bar() {
        let text = rows(&[0.3], &[0.9]);
        assert_eq!([text[0].as_str(), text[1].as_str(), text[2].as_str(), text[3].as_str()], ["^", " ", ":", "#"]);
    }

    #[test]
    fn stereo_puts_the_channels_side_by_side() {
        let left = Smoothed { levels: vec![1.0, 1.0], peaks: vec![1.0, 1.0], held: vec![0, 0] };
        let right = Smoothed { levels: vec![0.0, 0.5], peaks: vec![0.0, 0.5], held: vec![0, 0] };
        let text = stereo_rows(&left, &right);
        assert_eq!(text[0], "## |   ");
        assert_eq!(text[2], "## |  #");
        assert_eq!(text[3], "## | _#");
        assert!(text.iter().all(|r| r.chars().count() == 7));
    }

    #[test]
    fn mono_is_when_both_channels_agree() {
        assert!(is_mono(&[0.5, -0.2], &[0.5, -0.2]));
        assert!(is_mono(&[0.0; 4], &[0.0; 4]));
        assert!(!is_mono(&[0.5, -0.2], &[0.5, 0.2]));
    }

    #[test]
    fn the_spectrum_fills_the_columns_it_is_given() {
        assert_eq!(widths(WIDE_BANDS), (WIDE_BANDS, 16));
        for columns in [20, 35, 60, 61, 90, 140] {
            let (mono, side) = widths(columns);
            assert_eq!(mono, columns, "a mono sound uses every column");
            let stereo = side * 2 + GAP.len();
            assert!(stereo <= columns && stereo + 1 >= columns, "{columns}: left, gap and right take {stereo}");
            let mut left = Smoothed::default();
            left.update(&vec![0.5; side], side);
            assert_eq!(stereo_rows(&left, &left)[3].chars().count(), stereo);
        }
        // Too narrow still shows something on each side.
        assert_eq!(widths(3), (CHANNEL_BANDS, CHANNEL_BANDS / 2));
    }

    #[test]
    fn levels_fall_slowly() {
        let mut s = Smoothed::default();
        s.update(&[1.0; 8], 8);
        assert!(s.levels[0] > 0.7);
        s.update(&[], 8);
        assert!(s.levels[0] > 0.6 && !s.is_still());
        for _ in 0..30 {
            s.update(&[], 8);
        }
        // The peaks are still up, falling more slowly.
        assert!(s.peaks[0] > 0.0 && !s.is_still());
        for _ in 0..60 {
            s.update(&[], 8);
        }
        assert!(s.is_still());
    }
}
