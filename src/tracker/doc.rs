//! The tracker's own song, as it is edited and saved: every byte a ProTracker or FastTracker 2 module holds is kept,
//! so a module read and saved again comes back as it was. What a machine allows (how many tracks, how long a
//! pattern, what a note can be) is a [`Target`], so another machine is another target and not another editor.
//!
//! Playing it is playing the bytes it saves: [`Module::to_song`].

use crate::i18n::tr;

/// ProTracker's periods for its three octaves at no finetune: C-1 to B-3.
pub const PERIODS: [u16; 36] = [856, 808, 762, 720, 678, 640, 604, 570, 538, 508, 480, 453, 428, 404, 381, 360, 339, 320, 302, 285, 269, 254, 240, 226, 214, 202, 190, 180, 170, 160, 151, 143, 135, 127, 120, 113];

/// A note that lets go (FastTracker 2's key off).
pub const KEY_OFF: u8 = 97;

/// The machine a song is for: what sets how many tracks it has and what a track holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// ProTracker's four tracks, or more as the later Amiga trackers had (8CHN and the rest). Saved as .mod.
    Amiga(usize),
    /// FastTracker 2's, saved as .xm.
    Pc(usize),
    /// The AAA Amiga's eight channels, saved as an .xm with a block of its own (see `aaa`), as .a8m.
    Aaa,
}

/// What a target allows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Caps {
    pub channels: usize,
    pub max_rows: usize,
    /// The highest note (96 is B-7 on the PC; 36 is B-3 on the Amiga).
    pub max_note: u8,
    pub volume_column: bool,
    pub slots: usize,
    pub extension: &'static str,
}

impl Target {
    pub fn caps(self) -> Caps {
        match self {
            Target::Amiga(n) => Caps { channels: n, max_rows: 64, max_note: 36, volume_column: false, slots: 31, extension: "mod" },
            Target::Pc(n) => Caps { channels: n, max_rows: 256, max_note: 96, volume_column: true, slots: 128, extension: "xm" },
            Target::Aaa => Caps { channels: super::aaa::TRACKS, extension: "a8m", ..Target::Pc(0).caps() },
        }
    }

    pub fn channels(self) -> usize {
        self.caps().channels
    }

    pub fn is_amiga(self) -> bool {
        matches!(self, Target::Amiga(_))
    }

    pub fn label(self) -> String {
        match self {
            Target::Amiga(4) => tr("Amiga, 4 tracks (ProTracker)").into(),
            Target::Amiga(8) => tr("Amiga, 8 tracks (8CHN module)").into(),
            Target::Amiga(n) => crate::i18n::tf!("Amiga, {n} tracks"),
            Target::Pc(n) => crate::i18n::tf!("PC, {n} tracks (FastTracker 2)"),
            Target::Aaa => tr("AAA Amiga, 8 tracks").into(),
        }
    }

    /// The targets New as and Convert offer.
    pub const CHOICES: [Target; 5] = [Target::Amiga(4), Target::Amiga(8), Target::Aaa, Target::Pc(8), Target::Pc(16)];
}

/// One track on one row. On the Amiga `note` is 1 to 36 (C-1 to B-3); on the PC 1 to 96 (C-0 to B-7), 97 letting go.
/// `period` is only set for an Amiga module whose period isn't one of ProTracker's, so it is saved as it was.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Step {
    pub note: u8,
    pub sample: u8,
    /// FastTracker 2's volume column, as it is saved.
    pub volume: u8,
    pub effect: u8,
    pub param: u8,
    pub period: u16,
}

impl Step {
    pub fn is_empty(&self) -> bool {
        *self == Step::default()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pattern {
    pub rows: usize,
    pub steps: Vec<Step>,
}

impl Pattern {
    pub fn new(rows: usize, channels: usize) -> Pattern {
        Pattern { rows, steps: vec![Step::default(); rows * channels] }
    }
}

/// A sample: an Amiga sample slot, or the first sample of a PC instrument.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Slot {
    pub name: Vec<u8>,
    /// 16-bit; an 8-bit sample is kept as the byte shifted up, which comes back as it was.
    pub data: Vec<i16>,
    pub wide: bool,
    /// 0 to 64.
    pub volume: u8,
    /// ProTracker's -8 to 7, FastTracker's -128 to 127.
    pub finetune: i8,
    /// The rest of the byte a finetune is kept in, which saves as it was.
    pub extra: u8,
    pub relative: i8,
    pub pan: u8,
    /// FastTracker's type byte: 1 loops, 2 loops back and forth; 16 is 16-bit.
    pub kind: u8,
    pub loop_start: usize,
    pub loop_len: usize,
    pub reserved: u8,
    /// Impulse Tracker's sustain loop (start, end, back and forth), kept while the song is open: an .xm can't hold it.
    pub sustain: Option<(usize, usize, bool)>,
    /// In a song for the AAA Amiga, how many of its samples a second are played for the middle note (C-4). It's only
    /// so while the relative note and finetune are what's nearest to it: see `rate`.
    pub exact: u32,
}

impl Slot {
    pub fn empty() -> Slot {
        Slot { name: vec![0; 22], pan: 128, ..Slot::default() }
    }

    pub fn name_text(&self) -> String {
        super::text(&self.name)
    }

    /// A PC or AAA sample's rate at the middle note.
    pub fn rate(&self) -> u32 {
        if self.exact > 0 && super::aaa::notes_of(self.exact) == (self.relative, self.finetune) { self.exact } else { super::aaa::rate_of(self.relative, self.finetune) }
    }

    pub fn set_rate(&mut self, rate: u32) {
        self.exact = rate;
        (self.relative, self.finetune) = super::aaa::notes_of(rate);
    }

    /// Whether it plays just as another does, but for its volume.
    pub fn sounds_like(&self, other: &Slot) -> bool {
        let how = |s: &Slot| (s.wide, s.finetune, s.relative, s.pan, s.kind, s.loop_start, s.loop_len, s.sustain, s.exact);
        how(self) == how(other) && self.data == other.data
    }

    pub fn set_name(&mut self, text: &str) {
        self.name = text.bytes().take(22).collect();
        self.name.resize(22, 0);
    }

    /// Whether it loops: on the Amiga, a loop of 2 bytes or less is none.
    pub fn loops(&self, amiga: bool) -> bool {
        if amiga { self.loop_len > 2 } else { self.kind & 3 != 0 && self.loop_len > 0 }
    }

    /// Sets the loop to the part from `start` for `len` frames (an empty one turns it off).
    pub fn set_loop(&mut self, amiga: bool, start: usize, len: usize) {
        let n = self.data.len();
        let (mut start, mut len) = (start.min(n), len);
        if amiga {
            start &= !1;
            len &= !1;
        }
        if len == 0 || start + len > n || (amiga && len <= 2) {
            if amiga {
                (self.loop_start, self.loop_len) = (0, 2.min(n));
            } else {
                (self.loop_start, self.loop_len) = (0, 0);
                self.kind &= !3;
            }
            return;
        }
        (self.loop_start, self.loop_len) = (start, len);
        if !amiga && self.kind & 3 == 0 {
            self.kind |= 1;
        }
    }
}

/// A PC instrument: its header as saved, and its samples.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Instr {
    /// The whole header (size field, name and the rest) as saved.
    pub header: Vec<u8>,
    pub samples: Vec<Slot>,
    /// For the AAA Amiga: the steps it goes through as a note plays.
    pub program: Vec<super::program::Do>,
}

const FULL_HEADER: usize = 263;

impl Instr {
    pub fn empty() -> Instr {
        let mut header = vec![0u8; 29];
        header[0] = 29;
        Instr { header, samples: Vec::new(), program: Vec::new() }
    }

    /// An instrument that plays one sample over every key.
    pub fn with_sample(slot: Slot) -> Instr {
        let mut header = vec![0u8; FULL_HEADER];
        header[..4].copy_from_slice(&(FULL_HEADER as u32).to_le_bytes());
        header[4..26].copy_from_slice(&slot.name.iter().copied().chain(std::iter::repeat(0)).take(22).collect::<Vec<_>>());
        header[27] = 1;
        header[29..33].copy_from_slice(&40u32.to_le_bytes());
        // A volume envelope and a panning one with two points each, both off, as FastTracker 2 starts them.
        header[129..133].copy_from_slice(&[0, 0, 0, 64]);
        header[177..181].copy_from_slice(&[0, 0, 32, 0]);
        header[225] = 1;
        header[226] = 1;
        Instr { header, samples: vec![slot], program: Vec::new() }
    }

    /// Gives it a volume envelope: points of ticks and 0 to 64, held at one of them until the key's let go, and what's
    /// taken off in each tick from then on, of 32768.
    pub fn set_volume_envelope(&mut self, points: &[(u16, u8)], hold: u8, fade: u16) {
        for (i, (tick, value)) in points.iter().take(12).enumerate() {
            self.header[129 + i * 4..131 + i * 4].copy_from_slice(&tick.to_le_bytes());
            self.header[131 + i * 4..133 + i * 4].copy_from_slice(&u16::from(*value).to_le_bytes());
        }
        self.header[225] = points.len().min(12) as u8;
        // On, and held.
        (self.header[227], self.header[233]) = (hold, 3);
        self.header[239..241].copy_from_slice(&fade.to_le_bytes());
    }

    /// Which of its samples a note plays, by its keymap: FastTracker's, with a byte for each of 96 notes.
    pub fn sample_for(&self, note: u8) -> usize {
        self.header.get(33 + usize::from(note.clamp(1, 96)) - 1).copied().unwrap_or(0).into()
    }

    /// Whether it plays just as another does, but for its samples' volumes.
    pub fn sounds_like(&self, other: &Instr) -> bool {
        let keys_and_envelopes = |i: &Instr| i.header.get(27..).map(<[u8]>::to_vec);
        keys_and_envelopes(self) == keys_and_envelopes(other) && self.program == other.program && self.samples.len() == other.samples.len() && self.samples.iter().zip(&other.samples).all(|(a, b)| a.sounds_like(b))
    }

    pub fn name(&self) -> Vec<u8> {
        self.header.get(4..26).map_or_else(|| vec![0; 22], <[u8]>::to_vec)
    }

    pub fn name_text(&self) -> String {
        super::text(&self.name())
    }

    pub fn set_name(&mut self, text: &str) {
        if self.header.len() >= 26 {
            let mut name: Vec<u8> = text.bytes().take(22).collect();
            name.resize(22, 0);
            self.header[4..26].copy_from_slice(&name);
        }
    }
}

/// Everything that isn't patterns, samples or the order: the song's own details.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Head {
    pub title: Vec<u8>,
    pub speed: u8,
    pub tempo: u8,
    pub restart: u16,
    pub aaa: Option<super::aaa::Setup>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Module {
    pub target: Target,
    pub title: Vec<u8>,
    /// The tracker that saved it (a PC module says).
    pub tracker: Vec<u8>,
    /// The four letters at 1080 of an Amiga module.
    pub tag: [u8; 4],
    /// The order as saved in full (128 positions, 256 on the PC), and how many of it the song plays.
    pub order: Vec<u8>,
    pub length: usize,
    pub restart: u16,
    pub patterns: Vec<Pattern>,
    /// An Amiga module's 31 samples.
    pub slots: Vec<Slot>,
    /// A PC module's instruments.
    pub instruments: Vec<Instr>,
    pub speed: u8,
    pub tempo: u8,
    /// A PC module's flags (bit 0 is linear pitch) and version.
    pub flags: u16,
    pub version: u16,
    /// A song's tracks on an AAA Amiga's channels, when it's for one.
    pub aaa: Option<super::aaa::Setup>,
    /// Anything after the last sample.
    pub trailer: Vec<u8>,
}

fn pad(text: &[u8], n: usize) -> Vec<u8> {
    let mut v: Vec<u8> = text.iter().copied().take(n).collect();
    v.resize(n, 0);
    v
}

impl Module {
    pub fn new(target: Target) -> Module {
        let caps = target.caps();
        let amiga = target.is_amiga();
        let tag = match target {
            Target::Amiga(4) => *b"M.K.",
            Target::Amiga(8) => *b"8CHN",
            Target::Amiga(n) if n < 10 => [b'0' + n as u8, b'C', b'H', b'N'],
            Target::Amiga(n) => [b'0' + (n / 10) as u8, b'0' + (n % 10) as u8, b'C', b'H'],
            Target::Pc(_) | Target::Aaa => [0; 4],
        };
        Module {
            target,
            title: vec![0; 20],
            tracker: if amiga { Vec::new() } else { pad(b"Limoniter", 20) },
            tag,
            order: vec![0; if amiga { 128 } else { 256 }],
            length: 1,
            restart: if amiga { 127 } else { 0 },
            patterns: vec![Pattern::new(64, caps.channels)],
            slots: if amiga { (0..31).map(|_| Slot { loop_len: 2, ..Slot::empty() }).collect() } else { Vec::new() },
            instruments: if amiga { Vec::new() } else { (0..32).map(|_| Instr::empty()).collect() },
            speed: 6,
            tempo: 125,
            flags: 1,
            version: 0x0104,
            aaa: (target == Target::Aaa).then(super::aaa::Setup::default),
            trailer: Vec::new(),
        }
    }

    pub fn channels(&self) -> usize {
        self.target.channels()
    }

    pub fn title_text(&self) -> String {
        super::text(&self.title)
    }

    pub fn set_title(&mut self, text: &str) {
        self.title = pad(text.as_bytes(), 20);
    }

    pub fn head(&self) -> Head {
        Head { title: self.title.clone(), speed: self.speed, tempo: self.tempo, restart: self.restart, aaa: self.aaa.clone() }
    }

    pub fn set_head(&mut self, head: &Head) {
        self.title = head.title.clone();
        self.speed = head.speed;
        self.tempo = head.tempo;
        self.restart = head.restart;
        self.aaa.clone_from(&head.aaa);
    }

    /// How many samples (Amiga) or instruments (PC) it has.
    pub fn slot_count(&self) -> usize {
        if self.target.is_amiga() { self.slots.len() } else { self.instruments.len() }
    }

    /// The sample a number (from 1) names: the slot, or the instrument's first sample.
    pub fn slot(&self, n: usize) -> Option<&Slot> {
        if self.target.is_amiga() { self.slots.get(n.checked_sub(1)?) } else { self.instruments.get(n.checked_sub(1)?)?.samples.first() }
    }

    pub fn slot_mut(&mut self, n: usize) -> Option<&mut Slot> {
        if self.target.is_amiga() { self.slots.get_mut(n.checked_sub(1)?) } else { self.instruments.get_mut(n.checked_sub(1)?)?.samples.first_mut() }
    }

    /// The name shown for a sample number.
    pub fn slot_name(&self, n: usize) -> String {
        if self.target.is_amiga() { self.slot(n).map(Slot::name_text).unwrap_or_default() } else { n.checked_sub(1).and_then(|i| self.instruments.get(i)).map(Instr::name_text).unwrap_or_default() }
    }

    pub fn set_slot_name(&mut self, n: usize, text: &str) {
        if self.target.is_amiga() {
            if let Some(s) = self.slot_mut(n) {
                s.set_name(text);
            }
        } else if let Some(i) = n.checked_sub(1).and_then(|i| self.instruments.get_mut(i)) {
            i.set_name(text);
            if let Some(s) = i.samples.first_mut() {
                s.set_name(text);
            }
        }
    }

    /// Puts a sample in a slot, making an instrument round it on the PC.
    pub fn put_slot(&mut self, n: usize, slot: Slot) {
        if self.target.is_amiga() {
            if let Some(s) = n.checked_sub(1).and_then(|i| self.slots.get_mut(i)) {
                *s = slot;
            }
        } else if let Some(i) = n.checked_sub(1).and_then(|i| self.instruments.get_mut(i)) {
            if i.samples.is_empty() {
                *i = Instr { program: std::mem::take(&mut i.program), ..Instr::with_sample(slot) };
            } else {
                i.samples[0] = slot;
            }
        }
    }

    pub fn step(&self, pattern: usize, row: usize, channel: usize) -> Step {
        self.patterns.get(pattern).and_then(|p| p.steps.get(row * self.channels() + channel)).copied().unwrap_or_default()
    }

    /// The pattern the order's position plays.
    pub fn pattern_at(&self, position: usize) -> usize {
        usize::from(self.order.get(position).copied().unwrap_or(0))
    }

    /// The note's name as the tracker shows it: ProTracker's C-1 is its first, FastTracker's C-0.
    pub fn note_name(&self, note: u8) -> String {
        const NAMES: [&str; 12] = ["C-", "C#", "D-", "D#", "E-", "F-", "F#", "G-", "G#", "A-", "A#", "B-"];
        match note {
            0 => "---".into(),
            KEY_OFF if !self.target.is_amiga() => "==".to_string() + "=",
            n => {
                let i = usize::from(n) - 1;
                format!("{}{}", NAMES[i % 12], i / 12 + usize::from(self.target.is_amiga()))
            }
        }
    }

    /// The bytes it saves as.
    pub fn to_bytes(&self) -> Vec<u8> {
        if self.target.is_amiga() { self.write_mod() } else { self.write_xm() }
    }

    /// The song as the player plays it: the saved bytes, read as any other module is.
    pub fn to_song(&self) -> Result<super::Song, String> {
        super::load(&self.to_bytes(), if self.target.is_amiga() { "song.mod" } else { "song.xm" })
    }

    /// Opens a module for editing: a ProTracker-style .mod or an .xm as it is; an .s3m or .it made into an .xm.
    pub fn open(bytes: &[u8], name: &str) -> Result<(Module, Option<String>), String> {
        match super::pc_format(bytes) {
            Some(super::Format::Xm) => Ok((Module::read_xm(bytes)?, None)),
            Some(_) => {
                let song = super::load(bytes, name)?;
                let said = crate::i18n::tf!("{} is made into a FastTracker 2 module to edit; it is saved as .xm.", song.format.name());
                Ok((super::convert::from_song(&song), Some(said)))
            }
            None => Ok((Module::read_mod(bytes)?, None)),
        }
    }

    // ---------- Amiga modules ----------

    fn mod_channels(tag: &[u8]) -> Option<usize> {
        let digit = |b: u8| b.is_ascii_digit().then(|| usize::from(b - b'0'));
        match tag {
            b"M.K." | b"M!K!" | b"M&K!" | b"N.T." | b"FLT4" => Some(4),
            b"CD81" | b"OKTA" | b"OCTA" => Some(8),
            [n, b'C', b'H', b'N'] => digit(*n).filter(|n| *n > 0),
            [a, b, b'C', b'H'] | [a, b, b'C', b'N'] => Some(digit(*a)? * 10 + digit(*b)?).filter(|n| (1..=32).contains(n)),
            [b'T', b'D', b'Z', n] => digit(*n).filter(|n| *n > 0),
            _ => None,
        }
    }

    pub fn read_mod(bytes: &[u8]) -> Result<Module, String> {
        if bytes.len() < 1084 {
            return Err(tr("This isn't a 31-sample ProTracker module: it is too short.").into());
        }
        let tag: [u8; 4] = bytes[1080..1084].try_into().unwrap_or([0; 4]);
        let Some(channels) = Self::mod_channels(&tag) else {
            return Err(tr("This module can be played but not edited: it isn't a 31-sample module with a tag the tracker knows.").into());
        };
        let mut m = Module::new(Target::Amiga(channels));
        m.tag = tag;
        m.title = bytes[..20].to_vec();
        let mut lengths = Vec::new();
        for i in 0..31 {
            let h = &bytes[20 + i * 30..50 + i * 30];
            let words = |at: usize| usize::from(u16::from_be_bytes([h[at], h[at + 1]]));
            lengths.push(words(22) * 2);
            m.slots[i] = Slot { name: h[..22].to_vec(), finetune: ((h[24] & 15) as i8 ^ 8) - 8, extra: h[24] >> 4, volume: h[25], loop_start: words(26) * 2, loop_len: words(28) * 2, pan: 128, ..Slot::default() };
        }
        m.length = usize::from(bytes[950]);
        m.restart = u16::from(bytes[951]);
        m.order = bytes[952..1080].to_vec();
        let count = usize::from(m.order.iter().copied().max().unwrap_or(0)) + 1;
        let width = channels * 4;
        let end = 1084 + count * 64 * width;
        if bytes.len() < end {
            return Err(tr("This module is cut short: the patterns its order names aren't all there.").into());
        }
        m.patterns.clear();
        for p in 0..count {
            let at = 1084 + p * 64 * width;
            let steps = (0..64 * channels)
                .map(|i| {
                    let b = &bytes[at + i * 4..at + i * 4 + 4];
                    let period = (u16::from(b[0] & 15) << 8) | u16::from(b[1]);
                    let (note, odd) = match period {
                        0 => (0, 0),
                        p => PERIODS.iter().position(|&x| x == p).map_or_else(|| (PERIODS.iter().enumerate().min_by_key(|&(_, &x)| x.abs_diff(p)).map_or(1, |(i, _)| i as u8 + 1), p), |i| (i as u8 + 1, 0)),
                    };
                    Step { note, sample: (b[0] & 0xF0) | (b[2] >> 4), volume: 0, effect: b[2] & 15, param: b[3], period: odd }
                })
                .collect();
            m.patterns.push(Pattern { rows: 64, steps });
        }
        let mut at = end;
        for (i, &len) in lengths.iter().enumerate() {
            let raw = bytes.get(at.min(bytes.len())..(at + len).min(bytes.len())).unwrap_or(&[]);
            at += len;
            m.slots[i].data = raw.iter().map(|&b| i16::from(b as i8) << 8).collect();
            // A sample shorter in the file than it says is padded with silence.
            m.slots[i].data.resize(len, 0);
        }
        m.trailer = bytes.get(at.min(bytes.len())..).unwrap_or(&[]).to_vec();
        Ok(m)
    }

    fn write_mod(&self) -> Vec<u8> {
        let channels = self.channels();
        let mut out = Vec::new();
        out.extend(pad(&self.title, 20));
        for i in 0..31 {
            let empty = Slot::empty();
            let s = self.slots.get(i).unwrap_or(&empty);
            out.extend(pad(&s.name, 22));
            out.extend(((s.data.len().div_ceil(2)).min(0xFFFF) as u16).to_be_bytes());
            out.push((s.extra << 4) | (s.finetune as u8 & 15));
            out.push(s.volume);
            out.extend(((s.loop_start / 2).min(0xFFFF) as u16).to_be_bytes());
            out.extend(((s.loop_len / 2).min(0xFFFF) as u16).to_be_bytes());
        }
        out.push(self.length.min(128) as u8);
        out.push(self.restart as u8);
        out.extend(pad(&self.order, 128));
        out.extend(self.tag);
        let count = usize::from(self.order.iter().take(128).copied().max().unwrap_or(0)) + 1;
        for p in 0..count {
            let blank = Pattern::new(64, channels);
            let pattern = self.patterns.get(p).unwrap_or(&blank);
            for row in 0..64 {
                for c in 0..channels {
                    let s = pattern.steps.get(row * channels + c).copied().unwrap_or_default();
                    let period = if s.period != 0 {
                        s.period
                    } else if s.note > 0 {
                        PERIODS[usize::from(s.note.min(36)) - 1]
                    } else {
                        0
                    };
                    out.extend([(s.sample & 0xF0) | (period >> 8) as u8, period as u8, ((s.sample & 15) << 4) | (s.effect & 15), s.param]);
                }
            }
        }
        for s in self.slots.iter().take(31) {
            out.extend(s.data.iter().map(|&v| (v >> 8) as u8));
            if s.data.len() % 2 == 1 {
                out.push(0);
            }
        }
        out.extend(&self.trailer);
        out
    }

    // ---------- PC modules ----------

    pub fn read_xm(bytes: &[u8]) -> Result<Module, String> {
        use super::{u16_le, u32_le};
        if bytes.len() < 80 || !bytes.starts_with(b"Extended Module: ") {
            return Err(tr("This isn't a FastTracker 2 module: it doesn't start \u{201C}Extended Module:\u{201D}.").into());
        }
        let header_size = u32_le(bytes, 60) as usize;
        let channels = usize::from(u16_le(bytes, 68));
        if !(1..=32).contains(&channels) || header_size < 20 || bytes.len() < 60 + header_size {
            return Err(tr("This FastTracker 2 module's header isn't one the tracker can edit.").into());
        }
        let patterns = usize::from(u16_le(bytes, 70));
        let instruments = usize::from(u16_le(bytes, 72));
        let mut m = Module::new(Target::Pc(channels));
        m.title = bytes[17..37].to_vec();
        m.tracker = bytes[38..58].to_vec();
        m.version = u16_le(bytes, 58);
        m.length = usize::from(u16_le(bytes, 64)).min(256);
        m.restart = u16_le(bytes, 66);
        m.flags = u16_le(bytes, 74);
        m.speed = u16_le(bytes, 76).clamp(1, 255) as u8;
        m.tempo = u16_le(bytes, 78).clamp(1, 255) as u8;
        m.order = bytes[80..60 + header_size].to_vec();
        m.patterns.clear();
        m.instruments.clear();
        let mut at = 60 + header_size;
        let short = || -> String { tr("This module is cut short.").into() };
        for _ in 0..patterns {
            let header = u32_le(bytes, at) as usize;
            let rows = usize::from(u16_le(bytes, at + 5));
            let packed = usize::from(u16_le(bytes, at + 7));
            let start = at + header;
            if bytes.len() < start + packed || header < 9 || rows == 0 || rows > 256 {
                return Err(short());
            }
            let data = &bytes[start..start + packed];
            let mut p = Pattern::new(rows, channels);
            let mut i = 0;
            if packed > 0 {
                for s in &mut p.steps {
                    let mut take = || {
                        let b = data.get(i).copied().unwrap_or(0);
                        i += 1;
                        b
                    };
                    let first = take();
                    if first & 0x80 != 0 {
                        for (bit, field) in [(1, &mut s.note), (2, &mut s.sample), (4, &mut s.volume), (8, &mut s.effect), (16, &mut s.param)] {
                            if first & bit != 0 {
                                *field = take();
                            }
                        }
                    } else {
                        (s.note, s.sample, s.volume, s.effect, s.param) = (first, take(), take(), take(), take());
                    }
                }
            }
            m.patterns.push(p);
            at = start + packed;
        }
        for _ in 0..instruments {
            let size = (u32_le(bytes, at) as usize).max(29);
            let Some(header) = bytes.get(at..at + size) else { return Err(short()) };
            let mut instr = Instr { header: header.to_vec(), samples: Vec::new(), program: Vec::new() };
            let count = usize::from(u16_le(header, 27));
            at += size;
            if count > 0 {
                let sample_header = (u32_le(header, 29) as usize).max(40);
                let mut heads = Vec::new();
                for _ in 0..count {
                    let Some(h) = bytes.get(at..at + 40) else { return Err(short()) };
                    heads.push(h.to_vec());
                    at += sample_header;
                }
                for h in heads {
                    let length = u32_le(&h, 0) as usize;
                    let wide = h[14] & 16 != 0;
                    let Some(raw) = bytes.get(at..at + length) else { return Err(short()) };
                    at += length;
                    let data: Vec<i16> = if wide {
                        let mut old = 0i16;
                        raw.as_chunks::<2>().0.iter().map(|p| {
                            old = old.wrapping_add(i16::from_le_bytes(*p));
                            old
                        }).collect()
                    } else {
                        let mut old = 0i8;
                        raw.iter().map(|&b| {
                            old = old.wrapping_add(b as i8);
                            i16::from(old) << 8
                        }).collect()
                    };
                    let unit = if wide { 2 } else { 1 };
                    instr.samples.push(Slot { name: h[18..40].to_vec(), data, wide, volume: h[12], finetune: h[13] as i8, relative: h[16] as i8, pan: h[15], kind: h[14], loop_start: u32_le(&h, 4) as usize / unit, loop_len: u32_le(&h, 8) as usize / unit, reserved: h[17], extra: 0, sustain: None, exact: 0 });
                }
            }
            m.instruments.push(instr);
        }
        if let Some(super::aaa::Saved { setup, rates, programs, length }) = bytes.get(at..).and_then(super::aaa::Setup::read)
            && channels == super::aaa::TRACKS
        {
            (m.target, m.aaa) = (Target::Aaa, Some(setup));
            m.instruments.iter_mut().flat_map(|i| &mut i.samples).zip(rates).for_each(|(slot, rate)| slot.exact = rate);
            for (instrument, program) in programs {
                if let Some(instrument) = m.instruments.get_mut(instrument) {
                    instrument.program = program;
                }
            }
            at += length;
        }
        m.trailer = bytes.get(at..).unwrap_or(&[]).to_vec();
        Ok(m)
    }

    /// A pattern packed as FastTracker 2 packs it: a flag byte saying which of the five fields follow.
    fn pack_pattern(p: &Pattern) -> Vec<u8> {
        let mut out = Vec::new();
        if p.steps.iter().all(Step::is_empty) {
            return out;
        }
        for s in &p.steps {
            let fields = [s.note, s.sample, s.volume, s.effect, s.param];
            // A step with a note, an instrument, a volume and an effect is written as the five bytes, as
            // FastTracker 2 writes it.
            if fields[..4].iter().all(|&v| v != 0) {
                out.extend(fields);
                continue;
            }
            let flag = fields.iter().enumerate().fold(0x80u8, |f, (i, &v)| if v != 0 { f | (1 << i) } else { f });
            out.push(flag);
            out.extend(fields.iter().filter(|&&v| v != 0));
        }
        out
    }

    fn write_xm(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend(b"Extended Module: ");
        out.extend(pad(&self.title, 20));
        out.push(0x1A);
        out.extend(pad(&self.tracker, 20));
        out.extend(self.version.to_le_bytes());
        out.extend(((self.order.len().max(1) + 20) as u32).to_le_bytes());
        out.extend((self.length as u16).to_le_bytes());
        out.extend(self.restart.to_le_bytes());
        out.extend((self.channels() as u16).to_le_bytes());
        out.extend((self.patterns.len() as u16).to_le_bytes());
        out.extend((self.instruments.len() as u16).to_le_bytes());
        out.extend(self.flags.to_le_bytes());
        out.extend(u16::from(self.speed).to_le_bytes());
        out.extend(u16::from(self.tempo).to_le_bytes());
        out.extend(&self.order);
        for p in &self.patterns {
            let packed = Self::pack_pattern(p);
            out.extend(9u32.to_le_bytes());
            out.push(0);
            out.extend((p.rows as u16).to_le_bytes());
            out.extend((packed.len() as u16).to_le_bytes());
            out.extend(packed);
        }
        for i in &self.instruments {
            let mut header = i.header.clone();
            if header.len() >= 29 {
                header[27..29].copy_from_slice(&(i.samples.len() as u16).to_le_bytes());
            }
            out.extend(&header);
            if i.samples.is_empty() {
                continue;
            }
            let mut data = Vec::new();
            for s in &i.samples {
                let unit = if s.wide { 2 } else { 1 };
                let length = s.data.len() * unit;
                let mut h = vec![0u8; 40];
                h[..4].copy_from_slice(&(length as u32).to_le_bytes());
                h[4..8].copy_from_slice(&((s.loop_start * unit) as u32).to_le_bytes());
                h[8..12].copy_from_slice(&((s.loop_len * unit) as u32).to_le_bytes());
                h[12] = s.volume;
                h[13] = s.finetune as u8;
                h[14] = if s.wide { s.kind | 16 } else { s.kind & !16 };
                h[15] = s.pan;
                h[16] = s.relative as u8;
                h[17] = s.reserved;
                h[18..40].copy_from_slice(&pad(&s.name, 22));
                out.extend(h);
                if s.wide {
                    let mut old = 0i16;
                    for &v in &s.data {
                        data.extend(v.wrapping_sub(old).to_le_bytes());
                        old = v;
                    }
                } else {
                    let mut old = 0i8;
                    for &v in &s.data {
                        let b = (v >> 8) as i8;
                        data.push(b.wrapping_sub(old) as u8);
                        old = b;
                    }
                }
            }
            out.extend(data);
        }
        if let Some(setup) = &self.aaa {
            let rates: Vec<u32> = self.instruments.iter().flat_map(|i| &i.samples).map(Slot::rate).collect();
            let programs: Vec<_> = self.instruments.iter().enumerate().filter(|(_, i)| !i.program.is_empty()).map(|(n, i)| (n, &i.program[..])).collect();
            out.extend(setup.to_bytes(&rates, &programs));
        }
        out.extend(&self.trailer);
        out
    }
}
