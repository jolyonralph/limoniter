//! What editing does to a chip song: the cursor, the piano, the digits, rows, patterns, the order list and the
//! instruments' tables. Each change keeps the song as it was for undo (a song is small, so it is kept whole).

use super::{Cell, ChipSong, Envelope, Instrument, MAX_INSTRUMENTS, MAX_NOTE, MAX_ORDER, MAX_PATTERNS, MAX_ROWS, NOTE_OFF, Pattern, TABLE_LEN, TableKind};

/// What the cursor is on within a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CField {
    Note,
    InstrumentHigh,
    InstrumentLow,
    Volume,
    Effect,
    ParamHigh,
    ParamLow,
}

impl CField {
    pub const ALL: [CField; 7] = [CField::Note, CField::InstrumentHigh, CField::InstrumentLow, CField::Volume, CField::Effect, CField::ParamHigh, CField::ParamLow];

    /// Characters from the cell's left edge, and how many it covers.
    pub fn chars(self) -> (i32, i32) {
        match self {
            CField::Note => (0, 3),
            CField::InstrumentHigh => (4, 1),
            CField::InstrumentLow => (5, 1),
            CField::Volume => (7, 1),
            CField::Effect => (9, 1),
            CField::ParamHigh => (10, 1),
            CField::ParamLow => (11, 1),
        }
    }
}

/// Characters a track takes on the screen: `C-4 01 F 0A0 ` plus a gap.
pub const TRACK_CHARS: i32 = 13;

pub struct ChipEditor {
    pub song: ChipSong,
    pub position: usize,
    pub row: usize,
    pub track: usize,
    pub field: CField,
    pub octave: u8,
    /// The instrument entered with a note, and shown in the instrument editor (1 to 31).
    pub instrument: usize,
    pub step: usize,
    pub edit_mode: bool,
    pub muted: Vec<bool>,
    pub clip: Option<Cell>,
    /// The instrument editor's table, and the step the cursor is on.
    pub table: TableKind,
    pub table_at: usize,
    pub revision: u64,
    saved: u64,
    /// A stroke of drawing is going on: its changes are one undo step.
    stroke: bool,
    /// The undo step that more of the same belongs to, and how deep the list was with it: a chord's notes.
    joined: Option<(u64, usize)>,
    undo: Vec<ChipSong>,
    redo: Vec<ChipSong>,
}

impl ChipEditor {
    pub fn new(song: ChipSong) -> ChipEditor {
        let tracks = song.tracks();
        ChipEditor { song, position: 0, row: 0, track: 0, field: CField::Note, octave: 3, instrument: 1, step: 1, edit_mode: true, muted: vec![false; tracks], clip: None, table: TableKind::Volume, table_at: 0, revision: 0, saved: 0, stroke: false, joined: None, undo: Vec::new(), redo: Vec::new() }
    }

    pub fn is_modified(&self) -> bool {
        self.revision != self.saved
    }

    pub fn mark_saved(&mut self) {
        self.saved = self.revision;
    }

    pub fn pattern_number(&self) -> usize {
        self.song.pattern_at(self.position)
    }

    pub fn rows(&self) -> usize {
        self.song.patterns.get(self.pattern_number()).map_or(1, |p| p.rows)
    }

    /// Keeps the song as it is, before a change.
    fn change(&mut self) {
        if self.stroke {
            self.revision += 1;
            return;
        }
        self.undo.push(self.song.clone());
        if self.undo.len() > 200 {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.revision += 1;
    }

    /// Starts a stroke (dragging over a table): everything until `end_stroke` is undone as one.
    pub fn begin_stroke(&mut self) {
        self.change();
        self.stroke = true;
    }

    pub fn end_stroke(&mut self) {
        self.stroke = false;
    }

    /// Writes in a cell wherever it is, for a MIDI keyboard. What's written with one number is undone together.
    pub fn write(&mut self, (pattern, row, track): (usize, usize, usize), with: u64, f: impl FnOnce(&mut Cell)) {
        let mut cell = self.song.cell(pattern, row, track);
        let before = cell;
        f(&mut cell);
        if cell == before || self.song.cell_mut(pattern, row, track).is_none() {
            return;
        }
        if self.joined == Some((with, self.undo.len())) {
            self.redo.clear();
            self.revision += 1;
        } else {
            self.change();
            self.joined = Some((with, self.undo.len()));
        }
        if let Some(c) = self.song.cell_mut(pattern, row, track) {
            *c = cell;
        }
    }

    pub fn undo(&mut self) -> bool {
        self.joined = None;
        let Some(s) = self.undo.pop() else { return false };
        self.redo.push(std::mem::replace(&mut self.song, s));
        self.revision += 1;
        self.fit();
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(s) = self.redo.pop() else { return false };
        self.undo.push(std::mem::replace(&mut self.song, s));
        self.revision += 1;
        self.fit();
        true
    }

    /// The cursor back inside the song.
    fn fit(&mut self) {
        self.position = self.position.min(self.song.order.len() - 1);
        self.row = self.row.min(self.rows() - 1);
        self.instrument = self.instrument.clamp(1, self.song.instruments.len().max(1));
    }

    // ---------- The cursor ----------

    pub fn goto(&mut self, position: usize, row: usize, track: usize, field: CField) {
        self.position = position.min(self.song.order.len() - 1);
        self.row = row.min(self.rows() - 1);
        self.track = track.min(self.song.tracks() - 1);
        self.field = field;
    }

    pub fn move_rows(&mut self, by: i32) {
        let rows = self.rows() as i32;
        let r = self.row as i32 + by;
        if r < 0 {
            if self.position > 0 {
                self.position -= 1;
                self.row = (self.rows() as i32 + r).max(0) as usize;
            } else {
                self.row = 0;
            }
        } else if r >= rows {
            if self.position + 1 < self.song.order.len() {
                self.position += 1;
                self.row = ((r - rows) as usize).min(self.rows() - 1);
            } else {
                self.row = rows as usize - 1;
            }
        } else {
            self.row = r as usize;
        }
    }

    pub fn move_tracks(&mut self, by: i32) {
        self.track = (self.track as i32 + by).rem_euclid(self.song.tracks() as i32) as usize;
        self.field = CField::Note;
    }

    pub fn move_fields(&mut self, by: i32) {
        let at = CField::ALL.iter().position(|&f| f == self.field).unwrap_or(0) as i32 + by;
        if at < 0 {
            self.move_tracks(-1);
            self.field = CField::ParamLow;
        } else if at >= CField::ALL.len() as i32 {
            self.move_tracks(1);
        } else {
            self.field = CField::ALL[at as usize];
        }
    }

    pub fn change_octave(&mut self, by: i32) {
        self.octave = (i32::from(self.octave) + by).clamp(0, 7) as u8;
    }

    /// Down by the edit step, as after a note.
    pub fn advance(&mut self) {
        self.move_rows(self.step as i32);
    }

    // ---------- Entering ----------

    /// Edits the cell under the cursor.
    fn edit_cell(&mut self, f: impl FnOnce(&mut Cell)) {
        self.change();
        let (p, r, t) = (self.pattern_number(), self.row, self.track);
        if let Some(c) = self.song.cell_mut(p, r, t) {
            f(c);
        }
    }

    /// A piano key: the note it plays and the instrument, written when editing. `None` when not on the note.
    pub fn piano(&mut self, semitone: u8) -> Option<(u8, u8)> {
        let note = (u16::from(self.octave) * 12 + u16::from(semitone) + 1).min(u16::from(MAX_NOTE)) as u8;
        let instrument = self.instrument as u8;
        if self.edit_mode {
            self.edit_cell(|c| {
                c.note = note;
                c.instrument = instrument;
            });
            self.advance();
        }
        Some((note, instrument))
    }

    /// A hex digit (or `-`) typed in the field under the cursor.
    pub fn type_digit(&mut self, ch: char) {
        if !self.edit_mode {
            return;
        }
        let Some(d) = ch.to_digit(16) else { return };
        let d = d as u8;
        let max_instruments = MAX_INSTRUMENTS as u8;
        match self.field {
            CField::Note => return,
            CField::InstrumentHigh => self.edit_cell(|c| c.instrument = (d.min(1) << 4 | c.instrument & 15).min(max_instruments)),
            CField::InstrumentLow => self.edit_cell(|c| c.instrument = (c.instrument & 0x10 | d).min(max_instruments)),
            CField::Volume => self.edit_cell(|c| c.volume = d + 1),
            CField::Effect => self.edit_cell(|c| c.effect = d),
            CField::ParamHigh => self.edit_cell(|c| c.param = d << 4 | c.param & 15),
            CField::ParamLow => self.edit_cell(|c| c.param = c.param & 0xF0 | d),
        }
        // On through the cell's fields; after the last digit, down a row to the effect again.
        if self.field == CField::ParamLow {
            self.advance();
            self.field = CField::Effect;
        } else {
            self.move_fields(1);
        }
    }

    pub fn key_off(&mut self) {
        if self.edit_mode {
            self.edit_cell(|c| c.note = NOTE_OFF);
            self.advance();
        }
    }

    pub fn clear_cell(&mut self) {
        let field = self.field;
        self.edit_cell(|c| match field {
            CField::Note => c.note = 0,
            CField::InstrumentHigh | CField::InstrumentLow => c.instrument = 0,
            CField::Volume => c.volume = 0,
            _ => (c.effect, c.param) = (0, 0),
        });
        self.advance();
    }

    pub fn copy(&mut self) {
        self.clip = Some(self.song.cell(self.pattern_number(), self.row, self.track));
    }

    pub fn cut(&mut self) {
        self.copy();
        self.edit_cell(|c| *c = Cell::default());
    }

    pub fn paste(&mut self) {
        if let Some(clip) = self.clip {
            self.edit_cell(|c| *c = clip);
            self.advance();
        }
    }

    /// Moves the notes of the cell under the cursor by `by` semitones.
    pub fn transpose(&mut self, by: i32) {
        self.edit_cell(|c| {
            if c.note > 0 && c.note <= MAX_NOTE {
                c.note = (i32::from(c.note) + by).clamp(1, i32::from(MAX_NOTE)) as u8;
            }
        });
    }

    /// A row opened at the cursor (every track moves down; the last row falls off) or closed.
    pub fn insert_row(&mut self) {
        self.shift_rows(true);
    }

    pub fn delete_row(&mut self) {
        self.shift_rows(false);
    }

    fn shift_rows(&mut self, open: bool) {
        self.change();
        let (p, tracks, row) = (self.pattern_number(), self.song.tracks(), self.row);
        let Some(pat) = self.song.patterns.get_mut(p) else { return };
        let rows = pat.rows;
        if open {
            pat.cells.drain((rows - 1) * tracks..);
            pat.cells.splice(row * tracks..row * tracks, vec![Cell::default(); tracks]);
        } else {
            pat.cells.drain(row * tracks..(row + 1) * tracks);
            pat.cells.extend(vec![Cell::default(); tracks]);
        }
    }

    // ---------- Patterns and the order list ----------

    pub fn set_pattern_rows(&mut self, rows: usize) {
        let rows = rows.clamp(1, MAX_ROWS);
        if rows == self.rows() {
            return;
        }
        self.change();
        let (p, tracks) = (self.pattern_number(), self.song.tracks());
        if let Some(pat) = self.song.patterns.get_mut(p) {
            pat.cells.resize(rows * tracks, Cell::default());
            pat.rows = rows;
        }
        self.fit();
    }

    /// The pattern number at this position moved up or down.
    pub fn step_pattern_number(&mut self, by: i32) {
        let n = self.song.patterns.len() as i32;
        let now = i32::from(self.song.order[self.position]);
        let to = (now + by).clamp(0, n - 1) as u8;
        if to != self.song.order[self.position] {
            self.change();
            self.song.order[self.position] = to;
            self.fit();
        }
    }

    pub fn new_pattern(&mut self) {
        if self.song.patterns.len() >= MAX_PATTERNS {
            return;
        }
        self.change();
        let rows = self.rows();
        self.song.patterns.push(Pattern::new(rows, self.song.tracks()));
        self.song.order[self.position] = (self.song.patterns.len() - 1) as u8;
        self.fit();
    }

    pub fn clone_pattern(&mut self) {
        if self.song.patterns.len() >= MAX_PATTERNS {
            return;
        }
        self.change();
        let copy = self.song.patterns[self.pattern_number()].clone();
        self.song.patterns.push(copy);
        self.song.order[self.position] = (self.song.patterns.len() - 1) as u8;
    }

    pub fn insert_position(&mut self) {
        if self.song.order.len() >= MAX_ORDER {
            return;
        }
        self.change();
        let p = self.song.order[self.position];
        self.song.order.insert(self.position + 1, p);
        if self.song.restart > self.position {
            self.song.restart += 1;
        }
    }

    pub fn delete_position(&mut self) {
        if self.song.order.len() <= 1 {
            return;
        }
        self.change();
        self.song.order.remove(self.position);
        if self.song.restart > self.position || self.song.restart >= self.song.order.len() {
            self.song.restart = self.song.restart.saturating_sub(1);
        }
        self.fit();
    }

    pub fn set_restart(&mut self, position: usize) {
        self.change();
        self.song.restart = position.min(self.song.order.len() - 1);
    }

    pub fn set_speed(&mut self, speed: i32) {
        self.change();
        self.song.speed = speed.clamp(1, 31) as u8;
    }

    pub fn set_title(&mut self, title: &str) {
        self.change();
        let mut end = title.len().min(32);
        while !title.is_char_boundary(end) {
            end -= 1;
        }
        self.song.title = title[..end].to_string();
    }

    // ---------- Instruments ----------

    pub fn select_instrument(&mut self, by: i32) {
        self.instrument = (self.instrument as i32 + by).clamp(1, self.song.instruments.len().max(1) as i32) as usize;
        self.table_at = 0;
    }

    pub fn current_instrument(&self) -> Option<&Instrument> {
        self.song.instruments.get(self.instrument - 1)
    }

    fn edit_instrument(&mut self, f: impl FnOnce(&mut Instrument)) {
        if self.instrument == 0 || self.instrument > self.song.instruments.len() {
            return;
        }
        self.change();
        f(&mut self.song.instruments[self.instrument - 1]);
    }

    pub fn add_instrument(&mut self) {
        if self.song.instruments.len() >= MAX_INSTRUMENTS {
            return;
        }
        self.change();
        self.song.instruments.push(Instrument::new("New"));
        self.instrument = self.song.instruments.len();
    }

    pub fn set_instrument_name(&mut self, name: &str) {
        let name: String = name.chars().take(22).collect();
        self.edit_instrument(|i| i.name = name);
    }

    /// One bar of a table drawn: step `index` takes `value` (the table grows to hold it).
    pub fn set_table_step(&mut self, kind: TableKind, index: usize, value: i16) {
        if index >= TABLE_LEN {
            return;
        }
        self.edit_instrument(|i| i.table_mut(kind).set(index, value, kind));
    }

    pub fn set_table_loop(&mut self, kind: TableKind, start: usize, end: usize) {
        self.edit_instrument(|i| i.table_mut(kind).set_loop(start, end));
    }

    pub fn set_table_len(&mut self, kind: TableKind, len: usize) {
        self.edit_instrument(|i| {
            let t = i.table_mut(kind);
            if len < t.values.len() {
                t.truncate(len);
            } else {
                let fill = t.values.last().copied().unwrap_or(0);
                t.values.resize(len.min(TABLE_LEN), fill);
            }
        });
    }

    pub fn set_envelope(&mut self, envelope: Envelope) {
        self.edit_instrument(|i| i.envelope = Envelope { shape: envelope.shape & 15, ..envelope });
    }
}
