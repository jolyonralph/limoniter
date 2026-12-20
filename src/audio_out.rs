//! Music saved as sound in many formats, with the old machines' rates and depths: the chosen settings, the
//! presets per machine, and the steps from the player's 44.1 kHz stereo to the file (take the channels wanted, trim
//! the silence, resample with a windowed-sinc low-pass, normalise, fade, reduce the bits with dither) and then each
//! format's own encoder, written here from the formats' public descriptions.

pub(crate) mod flac;
mod formats;
mod mp3;
mod mp3_tables;
mod resample;
mod vorbis;

pub use resample::resample;

/// The bit rates an MP3 at a rate can have, in kbit/s.
pub fn mp3_bitrates(rate: f64) -> &'static [u32] {
    mp3::bitrates(rate)
}

/// The formats a file is saved in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    Wav,
    Aiff,
    Svx,
    Flac,
    Mp3,
    Vorbis,
    Au,
    Voc,
    Avr,
    Raw,
}

impl Format {
    pub const ALL: [Format; 10] = [Format::Wav, Format::Aiff, Format::Svx, Format::Flac, Format::Mp3, Format::Vorbis, Format::Au, Format::Voc, Format::Avr, Format::Raw];

    pub fn label(self) -> &'static str {
        match self {
            Format::Wav => "WAV",
            Format::Aiff => "AIFF",
            Format::Svx => "IFF 8SVX (Amiga)",
            Format::Flac => "FLAC",
            Format::Mp3 => "MP3",
            Format::Vorbis => "Ogg Vorbis",
            Format::Au => "Sun/NeXT .au",
            Format::Voc => "Creative VOC (SoundBlaster)",
            Format::Avr => "Atari ST AVR",
            Format::Raw => "Raw PCM (for code)",
        }
    }

    pub fn ending(self) -> &'static str {
        match self {
            Format::Wav => "wav",
            Format::Aiff => "aiff",
            Format::Svx => "8svx",
            Format::Flac => "flac",
            Format::Mp3 => "mp3",
            Format::Vorbis => "ogg",
            Format::Au => "au",
            Format::Voc => "voc",
            Format::Avr => "avr",
            Format::Raw => "raw",
        }
    }

    pub fn key(self) -> &'static str {
        self.ending()
    }

    pub fn from_key(key: &str) -> Option<Format> {
        Format::ALL.into_iter().find(|f| f.key() == key)
    }

    /// The bit depths the format holds. 32 is floating point; 4 is kept in a byte, as a sound of sixteen levels.
    pub fn depths(self) -> &'static [u8] {
        match self {
            Format::Wav => &[4, 8, 16, 24, 32],
            Format::Aiff => &[4, 8, 16, 24],
            Format::Svx => &[4, 8],
            Format::Flac => &[4, 8, 16, 24],
            Format::Mp3 | Format::Vorbis => &[16],
            Format::Au => &[4, 8, 16, 24, 32],
            Format::Voc => &[4, 8, 16],
            Format::Avr => &[4, 8, 16],
            Format::Raw => &[4, 8, 16, 24, 32],
        }
    }

    pub fn lossy(self) -> bool {
        matches!(self, Format::Mp3 | Format::Vorbis)
    }

    /// Whether the format can be μ-law or A-law.
    pub fn companded(self) -> bool {
        matches!(self, Format::Wav | Format::Au)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Channels {
    Stereo,
    Mono,
    Left,
    Right,
}

impl Channels {
    pub const ALL: [Channels; 4] = [Channels::Stereo, Channels::Mono, Channels::Left, Channels::Right];

    pub fn label(self) -> &'static str {
        match self {
            Channels::Stereo => "Stereo",
            Channels::Mono => "Mono (left and right mixed)",
            Channels::Left => "Left channel only",
            Channels::Right => "Right channel only",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Channels::Stereo => "stereo",
            Channels::Mono => "mono",
            Channels::Left => "left",
            Channels::Right => "right",
        }
    }

    pub fn count(self) -> usize {
        if self == Channels::Stereo { 2 } else { 1 }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Coding {
    Pcm,
    MuLaw,
    ALaw,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Dither {
    None,
    Tpdf,
    Shaped,
}

impl Dither {
    pub const ALL: [Dither; 3] = [Dither::None, Dither::Tpdf, Dither::Shaped];

    pub fn label(self) -> &'static str {
        match self {
            Dither::None => "None",
            Dither::Tpdf => "Triangular (TPDF)",
            Dither::Shaped => "Noise-shaped",
        }
    }
}

/// How long a song plays.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Length {
    Once,
    Loops(u32),
    Seconds(f64),
}

/// Everything the box chooses.
#[derive(Clone, PartialEq, Debug)]
pub struct Settings {
    pub format: Format,
    pub rate: f64,
    pub bits: u8,
    pub channels: Channels,
    pub coding: Coding,
    pub raw_signed: bool,
    pub raw_big_endian: bool,
    /// Raw 32-bit samples are floating point rather than whole numbers.
    pub raw_float: bool,
    /// 8SVX: packed as Fibonacci deltas (half the size), and repeated rather than played once.
    pub svx_packed: bool,
    pub svx_loop: bool,
    /// MP3 constant bit rate, in kbit/s.
    pub mp3_kbps: u32,
    /// Ogg Vorbis quality, 0 to 10 as the encoders say it.
    pub vorbis_quality: f32,
    pub dither: Dither,
    pub normalise: Option<f32>,
    pub trim: bool,
    pub fade: f32,
    pub length: Length,
    pub preset: usize,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            format: Format::Wav,
            rate: 44_100.0,
            bits: 16,
            channels: Channels::Stereo,
            coding: Coding::Pcm,
            raw_signed: true,
            raw_big_endian: false,
            raw_float: false,
            svx_packed: false,
            svx_loop: false,
            mp3_kbps: 192,
            vorbis_quality: 5.0,
            dither: Dither::Tpdf,
            normalise: None,
            trim: false,
            fade: 0.0,
            length: Length::Once,
            preset: 0,
        }
    }
}

/// A machine's sound: what it sets.
pub struct Preset {
    pub name: &'static str,
    pub rate: f64,
    pub bits: u8,
    pub channels: Channels,
    pub format: Format,
    pub coding: Coding,
    /// For a raw preset: the machine's natural sample layout, signed and big-endian (Amiga, Atari and Mac are
    /// big-endian, the PC little-endian).
    pub raw_order: Option<(bool, bool)>,
}

const fn preset(name: &'static str, rate: f64, bits: u8, channels: Channels, format: Format, coding: Coding) -> Preset {
    Preset { name, rate, bits, channels, format, coding, raw_order: None }
}

const fn raw_preset(name: &'static str, rate: f64, bits: u8, channels: Channels, signed: bool, big: bool) -> Preset {
    Preset { name, rate, bits, channels, format: Format::Raw, coding: Coding::Pcm, raw_order: Some((signed, big)) }
}

/// The presets; the first is the CD's, and the last (Custom) sets nothing.
pub const PRESETS: &[Preset] = &[
    preset("CD (44.1 kHz, 16-bit, stereo)", 44_100.0, 16, Channels::Stereo, Format::Wav, Coding::Pcm),
    preset("Amiga, note C-2 (8287 Hz, 8-bit)", 8287.0, 8, Channels::Mono, Format::Svx, Coding::Pcm),
    preset("Amiga, note C-3 (16574 Hz, 8-bit)", 16_574.0, 8, Channels::Mono, Format::Svx, Coding::Pcm),
    preset("Amiga, the highest rate (28867 Hz, 8-bit)", 28_867.0, 8, Channels::Mono, Format::Svx, Coding::Pcm),
    preset("Atari ST (6258 Hz, 8-bit)", 6258.0, 8, Channels::Mono, Format::Avr, Coding::Pcm),
    preset("Atari ST (12517 Hz, 8-bit)", 12_517.0, 8, Channels::Mono, Format::Avr, Coding::Pcm),
    preset("Atari STE (25033 Hz, 8-bit)", 25_033.0, 8, Channels::Stereo, Format::Avr, Coding::Pcm),
    preset("Atari STE (50066 Hz, 8-bit)", 50_066.0, 8, Channels::Stereo, Format::Avr, Coding::Pcm),
    preset("SoundBlaster (11025 Hz, 8-bit)", 11_025.0, 8, Channels::Mono, Format::Voc, Coding::Pcm),
    preset("SoundBlaster (22050 Hz, 8-bit)", 22_050.0, 8, Channels::Mono, Format::Voc, Coding::Pcm),
    preset("Mac (22254.5 Hz, 8-bit)", 22_254.5, 8, Channels::Mono, Format::Aiff, Coding::Pcm),
    preset("C64 digi (8000 Hz, 4-bit)", 8000.0, 4, Channels::Mono, Format::Raw, Coding::Pcm),
    preset("C64 digi, low (4000 Hz, 4-bit)", 4000.0, 4, Channels::Mono, Format::Raw, Coding::Pcm),
    preset("ZX Spectrum 128 / AY digi (7000 Hz, 4-bit)", 7000.0, 4, Channels::Mono, Format::Raw, Coding::Pcm),
    raw_preset("Amiga, raw 16-bit (44100 Hz, big-endian)", 44_100.0, 16, Channels::Stereo, true, true),
    raw_preset("Atari ST/Falcon, raw 16-bit (50066 Hz, big-endian)", 50_066.0, 16, Channels::Stereo, true, true),
    raw_preset("Mac, raw 16-bit (22254.5 Hz, big-endian)", 22_254.5, 16, Channels::Mono, true, true),
    raw_preset("PC, raw 16-bit (44100 Hz, little-endian)", 44_100.0, 16, Channels::Stereo, true, false),
    raw_preset("PC, raw 8-bit (22050 Hz, unsigned)", 22_050.0, 8, Channels::Mono, false, false),
    preset("Telephone (8000 Hz, \u{3BC}-law)", 8000.0, 16, Channels::Mono, Format::Au, Coding::MuLaw),
    preset("Custom", 0.0, 0, Channels::Stereo, Format::Wav, Coding::Pcm),
];

/// The index of the Custom preset.
pub const CUSTOM: usize = PRESETS.len() - 1;

impl Settings {
    /// Takes a preset's choices (Custom changes nothing).
    pub fn apply_preset(&mut self, index: usize) {
        self.preset = index;
        if let Some(p) = PRESETS.get(index).filter(|_| index != CUSTOM) {
            self.rate = p.rate;
            self.bits = p.bits;
            self.channels = p.channels;
            self.format = p.format;
            self.coding = p.coding;
            if let Some((signed, big)) = p.raw_order {
                self.raw_signed = signed;
                self.raw_big_endian = big;
                self.raw_float = false;
            }
            self.fix();
        }
    }

    /// Makes the choices fit what the format can hold.
    pub fn fix(&mut self) {
        if !self.format.companded() {
            self.coding = Coding::Pcm;
        }
        if !self.format.depths().contains(&self.bits) {
            let wanted = self.bits;
            self.bits = *self.format.depths().iter().rfind(|&&b| b <= wanted).unwrap_or(&self.format.depths()[0]);
            if self.format.lossy() {
                self.bits = 16;
            }
        }
        // 8SVX is a mono sound, here: two channels would need a file for each.
        if self.format == Format::Svx && self.channels == Channels::Stereo {
            self.channels = Channels::Mono;
        }
        if self.format == Format::Voc && self.bits == 4 {
            self.bits = 8;
        }
        if self.coding != Coding::Pcm {
            self.bits = 16;
        }
        if self.format == Format::Mp3 {
            self.rate = mp3::nearest_rate(self.rate);
            self.mp3_kbps = mp3::nearest_bitrate(self.rate, self.mp3_kbps);
        }
        self.rate = self.rate.clamp(1000.0, 192_000.0);
        self.vorbis_quality = self.vorbis_quality.clamp(0.0, 10.0);
    }

    /// The rate the file will really have: the formats that keep their rate in a coarse way round it.
    pub fn file_rate(&self) -> f64 {
        match self.format {
            Format::Voc if self.channels == Channels::Stereo || self.bits > 8 => self.rate.round(),
            Format::Voc => formats::voc_rate(self.rate),
            Format::Mp3 => mp3::nearest_rate(self.rate),
            Format::Svx => self.rate.round().clamp(1.0, 65_535.0),
            Format::Aiff => self.rate,
            _ => self.rate.round(),
        }
    }

    /// The file's ending for the name.
    pub fn ending(&self) -> &'static str {
        self.format.ending()
    }

    /// The choices as lines of text, to be remembered.
    pub fn to_text(&self) -> String {
        let length = match self.length {
            Length::Once => "once".to_string(),
            Length::Loops(n) => format!("loops:{n}"),
            Length::Seconds(s) => format!("seconds:{s}"),
        };
        let coding = match self.coding {
            Coding::Pcm => "pcm",
            Coding::MuLaw => "ulaw",
            Coding::ALaw => "alaw",
        };
        let dither = match self.dither {
            Dither::None => "none",
            Dither::Tpdf => "tpdf",
            Dither::Shaped => "shaped",
        };
        format!(
            "format={}\nrate={}\nbits={}\nchannels={}\ncoding={coding}\nraw_signed={}\nraw_big={}\nraw_float={}\nsvx_packed={}\nsvx_loop={}\nmp3_kbps={}\nvorbis_quality={}\ndither={dither}\nnormalise={}\ntrim={}\nfade={}\nlength={length}\npreset={}\n",
            self.format.key(),
            self.rate,
            self.bits,
            self.channels.key(),
            self.raw_signed,
            self.raw_big_endian,
            self.raw_float,
            self.svx_packed,
            self.svx_loop,
            self.mp3_kbps,
            self.vorbis_quality,
            self.normalise.map_or("off".to_string(), |n| n.to_string()),
            self.trim,
            self.fade,
            self.preset
        )
    }

    pub fn from_text(text: &str) -> Settings {
        let mut s = Settings::default();
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            match k {
                "format" => s.format = Format::from_key(v).unwrap_or(s.format),
                "rate" => s.rate = v.parse().unwrap_or(s.rate),
                "bits" => s.bits = v.parse().unwrap_or(s.bits),
                "channels" => s.channels = Channels::ALL.into_iter().find(|c| c.key() == v).unwrap_or(s.channels),
                "coding" => {
                    s.coding = match v {
                        "ulaw" => Coding::MuLaw,
                        "alaw" => Coding::ALaw,
                        _ => Coding::Pcm,
                    }
                }
                "raw_signed" => s.raw_signed = v == "true",
                "raw_big" => s.raw_big_endian = v == "true",
                "raw_float" => s.raw_float = v == "true",
                "svx_packed" => s.svx_packed = v == "true",
                "svx_loop" => s.svx_loop = v == "true",
                "mp3_kbps" => s.mp3_kbps = v.parse().unwrap_or(s.mp3_kbps),
                "vorbis_quality" => s.vorbis_quality = v.parse().unwrap_or(s.vorbis_quality),
                "dither" => {
                    s.dither = match v {
                        "none" => Dither::None,
                        "shaped" => Dither::Shaped,
                        _ => Dither::Tpdf,
                    }
                }
                "normalise" => s.normalise = v.parse().ok(),
                "trim" => s.trim = v == "true",
                "fade" => s.fade = v.parse().unwrap_or(0.0),
                "length" => {
                    s.length = match v.split_once(':') {
                        Some(("loops", n)) => Length::Loops(n.parse().unwrap_or(2)),
                        Some(("seconds", t)) => Length::Seconds(t.parse().unwrap_or(60.0)),
                        _ => Length::Once,
                    }
                }
                "preset" => s.preset = v.parse().unwrap_or(0).min(CUSTOM),
                _ => {}
            }
        }
        s.fix();
        s
    }
}

fn side_file() -> Option<std::path::PathBuf> {
    if cfg!(test) { None } else { crate::settings::data_folder().map(|d| d.join("audio-out.txt")) }
}

/// The choices made last time.
pub fn remembered() -> Settings {
    side_file().and_then(|p| std::fs::read_to_string(p).ok()).map_or_else(Settings::default, |t| Settings::from_text(&t))
}

pub fn remember(settings: &Settings) {
    if let Some(path) = side_file() {
        if let Some(folder) = path.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        let _ = std::fs::write(path, settings.to_text());
    }
}

/// The sound after the channels are taken, trimmed, resampled, normalised and faded: -1 to 1, a vector a channel.
#[derive(Clone, Debug)]
pub struct Prepared {
    pub rate: f64,
    pub channels: Vec<Vec<f32>>,
}

impl Prepared {
    pub fn frames(&self) -> usize {
        self.channels.first().map_or(0, Vec::len)
    }

    pub fn seconds(&self) -> f64 {
        self.frames() as f64 / self.rate
    }
}

/// The stereo frames (left, right, left, right) at `from` Hz made ready as the settings say.
pub fn prepare(frames: &[f32], from: u32, s: &Settings) -> Prepared {
    let n = frames.len() / 2;
    let mut chans: Vec<Vec<f32>> = match s.channels {
        Channels::Stereo => vec![(0..n).map(|i| frames[2 * i]).collect(), (0..n).map(|i| frames[2 * i + 1]).collect()],
        Channels::Mono => vec![(0..n).map(|i| (frames[2 * i] + frames[2 * i + 1]) * 0.5).collect()],
        Channels::Left => vec![(0..n).map(|i| frames[2 * i]).collect()],
        Channels::Right => vec![(0..n).map(|i| frames[2 * i + 1]).collect()],
    };
    if s.trim {
        // Silence at the ends: below about -66 dB.
        let quiet = 1.0 / 2048.0;
        let loud = |i: usize| chans.iter().any(|c| c[i].abs() > quiet);
        let first = (0..n).find(|&i| loud(i)).unwrap_or(n);
        let last = (0..n).rev().find(|&i| loud(i)).map_or(first, |i| i + 1);
        for c in &mut chans {
            *c = c[first..last].to_vec();
        }
    }
    let to = s.file_rate();
    if (to - f64::from(from)).abs() > 1e-9 {
        for c in &mut chans {
            *c = resample(c, f64::from(from), to);
        }
    }
    if let Some(peak) = s.normalise {
        let top = chans.iter().flat_map(|c| c.iter()).fold(0f32, |m, v| m.max(v.abs()));
        if top > 1e-9 {
            let gain = 10f32.powf(peak / 20.0) / top;
            for c in &mut chans {
                c.iter_mut().for_each(|v| *v *= gain);
            }
        }
    }
    if s.fade > 0.0 {
        let len = ((f64::from(s.fade) * to) as usize).min(chans[0].len());
        let total = chans[0].len();
        for c in &mut chans {
            for k in 0..len {
                let t = (k as f32 + 0.5) / len as f32;
                // A quarter of a cosine wave: gentle at both ends.
                c[total - len + k] *= (t * std::f32::consts::FRAC_PI_2).cos();
            }
        }
    }
    Prepared { rate: to, channels: chans }
}

/// A small, quick source of noise for dither.
struct Noise(u64);

impl Noise {
    /// -1 to 1.
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 40) as f32 / 8_388_608.0) - 1.0
    }
}

/// The μ-law byte of a 16-bit sample.
#[cfg(test)]
pub fn ulaw_byte(sample: i16) -> u8 {
    formats::ulaw(sample)
}

/// The A-law byte of a 16-bit sample.
#[cfg(test)]
pub fn alaw_byte(sample: i16) -> u8 {
    formats::alaw(sample)
}

/// Samples reduced to `bits` as whole numbers (signed, in the depth's range), with the dither asked for.
pub fn quantise(chans: &[Vec<f32>], bits: u8, dither: Dither) -> Vec<Vec<i32>> {
    let scale = (1i64 << (bits - 1)) as f32;
    let (lo, hi) = (-scale, scale - 1.0);
    let mut out = Vec::with_capacity(chans.len());
    for (ci, c) in chans.iter().enumerate() {
        let mut noise = Noise(0x9E37_79B9_7F4A_7C15 ^ (ci as u64 + 1).wrapping_mul(0x2545_F491_4F6C_DD1D));
        let (mut e1, mut e2) = (0f32, 0f32);
        let mut v = Vec::with_capacity(c.len());
        for &x in c {
            let want = x * scale;
            let y = match dither {
                Dither::None => want.round(),
                Dither::Tpdf => (want + (noise.next() + noise.next()) * 0.5).round(),
                Dither::Shaped => {
                    // The rounding error fed back so that its noise leaves the low notes for the top.
                    let u = want - (1.2 * e1 - 0.4 * e2);
                    let y = (u + (noise.next() + noise.next()) * 0.5).round().clamp(lo, hi);
                    e2 = e1;
                    e1 = (y - u).clamp(-2.0, 2.0);
                    y
                }
            };
            v.push(y.clamp(lo, hi) as i32);
        }
        out.push(v);
    }
    out
}

/// A finished file.
pub struct Encoded {
    pub bytes: Vec<u8>,
    /// What the file sounds like, as stereo frames at `rate` (to listen to when it isn't a file the player reads).
    pub listen: Vec<u8>,
    pub seconds: f64,
}

/// The file the settings make of the stereo frames at `from` Hz.
pub fn encode(frames: &[f32], from: u32, settings: &Settings) -> Result<Encoded, String> {
    let mut s = settings.clone();
    s.fix();
    let p = prepare(frames, from, &s);
    if p.frames() == 0 {
        return Err(crate::i18n::tr("There's no sound to save.").into());
    }
    encode_prepared(&p, &s)
}

/// The same, from sound that's been prepared.
pub fn encode_prepared(p: &Prepared, s: &Settings) -> Result<Encoded, String> {
    let rate = p.rate.round() as u32;
    let seconds = p.seconds();
    let (bytes, listen) = match s.format {
        Format::Mp3 => {
            let bytes = mp3::encode(p, s.mp3_kbps)?;
            (bytes.clone(), bytes)
        }
        Format::Vorbis => {
            let bytes = vorbis::encode(p, s.vorbis_quality)?;
            (bytes.clone(), bytes)
        }
        Format::Flac => {
            let bits = if s.bits == 4 { 8 } else { s.bits.min(24) };
            let shift = if s.bits == 4 { 4 } else { 0 };
            let ints: Vec<Vec<i32>> = quantise(&p.channels, bits - shift as u8, s.dither).iter().map(|c| c.iter().map(|&v| v << shift).collect()).collect();
            let bytes = flac::encode(&ints, rate, bits);
            (bytes.clone(), bytes)
        }
        _ => {
            let (bytes, heard) = formats::encode(p, s)?;
            (bytes, heard)
        }
    };
    Ok(Encoded { bytes, listen, seconds })
}

/// A 16-bit WAV of what the file sounds like, for the player: the quantised sound at its own rate.
pub fn listening_wav(p: &Prepared, s: &Settings) -> Vec<u8> {
    let bits = s.bits.clamp(4, 16);
    let q = quantise(&p.channels, bits, s.dither);
    let shift = 16 - u32::from(bits);
    let n = q[0].len();
    let ch = q.len();
    let mut b = Vec::with_capacity(44 + n * ch * 2);
    let data = (n * ch * 2) as u32;
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&(ch as u16).to_le_bytes());
    b.extend_from_slice(&(p.rate.round() as u32).to_le_bytes());
    b.extend_from_slice(&((p.rate.round() as u32) * ch as u32 * 2).to_le_bytes());
    b.extend_from_slice(&(ch as u16 * 2).to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data.to_le_bytes());
    for i in 0..n {
        for c in &q {
            b.extend_from_slice(&((c[i] << shift).clamp(-32768, 32767) as i16).to_le_bytes());
        }
    }
    b
}

#[cfg(test)]
mod tests;
