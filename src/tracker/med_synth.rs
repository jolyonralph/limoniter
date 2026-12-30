//! OctaMED's synth and hybrid sounds: an instrument that's a few short waveforms and two little programs, one for its
//! volume and one for its waveform and pitch, which run a step at a time as a note plays. What the commands are is
//! in Teijo Kinnunen's description of the format; just what each does, tick by tick, follows OpenMPT's player (BSD
//! licence; see the third-party notices).

use super::{Loop, Sample};

/// The two programs, as they're kept in the file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Synth {
    pub volume: Vec<u8>,
    pub waves: Vec<u8>,
    /// Ticks a step at the start.
    pub volume_speed: u8,
    pub wave_speed: u8,
    /// Its first waveform's place among the song's samples, and how many it has.
    pub first: usize,
    pub count: usize,
    /// Ticks until the volume's program goes to `decay`, if it's not 0.
    pub hold: u8,
    pub decay: u8,
}

/// Where one of the programs is.
#[derive(Clone, Debug)]
struct Running {
    at: usize,
    speed: u8,
    /// Ticks to the next step, and steps to wait before the next command.
    left: u8,
    wait: u8,
}

impl Running {
    fn new(speed: u8) -> Running {
        Running { at: 0, speed: speed.max(1), left: 0, wait: 0 }
    }

    /// Whether this tick is a step.
    fn steps(&mut self) -> bool {
        if self.speed == 0 {
            return false;
        }
        if self.left > 0 {
            self.left -= 1;
            return false;
        }
        self.left = self.speed - 1;
        true
    }

    fn go_to(&mut self, at: u8) {
        (self.at, self.wait) = (at.into(), 0);
    }

    fn next(&mut self, program: &[u8]) -> Option<u8> {
        let b = program.get(self.at).copied();
        self.at += 1;
        b
    }
}

/// What a tick makes of a note.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Now {
    /// 0 to 1, of the note's own volume.
    pub level: f32,
    /// Which waveform, from the instrument's first.
    pub wave: usize,
    /// Added to its period, in quarters, and semitones above its note.
    pub period: f64,
    pub semitones: f64,
}

#[derive(Clone, Debug)]
pub struct State {
    volume: Running,
    waves: Running,
    /// 0 to 64.
    level: f32,
    /// How much the level and the period change each step.
    louder: f32,
    higher: f64,
    wave: usize,
    period: f64,
    semitones: f64,
    /// Where an arpeggio's notes are in the program, and which is next.
    arpeggio: Option<(usize, usize)>,
    vibrato_speed: u8,
    vibrato_depth: u8,
    vibrato_at: u16,
    vibrato_wave: Option<u8>,
    /// The waveform the volume follows, whether it goes round, and how far along it is.
    envelope: Option<(u8, bool, u8)>,
    hold: Option<u8>,
}

/// The most commands in one step, for a program that goes round without waiting.
const MOST: usize = 160;

impl State {
    pub fn new(synth: &Synth) -> State {
        State {
            volume: Running::new(synth.volume_speed),
            waves: Running::new(synth.wave_speed),
            level: 64.0,
            louder: 0.0,
            higher: 0.0,
            wave: 0,
            period: 0.0,
            semitones: 0.0,
            arpeggio: None,
            vibrato_speed: 0,
            vibrato_depth: 0,
            vibrato_at: 0,
            vibrato_wave: None,
            envelope: None,
            hold: Some(synth.hold).filter(|&h| h > 0),
        }
    }

    /// The song's own command to send the waveform's program somewhere.
    pub fn jump(&mut self, to: u8) {
        self.waves.go_to(to);
        self.waves.left = 0;
    }

    /// Plays one of the song's ticks. `wave` gives a waveform's value (-128 to 127) at a place in it.
    pub fn tick(&mut self, synth: &Synth, wave: impl Fn(usize, usize) -> i8) -> Now {
        match self.hold {
            Some(0) => {
                self.volume.go_to(synth.decay);
                self.hold = None;
            }
            Some(ticks) => self.hold = Some(ticks - 1),
            None => {}
        }
        if self.volume.steps() {
            self.level = (self.level + self.louder).clamp(0.0, 64.0);
            if let Some((number, round, at)) = &mut self.envelope {
                self.level = (f32::from(wave((*number).into(), (*at).into())) + 128.0) / 4.0;
                if *at < 127 {
                    *at += 1;
                } else if *round {
                    *at = 0;
                }
            }
            if self.volume.wait > 0 {
                self.volume.wait -= 1;
            } else {
                self.volume_step(&synth.volume);
            }
        }
        if self.waves.steps() {
            self.period -= self.higher;
            if self.waves.wait > 0 {
                self.waves.wait -= 1;
            } else {
                self.wave_step(&synth.waves);
            }
        }
        if let Some((from, which)) = self.arpeggio {
            let note = |i: usize| synth.waves.get(from + i).copied().filter(|&n| n < 0x80);
            self.semitones = note(which).unwrap_or(0).into();
            self.arpeggio = Some((from, if note(which + 1).is_some() { which + 1 } else { 0 }));
        }
        let mut period = self.period;
        if self.vibrato_depth > 0 {
            let along = self.vibrato_at / 16;
            let value = match self.vibrato_wave {
                None => (f64::from(along) / 32.0 * std::f64::consts::TAU).sin() * 127.0,
                Some(number) => f64::from(wave(number.into(), along.into())),
            };
            self.vibrato_at = (self.vibrato_at + u16::from(self.vibrato_speed)) % (32 * 16);
            period += value * f64::from(self.vibrato_depth) / 64.0;
        }
        Now { level: self.level / 64.0, wave: self.wave, period, semitones: self.semitones }
    }

    fn volume_step(&mut self, program: &[u8]) {
        for _ in 0..MOST {
            let Some(b) = self.volume.next(program) else { return };
            let value = if matches!(b, 0xF0..=0xF5 | 0xFA | 0xFE) { self.volume.next(program).unwrap_or(0) } else { 0 };
            match b {
                0xFF | 0xFB => {
                    self.volume.at = program.len();
                    return;
                }
                0xFE => self.volume.at = value.into(),
                0xFA => self.jump(value),
                0xF5 => self.envelope = Some((value & 0x3F, true, 0)),
                0xF4 => self.envelope = Some((value & 0x3F, false, 0)),
                0xF3 => self.louder = value.into(),
                0xF2 => self.louder = -f32::from(value),
                0xF1 => {
                    self.volume.wait = value.saturating_sub(1);
                    return;
                }
                0xF0 => self.volume.speed = value,
                0..=64 => {
                    self.level = b.into();
                    return;
                }
                _ => {}
            }
        }
    }

    fn wave_step(&mut self, program: &[u8]) {
        for _ in 0..MOST {
            let Some(b) = self.waves.next(program) else { return };
            // The byte after most of the commands is theirs.
            let value = if matches!(b, 0xF0..=0xF5 | 0xF7 | 0xFA | 0xFE) { self.waves.next(program).unwrap_or(0) } else { 0 };
            match b {
                0xFF | 0xFB => {
                    self.waves.at = program.len();
                    return;
                }
                0xFE => self.waves.at = value.into(),
                // The notes of an arpeggio, up to a command, which is its end.
                0xFC => {
                    let from = self.waves.at;
                    while self.waves.next(program).is_some_and(|b| b < 0x80) {}
                    if self.waves.at > from + 1 {
                        self.arpeggio = Some((from, 0));
                        return;
                    }
                }
                0xFA => {
                    self.volume.go_to(value);
                    self.volume.left = 0;
                }
                0xF7 => self.vibrato_wave = Some(value),
                0xF6 => {
                    (self.period, self.semitones) = (0.0, 0.0);
                    return;
                }
                0xF5 => self.vibrato_speed = value,
                0xF4 => self.vibrato_depth = value,
                0xF3 => self.higher = f64::from(value) * 4.0,
                0xF2 => self.higher = -f64::from(value) * 4.0,
                0xF1 => {
                    self.waves.wait = value.saturating_sub(1);
                    return;
                }
                0xF0 => self.waves.speed = value,
                0..=0x7F => {
                    self.wave = b.into();
                    return;
                }
                _ => {}
            }
        }
    }

    /// Whether it has fallen silent for good.
    fn over(&self, synth: &Synth) -> bool {
        self.level == 0.0 && self.louder <= 0.0 && self.volume.at >= synth.volume.len() && self.envelope.is_none() && self.hold.is_none()
    }

    /// Whether nothing about the note will change any more.
    pub fn settled(&self, synth: &Synth) -> bool {
        self.volume.at >= synth.volume.len() && self.waves.at >= synth.waves.len() && self.louder == 0.0 && self.higher == 0.0 && self.arpeggio.is_none() && self.vibrato_depth == 0 && self.envelope.is_none() && self.hold.is_none()
    }
}

/// How many times finer than the waveforms a recording is.
const FINER: usize = 4;
/// The longest recording, in seconds, for a sound that never stops changing.
const LONGEST: f64 = 5.0;

/// The sound as an ordinary sample, for the trackers that have nothing else: its middle note, recorded with the song's
/// ticks at `tick` seconds, and looped where it goes on.
pub fn recorded(synth: &Synth, samples: &[Sample], tick: f64) -> Sample {
    let waves = samples.get(synth.first..synth.first + synth.count).unwrap_or(&[]);
    let Some(first) = waves.first() else { return Sample::default() };
    let rate = f64::from(first.base_rate) * FINER as f64;
    let middle = 14_317_056.0 / f64::from(first.base_rate);
    let mut out = Sample { data: Vec::new(), loop_kind: Loop::None, base_rate: rate as f32, bits: 16, ..first.clone() };
    let mut state = State::new(synth);
    let (mut wave, mut at, mut level) = (0, 0.0f64, 0.0f32);
    while (out.data.len() as f64) < LONGEST * rate {
        let settled = state.settled(synth);
        let now = state.tick(synth, |wave, at| waves.get(wave).and_then(|w| w.data.get(at)).map_or(0, |v| (v >> 8) as i8));
        if waves.get(now.wave).is_some_and(|w| !w.data.is_empty()) {
            wave = now.wave;
        }
        let Some(sound) = waves.get(wave).filter(|w| !w.data.is_empty()) else { return out };
        if now.level == 0.0 && state.over(synth) {
            return out;
        }
        let steady = settled && sound.loop_kind != Loop::None && now.period == 0.0 && level == now.level;
        if steady {
            // From here on it's one waveform over and over.
            let from = (at as usize).min(sound.data.len() - 1);
            let round = sound.loop_end - sound.loop_start;
            out.loop_start = out.data.len();
            out.data.extend((0..round * FINER).map(|i| {
                let i = from * FINER + i;
                let place = |i: usize| if i < sound.loop_end { i } else { sound.loop_start + (i - sound.loop_end) % round };
                let (a, b) = (f32::from(sound.data[place(i / FINER)]), f32::from(sound.data[place(i / FINER + 1)]));
                ((a + (b - a) * (i % FINER) as f32 / FINER as f32) * now.level) as i16
            }));
            (out.loop_kind, out.loop_end) = (Loop::Forward, out.data.len());
            return out;
        }
        let step = middle / (middle + now.period).max(1.0) * 2f64.powf(now.semitones / 12.0) / FINER as f64;
        let ticks = (tick * rate).round() as usize;
        at %= sound.data.len() as f64;
        for i in 0..ticks {
            let end = if sound.loop_kind == Loop::None { sound.data.len() } else { sound.loop_end };
            if at >= end as f64 {
                if sound.loop_kind == Loop::None {
                    return out;
                }
                at = sound.loop_start as f64 + (at - end as f64) % (end - sound.loop_start) as f64;
            }
            let here = at as usize;
            let next = if here + 1 < end { here + 1 } else { sound.loop_start };
            let (a, b) = (f32::from(sound.data[here]), f32::from(sound.data[next.min(sound.data.len() - 1)]));
            // The level moves over the first few samples, so that a change doesn't click.
            let share = (i as f32 / 64.0).min(1.0);
            out.data.push(((a + (b - a) * (at - here as f64) as f32) * (level + (now.level - level) * share)) as i16);
            at += step;
        }
        level = now.level;
    }
    // It goes on changing: the second half is played round, faded into what comes before it.
    let (end, start) = (out.data.len(), out.data.len() / 2);
    let fade = (rate / 50.0) as usize;
    for i in 0..fade.min(start) {
        let share = i as f32 / fade as f32;
        let (last, before) = (f32::from(out.data[end - fade + i]), f32::from(out.data[start - fade + i]));
        out.data[end - fade + i] = (last + (before - last) * share) as i16;
    }
    (out.loop_kind, out.loop_start, out.loop_end) = (Loop::Forward, start, end);
    out
}
