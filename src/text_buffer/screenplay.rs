//! Screenplays written in Fountain, laid out as they're typed (see `crate::fountain`): Enter and Tab move between the
//! elements, and scene headings and character names come out in capitals. The text stays plain Fountain.

use super::*;

impl TextBuffer {
    /// Whether the keys of a screenplay apply: a script's file, a single caret, nothing selected, and the caret at the
    /// end of its line (the keys only start new elements; in the middle of a line they do what they always do).
    fn screenplay_ready(&self) -> bool {
        self.screenplay && edit_prefs().screenplay_keys && !self.has_multi() && !self.has_selection() && !self.is_block() && !self.is_rows() && !self.read_only
    }

    fn at_line_end(&self) -> bool {
        let s = self.lines.get(self.caret_line);
        self.caret_col == visual_of(&s, s.chars().count())
    }

    /// Runs `ask` on the script's lines, which it can read.
    fn ask_screenplay<R>(&self, ask: impl FnOnce(&crate::fountain::Lines) -> R) -> R {
        let get = |i: usize| self.lines.get(i.min(self.lines.len() - 1)).clone();
        ask(&crate::fountain::Lines { len: self.lines.len(), get: &get })
    }

    fn cue_here(&self) -> bool {
        self.cue_line == Some(self.caret_line)
    }

    /// Puts in what Tab or Enter has decided on.
    fn apply_screenplay_edit(&mut self, edit: crate::fountain::Edit) {
        let line = self.caret_line;
        self.push_undo(None);
        self.collapse_to_caret();
        if let Some(text) = edit.set_line {
            self.set_line(line, text);
        }
        if !edit.rows.is_empty() {
            self.lines.replace_range(edit.insert_at, edit.insert_at, edit.rows.into_iter().map(Arc::from).collect());
        }
        let (to_line, to_col) = edit.caret;
        self.caret_line = to_line.min(self.lines.len() - 1);
        let s = self.lines.get(self.caret_line).clone();
        self.caret_col = visual_of(&s, to_col);
        self.collapse_to_caret();
        self.set_desired_col();
        self.cue_line = edit.cue.then_some(self.caret_line);
        self.settle_cursor();
        self.edited();
    }

    /// Enter in a script. True if it did something; if not, Enter goes on as usual.
    pub(super) fn screenplay_enter(&mut self) -> bool {
        if !self.screenplay_ready() || !self.at_line_end() {
            return false;
        }
        let (line, cue) = (self.caret_line, self.cue_here());
        match self.ask_screenplay(|lines| crate::fountain::on_enter(lines, line, cue)) {
            Some(edit) => {
                self.apply_screenplay_edit(edit);
                true
            }
            None => {
                self.cue_line = None;
                false
            }
        }
    }

    /// Tab in a script. True if it did something; if not, Tab goes on as usual.
    pub(super) fn screenplay_tab(&mut self) -> bool {
        if !self.screenplay_ready() {
            return false;
        }
        let (line, cue, at_end) = (self.caret_line, self.cue_here(), self.at_line_end());
        match self.ask_screenplay(|lines| crate::fountain::on_tab(lines, line, cue, at_end)) {
            Some(edit) => {
                self.apply_screenplay_edit(edit);
                true
            }
            None => false,
        }
    }

    /// After a character is typed at the end of a line: a heading or a name comes out in capitals.
    pub(super) fn screenplay_typed(&mut self) {
        if !self.screenplay_ready() || !self.at_line_end() {
            return;
        }
        let (line, cue) = (self.caret_line, self.cue_here());
        if let Some(text) = self.ask_screenplay(|lines| crate::fountain::capitalised(lines, line, cue)) {
            let end = visual_of(&text, text.chars().count());
            self.set_line(line, text);
            self.caret_col = end;
            self.collapse_to_caret();
        }
    }
}
