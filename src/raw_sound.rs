//! Raw sound: samples with no header, read as the person says they are laid out (sample format, byte order,
//! channels, rate, where they start and how many bytes), and a guess at that layout from how smooth the wave comes
//! out. The Open raw sound box (`raw_sound_host`) draws the choices; this holds what they mean.

use crate::sound_edit::Wave;

/// How one sample is written.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// 4-bit samples, a byte each (what Save as raw writes).
    Bits4,
    Bits8,
    Bits16,
    Bits24,
    Bits32,
    /// 32-bit floating point, -1 to 1.
    Float32,
    MuLaw,
    ALaw,
}

impl Kind {
    pub const ALL: [Kind; 8] = [Kind::Bits8, Kind::Bits16, Kind::Bits24, Kind::Bits32, Kind::Float32, Kind::MuLaw, Kind::ALaw, Kind::Bits4];

    pub fn label(self) -> &'static str {
        match self {
            Kind::Bits4 => "4-bit",
            Kind::Bits8 => "8-bit",
            Kind::Bits16 => "16-bit",
            Kind::Bits24 => "24-bit",
            Kind::Bits32 => "32-bit",
            Kind::Float32 => "32-bit float",
            Kind::MuLaw => "\u{3BC}-law",
            Kind::ALaw => "A-law",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Kind::Bits4 => "4",
            Kind::Bits8 => "8",
            Kind::Bits16 => "16",
            Kind::Bits24 => "24",
            Kind::Bits32 => "32",
            Kind::Float32 => "float",
            Kind::MuLaw => "ulaw",
            Kind::ALaw => "alaw",
        }
    }

    /// Bytes a sample takes.
    pub fn width(self) -> usize {
        match self {
            Kind::Bits4 | Kind::Bits8 | Kind::MuLaw | Kind::ALaw => 1,
            Kind::Bits16 => 2,
            Kind::Bits24 => 3,
            Kind::Bits32 | Kind::Float32 => 4,
        }
    }

    /// Whether signed or unsigned means anything.
    pub fn has_sign(self) -> bool {
        !matches!(self, Kind::Float32 | Kind::MuLaw | Kind::ALaw)
    }

    /// Whether the byte order means anything.
    pub fn has_order(self) -> bool {
        self.width() > 1
    }
}

/// Everything the Open raw sound box chooses.
#[derive(Clone, Debug, PartialEq)]
pub struct Params {
    pub kind: Kind,
    pub signed: bool,
    pub big_endian: bool,
    pub channels: usize,
    pub rate: f64,
    /// Bytes to skip at the start.
    pub offset: usize,
    /// Bytes to read from there; `None` is to the end.
    pub length: Option<usize>,
}

impl Default for Params {
    fn default() -> Params {
        Params { kind: Kind::Bits8, signed: true, big_endian: false, channels: 1, rate: 22_050.0, offset: 0, length: None }
    }
}

impl Params {
    /// The bytes the choices take from a source of `total` bytes.
    pub fn span(&self, total: usize) -> (usize, usize) {
        let start = self.offset.min(total);
        let end = self.length.map_or(total, |l| start.saturating_add(l)).min(total);
        (start, end)
    }

    pub fn to_text(&self) -> String {
        format!("kind={}\nsigned={}\nbig={}\nchannels={}\nrate={}\n", self.kind.key(), self.signed, self.big_endian, self.channels, self.rate)
    }

    /// The remembered choices; where it starts and how long are for this file only.
    pub fn from_text(text: &str) -> Params {
        let mut p = Params::default();
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            match k {
                "kind" => p.kind = Kind::ALL.into_iter().find(|k| k.key() == v).unwrap_or(p.kind),
                "signed" => p.signed = v == "true",
                "big" => p.big_endian = v == "true",
                "channels" => p.channels = v.parse().map_or(1, |c: usize| c.clamp(1, 2)),
                "rate" => p.rate = v.parse().map_or(22_050.0, |r: f64| r.clamp(1000.0, 192_000.0)),
                _ => {}
            }
        }
        p
    }
}

fn side_file() -> Option<std::path::PathBuf> {
    if cfg!(test) { None } else { crate::settings::data_folder().map(|d| d.join("raw-sound.txt")) }
}

/// The choices made last time.
pub fn remembered() -> Params {
    side_file().and_then(|p| std::fs::read_to_string(p).ok()).map_or_else(Params::default, |t| Params::from_text(&t))
}

pub fn remember(p: &Params) {
    if let Some(path) = side_file() {
        if let Some(folder) = path.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        let _ = std::fs::write(path, p.to_text());
    }
}

/// Files the sound editor takes as raw sound by their ending.
pub const ENDINGS: [&str; 5] = ["raw", "pcm", "bin", "smp", "sam"];

/// The endings that make "Open in the sound editor" worth offering (not .bin, which is anything).
pub const SOUND_ENDINGS: [&str; 4] = ["raw", "pcm", "smp", "sam"];

pub fn is_raw_name(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, e)| ENDINGS.contains(&e.to_ascii_lowercase().as_str()))
}

fn ulaw(b: u8) -> f32 {
    let b = !b;
    let exponent = (b >> 4) & 7;
    let mantissa = i32::from(b & 15);
    let magnitude = (((mantissa << 3) + 0x84) << exponent) - 0x84;
    (if b & 0x80 != 0 { -magnitude } else { magnitude }) as f32 / 32768.0
}

fn alaw(b: u8) -> f32 {
    let b = b ^ 0x55;
    let exponent = (b >> 4) & 7;
    let mantissa = i32::from(b & 15);
    let magnitude = if exponent == 0 { (mantissa << 4) + 8 } else { ((mantissa << 4) + 0x108) << (exponent - 1) };
    (if b & 0x80 != 0 { magnitude } else { -magnitude }) as f32 / 32768.0
}

/// One sample from its bytes, -1 to 1.
fn sample(kind: Kind, signed: bool, big: bool, b: &[u8]) -> f32 {
    match kind {
        Kind::MuLaw => ulaw(b[0]),
        Kind::ALaw => alaw(b[0]),
        Kind::Bits4 => {
            let v = i32::from(b[0] & 15);
            (if signed { if v >= 8 { v - 16 } else { v } } else { v - 8 }) as f32 / 8.0
        }
        Kind::Bits8 => {
            let v = if signed { i32::from(b[0] as i8) } else { i32::from(b[0]) - 128 };
            v as f32 / 128.0
        }
        Kind::Float32 => {
            let a = [b[0], b[1], b[2], b[3]];
            let v = if big { f32::from_be_bytes(a) } else { f32::from_le_bytes(a) };
            if v.is_finite() { v.clamp(-1.0, 1.0) } else { 0.0 }
        }
        Kind::Bits16 | Kind::Bits24 | Kind::Bits32 => {
            let n = b.len();
            // The most significant byte first, whatever the order in the file.
            let mut v: u32 = 0;
            for i in 0..n {
                v = (v << 8) | u32::from(if big { b[i] } else { b[n - 1 - i] });
            }
            let bits = (n * 8) as u32;
            let top = 1i64 << (bits - 1);
            let value = if signed { i64::from(v) - if i64::from(v) >= top { 1i64 << bits } else { 0 } } else { i64::from(v) - top };
            (value as f64 / top as f64) as f32
        }
    }
}

/// The sound the choices make of the bytes (one channel per channel, a frame at a time).
pub fn decode(bytes: &[u8], p: &Params) -> Wave {
    let (a, b) = p.span(bytes.len());
    let width = p.kind.width();
    let channels = p.channels.clamp(1, 2);
    let body = &bytes[a..b];
    let mut chans = vec![Vec::with_capacity(body.len() / (width * channels)); channels];
    for frame in body.chunks_exact(width * channels) {
        for (c, s) in frame.chunks_exact(width).enumerate() {
            chans[c].push(sample(p.kind, p.signed, p.big_endian, s));
        }
    }
    Wave { rate: p.rate.max(1.0), chans }
}

/// How rough a wave is: the average step from one sample to the next, in fractions of full scale (the layouts
/// all read the same bytes, so they share the scale). A smooth sound has small steps; a wrong byte order is noise,
/// and a wrong sign jumps by half the range at every zero crossing.
fn roughness(wave: &Wave) -> f64 {
    let Some(c) = wave.chans.first() else { return 2.0 };
    if c.len() < 16 {
        return 2.0;
    }
    c.windows(2).map(|w| f64::from((w[1] - w[0]).abs())).sum::<f64>() / (c.len() - 1) as f64
}

/// The best layout found, and how sure the guess is, from 0 to 1.
#[derive(Clone, Debug, PartialEq)]
pub struct Guess {
    pub kind: Kind,
    pub signed: bool,
    pub big_endian: bool,
    pub sureness: f32,
}

/// The most bytes the guess looks at.
const GUESS_BYTES: usize = 262_144;

/// Tries 8-bit and 16-bit, signed and unsigned, both byte orders, with the channels and start the box has, and
/// picks the layout whose wave is the smoothest.
pub fn guess(bytes: &[u8], p: &Params) -> Guess {
    let (a, b) = p.span(bytes.len());
    let slice = &bytes[a..b.min(a + GUESS_BYTES)];
    // Signed first, so a tie goes to the usual choice.
    let layouts = [(Kind::Bits8, true, false), (Kind::Bits8, false, false), (Kind::Bits16, true, false), (Kind::Bits16, true, true), (Kind::Bits16, false, false), (Kind::Bits16, false, true)];
    let mut scored: Vec<(f64, (Kind, bool, bool))> = layouts
        .iter()
        .map(|&(kind, signed, big)| {
            let q = Params { kind, signed, big_endian: big, offset: 0, length: None, ..p.clone() };
            (roughness(&decode(slice, &q)), (kind, signed, big))
        })
        .collect();
    scored.sort_by(|x, y| x.0.total_cmp(&y.0));
    let (best, (kind, signed, big_endian)) = scored[0];
    let second = scored[1].0;
    // Sure when the runner-up is much rougher, and when the best is smooth in itself.
    let gap = if second > 0.0 { (1.0 - best / second).clamp(0.0, 1.0) } else { 0.0 };
    let smooth = (1.0 - best / 0.4).clamp(0.0, 1.0);
    Guess { kind, signed, big_endian, sureness: (gap.sqrt() * smooth.sqrt()) as f32 }
}

impl Guess {
    /// Applies the layout to the choices.
    pub fn apply(&self, p: &mut Params) {
        p.kind = self.kind;
        p.signed = self.signed;
        p.big_endian = self.big_endian;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio_out::{self as ao, Channels, Format, Settings};

    fn tone(n: usize) -> Vec<f32> {
        (0..n).map(|i| ((i as f32) * 0.07).sin() * 0.5 + ((i as f32) * 0.19).sin() * 0.2).collect()
    }

    fn written(frames: &[f32], rate: f64, bits: u8, signed: bool, big: bool, float: bool, channels: Channels) -> Vec<u8> {
        let s = Settings { format: Format::Raw, rate, bits, channels, raw_signed: signed, raw_big_endian: big, raw_float: float, dither: ao::Dither::None, ..Settings::default() };
        ao::encode(frames, rate as u32, &s).unwrap().bytes
    }

    fn stereo_frames(n: usize) -> Vec<f32> {
        let t = tone(n);
        t.iter().flat_map(|&v| [v, -v * 0.5]).collect()
    }

    #[test]
    fn every_sample_format_is_written_and_read_back_the_same() {
        let rate = 22_050.0;
        let mono: Vec<f32> = tone(2000).iter().flat_map(|&v| [v, v]).collect();
        let cases: [(u8, bool, bool, bool, Kind, f32); 13] = [
            (16, true, false, false, Kind::Bits16, 1.0 / 32768.0),
            (16, true, true, false, Kind::Bits16, 1.0 / 32768.0),
            (16, false, false, false, Kind::Bits16, 1.0 / 32768.0),
            (16, false, true, false, Kind::Bits16, 1.0 / 32768.0),
            (24, true, false, false, Kind::Bits24, 1.0 / 8_388_608.0),
            (24, false, true, false, Kind::Bits24, 1.0 / 8_388_608.0),
            (32, true, false, false, Kind::Bits32, 1e-6),
            (32, false, true, false, Kind::Bits32, 1e-6),
            (32, true, false, true, Kind::Float32, 1e-7),
            (32, true, true, true, Kind::Float32, 1e-7),
            (8, true, false, false, Kind::Bits8, 1.0 / 128.0),
            (8, false, false, false, Kind::Bits8, 1.0 / 128.0),
            (4, true, false, false, Kind::Bits4, 1.0 / 8.0),
        ];
        for (bits, signed, big, float, kind, tolerance) in cases {
            let bytes = written(&mono, rate, bits, signed, big, float, Channels::Mono);
            let tol = tolerance;
            let p = Params { kind, signed, big_endian: big, channels: 1, rate, ..Params::default() };
            let wave = decode(&bytes, &p);
            let source = tone(2000);
            assert_eq!(wave.len(), 2000, "{bits} bits");
            for i in (0..2000).step_by(37) {
                assert!((wave.chans[0][i] - source[i]).abs() <= tol * 1.01, "{bits}-bit signed {signed} big {big} float {float}: {} against {}", wave.chans[0][i], source[i]);
            }
        }
    }

    #[test]
    fn stereo_is_read_interleaved_and_the_laws_decode() {
        let frames = stereo_frames(1500);
        let bytes = written(&frames, 22_050.0, 16, true, true, false, Channels::Stereo);
        assert_eq!(bytes.len(), 1500 * 4);
        let wave = decode(&bytes, &Params { kind: Kind::Bits16, big_endian: true, channels: 2, ..Params::default() });
        assert_eq!((wave.chans.len(), wave.len()), (2, 1500));
        for i in (0..1500).step_by(50) {
            assert!((wave.chans[0][i] - frames[i * 2]).abs() < 1e-4);
            assert!((wave.chans[1][i] - frames[i * 2 + 1]).abs() < 1e-4);
        }
        // μ-law and A-law bytes through the format that writes them.
        for (enc, kind) in [(0u8, Kind::MuLaw), (1, Kind::ALaw)] {
            let v: Vec<i16> = (-30_000i32..30_000).step_by(1001).map(|v| v as i16).collect();
            let bytes: Vec<u8> = v.iter().map(|&s| if enc == 0 { ao::ulaw_byte(s) } else { ao::alaw_byte(s) }).collect();
            let wave = decode(&bytes, &Params { kind, ..Params::default() });
            for (a, &b) in wave.chans[0].iter().zip(&v) {
                assert!((a * 32768.0 - f32::from(b)).abs() < 0.07 * f32::from(b).abs() + 40.0);
            }
        }
    }

    #[test]
    fn the_start_and_the_length_are_honoured() {
        let bytes: Vec<u8> = (0..100u8).collect();
        let p = Params { offset: 10, length: Some(20), ..Params::default() };
        let w = decode(&bytes, &p);
        assert_eq!(w.len(), 20);
        assert!((w.chans[0][0] - 10.0 / 128.0).abs() < 1e-6);
        let to_end = decode(&bytes, &Params { offset: 90, ..Params::default() });
        assert_eq!(to_end.len(), 10);
        let past = decode(&bytes, &Params { offset: 500, ..Params::default() });
        assert_eq!(past.len(), 0);
        let wide = decode(&bytes, &Params { kind: Kind::Bits16, offset: 1, length: Some(7), ..Params::default() });
        assert_eq!(wide.len(), 3, "whole samples only");
    }

    #[test]
    fn the_guess_finds_the_byte_order_and_the_sign() {
        let source: Vec<f32> = tone(6000).iter().flat_map(|&v| [v, v]).collect();
        let rate = 22_050.0;
        for big in [false, true] {
            let bytes = written(&source, rate, 16, true, big, false, Channels::Mono);
            let g = guess(&bytes, &Params::default());
            assert_eq!((g.kind, g.signed, g.big_endian), (Kind::Bits16, true, big), "16-bit, big {big}");
            assert!(g.sureness > 0.3, "sure: {}", g.sureness);
        }
        let bytes = written(&source, rate, 8, false, false, false, Channels::Mono);
        let g = guess(&bytes, &Params::default());
        assert_eq!((g.kind, g.signed), (Kind::Bits8, false), "8-bit unsigned");
        let bytes = written(&source, rate, 16, false, true, false, Channels::Mono);
        let g = guess(&bytes, &Params::default());
        assert_eq!((g.kind, g.signed, g.big_endian), (Kind::Bits16, false, true));
        // A swelling, quieter sound that crosses zero often, signed big-endian (the sign must not be missed).
        let swell: Vec<f32> = (0..20_000).map(|i| ((i as f32 * 0.05).sin() * 0.5 + (i as f32 * 0.31).sin() * 0.15) * (i as f32 * 0.0007 + 0.3).sin()).flat_map(|v| [v, v]).collect();
        let bytes = written(&swell, rate, 16, true, true, false, Channels::Mono);
        let g = guess(&bytes, &Params::default());
        assert_eq!((g.kind, g.signed, g.big_endian), (Kind::Bits16, true, true), "swell");
        let bytes = written(&swell, rate, 8, true, false, false, Channels::Mono);
        let g = guess(&bytes, &Params::default());
        assert_eq!((g.kind, g.signed), (Kind::Bits8, true), "8-bit signed swell");
        // Noise isn't sure of anything.
        let mut x = 12_345u32;
        let noise: Vec<u8> = (0..20_000)
            .map(|_| {
                x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (x >> 24) as u8
            })
            .collect();
        assert!(guess(&noise, &Params::default()).sureness < 0.3);
    }

    #[test]
    fn choices_are_remembered_as_text() {
        let p = Params { kind: Kind::Float32, signed: false, big_endian: true, channels: 2, rate: 44_100.0, offset: 7, length: Some(9) };
        let back = Params::from_text(&p.to_text());
        assert_eq!((back.kind, back.signed, back.big_endian, back.channels, back.rate), (Kind::Float32, false, true, 2, 44_100.0));
        assert_eq!((back.offset, back.length), (0, None));
    }
}
