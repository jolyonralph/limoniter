//! Vim's way of editing, as a keymap you can choose: normal, insert and visual modes, motions, operators with
//! motions and text objects, counts, registers, repeating with a dot, searching, and the everyday `:` commands.
//!
//! This is only the logic. It reads the text through `Text` and answers each key with a list of `Effect`s (put this
//! text there, move the cursor here); `vim_host` applies them to the real editor, and the tests apply them to a
//! list of lines. In insert mode the editor does the typing itself and `observe` only keeps what was typed, so that
//! a count (`3ix`) and the dot can type it again.
//!
//! Places are a line and a character along it, as in `text_objects`.

use crate::i18n::{tf, tr};
use crate::text_objects::{self, Object};
use regex::Regex;
use std::collections::HashMap;
use std::sync::Arc;

pub type Place = (usize, usize);

/// The text being edited, one line at a time, without line endings.
pub trait Text {
    fn line_count(&self) -> usize;
    fn line(&self, index: usize) -> String;
}

impl Text for Vec<String> {
    fn line_count(&self) -> usize {
        self.len()
    }
    fn line(&self, index: usize) -> String {
        self.get(index).cloned().unwrap_or_default()
    }
}

/// One key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    Char(char),
    Ctrl(char),
    Esc,
    Enter,
    Backspace,
    Left,
    Right,
    Up,
    Down,
}

/// What the editor is to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Put text in place of what lies between two places.
    Replace { from: Place, to: Place, text: String },
    /// The cursor goes here, with nothing selected.
    Caret(Place),
    /// Select from the first place to the second (the cursor is at the second).
    Select { from: Place, to: Place },
    Undo,
    Redo,
    /// Everything between these two comes off in one Undo.
    GroupBegin,
    GroupEnd,
    /// Type these keys again (the dot).
    Replay(Vec<Input>),
    Write,
    Quit { force: bool },
    WriteQuit,
    Edit(String),
    Message(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Normal,
    Insert,
    Visual,
    VisualLine,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Delete,
    Change,
    Yank,
    ShiftRight,
    ShiftLeft,
    Upper,
    Lower,
    Toggle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Motion {
    Left,
    Right,
    Down,
    Up,
    WordForward(bool),
    WordBack(bool),
    WordEnd(bool),
    WordEndBack(bool),
    LineStart,
    LineEnd,
    FirstNonBlank,
    Top,
    Bottom,
    Find(char, char),
    FindAgain(bool),
    Percent,
    ParagraphForward,
    ParagraphBack,
    SearchNext(bool),
    SearchWord(bool),
    /// `_`: the first non-blank of a line, count - 1 lines down.
    Underscore,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Motion(Motion),
    /// The operator typed twice (`dd`): the lines.
    Lines,
    Object { inner: bool, ch: char },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Simple {
    Insert,
    Append,
    InsertAtStart,
    AppendAtEnd,
    OpenBelow,
    OpenAbove,
    CutChar,
    CutBack,
    Substitute,
    SubstituteLine,
    ChangeToEnd,
    DeleteToEnd,
    YankLine,
    PasteAfter,
    PasteBefore,
    Undo,
    Redo,
    Join,
    ToggleChar,
    Replace(char),
    Visual,
    VisualLine,
    Dot,
    Prompt(char),
    WriteQuit,
    Quit,
    /// In visual mode: the other end of the selection.
    OtherEnd,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Motion(Motion),
    Op { op: Op, count2: Option<usize>, target: Target },
    Simple(Simple),
    /// In visual mode, a text object extends the selection.
    Object { inner: bool, ch: char },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Cmd {
    reg: Option<char>,
    count: Option<usize>,
    kind: Kind,
}

enum Parse<T> {
    More,
    Bad,
    Done(T),
}

#[derive(Clone, Debug)]
struct Reg {
    text: String,
    linewise: bool,
}

/// How far an operator reaches.
struct Span {
    from: Place,
    to: Place,
    linewise: bool,
}

/// Where a motion goes, and whether the place it lands on is part of what an operator takes.
struct Moved {
    to: Place,
    inclusive: bool,
    linewise: bool,
}

struct InsertState {
    count: usize,
    typed: String,
    /// Only the keys typed are known; moving about in insert mode makes them unreliable.
    broken: bool,
}

pub struct Vim {
    mode: Mode,
    cmd: Vec<Input>,
    prompt: Option<(char, String)>,
    regs: HashMap<char, Reg>,
    last_find: Option<(char, char)>,
    last_search: Option<(String, bool)>,
    want_col: Option<usize>,
    anchor: Place,
    cursor: Place,
    last_visual: Option<(usize, usize)>,
    insert: Option<InsertState>,
    /// The keys of the last change, for the dot, and the ones being collected for the next.
    dot: Option<Vec<Input>>,
    record: Vec<Input>,
    recording: bool,
    pub replaying: bool,
    pub shift_width: usize,
}

impl Default for Vim {
    fn default() -> Self {
        Vim {
            mode: Mode::Normal,
            cmd: Vec::new(),
            prompt: None,
            regs: HashMap::new(),
            last_find: None,
            last_search: None,
            want_col: None,
            anchor: (0, 0),
            cursor: (0, 0),
            last_visual: None,
            insert: None,
            dot: None,
            record: Vec::new(),
            recording: false,
            replaying: false,
            shift_width: 4,
        }
    }
}

// ---------- Characters and places ----------

fn class(c: char, big: bool) -> u8 {
    if c.is_whitespace() {
        0
    } else if big || c.is_alphanumeric() || c == '_' {
        1
    } else {
        2
    }
}

fn first_non_blank(text: &[char]) -> usize {
    text.iter().position(|c| !c.is_whitespace()).unwrap_or(text.len().saturating_sub(1)).min(text.len())
}

fn string_of(chars: &[char]) -> String {
    chars.iter().collect()
}

fn toggled(c: char) -> String {
    if c.is_lowercase() { c.to_uppercase().collect() } else { c.to_lowercase().collect() }
}

fn bracket_pair(ch: char) -> Option<(char, char)> {
    match ch {
        '(' | ')' | 'b' => Some(('(', ')')),
        '[' | ']' => Some(('[', ']')),
        '{' | '}' | 'B' => Some(('{', '}')),
        '<' | '>' => Some(('<', '>')),
        _ => None,
    }
}

impl Vim {
    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// The register's text, for a test or a status line.
    #[cfg(test)]
    pub fn register(&self, name: char) -> Option<(String, bool)> {
        self.regs.get(&name).map(|reg| (reg.text.clone(), reg.linewise))
    }

    /// What the status bar says: the mode, then what has been typed of a command or of a `:` or `/` line.
    pub fn status(&self) -> String {
        if let Some((lead, text)) = &self.prompt {
            return format!("{lead}{text}");
        }
        let mode = match self.mode {
            Mode::Normal => tr("-- NORMAL --"),
            Mode::Insert => tr("-- INSERT --"),
            Mode::Visual => tr("-- VISUAL --"),
            Mode::VisualLine => tr("-- VISUAL LINE --"),
        };
        let pending: String = self
            .cmd
            .iter()
            .map(|input| match input {
                Input::Char(c) => c.to_string(),
                Input::Ctrl(c) => format!("^{}", c.to_ascii_uppercase()),
                _ => String::new(),
            })
            .collect();
        if pending.is_empty() { mode.to_string() } else { format!("{mode}  {pending}") }
    }

    /// Back to normal mode with nothing half typed, whatever it was doing.
    pub fn back_to_normal(&mut self) {
        self.mode = Mode::Normal;
        self.cmd.clear();
        self.prompt = None;
        self.insert = None;
        self.recording = false;
        self.record.clear();
    }

    /// In insert mode: a key the editor typed, so that a count and the dot can type it again.
    pub fn observe(&mut self, input: Input) {
        if self.mode != Mode::Insert {
            return;
        }
        if self.recording {
            self.record.push(input);
        }
        let Some(state) = &mut self.insert else { return };
        match input {
            Input::Char(c) => state.typed.push(c),
            Input::Enter => state.typed.push('\n'),
            Input::Backspace => {
                if state.typed.pop().is_none() {
                    state.broken = true;
                }
            }
            _ => state.broken = true,
        }
    }

    // ---------- The text ----------

    fn chars(t: &dyn Text, line: usize) -> Vec<char> {
        t.line(line).chars().collect()
    }

    fn len(t: &dyn Text, line: usize) -> usize {
        t.line(line).chars().count()
    }

    fn last_line(t: &dyn Text) -> usize {
        t.line_count().saturating_sub(1)
    }

    /// The next place, going through the line endings: a line's end is a place of its own.
    fn next(t: &dyn Text, p: Place) -> Option<Place> {
        if p.1 < Self::len(t, p.0) {
            Some((p.0, p.1 + 1))
        } else if p.0 < Self::last_line(t) {
            Some((p.0 + 1, 0))
        } else {
            None
        }
    }

    fn prev(t: &dyn Text, p: Place) -> Option<Place> {
        if p.1 > 0 {
            Some((p.0, p.1 - 1))
        } else if p.0 > 0 {
            Some((p.0 - 1, Self::len(t, p.0 - 1)))
        } else {
            None
        }
    }

    /// The kind of character at a place; a line's end counts as a blank.
    fn class_at(t: &dyn Text, p: Place, big: bool) -> u8 {
        Self::chars(t, p.0).get(p.1).map_or(0, |c| class(*c, big))
    }

    fn is_empty_line(t: &dyn Text, p: Place) -> bool {
        p.1 == 0 && Self::len(t, p.0) == 0
    }

    fn text_between(t: &dyn Text, from: Place, to: Place) -> String {
        if from >= to {
            return String::new();
        }
        let mut out = String::new();
        for line in from.0..=to.0.min(Self::last_line(t)) {
            let chars = Self::chars(t, line);
            let a = if line == from.0 { from.1.min(chars.len()) } else { 0 };
            let b = if line == to.0 { to.1.min(chars.len()) } else { chars.len() };
            out.extend(&chars[a..b.max(a)]);
            if line != to.0 {
                out.push('\n');
            }
        }
        out
    }

    fn lines_text(t: &dyn Text, top: usize, bottom: usize) -> String {
        (top..=bottom.min(Self::last_line(t))).map(|line| t.line(line) + "\n").collect()
    }

    /// Where the cursor may rest in normal mode: on a character, not after the last.
    fn clamp(t: &dyn Text, p: Place) -> Place {
        let line = p.0.min(Self::last_line(t));
        (line, p.1.min(Self::len(t, line).saturating_sub(1)))
    }

    // ---------- Keys ----------

    /// One key. `caret` is where the editor's cursor is.
    pub fn press(&mut self, t: &dyn Text, caret: Place, input: Input) -> Vec<Effect> {
        let mut out = Vec::new();
        if self.mode == Mode::Insert {
            if input == Input::Esc || input == Input::Ctrl('[') {
                self.leave_insert(caret, &mut out);
            } else {
                self.observe(input);
            }
            return out;
        }
        if self.prompt.is_some() {
            self.prompt_key(t, caret, input, &mut out);
            return out;
        }
        if matches!(input, Input::Esc | Input::Ctrl('[')) {
            self.cmd.clear();
            self.record.clear();
            if self.mode != Mode::Normal {
                self.mode = Mode::Normal;
                out.push(Effect::Caret(Self::clamp(t, self.cursor)));
            }
            return out;
        }
        if self.cmd.is_empty() {
            self.record.clear();
        }
        self.cmd.push(input);
        self.record.push(input);
        let visual = self.mode != Mode::Normal;
        match Self::parse(&self.cmd, visual) {
            Parse::More => {}
            Parse::Bad => {
                self.cmd.clear();
                self.record.clear();
            }
            Parse::Done(cmd) => {
                self.cmd.clear();
                let at = if visual { self.cursor } else { caret };
                let before = out.len();
                let changed = self.run(t, at, cmd, &mut out);
                self.wrap_group(&mut out, before);
                if changed && !visual && !self.replaying {
                    if self.mode == Mode::Insert {
                        self.recording = true;
                    } else {
                        self.dot = Some(std::mem::take(&mut self.record));
                    }
                }
                if self.mode != Mode::Insert {
                    self.record.clear();
                }
            }
        }
        out
    }

    /// Edits that make up one command come off in one Undo; so does a whole insert, which is wrapped at Esc.
    fn wrap_group(&mut self, out: &mut Vec<Effect>, from: usize) {
        let edits = out[from..].iter().filter(|e| matches!(e, Effect::Replace { .. })).count();
        if self.mode == Mode::Insert {
            out.insert(from, Effect::GroupBegin);
        } else if edits > 1 {
            out.insert(from, Effect::GroupBegin);
            out.push(Effect::GroupEnd);
        }
    }

    fn leave_insert(&mut self, caret: Place, out: &mut Vec<Effect>) {
        let state = self.insert.take().unwrap_or(InsertState { count: 1, typed: String::new(), broken: true });
        let mut at = caret;
        if state.count > 1 && !state.broken && !state.typed.is_empty() {
            let more = state.typed.repeat(state.count - 1);
            out.push(Effect::Replace { from: caret, to: caret, text: more.clone() });
            let rows: Vec<&str> = more.split('\n').collect();
            at = if rows.len() == 1 { (caret.0, caret.1 + more.chars().count()) } else { (caret.0 + rows.len() - 1, rows[rows.len() - 1].chars().count()) };
        }
        self.mode = Mode::Normal;
        out.push(Effect::GroupEnd);
        out.push(Effect::Caret((at.0, at.1.saturating_sub(1))));
        if self.recording {
            self.record.push(Input::Esc);
            if !self.replaying && !state.broken {
                self.dot = Some(std::mem::take(&mut self.record));
            }
        }
        self.recording = false;
        self.record.clear();
    }

    fn enter_insert(&mut self, count: usize) {
        self.mode = Mode::Insert;
        self.insert = Some(InsertState { count, typed: String::new(), broken: false });
    }

    // ---------- Parsing ----------

    fn parse(cmd: &[Input], visual: bool) -> Parse<Cmd> {
        let mut i = 0;
        let mut reg = None;
        let mut count: Option<usize> = None;
        loop {
            match cmd.get(i) {
                None => return Parse::More,
                Some(Input::Char('"')) => match cmd.get(i + 1) {
                    None => return Parse::More,
                    Some(Input::Char(r)) if r.is_ascii_alphanumeric() || matches!(r, '"' | '_' | '+' | '*') => {
                        reg = Some(*r);
                        i += 2;
                    }
                    Some(_) => return Parse::Bad,
                },
                Some(Input::Char(c)) if c.is_ascii_digit() && (*c != '0' || count.is_some()) => {
                    count = Some(count.unwrap_or(0).saturating_mul(10).saturating_add(c.to_digit(10).unwrap_or(0) as usize).min(1_000_000));
                    i += 1;
                }
                _ => break,
            }
        }
        let Some(&key) = cmd.get(i) else { return Parse::More };
        // Motions, which both move and, after an operator, say how far it goes.
        match Self::parse_motion(cmd, i) {
            Parse::Done((motion, _)) => return Parse::Done(Cmd { reg, count, kind: Kind::Motion(motion) }),
            Parse::More => return Parse::More,
            _ => {}
        }
        let Input::Char(c) = key else {
            return if key == Input::Ctrl('r') { Parse::Done(Cmd { reg, count, kind: Kind::Simple(Simple::Redo) }) } else { Parse::Bad };
        };
        if visual {
            let op = match c {
                'd' | 'x' => Some(Op::Delete),
                'c' | 's' => Some(Op::Change),
                'y' => Some(Op::Yank),
                '>' => Some(Op::ShiftRight),
                '<' => Some(Op::ShiftLeft),
                'U' => Some(Op::Upper),
                'u' => Some(Op::Lower),
                '~' => Some(Op::Toggle),
                _ => None,
            };
            if let Some(op) = op {
                return Parse::Done(Cmd { reg, count, kind: Kind::Op { op, count2: None, target: Target::Lines } });
            }
            match c {
                'i' | 'a' => {
                    return match cmd.get(i + 1) {
                        None => Parse::More,
                        Some(Input::Char(ch)) => Parse::Done(Cmd { reg, count, kind: Kind::Object { inner: c == 'i', ch: *ch } }),
                        Some(_) => Parse::Bad,
                    };
                }
                'X' | 'D' | 'S' | 'C' | 'R' | 'Y' => {
                    let op = if c == 'Y' { Op::Yank } else if matches!(c, 'S' | 'C' | 'R') { Op::Change } else { Op::Delete };
                    return Parse::Done(Cmd { reg, count, kind: Kind::Op { op, count2: None, target: Target::Lines } });
                }
                'o' | 'O' => return Parse::Done(Cmd { reg, count, kind: Kind::Simple(Simple::OtherEnd) }),
                _ => {}
            }
        }
        // Operators.
        let op = match c {
            'd' => Some(Op::Delete),
            'c' => Some(Op::Change),
            'y' => Some(Op::Yank),
            '>' => Some(Op::ShiftRight),
            '<' => Some(Op::ShiftLeft),
            'g' => match cmd.get(i + 1) {
                None => return Parse::More,
                Some(Input::Char('~')) => Some(Op::Toggle),
                Some(Input::Char('u')) => Some(Op::Lower),
                Some(Input::Char('U')) => Some(Op::Upper),
                Some(_) => return Parse::Bad,
            },
            _ => None,
        };
        if let Some(op) = op {
            if visual {
                return Parse::Bad;
            }
            let mut j = i + if c == 'g' { 2 } else { 1 };
            let mut count2: Option<usize> = None;
            while let Some(Input::Char(d)) = cmd.get(j) {
                if d.is_ascii_digit() && (*d != '0' || count2.is_some()) {
                    count2 = Some(count2.unwrap_or(0).saturating_mul(10).saturating_add(d.to_digit(10).unwrap_or(0) as usize).min(1_000_000));
                    j += 1;
                } else {
                    break;
                }
            }
            let Some(&next) = cmd.get(j) else { return Parse::More };
            let twin = match op {
                Op::Toggle if c == 'g' => '~',
                Op::Lower if c == 'g' => 'u',
                Op::Upper if c == 'g' => 'U',
                _ => c,
            };
            if next == Input::Char(twin) {
                return Parse::Done(Cmd { reg, count, kind: Kind::Op { op, count2, target: Target::Lines } });
            }
            if let Input::Char(k @ ('i' | 'a')) = next {
                return match cmd.get(j + 1) {
                    None => Parse::More,
                    Some(Input::Char(ch)) => Parse::Done(Cmd { reg, count, kind: Kind::Op { op, count2, target: Target::Object { inner: k == 'i', ch: *ch } } }),
                    Some(_) => Parse::Bad,
                };
            }
            return match Self::parse_motion(cmd, j) {
                Parse::Done((motion, _)) => Parse::Done(Cmd { reg, count, kind: Kind::Op { op, count2, target: Target::Motion(motion) } }),
                Parse::More => Parse::More,
                Parse::Bad => Parse::Bad,
            };
        }
        let simple = match c {
            'i' => Simple::Insert,
            'a' => Simple::Append,
            'I' => Simple::InsertAtStart,
            'A' => Simple::AppendAtEnd,
            'o' => Simple::OpenBelow,
            'O' => Simple::OpenAbove,
            'x' => Simple::CutChar,
            'X' => Simple::CutBack,
            's' => Simple::Substitute,
            'S' => Simple::SubstituteLine,
            'C' => Simple::ChangeToEnd,
            'D' => Simple::DeleteToEnd,
            'Y' => Simple::YankLine,
            'p' => Simple::PasteAfter,
            'P' => Simple::PasteBefore,
            'u' => Simple::Undo,
            'J' => Simple::Join,
            '~' => Simple::ToggleChar,
            'v' => Simple::Visual,
            'V' => Simple::VisualLine,
            '.' => Simple::Dot,
            ':' | '/' | '?' => Simple::Prompt(c),
            'r' => match cmd.get(i + 1) {
                None => return Parse::More,
                Some(Input::Char(ch)) => Simple::Replace(*ch),
                Some(Input::Enter) => Simple::Replace('\n'),
                Some(_) => return Parse::Bad,
            },
            'Z' => match cmd.get(i + 1) {
                None => return Parse::More,
                Some(Input::Char('Z')) => Simple::WriteQuit,
                Some(Input::Char('Q')) => Simple::Quit,
                Some(_) => return Parse::Bad,
            },
            _ => return Parse::Bad,
        };
        Parse::Done(Cmd { reg, count, kind: Kind::Simple(simple) })
    }

    /// A motion at `cmd[i..]`. Gives it, and where the next key would be.
    fn parse_motion(cmd: &[Input], i: usize) -> Parse<(Motion, usize)> {
        let key = cmd[i];
        let one = |m: Motion| Parse::Done((m, i + 1));
        let c = match key {
            Input::Left | Input::Backspace => return one(Motion::Left),
            Input::Right => return one(Motion::Right),
            Input::Up => return one(Motion::Up),
            Input::Down | Input::Enter => return one(Motion::Down),
            Input::Char(c) => c,
            _ => return Parse::Bad,
        };
        match c {
            'h' => one(Motion::Left),
            'l' | ' ' => one(Motion::Right),
            'j' => one(Motion::Down),
            'k' => one(Motion::Up),
            'w' => one(Motion::WordForward(false)),
            'W' => one(Motion::WordForward(true)),
            'b' => one(Motion::WordBack(false)),
            'B' => one(Motion::WordBack(true)),
            'e' => one(Motion::WordEnd(false)),
            'E' => one(Motion::WordEnd(true)),
            '0' => one(Motion::LineStart),
            '$' => one(Motion::LineEnd),
            '^' => one(Motion::FirstNonBlank),
            '_' => one(Motion::Underscore),
            'G' => one(Motion::Bottom),
            '%' => one(Motion::Percent),
            '{' => one(Motion::ParagraphBack),
            '}' => one(Motion::ParagraphForward),
            ';' => one(Motion::FindAgain(false)),
            ',' => one(Motion::FindAgain(true)),
            'n' => one(Motion::SearchNext(false)),
            'N' => one(Motion::SearchNext(true)),
            '*' => one(Motion::SearchWord(true)),
            '#' => one(Motion::SearchWord(false)),
            'f' | 't' | 'F' | 'T' => match cmd.get(i + 1) {
                None => Parse::More,
                Some(Input::Char(ch)) => Parse::Done((Motion::Find(c, *ch), i + 2)),
                Some(_) => Parse::Bad,
            },
            'g' => match cmd.get(i + 1) {
                None => Parse::More,
                Some(Input::Char('g')) => Parse::Done((Motion::Top, i + 2)),
                Some(Input::Char('e')) => Parse::Done((Motion::WordEndBack(false), i + 2)),
                Some(Input::Char('E')) => Parse::Done((Motion::WordEndBack(true), i + 2)),
                Some(_) => Parse::Bad,
            },
            _ => Parse::Bad,
        }
    }

    // ---------- Running a command ----------

    /// Does the command. Says whether it changed the text (or began to), so that the dot can repeat it.
    fn run(&mut self, t: &dyn Text, at: Place, cmd: Cmd, out: &mut Vec<Effect>) -> bool {
        let visual = self.mode != Mode::Normal;
        let n = cmd.count.unwrap_or(1).max(1);
        match cmd.kind {
            Kind::Motion(motion) => {
                if let Some(moved) = self.motion(t, at, motion, cmd.count, false) {
                    if visual {
                        self.cursor = Self::clamp(t, moved.to);
                        self.show_visual(t, out);
                    } else {
                        out.push(Effect::Caret(Self::clamp(t, moved.to)));
                    }
                }
                false
            }
            Kind::Object { inner, ch } => {
                if let Some(span) = self.object(t, at, inner, ch, n) {
                    if self.mode == Mode::Normal {
                        return false;
                    }
                    if span.linewise {
                        self.mode = Mode::VisualLine;
                        self.anchor = (span.from.0, 0);
                        self.cursor = (span.to.0, 0);
                    } else {
                        if self.anchor == self.cursor {
                            self.anchor = span.from;
                        }
                        self.cursor = (span.to.0, span.to.1.saturating_sub(1));
                    }
                    self.show_visual(t, out);
                }
                false
            }
            Kind::Op { op, count2, target } => {
                let total = match (cmd.count, count2) {
                    (None, None) => None,
                    (a, b) => Some(a.unwrap_or(1) * b.unwrap_or(1)),
                };
                if visual {
                    let span = self.visual_span(t);
                    let linewise_forced = matches!(cmd.kind, Kind::Op { target: Target::Lines, .. }) && self.visual_whole_lines_key();
                    let span = if linewise_forced { Span { from: (span.from.0, 0), to: (span.to.0, 0), linewise: true } } else { span };
                    self.mode = Mode::Normal;
                    return self.operate(t, at, op, span, cmd.reg, out);
                }
                let span = match target {
                    Target::Lines => {
                        let count = total.unwrap_or(1);
                        let last = Self::last_line(t);
                        Some(Span { from: (at.0, 0), to: ((at.0 + count - 1).min(last), 0), linewise: true })
                    }
                    Target::Object { inner, ch } => self.object(t, at, inner, ch, total.unwrap_or(1)),
                    Target::Motion(motion) => self.operator_span(t, at, op, motion, total),
                };
                match span {
                    Some(span) => self.operate(t, at, op, span, cmd.reg, out),
                    None => false,
                }
            }
            Kind::Simple(simple) => self.simple(t, at, simple, cmd, out),
        }
    }

    /// Whether the visual operator key was a capital one (`D`, `X`, `Y`, `C`, `S`, `R`), which works on whole lines.
    fn visual_whole_lines_key(&self) -> bool {
        matches!(self.record.last(), Some(Input::Char('D' | 'X' | 'Y' | 'C' | 'S' | 'R')))
    }

    fn show_visual(&self, t: &dyn Text, out: &mut Vec<Effect>) {
        let (a, c) = (self.anchor, self.cursor);
        if self.mode == Mode::VisualLine {
            let (top, bottom) = (a.0.min(c.0), a.0.max(c.0));
            let (from, to) = if c.0 >= a.0 { ((top, 0), (bottom, Self::len(t, bottom))) } else { ((bottom, Self::len(t, bottom)), (top, 0)) };
            out.push(Effect::Select { from, to });
        } else if c >= a {
            out.push(Effect::Select { from: a, to: (c.0, (c.1 + 1).min(Self::len(t, c.0))) });
        } else {
            out.push(Effect::Select { from: (a.0, (a.1 + 1).min(Self::len(t, a.0))), to: c });
        }
    }

    fn visual_span(&self, t: &dyn Text) -> Span {
        let (a, c) = (self.anchor, self.cursor);
        let (from, to) = if a <= c { (a, c) } else { (c, a) };
        if self.mode == Mode::VisualLine {
            Span { from: (from.0, 0), to: (to.0, 0), linewise: true }
        } else {
            Span { from, to: (to.0, (to.1 + 1).min(Self::len(t, to.0))), linewise: false }
        }
    }

    fn simple(&mut self, t: &dyn Text, at: Place, simple: Simple, cmd: Cmd, out: &mut Vec<Effect>) -> bool {
        let n = cmd.count.unwrap_or(1).max(1);
        let visual = self.mode != Mode::Normal;
        let chars = Self::chars(t, at.0);
        // Visual mode takes only these; the rest are for normal mode.
        if visual && !matches!(simple, Simple::Visual | Simple::VisualLine | Simple::OtherEnd | Simple::Join | Simple::Replace(_) | Simple::PasteAfter | Simple::PasteBefore | Simple::Prompt(_)) {
            return false;
        }
        match simple {
            Simple::Insert => {
                self.enter_insert(n);
                out.push(Effect::Caret(at));
                true
            }
            Simple::Append => {
                self.enter_insert(n);
                out.push(Effect::Caret((at.0, (at.1 + 1).min(chars.len()))));
                true
            }
            Simple::InsertAtStart => {
                self.enter_insert(n);
                out.push(Effect::Caret((at.0, first_non_blank(&chars).min(chars.len()))));
                true
            }
            Simple::AppendAtEnd => {
                self.enter_insert(n);
                out.push(Effect::Caret((at.0, chars.len())));
                true
            }
            Simple::OpenBelow | Simple::OpenAbove => {
                let indent: String = chars.iter().take_while(|c| c.is_whitespace()).collect();
                let width = indent.chars().count();
                if simple == Simple::OpenBelow {
                    out.push(Effect::Replace { from: (at.0, chars.len()), to: (at.0, chars.len()), text: format!("\n{indent}") });
                    self.enter_insert(1);
                    out.push(Effect::Caret((at.0 + 1, width)));
                } else {
                    out.push(Effect::Replace { from: (at.0, 0), to: (at.0, 0), text: format!("{indent}\n") });
                    self.enter_insert(1);
                    out.push(Effect::Caret((at.0, width)));
                }
                true
            }
            Simple::CutChar | Simple::CutBack | Simple::Substitute | Simple::ChangeToEnd | Simple::DeleteToEnd => {
                let (op, motion) = match simple {
                    Simple::CutChar => (Op::Delete, Motion::Right),
                    Simple::CutBack => (Op::Delete, Motion::Left),
                    Simple::Substitute => (Op::Change, Motion::Right),
                    Simple::ChangeToEnd => (Op::Change, Motion::LineEnd),
                    _ => (Op::Delete, Motion::LineEnd),
                };
                let kind = Kind::Op { op, count2: None, target: Target::Motion(motion) };
                self.run(t, at, Cmd { kind, ..cmd }, out)
            }
            Simple::SubstituteLine => {
                let kind = Kind::Op { op: Op::Change, count2: None, target: Target::Lines };
                self.run(t, at, Cmd { kind, ..cmd }, out)
            }
            Simple::YankLine => {
                let kind = Kind::Op { op: Op::Yank, count2: None, target: Target::Lines };
                self.run(t, at, Cmd { kind, ..cmd }, out);
                false
            }
            Simple::PasteAfter | Simple::PasteBefore => {
                let Some(reg) = self.read_reg(cmd.reg) else {
                    out.push(Effect::Message(tr("Nothing in that register").to_string()));
                    return false;
                };
                if visual {
                    let span = self.visual_span(t);
                    self.mode = Mode::Normal;
                    let removed = Reg { text: self.span_text(t, &span), linewise: span.linewise };
                    self.delete_span(t, &span, out);
                    self.regs.insert('"', removed);
                    let last = Self::last_line(t);
                    if span.linewise {
                        // Through the end of the text, what is pasted goes after the line left last.
                        if span.to.0 >= last && span.from.0 > 0 {
                            self.paste_at(t, (span.from.0 - 1, 0), &reg, n, false, out);
                        } else {
                            self.paste_at(t, (span.from.0, 0), &reg, n, true, out);
                        }
                    } else {
                        let left = if span.from.0 == span.to.0 { Self::len(t, span.from.0) - (span.to.1 - span.from.1) } else { span.from.1 + Self::len(t, span.to.0) - span.to.1 };
                        if span.from.1 < left {
                            self.paste_at(t, span.from, &reg, n, true, out);
                        } else {
                            self.paste_at(t, (span.from.0, span.from.1.saturating_sub(1)), &reg, n, false, out);
                        }
                    }
                    return true;
                }
                self.paste_at(t, at, &reg, n, simple == Simple::PasteBefore, out);
                true
            }
            Simple::Undo => {
                out.push(Effect::Undo);
                false
            }
            Simple::Redo => {
                out.push(Effect::Redo);
                false
            }
            Simple::Join => {
                let (top, bottom) = if visual {
                    let span = self.visual_span(t);
                    self.mode = Mode::Normal;
                    (span.from.0, span.to.0.max(span.from.0 + 1))
                } else {
                    (at.0, at.0 + n.max(2) - 1)
                };
                self.join(t, top, bottom, out)
            }
            Simple::ToggleChar => {
                if chars.is_empty() {
                    return false;
                }
                let end = (at.1 + n).min(chars.len());
                let text: String = chars[at.1..end].iter().map(|c| toggled(*c)).collect();
                out.push(Effect::Replace { from: (at.0, at.1), to: (at.0, end), text });
                out.push(Effect::Caret((at.0, end.min(chars.len().saturating_sub(1)))));
                true
            }
            Simple::Replace(ch) => {
                let end = at.1 + n;
                if visual {
                    let span = self.visual_span(t);
                    self.mode = Mode::Normal;
                    let text: String = self.span_text(t, &span).chars().map(|c| if c == '\n' { c } else { ch }).collect();
                    out.push(Effect::Replace { from: span.from, to: span.to, text });
                    out.push(Effect::Caret(span.from));
                    return true;
                }
                if end > chars.len() {
                    return false;
                }
                if ch == '\n' {
                    out.push(Effect::Replace { from: at, to: (at.0, end), text: "\n".into() });
                    out.push(Effect::Caret((at.0 + 1, 0)));
                } else {
                    out.push(Effect::Replace { from: at, to: (at.0, end), text: ch.to_string().repeat(n) });
                    out.push(Effect::Caret((at.0, end - 1)));
                }
                true
            }
            Simple::Visual | Simple::VisualLine => {
                let wanted = if simple == Simple::Visual { Mode::Visual } else { Mode::VisualLine };
                if self.mode == wanted {
                    self.mode = Mode::Normal;
                    out.push(Effect::Caret(Self::clamp(t, self.cursor)));
                } else {
                    if self.mode == Mode::Normal {
                        self.anchor = at;
                        self.cursor = at;
                    }
                    self.mode = wanted;
                    self.show_visual(t, out);
                }
                false
            }
            Simple::OtherEnd => {
                std::mem::swap(&mut self.anchor, &mut self.cursor);
                self.show_visual(t, out);
                false
            }
            Simple::Dot => {
                let Some(mut keys) = self.dot.clone() else { return false };
                if let Some(count) = cmd.count {
                    // The new count takes the place of the old one.
                    let skip = keys.iter().take_while(|k| matches!(k, Input::Char(c) if c.is_ascii_digit())).count();
                    keys.drain(..skip);
                    let digits: Vec<Input> = count.to_string().chars().map(Input::Char).collect();
                    keys.splice(0..0, digits);
                }
                out.push(Effect::Replay(keys));
                false
            }
            Simple::Prompt(lead) => {
                let mut text = String::new();
                if visual && lead == ':' {
                    let span = self.visual_span(t);
                    self.last_visual = Some((span.from.0, span.to.0));
                    self.mode = Mode::Normal;
                    out.push(Effect::Caret(Self::clamp(t, self.cursor)));
                    text = "'<,'>".into();
                }
                self.prompt = Some((lead, text));
                false
            }
            Simple::WriteQuit => {
                out.push(Effect::WriteQuit);
                false
            }
            Simple::Quit => {
                out.push(Effect::Quit { force: true });
                false
            }
        }
    }

    // ---------- Registers ----------

    fn store(&mut self, reg: Option<char>, text: String, linewise: bool, yank: bool) {
        if reg == Some('_') {
            return;
        }
        let entry = Reg { text, linewise };
        if let Some(name) = reg.filter(char::is_ascii_alphabetic) {
            if name.is_ascii_uppercase() {
                let lower = name.to_ascii_lowercase();
                let merged = match self.regs.get(&lower) {
                    Some(old) => Reg { text: format!("{}{}", old.text, entry.text), linewise: old.linewise || linewise },
                    None => entry.clone(),
                };
                self.regs.insert(lower, merged);
            } else {
                self.regs.insert(name, entry.clone());
            }
        }
        if yank {
            self.regs.insert('0', entry.clone());
        }
        self.regs.insert('"', entry);
    }

    fn read_reg(&self, reg: Option<char>) -> Option<Reg> {
        let name = reg.map_or('"', |r| r.to_ascii_lowercase());
        let name = if matches!(name, '+' | '*') { '"' } else { name };
        self.regs.get(&name).cloned()
    }

    fn span_text(&self, t: &dyn Text, span: &Span) -> String {
        if span.linewise { Self::lines_text(t, span.from.0, span.to.0) } else { Self::text_between(t, span.from, span.to) }
    }

    // ---------- Operators ----------

    fn operate(&mut self, t: &dyn Text, at: Place, op: Op, span: Span, reg: Option<char>, out: &mut Vec<Effect>) -> bool {
        let text = self.span_text(t, &span);
        match op {
            Op::Yank => {
                self.store(reg, text, span.linewise, true);
                let place = if span.linewise { (span.from.0.min(at.0), at.1) } else { span.from };
                out.push(Effect::Caret(Self::clamp(t, place)));
                false
            }
            Op::Delete => {
                self.store(reg, text, span.linewise, false);
                self.delete_span(t, &span, out);
                true
            }
            Op::Change => {
                self.store(reg, text, span.linewise, false);
                if span.linewise {
                    let first = Self::chars(t, span.from.0);
                    let indent: String = first.iter().take_while(|c| c.is_whitespace()).collect();
                    let last = span.to.0.min(Self::last_line(t));
                    out.push(Effect::Replace { from: (span.from.0, 0), to: (last, Self::len(t, last)), text: indent.clone() });
                    self.enter_insert(1);
                    out.push(Effect::Caret((span.from.0, indent.chars().count())));
                } else {
                    out.push(Effect::Replace { from: span.from, to: span.to, text: String::new() });
                    self.enter_insert(1);
                    out.push(Effect::Caret(span.from));
                }
                true
            }
            Op::ShiftRight | Op::ShiftLeft => {
                let last = span.to.0.min(Self::last_line(t));
                for line in span.from.0..=last {
                    let chars = Self::chars(t, line);
                    if chars.is_empty() {
                        continue;
                    }
                    if op == Op::ShiftRight {
                        out.push(Effect::Replace { from: (line, 0), to: (line, 0), text: " ".repeat(self.shift_width) });
                    } else {
                        let spaces = chars.iter().take_while(|c| **c == ' ').count().min(self.shift_width);
                        let cut = if spaces == 0 && chars[0] == '\t' { 1 } else { spaces };
                        if cut > 0 {
                            out.push(Effect::Replace { from: (line, 0), to: (line, cut), text: String::new() });
                        }
                    }
                }
                out.push(Effect::Caret((span.from.0, 0)));
                true
            }
            Op::Upper | Op::Lower | Op::Toggle => {
                let changed: String = text
                    .chars()
                    .map(|c| match op {
                        Op::Upper => c.to_uppercase().collect::<String>(),
                        Op::Lower => c.to_lowercase().collect::<String>(),
                        _ => toggled(c),
                    })
                    .collect();
                if span.linewise {
                    let last = span.to.0.min(Self::last_line(t));
                    let body = changed.strip_suffix('\n').unwrap_or(&changed).to_string();
                    out.push(Effect::Replace { from: (span.from.0, 0), to: (last, Self::len(t, last)), text: body });
                    out.push(Effect::Caret(Self::clamp(t, (span.from.0, at.1))));
                } else {
                    out.push(Effect::Replace { from: span.from, to: span.to, text: changed });
                    out.push(Effect::Caret(Self::clamp(t, span.from)));
                }
                true
            }
        }
    }

    fn delete_span(&mut self, t: &dyn Text, span: &Span, out: &mut Vec<Effect>) {
        if span.linewise {
            let (top, bottom) = (span.from.0, span.to.0.min(Self::last_line(t)));
            let after = if bottom < Self::last_line(t) {
                out.push(Effect::Replace { from: (top, 0), to: (bottom + 1, 0), text: String::new() });
                top
            } else if top > 0 {
                out.push(Effect::Replace { from: (top - 1, Self::len(t, top - 1)), to: (bottom, Self::len(t, bottom)), text: String::new() });
                top - 1
            } else {
                out.push(Effect::Replace { from: (0, 0), to: (bottom, Self::len(t, bottom)), text: String::new() });
                0
            };
            // The line that is there now, which the cursor goes to the first character of.
            let shown = if bottom < Self::last_line(t) { Self::chars(t, bottom + 1) } else if top > 0 { Self::chars(t, top - 1) } else { Vec::new() };
            out.push(Effect::Caret((after, first_non_blank(&shown))));
        } else {
            out.push(Effect::Replace { from: span.from, to: span.to, text: String::new() });
            // After the deletion the text is shorter: the cursor may not be past its end.
            let line_len = if span.from.0 == span.to.0 { Self::len(t, span.from.0) - (span.to.1 - span.from.1).min(Self::len(t, span.from.0)) } else { span.from.1 + Self::len(t, span.to.0).saturating_sub(span.to.1) };
            out.push(Effect::Caret((span.from.0, span.from.1.min(line_len.saturating_sub(1)))));
        }
    }

    fn paste_at(&mut self, t: &dyn Text, at: Place, reg: &Reg, n: usize, before: bool, out: &mut Vec<Effect>) {
        let chars = Self::chars(t, at.0);
        if reg.linewise {
            let body = reg.text.repeat(n);
            if before {
                out.push(Effect::Replace { from: (at.0, 0), to: (at.0, 0), text: body.clone() });
                let first = body.split('\n').next().unwrap_or("").chars().collect::<Vec<_>>();
                out.push(Effect::Caret((at.0, first_non_blank(&first))));
            } else {
                let trimmed = body.strip_suffix('\n').unwrap_or(&body);
                out.push(Effect::Replace { from: (at.0, chars.len()), to: (at.0, chars.len()), text: format!("\n{trimmed}") });
                let first = trimmed.split('\n').next().unwrap_or("").chars().collect::<Vec<_>>();
                out.push(Effect::Caret((at.0 + 1, first_non_blank(&first))));
            }
            return;
        }
        let col = if before || chars.is_empty() { at.1.min(chars.len()) } else { (at.1 + 1).min(chars.len()) };
        let body = reg.text.repeat(n);
        out.push(Effect::Replace { from: (at.0, col), to: (at.0, col), text: body.clone() });
        let rows: Vec<&str> = body.split('\n').collect();
        if rows.len() == 1 {
            out.push(Effect::Caret((at.0, col + body.chars().count().saturating_sub(1))));
        } else {
            out.push(Effect::Caret((at.0, col)));
        }
    }

    fn join(&mut self, t: &dyn Text, top: usize, bottom: usize, out: &mut Vec<Effect>) -> bool {
        let last = Self::last_line(t);
        if top >= last {
            return false;
        }
        let bottom = bottom.min(last);
        let mut joined = t.line(top);
        let mut place = 0;
        for line in top + 1..=bottom {
            let next = t.line(line);
            let next = next.trim_start();
            place = joined.chars().count();
            let glue = if next.is_empty() || next.starts_with(')') || joined.is_empty() || joined.ends_with(' ') || joined.ends_with('\t') { "" } else { " " };
            joined = format!("{joined}{glue}{next}");
        }
        out.push(Effect::Replace { from: (top, 0), to: (bottom, Self::len(t, bottom)), text: joined.clone() });
        out.push(Effect::Caret((top, place.min(joined.chars().count().saturating_sub(1)))));
        true
    }

    // ---------- Motions ----------

    /// What an operator followed by a motion reaches.
    fn operator_span(&mut self, t: &dyn Text, at: Place, op: Op, motion: Motion, count: Option<usize>) -> Option<Span> {
        let n = count.unwrap_or(1).max(1);
        // `cw` is `ce`, except on a blank.
        let motion = match (op, motion) {
            (Op::Change, Motion::WordForward(big)) if Self::class_at(t, at, big) != 0 => {
                // The end of the word the cursor is on, then onward for the rest of the count.
                let mut p = at;
                let c = Self::class_at(t, at, big);
                while let Some(next) = Self::next(t, p) {
                    if Self::class_at(t, next, big) != c || next.0 != p.0 {
                        break;
                    }
                    p = next;
                }
                if n > 1 {
                    let rest = self.motion(t, p, Motion::WordEnd(big), Some(n - 1), true)?;
                    p = rest.to;
                }
                return Some(Span { from: at, to: (p.0, p.1 + 1), linewise: false });
            }
            _ => motion,
        };
        let moved = self.motion(t, at, motion, count, true)?;
        if moved.linewise {
            let (a, b) = (at.0.min(moved.to.0), at.0.max(moved.to.0));
            return Some(Span { from: (a, 0), to: (b, 0), linewise: true });
        }
        let (mut from, mut to) = if moved.to >= at { (at, moved.to) } else { (moved.to, at) };
        let mut inclusive = moved.inclusive;
        // A motion backwards never takes the character it started on; the one it lands on is taken.
        if moved.to < at {
            inclusive = false;
        }
        if inclusive {
            to = (to.0, (to.1 + 1).min(Self::len(t, to.0)));
        }
        // An exclusive motion that ends at the start of a line stops at the end of the one before.
        if !inclusive && to.1 == 0 && to.0 > from.0 && matches!(motion, Motion::WordForward(_) | Motion::ParagraphForward | Motion::FindAgain(_) | Motion::SearchNext(_) | Motion::SearchWord(_) | Motion::Right) {
            to = (to.0 - 1, Self::len(t, to.0 - 1));
        }
        if from > to {
            std::mem::swap(&mut from, &mut to);
        }
        Some(Span { from, to, linewise: false })
    }

    fn motion(&mut self, t: &dyn Text, at: Place, motion: Motion, count: Option<usize>, op: bool) -> Option<Moved> {
        let n = count.unwrap_or(1).max(1);
        let last = Self::last_line(t);
        let chars = Self::chars(t, at.0);
        let not_vertical = !matches!(motion, Motion::Down | Motion::Up | Motion::LineEnd);
        let result = match motion {
            Motion::Left => {
                if at.1 == 0 {
                    return None;
                }
                Moved { to: (at.0, at.1.saturating_sub(n)), inclusive: false, linewise: false }
            }
            Motion::Right => {
                let room = chars.len().saturating_sub(if op { 0 } else { 1 });
                if at.1 >= room {
                    return None;
                }
                Moved { to: (at.0, (at.1 + n).min(room)), inclusive: false, linewise: false }
            }
            Motion::Down | Motion::Up => {
                let line = if motion == Motion::Down {
                    if at.0 >= last {
                        return None;
                    }
                    (at.0 + n).min(last)
                } else {
                    if at.0 == 0 {
                        return None;
                    }
                    at.0.saturating_sub(n)
                };
                let want = *self.want_col.get_or_insert(at.1);
                let col = want.min(Self::len(t, line).saturating_sub(1));
                Moved { to: (line, col), inclusive: false, linewise: true }
            }
            Motion::WordForward(big) => {
                let mut p = at;
                let mut before = at;
                for _ in 0..n {
                    before = p;
                    p = Self::word_forward(t, p, big)?;
                }
                // With an operator, the last word moved over ending a line ends the stretch there.
                if op && p.0 > before.0 {
                    p = (before.0, Self::len(t, before.0));
                }
                if p == at {
                    return None;
                }
                Moved { to: p, inclusive: false, linewise: false }
            }
            Motion::WordBack(big) => {
                let mut p = at;
                for _ in 0..n {
                    p = Self::word_back(t, p, big)?;
                }
                Moved { to: p, inclusive: false, linewise: false }
            }
            Motion::WordEnd(big) => {
                let mut p = at;
                for _ in 0..n {
                    p = Self::word_end(t, p, big)?;
                }
                Moved { to: p, inclusive: true, linewise: false }
            }
            Motion::WordEndBack(big) => {
                let mut p = at;
                for _ in 0..n {
                    p = Self::word_end_back(t, p, big)?;
                }
                Moved { to: p, inclusive: true, linewise: false }
            }
            Motion::LineStart => Moved { to: (at.0, 0), inclusive: false, linewise: false },
            Motion::FirstNonBlank => Moved { to: (at.0, first_non_blank(&chars)), inclusive: false, linewise: false },
            Motion::Underscore => {
                let line = (at.0 + n - 1).min(last);
                Moved { to: (line, first_non_blank(&Self::chars(t, line))), inclusive: false, linewise: true }
            }
            Motion::LineEnd => {
                let line = (at.0 + n - 1).min(last);
                let len = Self::len(t, line);
                self.want_col = Some(usize::MAX);
                Moved { to: (line, len.saturating_sub(1)), inclusive: true, linewise: false }
            }
            Motion::Top | Motion::Bottom => {
                let line = match count {
                    Some(c) => (c - 1).min(last),
                    None if motion == Motion::Top => 0,
                    None => last,
                };
                Moved { to: (line, first_non_blank(&Self::chars(t, line))), inclusive: false, linewise: true }
            }
            Motion::Find(kind, ch) => {
                self.last_find = Some((kind, ch));
                Self::find_in_line(&chars, at, kind, ch, n, false)?
            }
            Motion::FindAgain(reverse) => {
                let (kind, ch) = self.last_find?;
                let kind = if reverse {
                    match kind {
                        'f' => 'F',
                        'F' => 'f',
                        't' => 'T',
                        _ => 't',
                    }
                } else {
                    kind
                };
                Self::find_in_line(&chars, at, kind, ch, n, true)?
            }
            Motion::Percent => {
                let to = Self::matching_bracket(t, at)?;
                Moved { to, inclusive: true, linewise: false }
            }
            Motion::ParagraphForward => {
                let mut line = at.0;
                for _ in 0..n {
                    while line < last && Self::len(t, line) == 0 {
                        line += 1;
                    }
                    while line < last && Self::len(t, line) != 0 {
                        line += 1;
                    }
                }
                let to = if line == last && Self::len(t, line) != 0 { (line, Self::len(t, line).saturating_sub(1)) } else { (line, 0) };
                Moved { to, inclusive: line == last && Self::len(t, line) != 0, linewise: false }
            }
            Motion::ParagraphBack => {
                let mut line = at.0;
                for _ in 0..n {
                    while line > 0 && Self::len(t, line) == 0 {
                        line -= 1;
                    }
                    while line > 0 && Self::len(t, line) != 0 {
                        line -= 1;
                    }
                }
                Moved { to: (line, 0), inclusive: false, linewise: false }
            }
            Motion::SearchNext(reverse) => {
                let (pattern, forward) = self.last_search.clone()?;
                let to = self.search(t, at, &pattern, forward != reverse, n)?;
                Moved { to, inclusive: false, linewise: false }
            }
            Motion::SearchWord(forward) => {
                let word = Self::word_at(&chars, at.1)?;
                let pattern = format!(r"\b{}\b", regex::escape(&word));
                self.last_search = Some((pattern.clone(), forward));
                let start = if forward { at } else { (at.0, Self::word_start(&chars, at.1)) };
                let to = self.search(t, start, &pattern, forward, n)?;
                Moved { to, inclusive: false, linewise: false }
            }
        };
        if not_vertical {
            self.want_col = None;
        }
        Some(result)
    }

    fn word_at(chars: &[char], col: usize) -> Option<String> {
        let start = Self::word_start(chars, col);
        let mut at = start;
        // On something that isn't a word, the next one along the line.
        while at < chars.len() && !(chars[at].is_alphanumeric() || chars[at] == '_') {
            at += 1;
        }
        if at >= chars.len() {
            return None;
        }
        let from = Self::word_start(chars, at);
        let mut to = at;
        while to < chars.len() && (chars[to].is_alphanumeric() || chars[to] == '_') {
            to += 1;
        }
        Some(string_of(&chars[from..to]))
    }

    fn word_start(chars: &[char], col: usize) -> usize {
        let is = |c: char| c.is_alphanumeric() || c == '_';
        let mut at = col.min(chars.len().saturating_sub(1));
        if chars.is_empty() || !is(chars[at]) {
            return at;
        }
        while at > 0 && is(chars[at - 1]) {
            at -= 1;
        }
        at
    }

    fn word_forward(t: &dyn Text, at: Place, big: bool) -> Option<Place> {
        let mut p = at;
        let c = Self::class_at(t, p, big);
        if c != 0 {
            while Self::class_at(t, p, big) == c {
                match Self::next(t, p) {
                    Some(next) => p = next,
                    None => return Some((p.0, Self::len(t, p.0))),
                }
            }
        }
        while Self::class_at(t, p, big) == 0 {
            if p != at && Self::is_empty_line(t, p) {
                break;
            }
            match Self::next(t, p) {
                Some(next) => p = next,
                None => return Some((p.0, Self::len(t, p.0))),
            }
        }
        Some(p)
    }

    fn word_back(t: &dyn Text, at: Place, big: bool) -> Option<Place> {
        let mut p = Self::prev(t, at)?;
        while Self::class_at(t, p, big) == 0 {
            if Self::is_empty_line(t, p) {
                return Some(p);
            }
            p = Self::prev(t, p)?;
        }
        let c = Self::class_at(t, p, big);
        while let Some(before) = Self::prev(t, p) {
            if before.0 != p.0 || Self::class_at(t, before, big) != c {
                break;
            }
            p = before;
        }
        Some(p)
    }

    fn word_end(t: &dyn Text, at: Place, big: bool) -> Option<Place> {
        let mut p = Self::next(t, at)?;
        while Self::class_at(t, p, big) == 0 {
            p = Self::next(t, p)?;
        }
        let c = Self::class_at(t, p, big);
        while let Some(after) = Self::next(t, p) {
            if after.0 != p.0 || Self::class_at(t, after, big) != c {
                break;
            }
            p = after;
        }
        Some(p)
    }

    fn word_end_back(t: &dyn Text, at: Place, big: bool) -> Option<Place> {
        let mut p = at;
        let c = Self::class_at(t, p, big);
        // Out of the word the cursor is in, then back to the end of the one before.
        if c != 0 {
            while Self::class_at(t, p, big) == c {
                p = Self::prev(t, p)?;
            }
        } else {
            p = Self::prev(t, p)?;
        }
        while Self::class_at(t, p, big) == 0 {
            if Self::is_empty_line(t, p) {
                return Some(p);
            }
            p = Self::prev(t, p)?;
        }
        Some(p)
    }

    fn find_in_line(chars: &[char], at: Place, kind: char, ch: char, n: usize, again: bool) -> Option<Moved> {
        let col = at.1;
        let forward = matches!(kind, 'f' | 't');
        let till = matches!(kind, 't' | 'T');
        let mut seen = 0;
        let mut p = col;
        // Repeating a "till" would find the character it is already beside.
        let mut skip_adjacent = again && till;
        loop {
            p = if forward {
                if p + 1 >= chars.len() {
                    return None;
                }
                p + 1
            } else {
                p.checked_sub(1)?
            };
            if chars[p] == ch {
                if skip_adjacent && ((forward && p == col + 1) || (!forward && p + 1 == col)) {
                    skip_adjacent = false;
                    continue;
                }
                seen += 1;
                if seen == n {
                    break;
                }
            }
        }
        let to = match (forward, till) {
            (true, true) => p - 1,
            (false, true) => p + 1,
            _ => p,
        };
        Some(Moved { to: (at.0, to), inclusive: forward, linewise: false })
    }

    fn matching_bracket(t: &dyn Text, at: Place) -> Option<Place> {
        let chars = Self::chars(t, at.0);
        let start = (at.1..chars.len()).find(|i| "()[]{}".contains(chars[*i]))?;
        let c = chars[start];
        let (open, close, forward) = match c {
            '(' => ('(', ')', true),
            '[' => ('[', ']', true),
            '{' => ('{', '}', true),
            ')' => ('(', ')', false),
            ']' => ('[', ']', false),
            _ => ('{', '}', false),
        };
        let mut depth = 0usize;
        let mut p = (at.0, start);
        loop {
            let here = Self::chars(t, p.0).get(p.1).copied();
            if here == Some(if forward { open } else { close }) {
                depth += 1;
            } else if here == Some(if forward { close } else { open }) {
                depth -= 1;
                if depth == 0 {
                    return Some(p);
                }
            }
            p = if forward { Self::next(t, p)? } else { Self::prev(t, p)? };
        }
    }

    // ---------- Searching ----------

    fn regex_of(pattern: &str) -> Option<Regex> {
        let pattern = pattern.replace("\\<", "\\b").replace("\\>", "\\b");
        Regex::new(&pattern).ok()
    }

    fn matches_in(re: &Regex, line: &str) -> Vec<usize> {
        re.find_iter(line).map(|m| line[..m.start()].chars().count()).collect()
    }

    /// The `n`th match from a place, wrapping round the end of the text.
    fn search(&self, t: &dyn Text, from: Place, pattern: &str, forward: bool, n: usize) -> Option<Place> {
        let re = Self::regex_of(pattern)?;
        let lines = t.line_count();
        let mut here = from;
        for _ in 0..n {
            here = Self::search_once(t, &re, here, forward, lines)?;
        }
        Some(here)
    }

    fn search_once(t: &dyn Text, re: &Regex, from: Place, forward: bool, lines: usize) -> Option<Place> {
        for step in 0..=lines {
            let line = if forward { (from.0 + step) % lines } else { (from.0 + lines - step % lines) % lines };
            let found = Self::matches_in(re, &t.line(line));
            let pick = if forward {
                if step == 0 { found.into_iter().find(|c| *c > from.1) } else if step == lines { found.into_iter().find(|c| *c <= from.1) } else { found.into_iter().next() }
            } else if step == 0 {
                found.into_iter().rfind(|c| *c < from.1)
            } else if step == lines {
                found.into_iter().rfind(|c| *c >= from.1)
            } else {
                found.into_iter().next_back()
            };
            if let Some(col) = pick {
                return Some((line, col));
            }
        }
        None
    }

    // ---------- Text objects ----------

    /// What an `i` or `a` object covers.
    fn object(&self, t: &dyn Text, at: Place, inner: bool, ch: char, count: usize) -> Option<Span> {
        let lines = t.line_count();
        let read = |line: usize| -> Arc<str> { Arc::from(t.line(line)) };
        let charwise = |from: Place, to: Place| Some(Span { from, to, linewise: false });
        match ch {
            'w' | 'W' => {
                if ch == 'W' {
                    return Self::big_word(t, at, inner);
                }
                let mut found = text_objects::find(&read, lines, at, at, Object::Word)?;
                // More words after the first.
                for _ in 1..count {
                    let end = if inner { found.inside.1 } else { found.around.1 };
                    let next = text_objects::find(&read, lines, end, end, Object::Word)?;
                    found = text_objects::Found { inside: (found.inside.0, next.inside.1), around: (found.around.0, next.around.1) };
                }
                let range = if inner { found.inside } else { found.around };
                charwise(range.0, range.1)
            }
            'p' => {
                let found = text_objects::find(&read, lines, at, at, Object::Paragraph)?;
                let range = if inner { found.inside } else { found.around };
                Some(Span { from: (range.0.0, 0), to: (if range.1.1 == 0 && range.1.0 > range.0.0 { range.1.0 - 1 } else { range.1.0 }, 0), linewise: true })
            }
            't' => {
                let mut found = text_objects::find(&read, lines, at, at, Object::Tag)?;
                // Each count reaches out to the tag around the last one.
                for _ in 1..count {
                    found = text_objects::find(&read, lines, found.around.0, found.around.1, Object::Tag)?;
                }
                let range = if inner { found.inside } else { found.around };
                charwise(range.0, range.1)
            }
            '"' | '\'' | '`' => {
                let text = Self::chars(t, at.0);
                let marks: Vec<usize> = (0..text.len()).filter(|i| text[*i] == ch && !(*i > 0 && text[*i - 1] == '\\')).collect();
                // Pairs in the order the quotes come; the cursor's pair, or the next one after it.
                let pairs: Vec<(usize, usize)> = marks.chunks(2).filter(|pair| pair.len() == 2).map(|pair| (pair[0], pair[1])).collect();
                let (open, close) = *pairs.iter().find(|(o, c)| *o <= at.1 && at.1 <= *c).or_else(|| pairs.iter().find(|(o, _)| *o > at.1))?;
                if inner { charwise((at.0, open + 1), (at.0, close)) } else {
                    // Around takes the spaces after the closing quote, or before the opening one.
                    let mut to = close + 1;
                    while to < text.len() && text[to].is_whitespace() {
                        to += 1;
                    }
                    let mut from = open;
                    if to == close + 1 {
                        while from > 0 && text[from - 1].is_whitespace() {
                            from -= 1;
                        }
                    }
                    charwise((at.0, from), (at.0, to))
                }
            }
            _ => {
                let (open, close) = bracket_pair(ch)?;
                let (o, c) = Self::enclosing(t, at, open, close, count)?;
                if inner {
                    // With the brackets ending and starting lines of their own, the lines between are what is inside.
                    let alone = o.1 + 1 >= Self::len(t, o.0) && c.0 > o.0 + 1 && Self::chars(t, c.0)[..c.1].iter().all(|x| x.is_whitespace());
                    if alone {
                        return Some(Span { from: (o.0 + 1, 0), to: (c.0 - 1, 0), linewise: true });
                    }
                    charwise((o.0, o.1 + 1), c)
                } else {
                    charwise(o, (c.0, c.1 + 1))
                }
            }
        }
    }

    fn big_word(t: &dyn Text, at: Place, inner: bool) -> Option<Span> {
        let chars = Self::chars(t, at.0);
        if chars.is_empty() {
            return None;
        }
        let on = at.1.min(chars.len() - 1);
        let blank = chars[on].is_whitespace();
        let (mut from, mut to) = (on, on + 1);
        while from > 0 && chars[from - 1].is_whitespace() == blank {
            from -= 1;
        }
        while to < chars.len() && chars[to].is_whitespace() == blank {
            to += 1;
        }
        if !inner {
            let mut after = to;
            while after < chars.len() && chars[after].is_whitespace() {
                after += 1;
            }
            if after > to && !blank {
                to = after;
            } else if !blank {
                while from > 0 && chars[from - 1].is_whitespace() {
                    from -= 1;
                }
            }
        }
        Some(Span { from: (at.0, from), to: (at.0, to), linewise: false })
    }

    /// The brackets of the given kind that hold a place (the `count`th one out), as where each is.
    fn enclosing(t: &dyn Text, at: Place, open: char, close: char, count: usize) -> Option<(Place, Place)> {
        let mut want = count;
        let mut depth = 0usize;
        let mut p = at;
        // On an opening bracket, it is the one that opens; on a closing one, the search for the one that opens it
        // begins just before it.
        let here = Self::chars(t, at.0).get(at.1).copied();
        let mut opener = None;
        if here == Some(open) {
            opener = Some(at);
            want -= 1;
        }
        while opener.is_none() {
            p = Self::prev(t, p)?;
            let c = Self::chars(t, p.0).get(p.1).copied();
            if c == Some(close) {
                depth += 1;
            } else if c == Some(open) {
                if depth == 0 {
                    want -= 1;
                    if want == 0 {
                        opener = Some(p);
                    }
                } else {
                    depth -= 1;
                }
            }
        }
        let o = opener?;
        let mut depth = 0usize;
        let mut q = o;
        loop {
            q = Self::next(t, q)?;
            let c = Self::chars(t, q.0).get(q.1).copied();
            if c == Some(open) {
                depth += 1;
            } else if c == Some(close) {
                if depth == 0 {
                    return Some((o, q));
                }
                depth -= 1;
            }
        }
    }

    // ---------- The : and / lines ----------

    fn prompt_key(&mut self, t: &dyn Text, caret: Place, input: Input, out: &mut Vec<Effect>) {
        let Some((lead, text)) = &mut self.prompt else { return };
        match input {
            Input::Char(c) => text.push(c),
            Input::Backspace => {
                if text.pop().is_none() {
                    self.prompt = None;
                }
            }
            Input::Esc | Input::Ctrl('[') => self.prompt = None,
            Input::Enter => {
                let (lead, text) = (*lead, text.clone());
                self.prompt = None;
                match lead {
                    ':' => self.ex(t, caret, &text, out),
                    _ => {
                        let pattern = if text.is_empty() { self.last_search.as_ref().map(|s| s.0.clone()).unwrap_or_default() } else { text };
                        let forward = lead == '/';
                        if pattern.is_empty() {
                            return;
                        }
                        if Self::regex_of(&pattern).is_none() {
                            out.push(Effect::Message(tf!("The pattern {pattern} isn't a pattern Limoniter can read")));
                            return;
                        }
                        self.last_search = Some((pattern.clone(), forward));
                        match self.search(t, caret, &pattern, forward, 1) {
                            Some(to) => out.push(Effect::Caret(Self::clamp(t, to))),
                            None => out.push(Effect::Message(tf!("Nothing found for {pattern}"))),
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// An address in a `:` command: a number, `.`, `$`, or the ends of the last selection, with `+` or `-` a number.
    fn address(&self, t: &dyn Text, caret: Place, text: &str) -> Option<(usize, usize)> {
        let rest = text.trim_start();
        let (base, used) = if let Some(r) = rest.strip_prefix('.') {
            (caret.0 as i64, rest.len() - r.len())
        } else if let Some(r) = rest.strip_prefix('$') {
            (Self::last_line(t) as i64, rest.len() - r.len())
        } else if let Some(r) = rest.strip_prefix("'<") {
            (self.last_visual?.0 as i64, rest.len() - r.len())
        } else if let Some(r) = rest.strip_prefix("'>") {
            (self.last_visual?.1 as i64, rest.len() - r.len())
        } else {
            let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
            if digits.is_empty() {
                return None;
            }
            (digits.parse::<i64>().ok()? - 1, digits.len())
        };
        let mut value = base;
        let mut tail = &rest[used..];
        while let Some(sign) = tail.chars().next().filter(|c| matches!(c, '+' | '-')) {
            let digits: String = tail[1..].chars().take_while(char::is_ascii_digit).collect();
            let amount = digits.parse::<i64>().unwrap_or(1);
            value += if sign == '+' { amount } else { -amount };
            tail = &tail[1 + digits.len()..];
        }
        let consumed = text.len() - tail.len();
        Some((value.clamp(0, Self::last_line(t) as i64) as usize, consumed))
    }

    fn ex(&mut self, t: &dyn Text, caret: Place, line: &str, out: &mut Vec<Effect>) {
        let mut rest = line.trim_start_matches([':', ' ']);
        let mut range: Option<(usize, usize)> = None;
        if let Some(r) = rest.strip_prefix('%') {
            range = Some((0, Self::last_line(t)));
            rest = r;
        } else if let Some((first, used)) = self.address(t, caret, rest) {
            rest = &rest[used..];
            if let Some(after) = rest.strip_prefix(',') {
                if let Some((second, used2)) = self.address(t, caret, after) {
                    range = Some((first, second));
                    rest = &after[used2..];
                } else {
                    range = Some((first, first));
                    rest = after;
                }
            } else {
                range = Some((first, first));
            }
        }
        let rest = rest.trim_start();
        if rest.is_empty() {
            if let Some((line, _)) = range {
                let target = (line, first_non_blank(&Self::chars(t, line)));
                out.push(Effect::Caret(target));
            }
            return;
        }
        let word: String = rest.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
        let args = rest[word.len()..].trim_start();
        let (bang, args) = args.strip_prefix('!').map_or((false, args), |a| (true, a.trim_start()));
        match word.as_str() {
            "w" | "write" => out.push(Effect::Write),
            "q" | "quit" | "clo" | "close" => out.push(Effect::Quit { force: bang }),
            "wq" | "x" | "xit" | "exit" => out.push(Effect::WriteQuit),
            "e" | "edit" if !args.is_empty() => out.push(Effect::Edit(args.to_string())),
            "noh" | "nohlsearch" => {}
            "d" | "delete" => {
                let (a, b) = range.unwrap_or((caret.0, caret.0));
                let span = Span { from: (a.min(b), 0), to: (a.max(b), 0), linewise: true };
                let text = self.span_text(t, &span);
                self.store(None, text, true, false);
                self.delete_span(t, &span, out);
            }
            "s" | "substitute" => self.substitute(t, caret, range, args, out),
            _ => {
                let name = rest.to_string();
                out.push(Effect::Message(tf!("Not a command Limoniter's Vim keys know: {name}")));
            }
        }
    }

    fn substitute(&mut self, t: &dyn Text, caret: Place, range: Option<(usize, usize)>, args: &str, out: &mut Vec<Effect>) {
        let mut chars = args.chars();
        let Some(delim) = chars.next().filter(|c| !c.is_alphanumeric() && !c.is_whitespace() && *c != '\\') else {
            out.push(Effect::Message(tr("Say it as :s/this/that/").to_string()));
            return;
        };
        let body: Vec<char> = chars.collect();
        // Pattern, replacement and flags, split at the delimiter; a backslash before it makes it plain.
        let mut parts: Vec<String> = vec![String::new()];
        let mut i = 0;
        while i < body.len() {
            let last = parts.len() - 1;
            if body[i] == '\\' && i + 1 < body.len() {
                if body[i + 1] != delim {
                    parts[last].push('\\');
                }
                parts[last].push(body[i + 1]);
                i += 2;
                continue;
            }
            if body[i] == delim && parts.len() < 3 {
                parts.push(String::new());
            } else {
                parts[last].push(body[i]);
            }
            i += 1;
        }
        let pattern = parts[0].clone();
        let replacement = parts.get(1).cloned().unwrap_or_default();
        let flags = parts.get(2).cloned().unwrap_or_default();
        let pattern = if pattern.is_empty() { self.last_search.as_ref().map(|s| s.0.clone()).unwrap_or_default() } else { pattern };
        let (global, ignore) = (flags.contains('g'), flags.contains('i'));
        let source = if ignore { format!("(?i){}", pattern.replace("\\<", "\\b").replace("\\>", "\\b")) } else { pattern.replace("\\<", "\\b").replace("\\>", "\\b") };
        let Ok(re) = Regex::new(&source) else {
            out.push(Effect::Message(tf!("The pattern {pattern} isn't a pattern Limoniter can read")));
            return;
        };
        self.last_search = Some((pattern, true));
        let (a, b) = range.unwrap_or((caret.0, caret.0));
        let (a, b) = (a.min(b), a.max(b));
        let (mut lines_changed, mut total) = (0, 0);
        let start = out.len();
        for line in a..=b.min(Self::last_line(t)) {
            let text = t.line(line);
            let mut made = String::new();
            let (mut last, mut count) = (0, 0);
            for caps in re.captures_iter(&text) {
                let Some(whole) = caps.get(0) else { continue };
                made.push_str(&text[last..whole.start()]);
                made.push_str(&Self::expand(&replacement, &caps));
                last = whole.end();
                count += 1;
                if !global {
                    break;
                }
            }
            if count == 0 {
                continue;
            }
            made.push_str(&text[last..]);
            lines_changed += 1;
            total += count;
            out.push(Effect::Replace { from: (line, 0), to: (line, text.chars().count()), text: made });
        }
        if total == 0 {
            out.push(Effect::Message(tf!("Nothing found for {}", parts[0])));
            return;
        }
        self.wrap_group(out, start);
        out.push(Effect::Caret(Self::clamp(t, (b.min(Self::last_line(t)), 0))));
        out.push(Effect::Message(tf!("{total} substitutions on {lines_changed} lines")));
    }

    /// The replacement of a match: `&` is the whole match, `\1` to `\9` the groups, `\n` a line ending, `\\` a backslash.
    fn expand(replacement: &str, caps: &regex::Captures<'_>) -> String {
        let mut out = String::new();
        let mut chars = replacement.chars();
        while let Some(c) = chars.next() {
            match c {
                '&' => out.push_str(caps.get(0).map_or("", |m| m.as_str())),
                '\\' => match chars.next() {
                    Some(d @ '0'..='9') => out.push_str(caps.get(d.to_digit(10).unwrap_or(0) as usize).map_or("", |m| m.as_str())),
                    Some('n') => out.push('\n'),
                    Some('t') => out.push('\t'),
                    Some(other) => out.push(other),
                    None => out.push('\\'),
                },
                other => out.push(other),
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A text being edited with Vim's keys, as `vim_host` would do it, for the tests.
    struct Sample {
        lines: Vec<String>,
        caret: Place,
        vim: Vim,
        undo: Vec<(Vec<String>, Place)>,
        redo: Vec<(Vec<String>, Place)>,
        grouped: bool,
        selection: Option<(Place, Place)>,
        messages: Vec<String>,
        asked: Vec<Effect>,
    }

    impl Sample {
        fn new(text: &str) -> Sample {
            Sample { lines: text.split('\n').map(str::to_string).collect(), caret: (0, 0), vim: Vim::default(), undo: Vec::new(), redo: Vec::new(), grouped: false, selection: None, messages: Vec::new(), asked: Vec::new() }
        }

        fn at(mut self, line: usize, col: usize) -> Sample {
            self.caret = (line, col);
            self
        }

        fn text(&self) -> String {
            self.lines.join("\n")
        }

        /// Types keys: letters as they are, `<Esc>`, `<CR>`, `<BS>`, `<C-r>` and the arrows in angle brackets.
        fn keys(&mut self, keys: &str) -> &mut Sample {
            let mut chars = keys.chars().peekable();
            while let Some(c) = chars.next() {
                if c == '<' {
                    let name: String = chars.by_ref().take_while(|c| *c != '>').collect();
                    let input = match name.as_str() {
                        "Esc" => Input::Esc,
                        "CR" => Input::Enter,
                        "BS" => Input::Backspace,
                        "lt" => Input::Char('<'),
                        n if n.starts_with("C-") => Input::Ctrl(n.chars().nth(2).unwrap_or('r')),
                        _ => Input::Esc,
                    };
                    self.feed(input);
                } else {
                    self.feed(Input::Char(c));
                }
            }
            self
        }

        fn snapshot(&mut self) {
            self.undo.push((self.lines.clone(), self.caret));
            self.redo.clear();
        }

        fn replace(&mut self, from: Place, to: Place, text: &str) {
            if !self.grouped {
                self.snapshot();
            }
            let head: String = self.lines[from.0].chars().take(from.1).collect();
            let tail: String = self.lines[to.0].chars().skip(to.1).collect();
            let rows: Vec<String> = format!("{head}{text}{tail}").split('\n').map(str::to_string).collect();
            self.lines.splice(from.0..=to.0, rows);
            self.caret.0 = self.caret.0.min(self.lines.len() - 1);
            self.caret.1 = self.caret.1.min(self.lines[self.caret.0].chars().count());
        }

        fn feed(&mut self, input: Input) {
            if self.vim.mode() == Mode::Insert {
                // The editor types what is typed.
                match input {
                    Input::Char(c) => {
                        let line = self.caret.0;
                        let (a, b) = (self.caret, self.caret);
                        self.replace(a, b, &c.to_string());
                        self.caret = (line, self.caret.1 + 1);
                    }
                    Input::Enter => {
                        let (a, b) = (self.caret, self.caret);
                        self.replace(a, b, "\n");
                        self.caret = (self.caret.0 + 1, 0);
                    }
                    Input::Backspace if self.caret.1 > 0 => {
                        let (a, b) = ((self.caret.0, self.caret.1 - 1), self.caret);
                        self.replace(a, b, "");
                        self.caret.1 -= 1;
                    }
                    _ => {}
                }
            }
            let effects = self.vim.press(&self.lines, self.caret, input);
            for effect in effects {
                self.apply(effect);
            }
        }

        fn apply(&mut self, effect: Effect) {
            match effect {
                Effect::Replace { from, to, text } => self.replace(from, to, &text),
                Effect::Caret(p) => {
                    self.caret = p;
                    self.selection = None;
                }
                Effect::Select { from, to } => {
                    self.selection = Some((from, to));
                    self.caret = to;
                }
                Effect::Undo => {
                    if let Some((lines, caret)) = self.undo.pop() {
                        self.redo.push((self.lines.clone(), self.caret));
                        self.lines = lines;
                        self.caret = caret;
                    }
                }
                Effect::Redo => {
                    if let Some((lines, caret)) = self.redo.pop() {
                        self.undo.push((self.lines.clone(), self.caret));
                        self.lines = lines;
                        self.caret = caret;
                    }
                }
                Effect::GroupBegin => {
                    if !self.grouped {
                        self.undo.push((self.lines.clone(), self.caret));
                        self.redo.clear();
                        self.grouped = true;
                    }
                }
                Effect::GroupEnd => self.grouped = false,
                Effect::Replay(keys) => {
                    self.vim.replaying = true;
                    for key in keys {
                        self.feed(key);
                    }
                    self.vim.replaying = false;
                }
                Effect::Message(m) => self.messages.push(m),
                other => self.asked.push(other),
            }
        }
    }

    const TEXT: &str = "The quick brown fox\njumps over (the lazy) dog\n\n  indented \"quoted text\" here\nlast line";

    fn after(keys: &str) -> String {
        let mut sample = Sample::new(TEXT);
        sample.keys(keys);
        sample.text()
    }

    fn caret_after(keys: &str) -> Place {
        let mut sample = Sample::new(TEXT);
        sample.keys(keys);
        sample.caret
    }

    #[test]
    fn the_modes_and_escape() {
        let mut s = Sample::new(TEXT);
        assert_eq!(s.vim.mode(), Mode::Normal);
        assert!(s.vim.status().contains("NORMAL"));
        s.keys("i");
        assert_eq!(s.vim.mode(), Mode::Insert);
        assert!(s.vim.status().contains("INSERT"));
        s.keys("<Esc>v");
        assert_eq!(s.vim.mode(), Mode::Visual);
        assert!(s.vim.status().contains("VISUAL"));
        s.keys("<Esc>");
        assert_eq!(s.vim.mode(), Mode::Normal);
        s.keys("V");
        assert!(s.vim.status().contains("VISUAL LINE"));
        s.keys("<Esc>");
        // Half a command, a prompt and a count are all let go of.
        s.keys("d<Esc>");
        assert_eq!(s.vim.status(), "-- NORMAL --");
        s.keys(":wq");
        assert_eq!(s.vim.status(), ":wq");
        s.keys("<Esc>");
        assert_eq!(s.vim.status(), "-- NORMAL --");
        // Typing in insert mode puts the text in, and Esc steps back one place.
        s.keys("Axyz<Esc>");
        assert_eq!(s.lines[0], "The quick brown foxxyz");
        assert_eq!(s.caret, (0, 21));
    }

    #[test]
    fn the_simple_motions() {
        assert_eq!(caret_after("l"), (0, 1));
        assert_eq!(caret_after("3l"), (0, 3));
        assert_eq!(caret_after("j"), (1, 0));
        assert_eq!(caret_after("jjj"), (3, 0));
        assert_eq!(caret_after("jjk"), (1, 0));
        assert_eq!(caret_after("h"), (0, 0));
        assert_eq!(caret_after("$"), (0, 18));
        assert_eq!(caret_after("$h0"), (0, 0));
        assert_eq!(caret_after("jjj^"), (3, 2));
        assert_eq!(caret_after("G"), (4, 0));
        assert_eq!(caret_after("Ggg"), (0, 0));
        assert_eq!(caret_after("2G"), (1, 0));
        assert_eq!(caret_after("100G"), (4, 0));
    }

    #[test]
    fn up_and_down_keep_the_column_they_started_at() {
        // From the end of a long line, through an empty one, and back to a long one.
        assert_eq!(caret_after("$jj"), (2, 0));
        assert_eq!(caret_after("$jjj"), (3, 28));
        assert_eq!(caret_after("llllllllljj"), (2, 0));
        assert_eq!(caret_after("llllllllljjk"), (1, 9));
    }

    #[test]
    fn the_word_motions() {
        assert_eq!(caret_after("w"), (0, 4));
        assert_eq!(caret_after("ww"), (0, 10));
        assert_eq!(caret_after("3w"), (0, 16));
        assert_eq!(caret_after("4w"), (1, 0));
        assert_eq!(caret_after("e"), (0, 2));
        assert_eq!(caret_after("ee"), (0, 8));
        assert_eq!(caret_after("wwb"), (0, 4));
        assert_eq!(caret_after("wb"), (0, 0));
        assert_eq!(caret_after("jb"), (0, 16));
        // Punctuation is a word of its own; a capital W goes by spaces.
        assert_eq!(caret_after("jwwww"), (1, 16));
        assert_eq!(caret_after("jwwW"), (1, 16));
        assert_eq!(caret_after("jWWW"), (1, 16));
        assert_eq!(caret_after("jEE"), (1, 9));
        assert_eq!(caret_after("jWWB"), (1, 6));
        // An empty line is a word.
        assert_eq!(caret_after("jw$w"), (2, 0));
        assert_eq!(caret_after("jj"), (2, 0));
        assert_eq!(caret_after("jwwwwwww"), (2, 0));
        assert_eq!(caret_after("jjb"), (1, 22));
        assert_eq!(caret_after("3jge"), (2, 0));
    }

    #[test]
    fn finding_a_character_and_the_matching_bracket() {
        assert_eq!(caret_after("fq"), (0, 4));
        assert_eq!(caret_after("tq"), (0, 3));
        assert_eq!(caret_after("fo"), (0, 12));
        assert_eq!(caret_after("fo;"), (0, 17));
        assert_eq!(caret_after("fo;,"), (0, 12));
        assert_eq!(caret_after("2fo"), (0, 17));
        assert_eq!(caret_after("$Fq"), (0, 4));
        assert_eq!(caret_after("$Tq"), (0, 5));
        assert_eq!(caret_after("tr;"), (0, 10));
        assert_eq!(caret_after("fz"), (0, 0));
        assert_eq!(caret_after("jf(%"), (1, 20));
        assert_eq!(caret_after("jf(%%"), (1, 11));
        assert_eq!(caret_after("j%"), (1, 20));
    }

    #[test]
    fn deleting_with_motions_and_counts() {
        assert_eq!(after("dw").lines().next(), Some("quick brown fox"));
        assert_eq!(after("2dw").lines().next(), Some("brown fox"));
        assert_eq!(after("d2w").lines().next(), Some("brown fox"));
        assert_eq!(after("2d2w").lines().next(), Some(""));
        assert_eq!(after("wde").lines().next(), Some("The  brown fox"));
        assert_eq!(after("$db").lines().next(), Some("The quick brown x"));
        assert_eq!(after("d$").lines().next(), Some(""));
        assert_eq!(after("wd0").lines().next(), Some("quick brown fox"));
        assert_eq!(after("wd^").lines().next(), Some("quick brown fox"));
        assert_eq!(after("dfq").lines().next(), Some("uick brown fox"));
        assert_eq!(after("dtq").lines().next(), Some("quick brown fox"));
        assert_eq!(after("$dFq").lines().next(), Some("The x"));
        // The last word on a line doesn't take the line break with it.
        assert_eq!(after("$dw").lines().take(2).collect::<Vec<_>>(), ["The quick brown fo", "jumps over (the lazy) dog"]);
        assert_eq!(after("x").lines().next(), Some("he quick brown fox"));
        assert_eq!(after("3x").lines().next(), Some(" quick brown fox"));
        assert_eq!(after("$X").lines().next(), Some("The quick brown fx"));
        assert_eq!(after("D").lines().next(), Some(""));
        assert_eq!(after("wD").lines().next(), Some("The "));
    }

    #[test]
    fn deleting_and_yanking_lines() {
        assert_eq!(after("dd").lines().next(), Some("jumps over (the lazy) dog"));
        assert_eq!(after("2dd").lines().next(), Some(""));
        assert_eq!(after("Gdd").lines().last(), Some("  indented \"quoted text\" here"));
        assert_eq!(after("djp"), "\nThe quick brown fox\njumps over (the lazy) dog\n  indented \"quoted text\" here\nlast line");
        assert_eq!(after("dG"), "");
        assert_eq!(after("jdgg"), "\n  indented \"quoted text\" here\nlast line");
        let mut s = Sample::new(TEXT);
        s.keys("yyjp");
        assert_eq!(s.lines[..3], ["The quick brown fox", "jumps over (the lazy) dog", "The quick brown fox"]);
        assert_eq!(s.caret, (2, 0));
        s.keys("P");
        assert_eq!(s.lines[2], "The quick brown fox");
        assert_eq!(s.lines[3], "The quick brown fox");
        let mut s = Sample::new(TEXT);
        s.keys("3yyGp");
        assert_eq!(s.lines.len(), 8);
        assert_eq!(s.lines[5], "The quick brown fox");
        assert_eq!(s.lines[7], "");
        let mut s = Sample::new(TEXT);
        s.keys("2Y3jP");
        assert_eq!(s.lines[3], "The quick brown fox");
        assert_eq!(s.lines[4], "jumps over (the lazy) dog");
    }

    #[test]
    fn changing() {
        assert_eq!(after("cwfast<Esc>").lines().next(), Some("fast quick brown fox"));
        assert_eq!(after("wcwslow<Esc>").lines().next(), Some("The slow brown fox"));
        assert_eq!(after("2cwA<Esc>").lines().next(), Some("A brown fox"));
        assert_eq!(after("cecat<Esc>").lines().next(), Some("cat quick brown fox"));
        assert_eq!(after("c$end<Esc>").lines().next(), Some("end"));
        assert_eq!(after("wCjam<Esc>").lines().next(), Some("The jam"));
        assert_eq!(after("ccnew<Esc>").lines().next(), Some("new"));
        assert_eq!(after("Snew<Esc>").lines().next(), Some("new"));
        assert_eq!(after("sA<Esc>").lines().next(), Some("Ahe quick brown fox"));
        assert_eq!(after("ctqX<Esc>").lines().next(), Some("Xquick brown fox"));
        // A change is one undo.
        let mut s = Sample::new(TEXT);
        s.keys("cwslow<Esc>");
        assert_eq!(s.lines[0], "slow quick brown fox");
        s.keys("u");
        assert_eq!(s.lines[0], "The quick brown fox");
    }

    #[test]
    fn inserting_and_opening_lines() {
        assert_eq!(after("ihello <Esc>").lines().next(), Some("hello The quick brown fox"));
        assert_eq!(after("ahello <Esc>").lines().next(), Some("Thello he quick brown fox"));
        assert_eq!(after("Ahello<Esc>").lines().next(), Some("The quick brown foxhello"));
        assert_eq!(after("jjjIhello <Esc>").lines().nth(3), Some("  hello indented \"quoted text\" here"));
        assert_eq!(after("onew<Esc>").lines().take(3).collect::<Vec<_>>(), ["The quick brown fox", "new", "jumps over (the lazy) dog"]);
        assert_eq!(after("Onew<Esc>").lines().take(2).collect::<Vec<_>>(), ["new", "The quick brown fox"]);
        assert_eq!(after("jjjonew<Esc>").lines().nth(4), Some("  new"));
        assert_eq!(after("3ix<Esc>").lines().next(), Some("xxxThe quick brown fox"));
        assert_eq!(after("2Aab<Esc>").lines().next(), Some("The quick brown foxabab"));
        assert_eq!(caret_after("ixy<Esc>"), (0, 1));
    }

    #[test]
    fn undo_redo_and_the_dot() {
        let mut s = Sample::new(TEXT);
        s.keys("dwdw");
        assert_eq!(s.lines[0], "brown fox");
        s.keys("u");
        assert_eq!(s.lines[0], "quick brown fox");
        s.keys("u");
        assert_eq!(s.lines[0], "The quick brown fox");
        s.keys("<C-r>");
        assert_eq!(s.lines[0], "quick brown fox");
        s.keys("<C-r>");
        assert_eq!(s.lines[0], "brown fox");
        // The dot.
        let mut s = Sample::new(TEXT);
        s.keys("dw.");
        assert_eq!(s.lines[0], "brown fox");
        s.keys("u");
        assert_eq!(s.lines[0], "quick brown fox");
        let mut s = Sample::new(TEXT);
        s.keys("ciwA<Esc>w.");
        assert_eq!(s.lines[0], "A A brown fox");
        let mut s = Sample::new(TEXT);
        s.keys("A;<Esc>j.");
        assert_eq!(s.lines[0], "The quick brown fox;");
        assert_eq!(s.lines[1], "jumps over (the lazy) dog;");
        let mut s = Sample::new(TEXT);
        s.keys("x3.");
        assert_eq!(s.lines[0], "quick brown fox");
        let mut s = Sample::new(TEXT);
        s.keys("dd.");
        assert_eq!(s.lines[0], "");
        assert_eq!(s.lines.len(), 3);
        let mut s = Sample::new(TEXT);
        s.keys("onew<Esc>j.");
        assert_eq!(s.lines.len(), 7);
        assert_eq!(s.lines[3], "new");
        // A yank is not a change, so the dot repeats the one before it.
        let mut s = Sample::new(TEXT);
        s.keys("xyyj.");
        assert_eq!(s.lines[1], "umps over (the lazy) dog");
        // With nothing to repeat, the dot does nothing.
        assert_eq!(after("."), TEXT);
    }

    #[test]
    fn text_objects_with_an_operator() {
        assert_eq!(after("wdiw").lines().next(), Some("The  brown fox"));
        assert_eq!(after("wdaw").lines().next(), Some("The brown fox"));
        assert_eq!(after("wd2aw").lines().next(), Some("The fox"));
        assert_eq!(after("wdiW").lines().next(), Some("The  brown fox"));
        assert_eq!(after("jfzdi(").lines().nth(1), Some("jumps over () dog"));
        assert_eq!(after("jf(da(").lines().nth(1), Some("jumps over  dog"));
        assert_eq!(after("jftdib").lines().nth(1), Some("jumps over () dog"));
        assert_eq!(after("jftcab(x)<Esc>").lines().nth(1), Some("jumps over (x) dog"));
        assert_eq!(after("jjjfqdi\"").lines().nth(3), Some("  indented \"\" here"));
        assert_eq!(after("jjjfqda\"").lines().nth(3), Some("  indented here"));
        assert_eq!(after("jjjfqci\"new<Esc>").lines().nth(3), Some("  indented \"new\" here"));
        assert_eq!(after("jjjdi\"").lines().nth(3), Some("  indented \"\" here"));
        // A paragraph is the lines up to a blank one.
        assert_eq!(after("dip"), "\n  indented \"quoted text\" here\nlast line");
        assert_eq!(after("dap"), "  indented \"quoted text\" here\nlast line");
        assert_eq!(after("yipGp").lines().count(), 7);
        // Nothing to find leaves the text alone.
        assert_eq!(after("di["), TEXT);
        assert_eq!(after("di{"), TEXT);
        let mut s = Sample::new("<p>Hello <b>big</b> world</p>");
        s.keys("fbdit");
        assert_eq!(s.text(), "<p>Hello <b></b> world</p>");
        let mut s = Sample::new("<p>Hello <b>big</b> world</p>");
        s.keys("fbdat");
        assert_eq!(s.text(), "<p>Hello  world</p>");
        let mut s = Sample::new("<p>Hello <b>big</b> world</p>");
        s.keys("fbd2it");
        assert_eq!(s.text(), "<p></p>");
    }

    #[test]
    fn brackets_across_lines_take_the_lines_between() {
        let mut s = Sample::new("fn main() {\n    one();\n    two();\n}\nafter").at(1, 4);
        s.keys("di{");
        assert_eq!(s.text(), "fn main() {\n}\nafter");
        let mut s = Sample::new("fn main() {\n    one();\n    two();\n}\nafter").at(1, 4);
        s.keys("da{");
        assert_eq!(s.text(), "fn main() \nafter");
        let mut s = Sample::new("a [b [c] d] e").at(0, 7);
        s.keys("di[");
        assert_eq!(s.text(), "a [b [] d] e");
        let mut s = Sample::new("a [b [c] d] e").at(0, 7);
        s.keys("d2i[");
        assert_eq!(s.text(), "a [] e");
        let mut s = Sample::new("{ \"k\": [1, (2)] }").at(0, 13);
        s.keys("diB");
        assert_eq!(s.text(), "{}");
    }

    #[test]
    fn yanking_putting_and_registers() {
        let mut s = Sample::new(TEXT);
        s.keys("ywP");
        assert_eq!(s.lines[0], "The The quick brown fox");
        let mut s = Sample::new(TEXT);
        s.keys("yiwwP");
        assert_eq!(s.lines[0], "The Thequick brown fox");
        let mut s = Sample::new(TEXT);
        s.keys("dwwP");
        assert_eq!(s.lines[0], "quick The brown fox");
        let mut s = Sample::new(TEXT);
        s.keys("xp");
        assert_eq!(s.lines[0], "hTe quick brown fox");
        let mut s = Sample::new(TEXT);
        s.keys("\"ayiww\"byiw0\"ap\"bp");
        assert_eq!(s.lines[0], "TThequickhe quick brown fox");
        // A capital register adds to the small one.
        let mut s = Sample::new(TEXT);
        s.keys("\"ayyj\"Ayy");
        assert_eq!(s.vim.register('a'), Some(("The quick brown fox\njumps over (the lazy) dog\n".to_string(), true)));
        let mut s = Sample::new(TEXT);
        s.keys("\"_ddjp");
        assert_eq!(s.lines.len(), 4);
        // A delete doesn't touch what was yanked into register 0.
        let mut s = Sample::new(TEXT);
        s.keys("yiwjdd");
        assert_eq!(s.vim.register('0'), Some(("The".to_string(), false)));
        // A count puts it again.
        let mut s = Sample::new(TEXT);
        s.keys("yl3p");
        assert_eq!(s.lines[0], "TTTThe quick brown fox");
    }

    #[test]
    fn joining_replacing_and_changing_case() {
        assert_eq!(after("J").lines().next(), Some("The quick brown fox jumps over (the lazy) dog"));
        assert_eq!(after("3J").lines().next(), Some("The quick brown fox jumps over (the lazy) dog"));
        assert_eq!(after("rX").lines().next(), Some("Xhe quick brown fox"));
        assert_eq!(after("3rx").lines().next(), Some("xxx quick brown fox"));
        assert_eq!(after("rx3l").lines().next(), Some("xhe quick brown fox"));
        assert_eq!(after("~").lines().next(), Some("the quick brown fox"));
        assert_eq!(after("4~").lines().next(), Some("tHE quick brown fox"));
        assert_eq!(after("gUw").lines().next(), Some("THE quick brown fox"));
        assert_eq!(after("gUU").lines().next(), Some("THE QUICK BROWN FOX"));
        assert_eq!(after("guu").lines().next(), Some("the quick brown fox"));
        assert_eq!(after("g~iw").lines().next(), Some("tHE quick brown fox"));
        assert_eq!(after(">>").lines().next(), Some("    The quick brown fox"));
        assert_eq!(after(">>j<<").lines().take(2).collect::<Vec<_>>(), ["    The quick brown fox", "jumps over (the lazy) dog"]);
        assert_eq!(after(">j").lines().nth(1), Some("    jumps over (the lazy) dog"));
    }

    #[test]
    fn searching() {
        let mut s = Sample::new(TEXT);
        s.keys("/o<CR>");
        assert_eq!(s.caret, (0, 12));
        s.keys("n");
        assert_eq!(s.caret, (0, 17));
        s.keys("n");
        assert_eq!(s.caret, (1, 6));
        s.keys("N");
        assert_eq!(s.caret, (0, 17));
        s.keys("?The<CR>");
        assert_eq!(s.caret, (0, 0));
        // Round the end of the text.
        let mut s = Sample::new(TEXT).at(4, 0);
        s.keys("/quick<CR>");
        assert_eq!(s.caret, (0, 4));
        // The word under the cursor.
        let mut s = Sample::new("one two one three one").at(0, 0);
        s.keys("*");
        assert_eq!(s.caret, (0, 8));
        s.keys("*");
        assert_eq!(s.caret, (0, 18));
        s.keys("#");
        assert_eq!(s.caret, (0, 8));
        s.keys("n");
        assert_eq!(s.caret, (0, 0));
        // `*` finds whole words only.
        let mut s = Sample::new("cat concat cat").at(0, 0);
        s.keys("*");
        assert_eq!(s.caret, (0, 11));
        // A search is a motion: with an operator it takes the text up to the match.
        let mut s = Sample::new(TEXT);
        s.keys("/quick<CR>0dn");
        assert_eq!(s.lines[0], "quick brown fox");
        let mut s = Sample::new(TEXT);
        s.keys("/nothing here<CR>");
        assert_eq!(s.caret, (0, 0));
        assert!(!s.messages.is_empty());
        // The count: the third match.
        let mut s = Sample::new(TEXT);
        s.keys("/o<CR>");
        s.keys("2n");
        assert_eq!(s.caret, (1, 6));
    }

    #[test]
    fn colon_commands() {
        let mut s = Sample::new(TEXT);
        s.keys(":s/quick/slow/<CR>");
        assert_eq!(s.lines[0], "The slow brown fox");
        let mut s = Sample::new("a a a\na a a\na a a");
        s.keys(":s/a/b/<CR>");
        assert_eq!(s.text(), "b a a\na a a\na a a");
        let mut s = Sample::new("a a a\na a a\na a a");
        s.keys(":s/a/b/g<CR>");
        assert_eq!(s.text(), "b b b\na a a\na a a");
        assert!(s.messages.iter().any(|m| m.contains('3')));
        let mut s = Sample::new("a a a\na a a\na a a");
        s.keys(":%s/a/b/g<CR>");
        assert_eq!(s.text(), "b b b\nb b b\nb b b");
        s.keys("u");
        assert_eq!(s.text(), "a a a\na a a\na a a");
        let mut s = Sample::new("a a a\na a a\na a a");
        s.keys(":2,3s/a/b/<CR>");
        assert_eq!(s.text(), "a a a\nb a a\nb a a");
        let mut s = Sample::new("a a a\na a a\na a a");
        s.keys(":2s/a/b/g<CR>");
        assert_eq!(s.text(), "a a a\nb b b\na a a");
        let mut s = Sample::new("a a a\na a a\na a a");
        s.keys(":.,$s/a/b/<CR>");
        assert_eq!(s.text(), "b a a\nb a a\nb a a");
        // Groups and the whole match in the replacement.
        let mut s = Sample::new("john smith");
        s.keys(r":s/(\w+) (\w+)/\2, \1/<CR>");
        assert_eq!(s.text(), "smith, john");
        let mut s = Sample::new("abc");
        s.keys(":s/b/[&]/<CR>");
        assert_eq!(s.text(), "a[b]c");
        let mut s = Sample::new("Abc abc");
        s.keys(":s/abc/x/gi<CR>");
        assert_eq!(s.text(), "x x");
        let mut s = Sample::new("a/b");
        s.keys(":s#/#-#<CR>");
        assert_eq!(s.text(), "a-b");
        // From a selection.
        let mut s = Sample::new("a\na\na\na");
        s.keys("Vj:s/a/b/<CR>");
        assert_eq!(s.text(), "b\nb\na\na");
        // A line number goes there.
        let mut s = Sample::new(TEXT);
        s.keys(":4<CR>");
        assert_eq!(s.caret, (3, 2));
        let mut s = Sample::new(TEXT);
        s.keys(":$<CR>");
        assert_eq!(s.caret.0, 4);
        // Saving and leaving are asked of the editor.
        let mut s = Sample::new(TEXT);
        s.keys(":w<CR>:q<CR>:q!<CR>:wq<CR>:x<CR>:e other.txt<CR>");
        assert_eq!(s.asked, [Effect::Write, Effect::Quit { force: false }, Effect::Quit { force: true }, Effect::WriteQuit, Effect::WriteQuit, Effect::Edit("other.txt".to_string())]);
        let mut s = Sample::new(TEXT);
        s.keys("ZZ");
        assert_eq!(s.asked, [Effect::WriteQuit]);
        let mut s = Sample::new(TEXT);
        s.keys(":2d<CR>");
        assert_eq!(s.lines.len(), 4);
        let mut s = Sample::new(TEXT);
        s.keys(":nonsense<CR>");
        assert_eq!(s.messages.len(), 1);
        // Backspace takes a typed letter back, and then leaves the line.
        let mut s = Sample::new(TEXT);
        s.keys(":wq<BS><BS>");
        assert_eq!(s.vim.status(), ":");
        s.keys("<BS>");
        assert_eq!(s.vim.status(), "-- NORMAL --");
    }

    #[test]
    fn visual_mode() {
        let mut s = Sample::new(TEXT);
        s.keys("vwd");
        assert_eq!(s.lines[0], "uick brown fox");
        let mut s = Sample::new(TEXT);
        s.keys("vee");
        assert_eq!(s.selection, Some(((0, 0), (0, 9))));
        s.keys("y");
        assert_eq!(s.vim.register('"'), Some(("The quick".to_string(), false)));
        assert_eq!(s.vim.mode(), Mode::Normal);
        let mut s = Sample::new(TEXT);
        s.keys("Vjd");
        assert_eq!(s.text(), "\n  indented \"quoted text\" here\nlast line");
        let mut s = Sample::new(TEXT);
        s.keys("wviwy$p");
        assert_eq!(s.lines[0], "The quick brown foxquick");
        let mut s = Sample::new(TEXT);
        s.keys("viwc");
        s.keys("A<Esc>");
        assert_eq!(s.lines[0], "A quick brown fox");
        let mut s = Sample::new(TEXT);
        s.keys("wvawd");
        assert_eq!(s.lines[0], "The brown fox");
        let mut s = Sample::new(TEXT);
        s.keys("jf(vi(d");
        assert_eq!(s.lines[1], "jumps over () dog");
        // The other end of the selection.
        let mut s = Sample::new(TEXT);
        s.keys("wvllohd");
        assert_eq!(s.lines[0], "Theck brown fox");
        // The selection grows backwards, too.
        let mut s = Sample::new(TEXT).at(0, 8);
        s.keys("vhhd");
        assert_eq!(s.lines[0], "The qu brown fox");
        let mut s = Sample::new(TEXT);
        s.keys("vlU");
        assert_eq!(s.lines[0], "THe quick brown fox");
        let mut s = Sample::new(TEXT);
        s.keys("vl~");
        assert_eq!(s.lines[0], "tHe quick brown fox");
        let mut s = Sample::new(TEXT);
        s.keys("Vj>");
        assert_eq!(s.lines[..2], ["    The quick brown fox", "    jumps over (the lazy) dog"]);
        let mut s = Sample::new(TEXT);
        s.keys("vjJ");
        assert_eq!(s.lines[0], "The quick brown fox jumps over (the lazy) dog");
        let mut s = Sample::new(TEXT);
        s.keys("vlrx");
        assert_eq!(s.lines[0], "xxe quick brown fox");
        // Putting over a selection swaps the text with what was yanked.
        let mut s = Sample::new(TEXT);
        s.keys("yiwwviwp");
        assert_eq!(s.lines[0], "The The brown fox");
        assert_eq!(s.vim.register('"'), Some(("quick".to_string(), false)));
        let mut s = Sample::new(TEXT);
        s.keys("yyjVp");
        assert_eq!(s.lines[..3], ["The quick brown fox", "The quick brown fox", ""]);
        // Visual mode and counts.
        let mut s = Sample::new(TEXT);
        s.keys("v3ld");
        assert_eq!(s.lines[0], "quick brown fox");
        let mut s = Sample::new(TEXT);
        s.keys("vip");
        assert_eq!(s.selection.map(|(a, b)| (a.0, b.0)), Some((0, 1)));
        let mut s = Sample::new(TEXT);
        s.keys("vv");
        assert_eq!(s.vim.mode(), Mode::Normal);
        let mut s = Sample::new(TEXT);
        s.keys("vV");
        assert_eq!(s.vim.mode(), Mode::VisualLine);
    }

    #[test]
    fn a_count_and_a_register_before_an_operator() {
        let mut s = Sample::new(TEXT);
        s.keys("\"a2yyG\"ap");
        assert_eq!(s.lines.len(), 7);
        assert_eq!(s.lines[5], "The quick brown fox");
        assert_eq!(s.lines[6], "jumps over (the lazy) dog");
        let mut s = Sample::new(TEXT);
        s.keys("2\"ayy");
        assert_eq!(s.vim.register('a').map(|r| r.0.lines().count()), Some(2));
    }

    #[test]
    fn keys_that_mean_nothing_are_let_go_of() {
        let mut s = Sample::new(TEXT);
        s.keys("dq");
        assert_eq!(s.vim.status(), "-- NORMAL --");
        s.keys("dd");
        assert_eq!(s.lines.len(), 4);
        s.keys("Z");
        s.keys("Q");
        assert_eq!(s.asked, [Effect::Quit { force: true }]);
    }

    #[test]
    fn arrows_move_like_the_letters() {
        let mut s = Sample::new(TEXT);
        s.feed(Input::Right);
        s.feed(Input::Down);
        assert_eq!(s.caret, (1, 1));
        s.feed(Input::Left);
        s.feed(Input::Up);
        assert_eq!(s.caret, (0, 0));
    }

    #[test]
    fn a_typed_insert_is_one_undo() {
        let mut s = Sample::new(TEXT);
        s.keys("Ahello world<Esc>");
        assert_eq!(s.lines[0], "The quick brown foxhello world");
        s.keys("u");
        assert_eq!(s.lines[0], "The quick brown fox");
    }
}
