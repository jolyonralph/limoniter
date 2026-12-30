//! What the tracker's editing does to a song: the cursor, the piano, the digits, rows, blocks, the order, patterns
//! and samples, each one undone and redone. No window here: `tracker_host` and `tracker_screen` turn keys and the
//! mouse into these.

use super::doc::{Caps, Head, Instr, KEY_OFF, Module, Pattern, Slot, Step};

/// A part of a song, as it is put back by undo and redo.
#[derive(Clone, Debug)]
enum Part {
    /// `None` takes the last pattern away; a number past the end adds it.
    Pattern(usize, Option<Pattern>),
    Slot(usize, Box<Slot>),
    Instr(usize, Box<Instr>),
    Order(Vec<u8>, usize),
    Head(Head),
}

#[derive(Clone, Debug)]
struct Edit {
    before: Part,
    after: Part,
}

/// What the cursor is on within a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Note,
    SampleHigh,
    SampleLow,
    VolumeHigh,
    VolumeLow,
    Effect,
    ParamHigh,
    ParamLow,
}

impl Field {
    const ALL: [Field; 8] = [Field::Note, Field::SampleHigh, Field::SampleLow, Field::VolumeHigh, Field::VolumeLow, Field::Effect, Field::ParamHigh, Field::ParamLow];

    fn shown(caps: &Caps) -> Vec<Field> {
        Self::ALL.iter().copied().filter(|f| caps.volume_column || !matches!(f, Field::VolumeHigh | Field::VolumeLow)).collect()
    }
}

/// A block of steps copied: rows by tracks.
#[derive(Clone, Debug)]
pub struct Clip {
    pub rows: usize,
    pub channels: usize,
    pub steps: Vec<Step>,
}

/// The piano on the keyboard: the semitone above the octave's C each key plays (Z S X D C V G B H N J M, then
/// Q 2 W 3 E R 5 T 6 Y 7 U an octave higher, and I 9 O 0 P above that).
pub fn piano_semitone(c: char) -> Option<u8> {
    const LOWER: &str = "zsxdcvgbhnjm";
    const UPPER: &str = "q2w3er5t6y7u";
    const TOP: &str = "i9o0p";
    let c = c.to_ascii_lowercase();
    LOWER.find(c).map(|i| i as u8).or_else(|| UPPER.find(c).map(|i| 12 + i as u8)).or_else(|| TOP.find(c).map(|i| 24 + i as u8))
}

pub struct Editor {
    pub module: Module,
    undo: Vec<Edit>,
    redo: Vec<Edit>,
    /// How deep the undo list was when it was saved; none when saving is out of reach by undo.
    saved: Option<usize>,
    /// Counts every change, for what plays it to know.
    pub revision: u64,
    /// Counts the changes to what the instruments sound like, but for their volumes.
    pub sounds: u64,
    /// Counts the changes that aren't only to what's written in patterns.
    pub settings: u64,
    /// The undo step that more of the same belongs to, and how deep the list was with it: a chord's notes, a knob's turn.
    joined: Option<(u64, usize)>,
    pub position: usize,
    pub row: usize,
    pub channel: usize,
    pub field: Field,
    pub edit_mode: bool,
    /// The octave the piano's lowest C is in: ProTracker's 1 to 3, FastTracker's 0 to 7.
    pub octave: u8,
    /// The sample or instrument (from 1) notes are entered with.
    pub sample: usize,
    /// How many rows the cursor moves after a note is entered.
    pub step: usize,
    pub anchor: Option<(usize, usize)>,
    pub clip: Option<Clip>,
    pub muted: Vec<bool>,
}

const UNDO_LIMIT: usize = 400;

impl Editor {
    pub fn new(module: Module) -> Editor {
        let channels = module.channels();
        let octave = if module.target.is_amiga() { 2 } else { 4 };
        Editor { module, undo: Vec::new(), redo: Vec::new(), saved: Some(0), revision: 0, sounds: 0, settings: 0, joined: None, position: 0, row: 0, channel: 0, field: Field::Note, edit_mode: true, octave, sample: 1, step: 1, anchor: None, clip: None, muted: vec![false; channels] }
    }

    pub fn caps(&self) -> Caps {
        self.module.target.caps()
    }

    pub fn pattern_number(&self) -> usize {
        self.module.pattern_at(self.position)
    }

    pub fn rows(&self) -> usize {
        self.module.patterns.get(self.pattern_number()).map_or(64, |p| p.rows)
    }

    pub fn is_modified(&self) -> bool {
        self.saved != Some(self.undo.len())
    }

    pub fn mark_saved(&mut self) {
        self.saved = Some(self.undo.len());
    }

    pub fn current(&self) -> Step {
        self.module.step(self.pattern_number(), self.row, self.channel)
    }

    // ---------- Undo ----------

    fn apply(&mut self, part: &Part) {
        self.settings += u64::from(!matches!(part, Part::Pattern(..)));
        match part {
            Part::Pattern(i, Some(p)) => {
                if *i < self.module.patterns.len() {
                    self.module.patterns[*i] = p.clone();
                } else {
                    self.module.patterns.push(p.clone());
                }
            }
            Part::Pattern(_, None) => {
                self.module.patterns.pop();
            }
            Part::Slot(n, s) => {
                if let Some(slot) = self.module.slots.get_mut(n - 1) {
                    self.sounds += u64::from(!slot.sounds_like(s));
                    *slot = (**s).clone();
                }
            }
            Part::Instr(n, i) => {
                if let Some(slot) = self.module.instruments.get_mut(n - 1) {
                    self.sounds += u64::from(!slot.sounds_like(i));
                    *slot = (**i).clone();
                }
            }
            Part::Order(table, length) => {
                self.module.order = table.clone();
                self.module.length = *length;
            }
            Part::Head(h) => {
                // The envelopes go by the tempo.
                self.sounds += u64::from(h.tempo != self.module.tempo);
                self.module.set_head(h);
            }
        }
        self.revision += 1;
        self.fit_cursor();
    }

    fn commit(&mut self, before: Part, after: Part) {
        self.apply(&after);
        if self.saved.is_some_and(|s| s > self.undo.len()) {
            self.saved = None;
        }
        self.undo.push(Edit { before, after });
        self.redo.clear();
        if self.undo.len() > UNDO_LIMIT {
            self.undo.remove(0);
            self.saved = self.saved.and_then(|s| s.checked_sub(1));
        }
    }

    /// The same, as part of the last undo step if that was made with the same number: they're undone together.
    fn commit_joined(&mut self, with: u64, before: Part, after: Part) {
        let same = match (&before, self.undo.last().map(|e| &e.after)) {
            (Part::Pattern(a, Some(_)), Some(Part::Pattern(b, Some(_)))) => a == b,
            (Part::Slot(a, _), Some(Part::Slot(b, _))) | (Part::Instr(a, _), Some(Part::Instr(b, _))) => a == b,
            _ => false,
        };
        let depth = self.undo.len();
        // Not if it was saved in between: that place has to be there to come back to.
        if same && self.joined == Some((with, depth)) && self.saved != Some(depth) {
            self.apply(&after);
            if let Some(last) = self.undo.last_mut() {
                last.after = after;
            }
            self.redo.clear();
        } else {
            self.commit(before, after);
            self.joined = Some((with, self.undo.len()));
        }
    }

    pub fn undo(&mut self) -> bool {
        self.joined = None;
        let Some(edit) = self.undo.pop() else { return false };
        self.apply(&edit.before);
        self.redo.push(edit);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(edit) = self.redo.pop() else { return false };
        self.apply(&edit.after);
        self.undo.push(edit);
        true
    }

    fn fit_cursor(&mut self) {
        self.position = self.position.min(self.module.length.saturating_sub(1));
        self.row = self.row.min(self.rows().saturating_sub(1));
        self.channel = self.channel.min(self.module.channels().saturating_sub(1));
    }

    /// Changes a pattern (the one the cursor is in, by default), kept as one undo step if it changed anything.
    fn change_pattern(&mut self, number: usize, f: impl FnOnce(&mut Pattern, usize)) {
        let channels = self.module.channels();
        let Some(old) = self.module.patterns.get(number).cloned() else { return };
        let mut new = old.clone();
        f(&mut new, channels);
        if new != old {
            self.commit(Part::Pattern(number, Some(old)), Part::Pattern(number, Some(new)));
        }
    }

    fn change_step(&mut self, f: impl FnOnce(&mut Step)) {
        let (p, row, channel) = (self.pattern_number(), self.row, self.channel);
        self.change_pattern(p, |pat, channels| {
            if let Some(s) = pat.steps.get_mut(row * channels + channel) {
                f(s);
            }
        });
    }

    // ---------- From a MIDI keyboard ----------

    /// Writes in a step wherever it is. What's written with one number is undone together.
    pub fn write(&mut self, (pattern, row, channel): (usize, usize, usize), with: u64, f: impl FnOnce(&mut Step)) {
        let channels = self.module.channels();
        let Some(old) = self.module.patterns.get(pattern) else { return };
        let mut new = old.clone();
        let Some(step) = new.steps.get_mut(row * channels + channel).filter(|_| channel < channels) else { return };
        f(step);
        if new != *old {
            let old = old.clone();
            self.commit_joined(with, Part::Pattern(pattern, Some(old)), Part::Pattern(pattern, Some(new)));
        }
    }

    /// The chosen sample's volume as a knob turns it: one undo step for the whole turn.
    pub fn turn_volume(&mut self, volume: u8, with: u64) {
        let n = self.sample;
        let Some(before) = self.sample_part(n) else { return };
        let mut after = before.clone();
        let slot = match &mut after {
            Part::Slot(_, slot) => Some(&mut **slot),
            Part::Instr(_, instr) => instr.samples.first_mut(),
            _ => None,
        };
        if let Some(slot) = slot.filter(|s| s.volume != volume.min(64)) {
            slot.volume = volume.min(64);
            self.commit_joined(with, before, after);
        }
    }

    // ---------- The cursor ----------

    pub fn move_rows(&mut self, by: i32) {
        let rows = self.rows() as i32;
        let mut row = self.row as i32 + by;
        // Past the end of a pattern is the next position's start, and before the start the last one's end.
        while row >= rows && self.position + 1 < self.module.length {
            row -= rows;
            self.position += 1;
        }
        while row < 0 && self.position > 0 {
            self.position -= 1;
            row += self.rows() as i32;
        }
        self.row = row.clamp(0, self.rows() as i32 - 1) as usize;
    }

    pub fn move_fields(&mut self, by: i32) {
        let fields = Field::shown(&self.caps());
        let channels = self.module.channels() as i32;
        let at = fields.iter().position(|&f| f == self.field).unwrap_or(0) as i32;
        let mut index = at + by;
        let mut channel = self.channel as i32;
        while index >= fields.len() as i32 {
            index -= fields.len() as i32;
            channel += 1;
        }
        while index < 0 {
            index += fields.len() as i32;
            channel -= 1;
        }
        self.channel = channel.rem_euclid(channels) as usize;
        self.field = fields[index as usize];
    }

    /// To the same field of another track.
    pub fn move_channels(&mut self, by: i32) {
        self.channel = (self.channel as i32 + by).rem_euclid(self.module.channels() as i32) as usize;
    }

    pub fn goto(&mut self, position: usize, row: usize, channel: usize, field: Field) {
        self.position = position.min(self.module.length.saturating_sub(1));
        self.row = row.min(self.rows().saturating_sub(1));
        self.channel = channel.min(self.module.channels() - 1);
        self.field = field;
    }

    pub fn octave_range(&self) -> (u8, u8) {
        if self.module.target.is_amiga() { (1, 3) } else { (0, 7) }
    }

    pub fn change_octave(&mut self, by: i32) {
        let (lo, hi) = self.octave_range();
        self.octave = (i32::from(self.octave) + by).clamp(i32::from(lo), i32::from(hi)) as u8;
    }

    // ---------- Entering ----------

    /// The note a piano key makes at the octave, or none if it is out of the target's range.
    pub fn note_for(&self, semitone: u8) -> Option<u8> {
        let (lo, _) = self.octave_range();
        let note = u32::from(self.octave - lo) * 12 + u32::from(semitone) + 1;
        (note <= u32::from(self.caps().max_note)).then_some(note as u8)
    }

    /// A piano key pressed: the note to be heard (and its sample), entered if editing with the cursor on the note.
    pub fn piano(&mut self, semitone: u8) -> Option<(u8, usize)> {
        let note = self.note_for(semitone)?;
        let sample = if self.sample > 0 { self.sample } else { usize::from(self.current().sample) };
        if self.edit_mode && self.field == Field::Note {
            let amiga = self.module.target.is_amiga();
            let chosen = self.sample;
            self.change_step(|s| {
                s.note = note;
                s.period = 0;
                if chosen > 0 {
                    s.sample = chosen as u8;
                }
                let _ = amiga;
            });
            self.advance();
        }
        Some((note, sample))
    }

    /// A note let go of, on the PC.
    pub fn key_off(&mut self) {
        if !self.module.target.is_amiga() && self.edit_mode {
            self.change_step(|s| s.note = KEY_OFF);
            self.advance();
        }
    }

    /// Down by the edit step, as after a note.
    pub fn advance(&mut self) {
        self.move_rows(self.step as i32);
    }

    /// A hexadecimal digit (or, for a PC effect, a letter) typed with the cursor on a digit.
    pub fn type_digit(&mut self, c: char) -> bool {
        if !self.edit_mode {
            return false;
        }
        let pc = !self.module.target.is_amiga();
        let Some(d) = c.to_digit(36) else { return false };
        let hex = d < 16;
        let field = self.field;
        let ok = match field {
            Field::Note => false,
            Field::Effect => hex || pc,
            _ => hex,
        };
        if !ok {
            return false;
        }
        let d = d as u8;
        let max_sample = self.module.slot_count();
        self.change_step(|s| match field {
            Field::SampleHigh => s.sample = ((d << 4) | (s.sample & 15)).min(max_sample as u8),
            Field::SampleLow => s.sample = ((s.sample & 0xF0) | d).min(max_sample as u8),
            Field::VolumeHigh => s.volume = (d << 4) | (s.volume & 15),
            Field::VolumeLow => s.volume = (s.volume & 0xF0) | d,
            Field::Effect => s.effect = d,
            Field::ParamHigh => s.param = (d << 4) | (s.param & 15),
            Field::ParamLow => s.param = (s.param & 0xF0) | d,
            Field::Note => {}
        });
        // Typing across a step goes on to the next field, and down a row from the last.
        if field == Field::ParamLow {
            self.field = Field::Note;
            self.advance();
        } else {
            self.move_fields(1);
        }
        true
    }

    /// Delete: the step under the cursor is cleared.
    pub fn clear_step(&mut self) {
        if self.edit_mode {
            self.change_step(|s| *s = Step::default());
            self.advance();
        }
    }

    /// Insert a blank row in the track, the rest moving down (and the last one lost).
    pub fn insert_row(&mut self) {
        let (row, channel) = (self.row, self.channel);
        let p = self.pattern_number();
        self.change_pattern(p, |pat, channels| {
            for r in (row + 1..pat.rows).rev() {
                pat.steps[r * channels + channel] = pat.steps[(r - 1) * channels + channel];
            }
            pat.steps[row * channels + channel] = Step::default();
        });
    }

    /// Backspace: the row in the track is taken away, the rest moving up.
    pub fn delete_row(&mut self) {
        let (row, channel) = (self.row, self.channel);
        let p = self.pattern_number();
        self.change_pattern(p, |pat, channels| {
            for r in row..pat.rows - 1 {
                pat.steps[r * channels + channel] = pat.steps[(r + 1) * channels + channel];
            }
            let last = pat.rows - 1;
            pat.steps[last * channels + channel] = Step::default();
        });
    }

    // ---------- Blocks ----------

    /// The marked block as (first row, first track, rows, tracks); the cursor's step if nothing is marked.
    pub fn block(&self) -> (usize, usize, usize, usize) {
        let (ar, ac) = self.anchor.unwrap_or((self.row, self.channel));
        (ar.min(self.row), ac.min(self.channel), ar.abs_diff(self.row) + 1, ac.abs_diff(self.channel) + 1)
    }

    pub fn mark(&mut self) {
        self.anchor = Some((self.row, self.channel));
    }

    pub fn unmark(&mut self) {
        self.anchor = None;
    }

    pub fn copy(&mut self) {
        let (r0, c0, rows, chans) = self.block();
        let p = self.pattern_number();
        let mut steps = Vec::new();
        for r in 0..rows {
            for c in 0..chans {
                steps.push(self.module.step(p, r0 + r, c0 + c));
            }
        }
        self.clip = Some(Clip { rows, channels: chans, steps });
    }

    pub fn clear_block(&mut self) {
        let (r0, c0, rows, chans) = self.block();
        let p = self.pattern_number();
        self.change_pattern(p, |pat, channels| {
            for r in r0..(r0 + rows).min(pat.rows) {
                for c in c0..(c0 + chans).min(channels) {
                    pat.steps[r * channels + c] = Step::default();
                }
            }
        });
    }

    pub fn cut(&mut self) {
        self.copy();
        self.clear_block();
    }

    pub fn paste(&mut self) {
        let Some(clip) = self.clip.clone() else { return };
        let (row, channel, p) = (self.row, self.channel, self.pattern_number());
        self.change_pattern(p, |pat, channels| {
            for r in 0..clip.rows {
                for c in 0..clip.channels {
                    if row + r < pat.rows && channel + c < channels {
                        pat.steps[(row + r) * channels + channel + c] = clip.steps[r * clip.channels + c];
                    }
                }
            }
        });
    }

    /// Notes of the block (or the step) up or down by semitones, left where they are if they'd go off the target.
    pub fn transpose(&mut self, by: i32) {
        let (r0, c0, rows, chans) = self.block();
        let max = i32::from(self.caps().max_note);
        let p = self.pattern_number();
        self.change_pattern(p, |pat, channels| {
            for r in r0..(r0 + rows).min(pat.rows) {
                for c in c0..(c0 + chans).min(channels) {
                    let s = &mut pat.steps[r * channels + c];
                    if s.note > 0 && s.note < KEY_OFF {
                        let n = i32::from(s.note) + by;
                        if (1..=max).contains(&n) {
                            s.note = n as u8;
                            s.period = 0;
                        }
                    }
                }
            }
        });
    }

    // ---------- The order and the patterns ----------

    fn change_order(&mut self, f: impl FnOnce(&mut Vec<u8>, &mut usize)) {
        let before = Part::Order(self.module.order.clone(), self.module.length);
        let (mut table, mut length) = (self.module.order.clone(), self.module.length);
        f(&mut table, &mut length);
        if let Part::Order(t, l) = &before
            && (*t != table || *l != length)
        {
            self.commit(before, Part::Order(table, length));
        }
    }

    /// Adds a blank pattern at the end, and makes the position play it.
    pub fn new_pattern(&mut self) {
        let max = if self.module.target.is_amiga() { 127 } else { 255 };
        let n = self.module.patterns.len();
        if n > max {
            return;
        }
        let rows = self.rows();
        let blank = Pattern::new(if self.module.target.is_amiga() { 64 } else { rows }, self.module.channels());
        self.commit(Part::Pattern(n, None), Part::Pattern(n, Some(blank)));
        self.set_pattern_here(n);
    }

    /// Adds a copy of the pattern here, and makes the position play it.
    pub fn clone_pattern(&mut self) {
        let max = if self.module.target.is_amiga() { 127 } else { 255 };
        let n = self.module.patterns.len();
        let Some(copy) = self.module.patterns.get(self.pattern_number()).cloned() else { return };
        if n > max {
            return;
        }
        self.commit(Part::Pattern(n, None), Part::Pattern(n, Some(copy)));
        self.set_pattern_here(n);
    }

    fn set_pattern_here(&mut self, n: usize) {
        let at = self.position;
        self.change_order(|t, _| {
            if let Some(slot) = t.get_mut(at) {
                *slot = n as u8;
            }
        });
    }

    /// The pattern number at the position, changed by a step; patterns up to it are made as needed.
    pub fn step_pattern_number(&mut self, by: i32) {
        let max = if self.module.target.is_amiga() { 127 } else { 255 };
        let n = (self.pattern_number() as i32 + by).clamp(0, max) as usize;
        while self.module.patterns.len() <= n {
            let at = self.module.patterns.len();
            let blank = Pattern::new(64, self.module.channels());
            self.commit(Part::Pattern(at, None), Part::Pattern(at, Some(blank)));
        }
        self.set_pattern_here(n);
    }

    /// A position put in before this one, playing the same pattern.
    pub fn insert_position(&mut self) {
        let at = self.position;
        let limit = if self.module.target.is_amiga() { 128 } else { 256 };
        self.change_order(|t, l| {
            if *l < limit {
                t.insert(at, t[at]);
                t.truncate(limit);
                *l += 1;
            }
        });
        self.position = at + 1;
    }

    pub fn delete_position(&mut self) {
        let at = self.position;
        let limit = self.module.order.len();
        self.change_order(|t, l| {
            if *l > 1 {
                t.remove(at);
                t.push(0);
                t.truncate(limit);
                *l -= 1;
            }
        });
        self.fit_cursor();
    }

    /// How many positions the song plays.
    pub fn set_length(&mut self, length: usize) {
        self.change_order(|_, l| *l = length);
    }

    pub fn set_pattern_rows(&mut self, rows: usize) {
        if self.module.target.is_amiga() {
            return;
        }
        let rows = rows.clamp(1, 256);
        let p = self.pattern_number();
        self.change_pattern(p, |pat, channels| {
            pat.steps.resize(rows * channels, Step::default());
            pat.rows = rows;
        });
    }

    // ---------- Samples and the song ----------

    pub fn select_sample(&mut self, by: i32) {
        self.sample = (self.sample as i32 + by).clamp(1, self.module.slot_count().max(1) as i32) as usize;
    }

    fn sample_part(&self, n: usize) -> Option<Part> {
        if self.module.target.is_amiga() { self.module.slots.get(n.checked_sub(1)?).map(|s| Part::Slot(n, Box::new(s.clone()))) } else { self.module.instruments.get(n.checked_sub(1)?).map(|i| Part::Instr(n, Box::new(i.clone()))) }
    }

    /// Changes the selected sample as one undo step.
    pub fn change_sample(&mut self, f: impl FnOnce(&mut Module, usize)) {
        let n = self.sample;
        let Some(before) = self.sample_part(n) else { return };
        let mut scratch = self.module.clone_for_sample(n);
        f(&mut scratch, n);
        let Some(after) = scratch.sample_part_of(n) else { return };
        let same = match (&before, &after) {
            (Part::Slot(_, a), Part::Slot(_, b)) => a == b,
            (Part::Instr(_, a), Part::Instr(_, b)) => a == b,
            _ => true,
        };
        if !same {
            self.commit(before, after);
        }
    }

    pub fn set_volume(&mut self, volume: u8) {
        self.change_sample(|m, n| {
            if let Some(s) = m.slot_mut(n) {
                s.volume = volume.min(64);
            }
        });
    }

    pub fn set_finetune(&mut self, finetune: i32) {
        let amiga = self.module.target.is_amiga();
        self.change_sample(|m, n| {
            if let Some(s) = m.slot_mut(n) {
                s.finetune = if amiga { finetune.clamp(-8, 7) as i8 } else { finetune.clamp(-128, 127) as i8 };
            }
        });
    }

    pub fn set_sample_loop(&mut self, start: usize, len: usize) {
        let amiga = self.module.target.is_amiga();
        self.change_sample(|m, n| {
            if let Some(s) = m.slot_mut(n) {
                s.set_loop(amiga, start, len);
            }
        });
    }

    pub fn set_sample_name(&mut self, text: &str) {
        self.change_sample(|m, n| m.set_slot_name(n, text));
    }

    /// Puts a sample in the selected slot.
    pub fn load_sample(&mut self, slot: Slot) {
        self.change_sample(|m, n| m.put_slot(n, slot));
    }

    pub fn clear_sample(&mut self) {
        let amiga = self.module.target.is_amiga();
        self.change_sample(|m, n| {
            if amiga {
                m.put_slot(n, Slot { loop_len: 2, ..Slot::empty() });
            } else if let Some(i) = n.checked_sub(1).and_then(|i| m.instruments.get_mut(i)) {
                *i = Instr::empty();
            }
        });
    }

    pub fn set_title(&mut self, text: &str) {
        let before = self.module.head();
        let mut after = before.clone();
        let mut m = self.module.clone_for_sample(0);
        m.set_title(text);
        after.title = m.title;
        if before != after {
            self.commit(Part::Head(before), Part::Head(after));
        }
    }

    pub fn set_speed(&mut self, speed: i32) {
        if self.module.target.is_amiga() {
            return;
        }
        let before = self.module.head();
        let after = Head { speed: speed.clamp(1, 31) as u8, ..before.clone() };
        if before != after {
            self.commit(Part::Head(before), Part::Head(after));
        }
    }

    /// How the tracks are on an AAA Amiga's channels.
    pub fn set_aaa(&mut self, setup: &super::aaa::Setup) {
        let before = self.module.head();
        if before.aaa.as_ref().is_some_and(|have| have != setup) {
            let after = Head { aaa: Some(setup.clone()), ..before.clone() };
            self.commit(Part::Head(before), Part::Head(after));
        }
    }

    /// How many of a sample a second are played for the middle note.
    pub fn set_sample_rate(&mut self, sample: usize, rate: u32) {
        let chosen = std::mem::replace(&mut self.sample, sample);
        self.change_sample(|m, n| {
            if let Some(slot) = m.slot_mut(n).filter(|slot| slot.rate() != rate) {
                slot.set_rate(rate);
            }
        });
        self.sample = chosen;
    }

    /// The steps an instrument goes through as a note plays, in a song for the AAA Amiga.
    pub fn set_program(&mut self, instrument: usize, program: &[super::program::Do]) {
        let chosen = std::mem::replace(&mut self.sample, instrument);
        self.change_sample(|m, n| {
            if let Some(instrument) = n.checked_sub(1).and_then(|n| m.instruments.get_mut(n)) {
                instrument.program = program.to_vec();
            }
        });
        self.sample = chosen;
    }

    pub fn set_tempo(&mut self, tempo: i32) {
        if self.module.target.is_amiga() {
            return;
        }
        let before = self.module.head();
        let after = Head { tempo: tempo.clamp(32, 255) as u8, ..before.clone() };
        if before != after {
            self.commit(Part::Head(before), Part::Head(after));
        }
    }
}

impl Module {
    /// A copy with only the one sample's data, so changing it costs the sample and not the whole song.
    fn clone_for_sample(&self, n: usize) -> Module {
        let mut m = self.clone_light();
        if n > 0 {
            if self.target.is_amiga() {
                if let Some(s) = self.slots.get(n - 1) {
                    m.slots[n - 1] = s.clone();
                }
            } else if let Some(i) = self.instruments.get(n - 1) {
                m.instruments[n - 1] = i.clone();
            }
        }
        m
    }

    /// A copy without patterns, sample data or the order's tail.
    fn clone_light(&self) -> Module {
        Module {
            patterns: Vec::new(),
            slots: self.slots.iter().map(|s| Slot { data: Vec::new(), ..s.clone() }).collect(),
            instruments: self.instruments.iter().map(|i| Instr { header: i.header.clone(), program: i.program.clone(), samples: i.samples.iter().map(|s| Slot { data: Vec::new(), ..s.clone() }).collect() }).collect(),
            trailer: Vec::new(),
            ..self.clone_shell()
        }
    }

    /// A copy without its patterns.
    pub(super) fn clone_with_samples(&self) -> Module {
        Module { slots: self.slots.clone(), instruments: self.instruments.clone(), ..self.clone_shell() }
    }

    fn clone_shell(&self) -> Module {
        Module { target: self.target, title: self.title.clone(), tracker: self.tracker.clone(), tag: self.tag, aaa: self.aaa.clone(), order: self.order.clone(), length: self.length, restart: self.restart, patterns: Vec::new(), slots: Vec::new(), instruments: Vec::new(), speed: self.speed, tempo: self.tempo, flags: self.flags, version: self.version, trailer: Vec::new() }
    }

    fn sample_part_of(&self, n: usize) -> Option<Part> {
        if self.target.is_amiga() { self.slots.get(n.checked_sub(1)?).map(|s| Part::Slot(n, Box::new(s.clone()))) } else { self.instruments.get(n.checked_sub(1)?).map(|i| Part::Instr(n, Box::new(i.clone()))) }
    }
}
