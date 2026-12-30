//! A TFMX song for the AAA Amiga: one that can be edited in LimTracker, whose instruments are programs made from the
//! song's macros (`tracker::program`), or every tick just as it's played, for the replayer (`tracker::aaa`).

use super::*;
use crate::i18n::{tf, tr};
use crate::tracker::aaa;
use crate::tracker::doc::{Instr, KEY_OFF, Module, Pattern, Slot, Step, Target};
use crate::tracker::program::{self, Do};
use std::collections::HashMap;

/// What a track tells a voice.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Told {
    Note { note: u8, number: u8, loudness: u8, detune: i8 },
    SlideTo { note: u8, every: u8, by: u8 },
    KeyUp,
    Vibrato { half: u8, by: i8 },
    Fade { every: u8, by: u8, to: u8 },
    Slide { every: u8, by: i8 },
    Silence,
}

/// The song's note (1 is C-0) for the first of TFMX's, and the sample's rate for the note C-4.
const FIRST_NOTE: i32 = 25;
const RATE: f64 = CLOCK / 428.0;
/// The hundredths of a semitone in a 256th of a period.
const PART: f64 = 1_200.0 / std::f64::consts::LN_2 / 256.0;
/// A part of a sample that says there's nothing to hear.
const SILENCE: u32 = u32::MAX;
/// The longest program made, for a macro that goes on changing.
const MOST_STEPS: usize = 1_500;

/// A period in hundredths of a semitone above the note C-4.
fn cents(period: u16) -> f64 {
    1_200.0 * (428.0 / f64::from(period.max(1))).log2()
}

fn plain(note: u8) -> f64 {
    cents(PERIODS[usize::from(note & 0x3F)])
}

/// The song's note for one of TFMX's, whose highest are an octave lower than they'd be.
fn tracker_note(note: u8) -> u8 {
    ((plain(note) / 100.0).round() as i32 + 24 + FIRST_NOTE).clamp(1, 96) as u8
}

/// An instrument made from a macro.
struct Made {
    program: Vec<Do>,
    /// Which bytes of the samples it has.
    from: usize,
    to: usize,
    /// With some silence after them.
    silence: bool,
    /// What its volume begins at for the loudness it was made for, and how much of that isn't the note's.
    loudest: u8,
    own: Option<u8>,
    /// What couldn't be made.
    cut: bool,
    odd: bool,
}

/// How a macro's voice is as its steps are gone through.
#[derive(Clone, Copy, PartialEq)]
struct Now {
    start: i64,
    words: u16,
    on: bool,
    /// To be struck, or told of another part to go round, before it next waits.
    strike: bool,
    changed: bool,
}

struct Maker<'a> {
    file: &'a TfmxFile,
    note: u8,
    loudness: u8,
    now: Now,
    volume: u8,
    fade: Slide,
    fade_to: u8,
    /// Its pitch: where it is and where it's to go, in hundredths of a semitone above the note, with a slide.
    pitch: f64,
    target: f64,
    porta: Option<(u8, u8)>,
    sweep: Slide,
    vibrates: bool,
    out: Vec<Do>,
    /// How many ticks have gone before it was first heard, and since it was struck.
    before: u16,
    struck: Option<u16>,
    muted: bool,
    /// The bytes it plays.
    low: i64,
    high: i64,
    own: Option<u8>,
    odd: bool,
}

impl Maker<'_> {
    fn bytes(&self) -> i64 {
        if self.now.words == 0 { 0x2_0000 } else { i64::from(self.now.words) * 2 }
    }

    fn silent(&self) -> bool {
        self.now.start < 4 && self.now.words <= 2 || self.now.start >= self.file.samples.len() as i64
    }

    fn heard(&mut self) {
        if !self.silent() {
            self.low = self.low.min(self.now.start.max(0));
            self.high = self.high.max(self.now.start + self.bytes());
        }
    }

    /// Writes what's to be told before a wait.
    fn flush(&mut self) {
        if (self.now.strike || self.now.changed && self.struck.is_some()) && self.now.on {
            let (start, length) = if self.silent() { (SILENCE, 4) } else { (self.now.start.max(0) as u32, self.bytes() as u32) };
            if self.now.strike {
                if self.muted {
                    self.muted = false;
                    self.out.push(Do::Volume(self.volume.min(64)));
                }
                self.out.push(Do::Part { start, length });
                self.struck = Some(0);
            } else {
                self.out.push(Do::Loop { start, length });
            }
            if self.sweep.every > 0 {
                self.out.push(Do::Move { by: self.sweep.by, ticks: self.sweep.every.into() });
            }
            self.heard();
        } else if !self.now.on && self.struck.is_some() && !self.muted {
            self.muted = true;
            self.out.push(Do::Volume(0));
        }
        (self.now.strike, self.now.changed) = (false, false);
        if let Some((every, by)) = self.porta.filter(|_| self.pitch != self.target) {
            let ticks = ((self.target - self.pitch).abs() / (f64::from(by.max(1)) * PART) * f64::from(every.max(1))).ceil().clamp(1.0, 9_999.0);
            self.out.push(Do::Glide { to: self.target.round().clamp(-9_600.0, 9_600.0) as i16, ticks: ticks as u16 });
            (self.pitch, self.porta) = (self.target, None);
        }
    }

    /// So many ticks go by.
    fn rest(&mut self, ticks: u16) {
        self.flush();
        if self.struck.is_none() {
            self.before = self.before.saturating_add(ticks);
            return;
        }
        // Two waits one after the other are one, but where something goes back to between them.
        self.out.push(Do::Wait(ticks));
        self.pass(ticks);
    }

    fn pass(&mut self, ticks: u16) {
        self.struck = self.struck.map(|since| since.saturating_add(ticks));
        for _ in 0..ticks.min(2_000) {
            if self.sweep.every > 0 {
                self.now.start += i64::from(self.sweep.by);
                self.sweep.left -= 1;
                if self.sweep.left == 0 {
                    self.sweep.left = self.sweep.every;
                    self.sweep.by = -self.sweep.by;
                }
                self.heard();
            }
            if self.fade.every > 1 {
                self.fade.left -= 1;
                if self.fade.left == 0 {
                    self.fade.left = self.fade.every;
                    let (now, by, to) = (i32::from(self.volume), self.fade.by, i32::from(self.fade_to));
                    self.volume = if now > to { (now - by).max(to) } else { (now + by).min(to) } as u8;
                    if self.volume == self.fade_to {
                        self.fade.every = 0;
                    }
                }
            }
        }
    }

    fn set_volume(&mut self, volume: u8) {
        self.volume = volume;
        if !self.muted {
            self.out.push(Do::Volume(volume.min(64)));
        }
    }

    fn set_pitch(&mut self, to: f64, always: Option<u16>) {
        self.target = to;
        if self.porta.is_none() {
            self.pitch = to;
            let near = |cents: f64| cents.round().clamp(-9_600.0, 9_600.0) as i16;
            self.out.push(match always {
                Some(period) => {
                    let above = cents(period);
                    let note = (above / 100.0).round();
                    Do::Fixed { note: (note as i32 + 24 + FIRST_NOTE).clamp(1, 96) as u8, above: near(above - note * 100.0) }
                }
                None => Do::Note(near(to)),
            });
        }
    }

    fn stop_effects(&mut self) {
        if std::mem::take(&mut self.vibrates) {
            self.out.push(Do::Vibrato { depth: 0, ticks: 0 });
        }
        if self.sweep.every > 0 {
            self.out.push(Do::Move { by: 0, ticks: 0 });
        }
        if self.fade.every > 1 {
            self.out.push(Do::Volume(self.volume.min(64)));
        }
        (self.porta, self.fade, self.sweep) = (None, Slide::default(), Slide::default());
    }
}

/// A macro's program, made for a note and a loudness, which only what goes by them depends on. None for one that plays
/// nothing.
fn made_from(file: &TfmxFile, number: u8, note: u8, loudness: u8, tick: f64) -> Option<Made> {
    let lines = |at: At| {
        let from = at.base + usize::from(at.step) * 4;
        file.music.get(from..from + 4).map(|b| [b[0], b[1], b[2], b[3]])
    };
    let macro_at = |number: u8, step: u16| At { base: long(&file.music, file.macros + usize::from(number & 0x7F) * 4) as usize, step };
    let now = Now { start: i64::from(NOWHERE), words: 0, on: false, strike: false, changed: false };
    let mut m = Maker {
        file, note, loudness, now, volume: loudness * 3, fade: Slide::default(), fade_to: 0, pitch: 0.0, target: 0.0, porta: None, sweep: Slide::default(), vibrates: false, out: Vec::new(),
        before: 0, struck: None, muted: false, low: i64::MAX, high: 0, own: None, odd: false,
    };
    let first_kind = file.first_kind;
    let detuned = |detune: i32| if detune == 0 { 0.0 } else { -1_200.0 * (1.0 + f64::from(detune.clamp(-255, 9_999)) / 256.0).log2() };
    let (mut at, mut back) = (macro_at(number, 0), At::default());
    let mut loops: Option<u8> = None;
    // Setting a voice up straight on, and how long it's then to wait.
    let (mut straight, mut after) = (false, 0);
    // Where each line that's been come to is among the steps, and how things were.
    let mut been: HashMap<(usize, u16), (usize, Now)> = HashMap::new();
    let mut cut = false;
    // A line goes on in the same tick, or something waits.
    for _ in 0..20_000 {
        if m.out.len() >= MOST_STEPS {
            cut = true;
            break;
        }
        been.insert((at.base, at.step), (m.out.len(), m.now));
        let Some(line) = lines(at) else { break };
        at.step = at.step.wrapping_add(1);
        let [command, a, b, c] = line;
        let mut rest = |m: &mut Maker, ticks: u16| m.rest(ticks + std::mem::take(&mut after));
        match command & 0x3F {
            0x00 | 0x13 => {
                if command & 0x3F == 0 {
                    m.stop_effects();
                }
                m.now.on = false;
                m.now.strike = false;
                straight = a != 0;
                if straight && !first_kind {
                    // Off for just a moment.
                    m.now.changed = false;
                    let muted = std::mem::replace(&mut m.muted, true);
                    rest(&mut m, 1);
                    m.muted = muted;
                }
            }
            0x01 => {
                (m.now.strike, m.now.on) = (m.now.strike || !m.now.on, true);
                straight = false;
            }
            0x02 => {
                if m.sweep.every > 0 {
                    m.sweep = Slide::default();
                }
                (m.now.start, m.now.changed) = (i64::from(low3(line) as u32 & 0xFF_FFFF), true);
            }
            0x03 => (m.now.words, m.now.changed) = (low(line), true),
            0x04 => {
                if straight {
                    if !first_kind {
                        after = low(line);
                        straight = false;
                    }
                } else {
                    rest(&mut m, low(line).saturating_add(1));
                }
            }
            0x05 | 0x10 => {
                let to = low(line);
                match loops {
                    Some(0) => loops = None,
                    _ => {
                        let left = loops.map_or(a.checked_sub(1), |left| Some(left - 1));
                        // As it was the last time here, it goes round; otherwise it's written out again.
                        let same = been.get(&(at.base, to)).filter(|(place, then)| {
                            let going = m.sweep.every > 0 && then.words == m.now.words;
                            *place < m.out.len() && then.strike == m.now.strike && then.on == m.now.on && (then.words == m.now.words && then.start == m.now.start || going)
                        }).map(|been| been.0);
                        if let Some(place) = same.filter(|_| m.struck.is_some()) {
                            m.flush();
                            if command & 0x3F == 0x10 {
                                let next = m.out.len() as u16 + 2;
                                m.out.push(Do::LetGo(next));
                            }
                            m.out.push(Do::Repeat { to: place as u16, times: left.map_or(0, |left| u16::from(left) + 1) });
                            loops = None;
                            if left.is_none() && command & 0x3F == 5 {
                                break;
                            }
                        } else {
                            loops = left;
                            at.step = to;
                            if left.is_none() && m.struck.is_none() && been.contains_key(&(at.base, to)) && m.before > 1_000 {
                                break;
                            }
                        }
                    }
                }
            }
            0x06 | 0x15 => {
                if command & 0x3F == 0x15 {
                    back = at;
                }
                loops = None;
                at = macro_at(a, low(line));
            }
            0x07 => break,
            0x08 | 0x09 | 0x1E | 0x1F | 0x1B => {
                let command = command & 0x3F;
                if command == 0x1E {
                    m.own = m.own.or(Some(c));
                    m.set_volume((m.loudness * 3).wrapping_add(c));
                }
                m.odd |= matches!(command, 0x1F | 0x1B);
                let detune = if matches!(command, 0x08 | 0x09 | 0x1F) { i32::from(low(line) as i16) } else { 0 };
                if command == 0x09 {
                    m.set_pitch(cents(period(a & 0x3F, detune)) - plain(m.note), Some(period(a & 0x3F, detune)));
                } else {
                    let by = if command == 0x1B { 0 } else { a };
                    let other = m.note.wrapping_add(by) & 0x3F;
                    let to = ((plain(other) - plain(m.note)) / 100.0).round() * 100.0 + detuned(detune);
                    m.set_pitch(to, None);
                }
                if !straight {
                    rest(&mut m, 1);
                }
            }
            0x17 => {
                m.set_pitch(cents(low(line)) - plain(m.note), Some(low(line)));
                if !straight {
                    rest(&mut m, 1);
                }
            }
            0x0A => m.stop_effects(),
            0x0B => {
                let by = low(line) as i16;
                m.porta = (by != 0).then_some((a, by.unsigned_abs().min(255) as u8));
            }
            0x0C => {
                let depth = f64::from(a / 2) * f64::from(c as i8) / 2_048.0 * 256.0 * PART / 2.0;
                m.vibrates = depth != 0.0 && a > 0;
                m.out.push(Do::Vibrato { depth: -depth.round() as i16, ticks: u16::from(a) * 2 });
            }
            0x0D => {
                m.own = m.own.or(Some(c));
                m.set_volume((m.loudness * 3).wrapping_add(c));
            }
            0x0E => m.set_volume(c),
            0x0F => {
                m.fade = Slide { every: b.saturating_add(1), left: b.saturating_add(1), by: a.into() };
                m.fade_to = c;
                if m.fade.every > 1 && a > 0 && c != m.volume {
                    let ticks = u16::from(m.volume.abs_diff(c).div_ceil(a)) * u16::from(m.fade.every);
                    m.out.push(Do::Fade { to: c.min(64), ticks });
                } else {
                    m.fade = Slide::default();
                }
            }
            0x11 => {
                let by = i32::from(low(line) as i16);
                m.now.start = (m.now.start + i64::from(by)).max(0);
                if first_kind || a == 0 {
                    m.sweep = Slide::default();
                    m.now.changed = true;
                } else {
                    m.sweep = Slide { every: a, left: a, by };
                    if m.now.changed || m.now.strike || m.struck.is_none() {
                        m.now.changed = true;
                    } else {
                        m.out.push(Do::Move { by, ticks: a.into() });
                    }
                }
            }
            0x12 => (m.now.words, m.now.changed) = (m.now.words.wrapping_add(low(line)), true),
            0x14 => {
                m.flush();
                if m.struck.is_some() {
                    m.out.push(Do::Hold(c.into()));
                    m.pass(if c == 0 { 96 } else { c.into() });
                }
            }
            0x16 => at = back,
            0x18 => {
                let on = low3(line);
                m.now.start = (m.now.start + i64::from(on)).max(0);
                (m.now.words, m.now.changed) = (m.now.words.wrapping_sub((on >> 1) as u16), true);
            }
            0x19 => {
                m.sweep = Slide::default();
                (m.now.start, m.now.words, m.now.changed) = (0, 1, true);
            }
            0x1A => {
                let plays = if first_kind { 0 } else { low(line) };
                // As long as it takes at the note it's made for.
                let seconds = f64::from(plays) * m.bytes() as f64 / (RATE * 2f64.powf((plain(m.note) + m.pitch) / 1_200.0));
                m.odd |= plays > 0;
                rest(&mut m, (seconds / tick).round().clamp(1.0, 9_999.0) as u16);
            }
            0x1C => {
                m.odd = true;
                if m.note > a {
                    at.step = low(line);
                }
            }
            0x1D => {
                m.odd = true;
                if m.volume > a {
                    at.step = low(line);
                }
            }
            0x21 => m.odd = true,
            _ => {}
        }
    }
    m.flush();
    m.struck?;
    // The samples are clipped to those there are.
    let whole = file.samples.len() as i64;
    let from = if m.low > m.high { 0 } else { m.low.min(whole) & !3 };
    let to = (if m.low > m.high { 0 } else { m.high.min(whole) }).max(from);
    let mut program = m.out;
    once_through(&mut program, to as u32);
    let silence = to - from < 8 || program.iter().any(|step| matches!(step, Do::Part { start: SILENCE, .. } | Do::Loop { start: SILENCE, .. }));
    let quiet = (to - from) as u32;
    for step in &mut program {
        match step {
            Do::Part { start, .. } | Do::Loop { start, .. } => *start = if *start == SILENCE { quiet.next_multiple_of(4) } else { start.saturating_sub(from as u32) },
            Do::From(start) => *start = start.saturating_sub(from as u32),
            _ => {}
        }
    }
    joined_waits(&mut program);
    if m.before > 3 {
        // It's quiet at first.
        for step in [Do::Volume(0), Do::Wait(m.before - 1), Do::Volume(m.loudness * 3)].into_iter().rev() {
            program::insert(&mut program, 0, step);
        }
    }
    if program.len() > program::LONGEST {
        program.truncate(program::LONGEST);
        cut = true;
    }
    let loudest = (loudness * 3).saturating_add(m.own.unwrap_or(0)).min(64);
    Some(Made { program, from: from as usize, to: to as usize, silence, loudest, own: m.own, cut, odd: m.odd })
}

/// A sample that's struck and at once told to have silence after it is played once: from there to its end.
fn once_through(program: &mut Vec<Do>, end: u32) {
    let mut n = 0;
    while n < program.len() {
        if let Do::Part { start, length } = program[n]
            && start != SILENCE
            && start + length >= end
        {
            let mut waited = 0;
            let mut found = None;
            for (later, step) in program.iter().enumerate().skip(n + 1) {
                match step {
                    Do::Wait(ticks) => waited += ticks,
                    Do::Loop { start: SILENCE, .. } => found = Some(later),
                    Do::Part { .. } | Do::Loop { .. } | Do::Repeat { .. } | Do::Move { .. } | Do::Hold(_) => break,
                    _ => {}
                }
                if waited > 2 || found.is_some() {
                    break;
                }
            }
            if let Some(later) = found {
                program[n] = Do::From(start);
                program::remove(program, later);
            }
        }
        n += 1;
    }
}

/// Waits that follow each other made one, where nothing goes to the second.
fn joined_waits(program: &mut Vec<Do>) {
    let mut n = 1;
    while n < program.len() {
        let gone_to = program.iter_mut().filter_map(Do::goes_to).any(|to| usize::from(*to) == n);
        if let (Do::Wait(a), Do::Wait(b), false) = (program[n - 1], program[n], gone_to) {
            program[n - 1] = Do::Wait(a.saturating_add(b));
            program::remove(program, n);
        } else {
            n += 1;
        }
    }
    // And at the end there's nothing to wait for.
    while matches!(program.last(), Some(Do::Wait(_))) && !program.iter_mut().filter_map(Do::goes_to).any(|_| true) {
        program.pop();
    }
}

/// A row of the song: what each voice is told in it, and how the song is.
struct Row {
    told: Vec<(usize, Told)>,
    position: u16,
    speed: u16,
    tempo: f64,
    master: u8,
}

/// The song's rows, once through, and the one it goes back to.
fn rows(file: &Arc<TfmxFile>, song: usize) -> (Vec<Row>, Option<usize>) {
    let mut sequencer = Sequencer::new(file.clone(), song);
    sequencer.listening = Some(Vec::new());
    let mut rows: Vec<Row> = Vec::new();
    for _ in 0..LONGEST {
        let count = sequencer.rows;
        let Some(length) = sequencer.tick(&mut Vec::new()) else { break };
        if sequencer.rows == count {
            continue;
        }
        let told = std::mem::take(sequencer.listening.as_mut().unwrap_or(&mut Vec::new()));
        if sequencer.over {
            // This is the first row of where it goes back to, which has been had.
            break;
        }
        let _ = length;
        let tempo = f64::from(sequencer.beats) * PER_BEAT / sequencer.stretch * 2.5;
        rows.push(Row { told, position: sequencer.position, speed: sequencer.speed, tempo, master: sequencer.master });
    }
    let again = (!sequencer.halted).then(|| rows.iter().position(|row| row.position == sequencer.position)).flatten();
    (rows, again)
}

/// What goes on for a voice from row to row, until its next note.
#[derive(Clone, Copy, Default)]
struct Goes {
    effect: Option<(u8, u8, u8)>,
    left: u16,
    /// Its instrument hears the key let go of.
    hears: bool,
    sounds: bool,
}

/// One of the file's songs to edit, and what isn't as it was, a line each.
pub fn module(file: &Arc<TfmxFile>, song: usize) -> Result<(Module, Vec<String>), String> {
    file.setup(song)?;
    let (rows, again) = rows(file, song);
    if rows.is_empty() {
        return Err(tr("There's nothing in the song to play.").into());
    }
    let mut report = Vec::new();
    let mut m = Module::new(Target::Aaa);
    let text: String = file.music[16..56].iter().map(|&b| if (32..127).contains(&b) { char::from(b) } else { ' ' }).collect();
    m.set_title(text.trim());
    let mut setup = aaa::Setup::default();
    let seven = rows.iter().flat_map(|row| &row.told).any(|told| told.0 > 3);
    for (n, track) in setup.tracks.iter_mut().enumerate() {
        track.right = matches!(n, 1 | 2);
        track.left = !track.right;
    }
    setup.divide = u8::from(seven);
    m.aaa = Some(setup);

    // An instrument for each macro that's played, made for its loudest note and the note it plays most.
    let mut uses: std::collections::BTreeMap<u8, (u8, HashMap<u8, usize>)> = Default::default();
    for (_, told) in rows.iter().flat_map(|row| &row.told) {
        if let Told::Note { note, number, loudness, .. } = *told {
            let used = uses.entry(number & 0x7F).or_default();
            used.0 = used.0.max(loudness);
            *used.1.entry(note).or_default() += 1;
        }
    }
    let tick = 2.5 / rows[0].tempo;
    let mut made: HashMap<u8, (u8, Made)> = HashMap::new();
    let (mut cut, mut odd) = (Vec::new(), Vec::new());
    m.instruments.clear();
    for (&number, (loudness, notes)) in &uses {
        let note = notes.iter().max_by_key(|(note, count)| (**count, std::cmp::Reverse(**note))).map_or(24, |n| *n.0);
        let Some(made_one) = made_from(file, number, note, *loudness, tick) else { continue };
        if m.instruments.len() == 128 {
            report.push(tr("Only its first 128 instruments fit.").to_string());
            break;
        }
        let mut data: Vec<i16> = file.samples[made_one.from..made_one.to].iter().map(|&b| i16::from(b as i8) << 8).collect();
        if made_one.silence {
            data.resize(data.len().next_multiple_of(4) + 8, 0);
        }
        // Parts that aren't whole longwords need a sample of 16 bits, whose longwords are only two.
        let whole = |n: u32| n.is_multiple_of(4);
        let wide = made_one.program.iter().any(|step| match *step {
            Do::Part { start, length } | Do::Loop { start, length } => !whole(start) || !whole(length),
            Do::From(start) => !whole(start),
            Do::Move { by, .. } => !whole(by.unsigned_abs()),
            _ => false,
        });
        let mut slot = Slot { data, wide, volume: 64, ..Slot::empty() };
        slot.set_rate(RATE.round() as u32);
        let name = format!("Macro {number:02X}");
        slot.set_name(&name);
        let mut instrument = Instr::with_sample(slot);
        instrument.set_name(&name);
        instrument.program.clone_from(&made_one.program);
        m.instruments.push(instrument);
        if made_one.cut {
            cut.push(format!("{number:02X}"));
        }
        if made_one.odd {
            odd.push(format!("{number:02X}"));
        }
        made.insert(number, (m.instruments.len() as u8, made_one));
    }
    m.instruments.resize_with(m.instruments.len().max(32), Instr::empty);

    // The rows, each with what the voices are told and then what the song is.
    let mut goes = [Goes::default(); VOICES];
    let (mut speed, mut tempo, mut master) = (0, 0, 64);
    let mut left_out = 0;
    let mut quiet = 0;
    let mut steps: Vec<[Step; VOICES]> = Vec::with_capacity(rows.len());
    for row in &rows {
        let mut line = [Step::default(); VOICES];
        let row_speed = (row.speed + 1).clamp(1, 31);
        for &(voice, told) in &row.told {
            let step = &mut line[voice];
            let goes = &mut goes[voice];
            match told {
                Told::Note { note, number, loudness, detune } => {
                    *step = Step::default();
                    let Some((instrument, one)) = made.get(&(number & 0x7F)) else {
                        // It only changes what's playing, or turns it off.
                        if silences(file, number) {
                            step.volume = 0x10;
                            goes.sounds = false;
                        } else {
                            (step.note, step.effect, step.param) = (tracker_note(note), 3, 0xFF);
                            quiet += 1;
                        }
                        goes.effect = None;
                        continue;
                    };
                    (step.note, step.sample) = (tracker_note(note), *instrument);
                    if let Some(own) = one.own {
                        let volume = (loudness * 3).wrapping_add(own).min(64);
                        step.volume = 0x10 + (f64::from(volume) * 64.0 / f64::from(one.loudest.max(1))).round().min(64.0) as u8;
                    }
                    if detune != 0 {
                        // Sixteenths of a semitone either way are what the song has.
                        let up = (-f64::from(detune) * PART / 12.5).round().clamp(-8.0, 7.0) as i8;
                        if up != 0 {
                            (step.effect, step.param) = (0xE, 0x50 | (up as u8 & 15));
                        }
                    }
                    *goes = Goes { hears: program::hears_letting_go(&one.program), sounds: true, ..Goes::default() };
                }
                Told::SlideTo { note, every, by } => {
                    if goes.sounds {
                        let each = (f64::from(by) * PART / 6.25 / f64::from(every.max(1))).round().clamp(1.0, 255.0) as u8;
                        (step.note, step.effect, step.param) = (tracker_note(note), 3, each);
                        // Two octaves is as far as any goes.
                        (goes.effect, goes.left) = (Some((3, 0, 0)), (400 / u16::from(each) / row_speed).max(1));
                    }
                }
                Told::KeyUp => {
                    if goes.hears && step.note == 0 {
                        step.note = KEY_OFF;
                    }
                }
                Told::Vibrato { half, by } => {
                    let depth = f64::from(half / 2) * f64::from(by.unsigned_abs()) / 2_048.0 * 256.0 * PART / 2.0;
                    let param = ((32.0 / f64::from(half.max(1))).round().clamp(1.0, 15.0) as u8) << 4 | (depth / 12.5).round().clamp(1.0, 15.0) as u8;
                    (goes.effect, goes.left) = (Some((4, param, param)), if half == 0 || by == 0 { 0 } else { u16::MAX });
                }
                Told::Fade { every, by, to } => {
                    let each = (f64::from(by) / f64::from(every.max(1)) * f64::from(row_speed) / f64::from((row_speed - 1).max(1))).round().clamp(1.0, 15.0) as u8;
                    let param = if to == 0 { each } else { each << 4 };
                    (goes.effect, goes.left) = (Some((0xA, param, param)), 64 / (u16::from(each) * row_speed).max(1) + 1);
                }
                Told::Slide { every, by } => {
                    let each = (f64::from(by.unsigned_abs()) * PART / 6.25 / f64::from(every.max(1))).round().clamp(1.0, 255.0) as u8;
                    (goes.effect, goes.left) = (Some((if by < 0 { 1 } else { 2 }, each, each)), if by == 0 { 0 } else { u16::MAX });
                }
                Told::Silence => {
                    *step = Step { volume: 0x10, ..Step::default() };
                    *goes = Goes::default();
                }
            }
        }
        for (step, goes) in line.iter_mut().zip(&mut goes) {
            if let Some((effect, param, _)) = goes.effect.filter(|_| goes.left > 0 && goes.sounds)
                && step.effect == 0
                && step.param == 0
                && (step.note == 0 || step.note == KEY_OFF)
            {
                (step.effect, step.param) = (effect, param);
                goes.left -= 1;
            }
        }
        // The song's own, wherever there's room for them: a tempo and a speed matter most.
        let row_tempo = (row.tempo.round() as i32).clamp(32, 255) as u8;
        let mut wanted = Vec::new();
        if row_speed != speed {
            wanted.push((0xF, row_speed as u8));
        }
        if row_tempo != tempo {
            wanted.push((0xF, row_tempo));
        }
        if row.master != master {
            wanted.push((0x10, row.master));
        }
        (speed, tempo, master) = (row_speed, row_tempo, row.master);
        if steps.is_empty() {
            (m.speed, m.tempo) = (row_speed as u8, row_tempo);
            wanted.retain(|w| w.0 != 0xF);
        }
        for (effect, param) in wanted {
            let free = line.iter().position(|step| step.effect == 0 && step.param == 0).or_else(|| line.iter().position(|step| step.effect == 0xE || step.effect == 4));
            match free {
                Some(n) => (line[n].effect, line[n].param) = (effect, param),
                None => left_out += 1,
            }
        }
        steps.push(line);
    }

    // A pattern for each of the song's own steps, unless that's too many.
    let mut starts: Vec<usize> = (0..rows.len()).filter(|&n| n == 0 || rows[n].position != rows[n - 1].position || Some(n) == again).collect();
    if starts.len() > 200 {
        starts = [Some(0), again].into_iter().flatten().collect();
        starts.dedup();
    }
    starts.push(rows.len());
    let mut parts = Vec::new();
    for pair in starts.windows(2) {
        let mut from = pair[0];
        while from < pair[1] {
            // Too long for one: halves of a round number.
            let to = if pair[1] - from > 256 { from + 128 } else { pair[1] };
            parts.push((from, to));
            from = to;
        }
    }
    if parts.len() > 255 {
        parts.truncate(255);
        report.push(tr("It's longer than a song can be, and ends early.").to_string());
    }
    m.patterns.clear();
    m.order.iter_mut().for_each(|place| *place = 0);
    m.length = parts.len();
    for (n, &(from, to)) in parts.iter().enumerate() {
        let pattern = Pattern { rows: to - from, steps: steps[from..to].concat() };
        let number = m.patterns.iter().position(|have| *have == pattern).unwrap_or_else(|| {
            m.patterns.push(pattern);
            m.patterns.len() - 1
        });
        m.order[n] = number as u8;
        if Some(from) == again {
            m.restart = n as u16;
        }
    }
    let gone = rows.iter().map(|row| row.tempo).fold(0.0f64, |most, tempo| most.max((tempo.clamp(32.0, 255.0).round() / tempo - 1.0).abs()));
    if gone > 0.01 {
        report.push(tf!("Its tempo is up to {:.0}% different: a song can only have 32 to 255.", gone * 100.0));
    }
    if !cut.is_empty() {
        report.push(tf!("These macros go on changing for longer than a program can say: {}.", cut.join(", ")));
    }
    if !odd.is_empty() {
        report.push(tf!("These macros go by the note, by chance or by another voice, and are as they'd be for one note: {}.", odd.join(", ")));
    }
    if quiet > 0 {
        report.push(tf!("{quiet} notes only change the pitch of what's playing: what else their macros do is left out."));
    }
    if left_out > 0 {
        report.push(tf!("{left_out} changes of speed, tempo or volume had no room in their row."));
    }
    Ok((m, report))
}

/// One of the file's songs just as it's played, every tick of it, for the replayer.
pub fn exact(file: &Arc<TfmxFile>, song: usize, writer: aaa::Writer) -> Result<aaa::Packed, String> {
    file.setup(song)?;
    let mut sequencer = Sequencer::new(file.clone(), song);
    let (mut ticks, mut tempos, mut again) = (Vec::new(), Vec::new(), None);
    // The first tick after which the song was at each of its steps.
    let mut first = HashMap::new();
    first.insert(sequencer.position, 0);
    let mut writes = Vec::new();
    while ticks.len() < LONGEST {
        writes.clear();
        let Some(length) = sequencer.tick(&mut writes) else { break };
        let voices = sequencer.registers().map(|(registers, on)| {
            let length = if registers.words == 0 { 0x2_0000 } else { usize::from(registers.words) * 2 };
            // Past the samples there's nothing, which the first of them are too.
            let (start, length) = if registers.start as usize >= file.samples.len() { (0, 4) } else { (registers.start as usize, length) };
            aaa::Voice { start, length, period: registers.period.max(113), volume: registers.volume.min(64), on, struck: false }
        });
        let voices: [aaa::Voice; VOICES] = std::array::from_fn(|n| aaa::Voice { struck: writes.iter().any(|write| write.reg == (n as u16) << 4 | 8 && write.val == 1), ..voices[n] });
        ticks.push(voices);
        tempos.push((2.5 / length).round() as u32);
        if sequencer.over {
            // What it is now it was after another tick, and so what comes next came after that.
            again = first.get(&sequencer.position).map(|at| at + 1).filter(|_| !sequencer.halted);
            break;
        }
        first.entry(sequencer.position).or_insert(ticks.len() - 1);
    }
    let seven = ticks.iter().any(|voices| voices[4..].iter().any(|voice| voice.on));
    aaa::pack_voices(&ticks, &tempos, again, &std::array::from_fn(|n| [!matches!(n, 1 | 2), matches!(n, 1 | 2)]), u8::from(seven), &file.samples, writer)
}

/// Whether a macro turns its voice off and does nothing else.
fn silences(file: &TfmxFile, number: u8) -> bool {
    let at = long(&file.music, file.macros + usize::from(number & 0x7F) * 4) as usize;
    let mut off = false;
    for line in file.music.get(at..).unwrap_or(&[]).as_chunks::<4>().0.iter().take(64) {
        match line[0] & 0x3F {
            0x00 | 0x13 => off = true,
            0x07 => break,
            0x01 | 0x08 | 0x09 | 0x17 => return false,
            _ => {}
        }
    }
    off
}

#[cfg(test)]
#[path = "tfmx_convert_tests.rs"]
mod tests;
