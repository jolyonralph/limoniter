//! Instruments that are small programs, for the AAA Amiga's songs: a list of steps that changes the sample, the part of
//! it that goes round, its pitch and its volume as a note plays, so that a small sample makes a rich sound. TFMX's
//! instruments are the idea. The player runs them a tick at a time, so what's exported only has what they come to
//! (`aaa::pack`), and costs an Amiga nothing to work out.

use super::play::Voice;
use super::{Sample, Song};

/// A step of a program. All those up to a `Wait` are done in the same tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Do {
    /// Plays an instrument's sample (from 1) from its start, with the loop it has.
    Sample(u8),
    /// Plays the sample from part of the way in, with the loop it has.
    From(u32),
    /// Plays a part of the sample round and round, from now.
    Part { start: u32, length: u32 },
    /// Makes this the part that goes round, once what's playing has come to its end.
    Loop { start: u32, length: u32 },
    /// Moves the part that goes round by so much each tick, and back again after so many ticks: with 0 only at the
    /// sample's ends.
    Move { by: i32, ticks: u16 },
    /// Of the note's own, 0 to 64.
    Volume(u8),
    Fade { to: u8, ticks: u16 },
    /// Hundredths of a semitone above the note, or below.
    Note(i16),
    /// Always this note, whatever's played, and so many hundredths of a semitone above it.
    Fixed { note: u8, above: i16 },
    /// Hundredths of a semitone each tick, from now on.
    Slide(i16),
    /// Evenly to so many hundredths of a semitone above the note, over so many ticks.
    Glide { to: i16, ticks: u16 },
    /// How far either way in hundredths of a semitone (down first when it's below 0), and how many ticks there and back.
    Vibrato { depth: i16, ticks: u16 },
    Wait(u16),
    /// Waits for the key to be let go of, but no longer than so many ticks: for ever with 0.
    Hold(u16),
    /// Goes back (or on) to a step, so many times, or for ever with 0.
    Repeat { to: u16, times: u16 },
    /// Where to go when the key's let go of.
    LetGo(u16),
    Stop,
}

/// A step that tells of more than this many others in a tick has forgotten to wait.
const MOST: usize = 200;
/// The longest program.
pub const LONGEST: usize = 255;

impl Do {
    /// In the file: its kind and two numbers.
    fn numbers(self) -> (u8, i32, i32) {
        match self {
            Do::Sample(n) => (1, n.into(), 0),
            Do::From(at) => (2, at as i32, 0),
            Do::Part { start, length } => (3, start as i32, length as i32),
            Do::Loop { start, length } => (4, start as i32, length as i32),
            Do::Move { by, ticks } => (5, by, ticks.into()),
            Do::Volume(to) => (6, to.into(), 0),
            Do::Fade { to, ticks } => (7, to.into(), ticks.into()),
            Do::Note(by) => (8, by.into(), 0),
            Do::Fixed { note, above } => (9, note.into(), above.into()),
            Do::Slide(by) => (10, by.into(), 0),
            Do::Vibrato { depth, ticks } => (11, depth.into(), ticks.into()),
            Do::Wait(ticks) => (12, ticks.into(), 0),
            Do::Repeat { to, times } => (13, to.into(), times.into()),
            Do::LetGo(to) => (14, to.into(), 0),
            Do::Stop => (15, 0, 0),
            Do::Glide { to, ticks } => (16, to.into(), ticks.into()),
            Do::Hold(ticks) => (17, ticks.into(), 0),
        }
    }

    fn from_numbers(kind: u8, a: i32, b: i32) -> Option<Do> {
        let word = |n: i32| n.clamp(0, 65_535) as u16;
        let pitch = |n: i32| n.clamp(-9_600, 9_600) as i16;
        Some(match kind {
            1 => Do::Sample(a.clamp(1, 255) as u8),
            2 => Do::From(a.max(0) as u32),
            3 => Do::Part { start: a.max(0) as u32, length: b.max(0) as u32 },
            4 => Do::Loop { start: a.max(0) as u32, length: b.max(0) as u32 },
            5 => Do::Move { by: a, ticks: word(b) },
            6 => Do::Volume(a.clamp(0, 64) as u8),
            7 => Do::Fade { to: a.clamp(0, 64) as u8, ticks: word(b) },
            8 => Do::Note(pitch(a)),
            9 => Do::Fixed { note: a.clamp(1, 96) as u8, above: pitch(b) },
            10 => Do::Slide(pitch(a)),
            11 => Do::Vibrato { depth: pitch(a), ticks: word(b) },
            12 => Do::Wait(word(a)),
            13 => Do::Repeat { to: word(a), times: word(b) },
            14 => Do::LetGo(word(a)),
            15 => Do::Stop,
            16 => Do::Glide { to: pitch(a), ticks: word(b) },
            17 => Do::Hold(word(a)),
            _ => return None,
        })
    }

    /// The step it goes to, for one that goes somewhere.
    pub fn goes_to(&mut self) -> Option<&mut u16> {
        match self {
            Do::Repeat { to, .. } | Do::LetGo(to) => Some(to),
            _ => None,
        }
    }
}

/// The programs of a song's instruments (by number, from 0), as they're kept in the file.
pub fn to_bytes(programs: &[(usize, &[Do])]) -> Vec<u8> {
    let mut out = (programs.len() as u16).to_le_bytes().to_vec();
    for (instrument, program) in programs {
        out.extend((*instrument as u16).to_le_bytes());
        out.extend((program.len() as u16).to_le_bytes());
        for step in *program {
            let (kind, a, b) = step.numbers();
            out.push(kind);
            out.extend(a.to_le_bytes());
            out.extend(b.to_le_bytes());
        }
    }
    out
}

pub fn read(bytes: &[u8]) -> Vec<(usize, Vec<Do>)> {
    let mut at = 0;
    let word = |at: &mut usize| {
        let word = bytes.get(*at..*at + 2).map(|b| usize::from(u16::from_le_bytes([b[0], b[1]])));
        *at += 2;
        word
    };
    let mut out = Vec::new();
    for _ in 0..word(&mut at).unwrap_or(0) {
        let (Some(instrument), Some(count)) = (word(&mut at), word(&mut at)) else { break };
        let Some(steps) = bytes.get(at..at + count * 9) else { break };
        at += count * 9;
        let long = |b: &[u8]| i32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        // One that isn't known waits no time, so that the others keep their numbers.
        out.push((instrument, steps.as_chunks::<9>().0.iter().take(LONGEST).map(|s| Do::from_numbers(s[0], long(&s[1..5]), long(&s[5..9])).unwrap_or(Do::Wait(0))).collect()));
    }
    out
}

/// Puts a step in at a place, and those that go to one after it still do.
pub fn insert(program: &mut Vec<Do>, at: usize, step: Do) {
    if program.len() >= LONGEST {
        return;
    }
    let at = at.min(program.len());
    for to in program.iter_mut().filter_map(Do::goes_to).filter(|to| usize::from(**to) >= at) {
        *to += 1;
    }
    program.insert(at, step);
}

/// Takes one out. What went to it goes to the one after.
pub fn remove(program: &mut Vec<Do>, at: usize) {
    if at < program.len() {
        program.remove(at);
        for to in program.iter_mut().filter_map(Do::goes_to).filter(|to| usize::from(**to) > at) {
            *to -= 1;
        }
    }
}

/// Changes two that are next to each other about, the first being at `at`; what went to either still does.
pub fn swap(program: &mut [Do], at: usize) {
    if at + 1 < program.len() {
        program.swap(at, at + 1);
        for to in program.iter_mut().filter_map(Do::goes_to) {
            *to = if usize::from(*to) == at { *to + 1 } else if usize::from(*to) == at + 1 { *to - 1 } else { *to };
        }
    }
}

/// The step that a program would never get past, waiting for nothing: it goes round without a `Wait`.
pub fn never_waits(program: &[Do]) -> Option<usize> {
    program.iter().enumerate().find_map(|(n, step)| match step {
        Do::Repeat { to, times: 0 } if usize::from(*to) <= n && !program[usize::from(*to)..n].iter().any(|step| matches!(step, Do::Wait(1..) | Do::Hold(_) | Do::Stop | Do::Repeat { .. })) => Some(n),
        _ => None,
    })
}

/// Whether anything's done when a key's let go of.
pub fn hears_letting_go(program: &[Do]) -> bool {
    program.iter().any(|step| matches!(step, Do::LetGo(_) | Do::Hold(_)))
}

/// Some to begin from. They're made for the sample, whose length is given and whether it's of 16 bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ready {
    Sweep,
    Chord,
    Drum,
    Echoes,
    Late,
    LetGo,
}

impl Ready {
    pub const ALL: [Ready; 6] = [Ready::Sweep, Ready::Chord, Ready::Drum, Ready::Echoes, Ready::Late, Ready::LetGo];

    pub fn made(self, length: usize) -> Vec<Do> {
        let length = length as u32;
        match self {
            Ready::Sweep => {
                let part = (length / 8).clamp(32, 256).min(length.max(4)) & !3;
                // Across the sample in about a second and a half, and back.
                let by = (length.saturating_sub(part) / 75).max(1) as i32;
                vec![Do::Part { start: 0, length: part }, Do::Move { by, ticks: 0 }]
            }
            Ready::Chord => vec![Do::Note(0), Do::Wait(1), Do::Note(400), Do::Wait(1), Do::Note(700), Do::Wait(1), Do::Repeat { to: 0, times: 0 }],
            Ready::Drum => vec![Do::Note(2_400), Do::Slide(-600), Do::Wait(6), Do::Slide(-100), Do::Fade { to: 0, ticks: 10 }, Do::Wait(10), Do::Stop],
            Ready::Echoes => vec![Do::Wait(9), Do::From(0), Do::Volume(32), Do::Wait(9), Do::From(0), Do::Volume(16), Do::Wait(9), Do::From(0), Do::Volume(8)],
            Ready::Late => vec![Do::Wait(20), Do::Vibrato { depth: 10, ticks: 8 }, Do::Wait(12), Do::Vibrato { depth: 25, ticks: 8 }],
            Ready::LetGo => vec![Do::Fade { to: 48, ticks: 12 }, Do::Hold(0), Do::Fade { to: 0, ticks: 30 }, Do::Wait(30), Do::Stop],
        }
    }
}

/// How far a voice's program has got.
#[derive(Clone, Debug, Default)]
pub struct State {
    at: usize,
    wait: u16,
    /// Waiting for the key, and for how much longer: for ever with 0.
    hold: Option<u16>,
    /// How many times each step has been gone back from.
    times: Vec<u16>,
    level: f32,
    /// How much more each tick, for so many.
    louder: f32,
    fading: u16,
    to: f32,
    /// Hundredths of a semitone: above its note or the one it's always, and what slides add.
    note: f64,
    fixed: Option<u8>,
    slide: f64,
    slid: f64,
    /// Ticks left of a glide, and where it's going.
    gliding: u16,
    glides_to: f64,
    vibrato: (i16, u16),
    along: u32,
    /// The part that goes round, and how it's moving: exactly where it starts, how far each tick, and for how many
    /// before it turns.
    part: (f64, usize),
    moves: f64,
    turn: u16,
    moved: u16,
    let_go: Option<u16>,
    ended: bool,
}

/// What a tick makes of a note.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Now {
    /// 0 to 1, of the note's own volume.
    pub level: f32,
    /// How many times as fast it plays.
    pub faster: f64,
}

/// How many frames a part's start and length are in, as the chips fetch them.
pub fn unit(sample: &Sample) -> usize {
    if sample.bits > 8 { 2 } else { 4 }
}

/// A part of a sample as the chips can play it: from one of their longwords to another, and never past the end.
fn part(sample: &Sample, start: usize, length: usize) -> Option<(usize, usize)> {
    let unit = unit(sample);
    let whole = sample.data.len() / unit * unit;
    let length = (length / unit * unit).clamp(unit, whole.max(unit));
    (whole > 0).then(|| {
        let start = (start / unit * unit).min(whole - length);
        (start, start + length)
    })
}

/// Its pitch at the song's middle note, as so many semitones.
fn tuned(sample: &Sample) -> f64 {
    12.0 * f64::from(sample.base_rate).max(1.0).log2() + f64::from(sample.relative) + f64::from(sample.finetune) / 128.0
}

impl State {
    pub fn new(program: &[Do]) -> State {
        State { times: vec![0; program.len()], level: 64.0, ..State::default() }
    }

    /// Whether it may yet play something in a voice that has fallen silent.
    fn more(&self, program: &[Do]) -> bool {
        // The first step that it can come to again, from here on.
        let first = program.iter().enumerate().skip(self.at).filter_map(|(n, step)| match *step {
            Do::Repeat { to, .. } | Do::LetGo(to) => Some(usize::from(to).min(n)),
            _ => None,
        }).chain([self.at]).chain(self.let_go.map(usize::from)).min().unwrap_or(0);
        !self.ended && program.iter().skip(first).any(|step| matches!(step, Do::Sample(_) | Do::From(_) | Do::Part { .. }))
    }

    /// What was changing goes on by a tick.
    fn go_on(&mut self) {
        if self.fading > 0 {
            self.fading -= 1;
            self.level = if self.fading == 0 { self.to } else { self.level + self.louder };
        }
        self.slid += self.slide;
        if self.gliding > 0 {
            self.gliding -= 1;
            if self.gliding == 0 {
                (self.slide, self.slid) = (0.0, self.glides_to - self.note);
            }
        }
        self.along += 1;
    }

    fn now(&self, voice: &Voice, song: &Song, own: usize) -> Now {
        let mut semitones = self.fixed.map_or(0.0, |fixed| f64::from(fixed) - f64::from(voice.note)) + (self.note + self.slid) / 100.0;
        let (depth, ticks) = self.vibrato;
        if depth != 0 && ticks > 0 {
            semitones += f64::from(depth) / 100.0 * (f64::from(self.along) / f64::from(ticks) * std::f64::consts::TAU).sin();
        }
        if voice.sample != own
            && let (Some(now), Some(own)) = (song.samples.get(voice.sample), song.samples.get(own))
        {
            semitones += tuned(now) - tuned(own);
        }
        Now { level: self.level / 64.0, faster: 2f64.powf(semitones.clamp(-120.0, 120.0) / 12.0) }
    }
}

impl Voice {
    /// The program its instrument has, if it has one.
    fn program<'a>(&self, song: &'a Song) -> Option<&'a [Do]> {
        self.instrument.and_then(|i| song.instruments.get(i)).map(|i| &i.program[..]).filter(|program| !program.is_empty())
    }

    /// Whether it's silent only until its program plays something.
    pub(super) fn waits(&self, song: &Song) -> bool {
        !self.background && !self.vanishing && self.steps.as_ref().zip(self.program(song)).is_some_and(|(state, program)| state.more(program))
    }

    /// Plays a sample from somewhere, with the loop it has or going round a part.
    fn strike(&mut self, position: usize, part: Option<(usize, usize)>) {
        if !self.on {
            // From silence, as a new note is, and not from as loud as it last was.
            (self.left, self.right) = (0.0, 0.0);
        }
        (self.position, self.backwards, self.on, self.part, self.next) = (position as f64, false, true, part, None);
        self.begun = true;
    }

    /// Runs its instrument's program for one of the song's ticks. `own` is the sample that its pitch is for.
    pub(super) fn run(&mut self, song: &Song, own: usize) -> Option<Now> {
        self.begun = false;
        let program = self.program(song)?;
        let first = self.steps.is_none();
        let mut state = self.steps.take().unwrap_or_else(|| Box::new(State::new(program)));
        if !first && !state.ended {
            state.go_on();
            self.move_part(song, &mut state);
        }
        if self.released && let Some(to) = state.let_go.take() {
            (state.at, state.wait, state.hold) = (to.into(), 0, None);
        }
        state.wait = state.wait.saturating_sub(1);
        state.hold = match state.hold {
            Some(1) => None,
            _ if self.released => None,
            Some(ticks) => Some(ticks.saturating_sub(1)),
            None => None,
        };
        for _ in 0..MOST {
            if state.wait > 0 || state.hold.is_some() || state.ended {
                break;
            }
            let Some(&step) = program.get(state.at) else { break };
            state.at += 1;
            self.step(song, step, &mut state);
        }
        let now = state.now(self, song, own);
        self.steps = Some(state);
        Some(now)
    }

    fn step(&mut self, song: &Song, step: Do, state: &mut State) {
        let playing = song.samples.get(self.sample);
        match step {
            Do::Sample(instrument) => {
                let sample = usize::from(instrument).checked_sub(1).and_then(|i| song.instruments.get(i)).and_then(|i| i.keymap.iter().find(|key| key.1 > 0)).map(|key| usize::from(key.1) - 1);
                if let Some(sample) = sample.filter(|&n| song.samples.get(n).is_some_and(|s| !s.data.is_empty())) {
                    self.sample = sample;
                    self.strike(0, None);
                    state.moves = 0.0;
                }
            }
            Do::From(at) => {
                if let Some(sample) = playing.filter(|s| !s.data.is_empty()) {
                    let unit = unit(sample);
                    let last = (sample.data.len() - 1) / unit * unit;
                    self.strike((at as usize / unit * unit).min(last), None);
                    state.moves = 0.0;
                }
            }
            Do::Part { start, length } => {
                if let Some(part) = playing.and_then(|sample| part(sample, start as usize, length as usize)) {
                    self.strike(part.0, Some(part));
                    (state.part, state.moves) = ((part.0 as f64, part.1 - part.0), 0.0);
                }
            }
            Do::Loop { start, length } => {
                if let Some(part) = playing.and_then(|sample| part(sample, start as usize, length as usize)) {
                    self.next = Some(part);
                    (state.part, state.moves) = ((part.0 as f64, part.1 - part.0), 0.0);
                }
            }
            Do::Move { by, ticks } => (state.moves, state.turn, state.moved) = (by.into(), ticks, 0),
            Do::Volume(to) => (state.level, state.fading) = (to.min(64).into(), 0),
            Do::Fade { to, ticks } => {
                (state.to, state.fading) = (to.min(64).into(), ticks);
                if ticks == 0 {
                    state.level = state.to;
                }
                state.louder = (state.to - state.level) / f32::from(ticks.max(1));
            }
            Do::Note(above) | Do::Fixed { above, .. } => {
                let fixed = if let Do::Fixed { note, .. } = step { Some(note) } else { None };
                (state.note, state.fixed, state.slid) = (above.into(), fixed, 0.0);
                if std::mem::take(&mut state.gliding) > 0 {
                    state.slide = 0.0;
                }
            }
            Do::Slide(by) => (state.slide, state.gliding) = (by.into(), 0),
            Do::Glide { to, ticks } => {
                let from = state.note + state.slid;
                (state.glides_to, state.gliding) = (to.into(), ticks);
                state.slide = if ticks == 0 { 0.0 } else { (f64::from(to) - from) / f64::from(ticks) };
                if ticks == 0 {
                    state.slid = f64::from(to) - state.note;
                }
            }
            Do::Vibrato { depth, ticks } => {
                if state.vibrato.0 == 0 {
                    state.along = 0;
                }
                // The same place in the wave, when it's only its size that changes.
                state.vibrato = (depth, ticks);
            }
            Do::Wait(ticks) => state.wait = ticks,
            Do::Hold(ticks) => state.hold = (!self.released).then_some(ticks),
            Do::Repeat { to, times } => {
                let been = state.times.get_mut(state.at - 1);
                let again = times == 0 || been.is_some_and(|been| {
                    *been = if *been < times { *been + 1 } else { 0 };
                    *been > 0
                });
                if again {
                    state.at = to.into();
                }
            }
            Do::LetGo(to) => state.let_go = Some(to),
            Do::Stop => {
                state.ended = true;
                if self.on {
                    self.vanishing = true;
                }
            }
        }
    }

    fn move_part(&mut self, song: &Song, state: &mut State) {
        // Nothing goes round yet, unless it has been told to.
        if state.moves == 0.0 || self.part.or(self.next).is_none() {
            return;
        }
        let Some(sample) = song.samples.get(self.sample) else { return };
        let (start, length) = state.part;
        let last = sample.data.len().saturating_sub(length) as f64;
        let to = start + state.moves;
        state.part.0 = to.clamp(0.0, last);
        state.moved += 1;
        if !(0.0..=last).contains(&to) || state.turn > 0 && state.moved >= state.turn {
            (state.moves, state.moved) = (-state.moves, 0);
        }
        let new = part(sample, state.part.0 as usize, length);
        self.next = new.filter(|&new| self.part != Some(new));
    }
}

#[cfg(test)]
#[path = "program_tests.rs"]
mod tests;
