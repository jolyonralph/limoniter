//! Comparisons to stage from, and the quick view of one change. A file in the Source control panel opens as a
//! comparison: for a changed file, what's in the next commit (left, read-only) against the file itself (right,
//! editable); for a staged file, the last commit (left) against what's in the next commit (right). In each, the
//! selected lines, or the change the cursor is in, can be staged, unstaged or undone, one change at a time with the
//! arrows between the sides. Clicking a change's mark in an editor's margin opens a small view of just that change.

use super::*;
use crate::codec::TextFormat;
use crate::git;
use crate::git_lines::Lines;
use std::time::{Instant, SystemTime};

/// Which of the two lists the comparison was opened from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitDiffKind {
    /// What stays behind: the next commit's version against the file.
    Changes,
    /// What will be committed: the last commit against the next commit's version.
    Staged,
}

/// What a Git comparison tab knows of where it came from.
#[derive(Clone, Debug)]
pub struct GitDiff {
    pub root: PathBuf,
    pub relative: String,
    pub kind: GitDiffKind,
    /// Git's own index file and how it was last seen, to read the next commit's version again when it changes.
    index_path: Option<PathBuf>,
    index_seen: Option<(u64, Option<SystemTime>)>,
    looked: Option<Instant>,
}

/// What a button or arrow does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Do {
    /// The file's change goes into the next commit.
    Stage,
    /// The next commit's change goes back out of it.
    Unstage,
    /// The file goes back to what the next commit has, as an edit.
    Undo,
}

/// An action on lines of the right-hand side, first to last.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GitAct {
    pub what: Do,
    pub from: usize,
    pub to: usize,
}

/// Which end of the strip between the sides an arrow sits at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrow {
    Left,
    Right,
}

impl Do {
    pub fn with_lines(self, from: usize, to: usize) -> GitAct {
        GitAct { what: self, from, to }
    }

    /// What hovering over an arrow says.
    pub fn tip(self, _kind: GitDiffKind) -> &'static str {
        match self {
            Do::Stage => "Put this change in the next commit",
            Do::Unstage => "Take this change out of the next commit",
            Do::Undo => "Undo this change: the file goes back to what's in the next commit",
        }
    }
}

/// Which actions are allowed: [stage or unstage, undo]. Undoing edits the file, so it needs the file to be open
/// for editing; staging only writes Git's copy.
pub fn can_change(kind: GitDiffKind, right_locked: bool) -> [bool; 2] {
    match kind {
        GitDiffKind::Changes => [!right_locked, !right_locked],
        GitDiffKind::Staged => [true, false],
    }
}

/// The arrows each change gets, and the end of the strip each sits at.
pub fn arrows(kind: GitDiffKind, can: [bool; 2]) -> Vec<(Do, Arrow)> {
    let mut found = Vec::new();
    match kind {
        GitDiffKind::Changes => {
            if can[0] {
                found.push((Do::Stage, Arrow::Left));
            }
            if can[1] {
                found.push((Do::Undo, Arrow::Right));
            }
        }
        GitDiffKind::Staged => {
            if can[0] {
                found.push((Do::Unstage, Arrow::Left));
            }
        }
    }
    found
}

/// The right side's lines a change covers, first and last: a change that only takes lines out is counted on the
/// line above, where the margin marks it.
pub fn change_lines(right: &Range<usize>) -> (usize, usize) {
    if right.is_empty() {
        let line = right.start.saturating_sub(1);
        (line, line)
    } else {
        (right.start, right.end - 1)
    }
}

/// The lines of the right side the buttons act on: the selected ones, or the change the cursor is in. A selection
/// on the left side is taken as the changes it touches.
pub(super) fn target_lines(dv: &DiffView, docs: [&Document; 2]) -> Option<(usize, usize)> {
    let side = dv.active;
    let text = &docs[side].text;
    if text.has_selection() {
        let (from, to) = crate::app::git_host::selected_lines(text);
        if side == 1 {
            return Some((from, to));
        }
        let touched: Vec<(usize, usize)> = engine::changes(&dv.chunks).filter(|(_, chunk)| chunk.left.start <= to + 1 && (chunk.left.end > from || chunk.left.is_empty() && chunk.left.start >= from)).map(|(_, chunk)| change_lines(&chunk.right)).collect();
        let first = touched.iter().map(|t| t.0).min()?;
        let last = touched.iter().map(|t| t.1).max()?;
        return Some((first, last));
    }
    let at = dv.difference_here(docs)?;
    Some(change_lines(&dv.chunks[at].right))
}

/// The buttons over a Git comparison. `target` is what they'd act on, if anything.
pub fn toolbar(ui: &mut Ui, kind: GitDiffKind, target: Option<(usize, usize)>, can: [bool; 2]) -> Vec<GitAct> {
    let mut acts = Vec::new();
    let ready = |allowed: bool| allowed && target.is_some();
    let (from, to) = target.unwrap_or((0, 0));
    match kind {
        GitDiffKind::Changes => {
            if ui.add_enabled(ready(can[0]), Button::new(crate::i18n::tr("Stage"))).on_hover_text(crate::i18n::tr("Put the selected lines, or the change the cursor is in, in the next commit")).clicked() {
                acts.push(Do::Stage.with_lines(from, to));
            }
            if ui.add_enabled(ready(can[1]), Button::new(crate::i18n::tr("Undo"))).on_hover_text(crate::i18n::tr("Put the selected lines, or the change the cursor is in, back as the next commit has them. An edit, which Undo takes back")).clicked() {
                acts.push(Do::Undo.with_lines(from, to));
            }
        }
        GitDiffKind::Staged => {
            if ui.add_enabled(ready(can[0]), Button::new(crate::i18n::tr("Unstage the selected lines"))).on_hover_text(crate::i18n::tr("Take the selected lines, or the change the cursor is in, out of the next commit. The file itself isn't touched")).clicked() {
                acts.push(Do::Unstage.with_lines(from, to));
            }
        }
    }
    acts
}

/// A read-only document of lines, as a version of a file from Git.
fn lines_doc(name: &str, lines: Vec<Arc<str>>) -> Document {
    let mut doc = Document::untitled(name.to_string(), &PRESETS[0]);
    doc.text.splice_lines(0, 1, lines);
    doc.text.mark_saved();
    doc.set_read_only(true);
    doc
}

/// A version of a file from Git as lines, read in the given format; empty when it wasn't there.
fn version_lines(root: &Path, revision: &str, relative: &str, format: &TextFormat) -> Vec<String> {
    let mut format = format.clone();
    git::file_at(root, revision, relative).map(|bytes| codec::decode(&bytes, &mut format).lines).unwrap_or_default()
}

/// A version of a file from Git as lines with their own endings, read in the open file's format; empty when it
/// wasn't there.
fn version_with_endings(root: &Path, revision: &str, relative: &str, format: &TextFormat) -> Lines {
    let mut format = format.clone();
    let decoded = git::file_at(root, revision, relative).map(|bytes| codec::decode(&bytes, &mut format));
    decoded.map_or_else(|| Lines::from_bytes(&[]), |decoded| Lines::from_decoded(&decoded, format.has_bom))
}

/// Only a file in UTF-8 (or plain ASCII) can be staged a part at a time: the next commit's version is made as text.
fn can_stage_in_parts(doc: &Document) -> Result<(), String> {
    if matches!(doc.text.format.charset.id.as_str(), "utf-8" | "us-ascii") {
        Ok(())
    } else {
        Err(crate::i18n::tr("Only a UTF-8 file can be committed a change at a time. Press + beside it in Source control to put the whole file in.").into())
    }
}

/// Puts the changes on lines `from` to `to` of the file as `doc` has it into the next commit, and nothing else; each
/// line keeps its own ending.
fn stage_range(root: &Path, relative: &str, doc: &Document, from: usize, to: usize) -> Result<String, String> {
    can_stage_in_parts(doc)?;
    let staged = version_with_endings(root, "", relative, &doc.text.format);
    let working = Lines::from_document(&doc.text, staged.bom);
    let Some(picks) = git::pick_lines(&staged.text, &working.text, from, to, true) else {
        return Err(crate::i18n::tr("None of those lines has a change that isn't in the next commit already.").into());
    };
    git::stage_lines(root, relative, &Lines::picked(&picks, &staged, &working).ending_like(&staged))?;
    Ok(crate::i18n::tf!("Put the changes on lines {} to {} in the next commit", from + 1, to + 1))
}

/// Takes the changes on lines `from` to `to` of the next commit's version back out of it, line by line, so it's as
/// the last commit has them there. Only Git's copy changes; each line keeps its own ending.
fn unstage_range(root: &Path, relative: &str, from: usize, to: usize) -> Result<String, String> {
    if git::file_at(root, "", relative).is_none() {
        return Err(crate::i18n::tr("That file isn't in the next commit.").into());
    }
    let format = TextFormat::default();
    let head = version_with_endings(root, "HEAD", relative, &format);
    let index = version_with_endings(root, "", relative, &format);
    let Some(picks) = git::pick_lines(&head.text, &index.text, from, to, false) else {
        return Err(crate::i18n::tr("None of those lines has a change in the next commit.").into());
    };
    git::stage_lines(root, relative, &Lines::picked(&picks, &head, &index).ending_like(&index))?;
    Ok(crate::i18n::tf!("Took the changes on lines {} to {} out of the next commit", from + 1, to + 1))
}

/// Puts the changes on lines `from` to `to` of the file back as the next commit has them: one edit, each line put
/// in keeping the ending it has there and lines left alone keeping theirs.
fn undo_range(root: &Path, relative: &str, doc: &mut Document, from: usize, to: usize) -> Result<(), String> {
    if doc.text.read_only {
        return Err(crate::i18n::tf!("{} is read-only here.", doc.name()));
    }
    let index = version_with_endings(root, "", relative, &doc.text.format);
    let now = Lines::from_document(&doc.text, index.bom);
    let Some(picks) = git::pick_lines(&index.text, &now.text, from, to, false) else {
        return Err(crate::i18n::tr("None of those lines has a change from what's in the next commit.").into());
    };
    let wanted = Lines::picked(&picks, &index, &now);
    let same_start = now.text.iter().zip(&wanted.text).take_while(|(a, b)| a == b).count();
    let same_end = now.text[same_start..].iter().rev().zip(wanted.text[same_start..].iter().rev()).take_while(|(a, b)| a == b).count();
    let last = wanted.text.len() - same_end;
    let lines: Vec<Arc<str>> = wanted.text[same_start..last].iter().map(|s| Arc::from(s.as_str())).collect();
    let text = &mut doc.text;
    text.splice_lines_ended(same_start, now.text.len() - same_end, lines, &wanted.endings[same_start..last]);
    text.move_caret(from.min(text.line_count().saturating_sub(1)), 0, false);
    text.reveal = true;
    Ok(())
}

/// Makes `text` hold `wanted`, replacing only the stretch that differs, so Undo takes it back in one step.
fn replace_changed(text: &mut TextBuffer, now: &[Arc<str>], wanted: &[String], caret: usize) {
    let same_start = now.iter().zip(wanted).take_while(|(a, b)| a.as_ref() == b.as_str()).count();
    let same_end = now[same_start..].iter().rev().zip(wanted[same_start..].iter().rev()).take_while(|(a, b)| a.as_ref() == b.as_str()).count();
    let lines: Vec<Arc<str>> = wanted[same_start..wanted.len() - same_end].iter().map(|s| Arc::from(s.as_str())).collect();
    text.splice_lines(same_start, now.len() - same_end, lines);
    text.move_caret(caret.min(text.line_count().saturating_sub(1)), 0, false);
    text.reveal = true;
}

fn file_name(relative: &str) -> &str {
    relative.rsplit('/').next().unwrap_or(relative)
}

impl Limoniter {
    /// Opens a file from the Source control panel as a comparison to stage from (or brings forward the one that's
    /// open already).
    pub(crate) fn open_git_diff(&mut self, root: &Path, relative: &str, kind: GitDiffKind) {
        let mine = |git: &GitDiff| git.root == root && git.relative == relative && git.kind == kind;
        if let Some(found) = self.docs.iter().position(|doc| matches!(doc.compare.as_deref(), Some(CompareTab::Files(files)) if files.git.as_ref().is_some_and(mine))) {
            self.active = found;
            self.pending_focus = true;
            return;
        }
        let path = root.join(relative);
        let name = file_name(relative).to_string();
        let format = self.doc_for_path(&path).map(|i| self.docs[i].text.format.clone()).unwrap_or_default();
        let arc = |lines: Vec<String>| -> Vec<Arc<str>> { lines.into_iter().map(Arc::from).collect() };
        let (left, right, title) = match kind {
            GitDiffKind::Changes => {
                let index = FileSide::Lines { name: crate::i18n::tf!("{name} in the next commit"), lines: arc(version_lines(root, "", relative, &format)) };
                let file = if path.is_file() { FileSide::Path(path) } else { FileSide::Lines { name: crate::i18n::tf!("{name} (deleted)"), lines: Vec::new() } };
                (index, file, crate::i18n::tf!("{name}: changes"))
            }
            GitDiffKind::Staged => {
                let default = TextFormat::default();
                let head = FileSide::Lines { name: crate::i18n::tf!("{name} at the last commit"), lines: arc(version_lines(root, "HEAD", relative, &default)) };
                let index = FileSide::Lines { name: crate::i18n::tf!("{name} in the next commit"), lines: arc(version_lines(root, "", relative, &default)) };
                (head, index, crate::i18n::tf!("{name}: staged"))
            }
        };
        match self.build_file_compare(left, right) {
            Ok(Some((_, mut tab))) => {
                if let CompareTab::Files(files) = &mut tab {
                    let index_path = git::run(root, &["rev-parse", "--git-path", "index"]).ok().map(|said| said.trim().to_string()).filter(|said| !said.is_empty()).map(|said| root.join(said));
                    let index_seen = index_path.as_ref().and_then(|p| std::fs::metadata(p).ok()).map(|meta| (meta.len(), meta.modified().ok()));
                    files.git = Some(GitDiff { root: root.to_path_buf(), relative: relative.to_string(), kind, index_path, index_seen, looked: None });
                    // Lines are compared as text; the file's own line endings are for the margin's changes to keep.
                    files.diff.options.ignore_line_endings = true;
                    files.diff.worked_out = None;
                    if let Some(pair) = two_docs(&mut self.docs, &mut files.sources) {
                        files.diff.refresh([&*pair[0], &*pair[1]]);
                        if files.diff.difference_count() > 0 {
                            files.diff.step(pair, true);
                        }
                    }
                }
                self.add_compare_tab(title, tab);
            }
            Ok(None) => {}
            Err(problem) => self.message("Compare", problem),
        }
    }

    /// Does what a button or arrow in a Git comparison asks.
    pub(crate) fn git_diff_act(&mut self, doc_id: u64, act: GitAct) {
        let outcome = self.with_compare_tab(doc_id, |app, tab| -> Result<String, String> {
            let CompareTab::Files(files) = tab else { return Err(String::new()) };
            let Some(git) = files.git.clone() else { return Err(String::new()) };
            let said = {
                let Some([_, right]) = two_docs(&mut app.docs, &mut files.sources) else {
                    return Err(crate::i18n::tr("One of the files has been closed.").into());
                };
                match (git.kind, act.what) {
                    (GitDiffKind::Changes, Do::Stage) => stage_range(&git.root, &git.relative, right, act.from, act.to)?,
                    (GitDiffKind::Changes, Do::Undo) => {
                        undo_range(&git.root, &git.relative, right, act.from, act.to)?;
                        crate::i18n::tf!("Put lines {} to {} back as the next commit has them", act.from + 1, act.to + 1)
                    }
                    (GitDiffKind::Staged, Do::Unstage) => unstage_range(&git.root, &git.relative, act.from, act.to)?,
                    _ => return Err(String::new()),
                }
            };
            app.reread_index_side(files);
            Ok(said)
        });
        match outcome {
            Some(Ok(said)) => self.git.said = Some((said, false, Instant::now())),
            Some(Err(problem)) if !problem.is_empty() => self.message("Source control", problem),
            _ => {}
        }
        self.git.refresh();
    }

    /// Reads the next commit's version again into the side that shows it.
    fn reread_index_side(&mut self, files: &mut FileCompare) {
        let Some(git) = files.git.clone() else { return };
        match git.kind {
            GitDiffKind::Changes => {
                let format = two_docs(&mut self.docs, &mut files.sources).map(|pair| pair[1].text.format.clone()).unwrap_or_default();
                let lines: Vec<Arc<str>> = version_lines(&git.root, "", &git.relative, &format).into_iter().map(Arc::from).collect();
                files.sources[0] = Source2::Own(Box::new(lines_doc(&files.names[0], lines)));
            }
            GitDiffKind::Staged => {
                let lines: Vec<Arc<str>> = version_lines(&git.root, "", &git.relative, &TextFormat::default()).into_iter().map(Arc::from).collect();
                files.sources[1] = Source2::Own(Box::new(lines_doc(&files.names[1], lines)));
            }
        }
        files.diff.worked_out = None;
    }

    /// A comparison reads the next commit's version again when Git's index file changes, so staging from anywhere
    /// (the panel's buttons, the margin, another program) shows. Looked at twice a second.
    pub(super) fn follow_git_index(&mut self, files: &mut FileCompare, ctx: &Context) {
        let Some(git) = files.git.as_mut() else { return };
        ctx.request_repaint_after(Duration::from_millis(500));
        if git.looked.is_some_and(|at| at.elapsed() < Duration::from_millis(500)) {
            return;
        }
        git.looked = Some(Instant::now());
        let Some(path) = &git.index_path else { return };
        let stamp = std::fs::metadata(path).ok().map(|meta| (meta.len(), meta.modified().ok()));
        if stamp == git.index_seen {
            return;
        }
        git.index_seen = stamp;
        self.reread_index_side(files);
    }
}

// ---------- The quick view of one change ----------

/// A change clicked in the margin: what the last commit had there and what's there now.
pub struct QuickDiff {
    pub root: PathBuf,
    pub relative: String,
    pub doc_id: u64,
    /// The file as the last commit had it.
    pub head: Vec<String>,
    /// The file's changes since then, and the one showing.
    pub hunks: Vec<git::Hunk>,
    pub at: usize,
}

impl QuickDiff {
    fn read_again(&mut self, doc: &Document) {
        self.hunks = git::hunks(&self.head, &doc.text.all_lines());
        self.at = self.at.min(self.hunks.len().saturating_sub(1));
    }
}

impl Limoniter {
    /// Opens the quick view for the change whose mark was clicked, on the line `line` of the file in front.
    pub(crate) fn open_quick_diff(&mut self, line: usize) {
        let Some((root, relative)) = self.git_file() else { return };
        let doc = &self.docs[self.active];
        let head = version_lines(&root, "HEAD", &relative, &doc.text.format);
        let hunks = git::hunks(&head, &doc.text.all_lines());
        let Some(at) = hunks.iter().position(|h| (h.new_start..h.new_start + h.new_lines.len().max(1)).contains(&line)) else { return };
        self.dialog = Dialog::QuickDiff(Box::new(QuickDiff { root, relative, doc_id: doc.id, head, hunks, at }));
    }

    /// Stages or undoes the change showing in the quick view, or moves to another; true when nothing is left to show.
    pub(crate) fn quick_diff_act(&mut self, stage: bool, undo: bool, step: isize) -> bool {
        let Dialog::QuickDiff(state) = &mut self.dialog else { return true };
        let Some(index) = self.docs.iter().position(|doc| doc.id == state.doc_id) else { return true };
        let count = state.hunks.len();
        let hunk = state.hunks.get(state.at).cloned();
        let mut close = false;
        if step != 0 && count > 0 {
            state.at = (state.at as isize + step).rem_euclid(count as isize) as usize;
            let line = state.hunks[state.at].new_start;
            let text = &mut self.docs[index].text;
            text.move_caret(line.min(text.line_count().saturating_sub(1)), 0, false);
            text.reveal = true;
        }
        if let (Some(h), true) = (hunk, stage || undo) {
            let (root, relative) = (state.root.clone(), state.relative.clone());
            let (from, to) = change_lines(&(h.new_start..h.new_start + h.new_lines.len()));
            if stage {
                match stage_range(&root, &relative, &self.docs[index], from, to) {
                    Ok(said) => self.git.said = Some((said, false, Instant::now())),
                    Err(problem) => self.message("Put this change in the next commit", problem),
                }
            } else {
                let text = &mut self.docs[index].text;
                let now = text.all_lines();
                let mut wanted: Vec<String> = now.iter().map(|l| l.to_string()).collect();
                wanted.splice(h.new_start..h.new_start + h.new_lines.len(), h.old_lines.iter().cloned());
                replace_changed(text, &now, &wanted, h.new_start);
            }
            self.git.refresh();
            if let Dialog::QuickDiff(state) = &mut self.dialog {
                state.read_again(&self.docs[index]);
                close = state.hunks.is_empty();
            }
        }
        close
    }

    /// The small box showing one change, old lines over new, with Stage, Undo and the way to the others.
    pub(crate) fn quick_diff_dialog(&mut self, ctx: &Context) -> bool {
        let Dialog::QuickDiff(state) = &mut self.dialog else { return false };
        let Some(index) = self.docs.iter().position(|doc| doc.id == state.doc_id) else {
            self.close_dialog();
            return true;
        };
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape));
        let (mut stage, mut undo, mut step) = (false, false, 0_isize);
        let hunk = state.hunks.get(state.at).cloned();
        let title = match &hunk {
            Some(h) => crate::i18n::tf!("Change at line {}", h.new_start + 1),
            None => crate::i18n::tr("Change").to_string(),
        };
        let (position, count) = (state.at + 1, state.hunks.len());
        let others: Vec<(usize, String)> = self.git.lists.lists.lists.iter().enumerate().filter(|(_, l)| l.aside.is_none()).map(|(i, l)| (i, l.name.clone())).collect();
        let mut move_to: Option<usize> = None;
        let _ = index;
        crate::fit::Dialog::new(title).collapsible(false).resizable(true).default_size([520.0, 300.0]).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            if let Some(h) = &hunk {
                ui.label(RichText::new(crate::i18n::tf!("Change {position} of {count} since the last commit")).color(theme::text_dim()));
                egui::ScrollArea::vertical().max_height(200.0).auto_shrink([false, true]).show(ui, |ui| {
                    if h.old_lines.is_empty() {
                        ui.label(RichText::new(crate::i18n::tr("Nothing was here: these lines are new.")).color(theme::text_dim()));
                    }
                    for old in &h.old_lines {
                        ui.label(RichText::new(format!("- {old}")).monospace().color(theme::git_deleted()));
                    }
                    if h.new_lines.is_empty() {
                        ui.label(RichText::new(crate::i18n::tr("These lines were taken out.")).color(theme::text_dim()));
                    }
                    for new in &h.new_lines {
                        ui.label(RichText::new(format!("+ {new}")).monospace().color(theme::git_added()));
                    }
                });
            }
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                stage |= ui.button(crate::i18n::tr("Stage")).on_hover_text(crate::i18n::tr("Put this change in the next commit")).clicked();
                undo |= ui.button(crate::i18n::tr("Undo")).on_hover_text(crate::i18n::tr("Put these lines back as the last commit had them. An edit, which Undo takes back")).clicked();
                if others.len() > 1 && hunk.is_some() {
                    crate::fit::menu_button(ui, crate::i18n::tr("Move to list\u{2026}"), |ui| {
                        for (to, name) in &others {
                            if ui.button(name).clicked() {
                                move_to = Some(*to);
                                ui.close();
                            }
                        }
                    });
                }
                if ui.add_enabled(count > 1, Button::new(crate::i18n::tr("\u{25B2} Previous"))).clicked() {
                    step = -1;
                }
                if ui.add_enabled(count > 1, Button::new(crate::i18n::tr("\u{25BC} Next"))).clicked() {
                    step = 1;
                }
                close |= ui.button(crate::i18n::tr("Close")).clicked();
            });
        });
        if let (Some(to), Some(h), Dialog::QuickDiff(state)) = (move_to, hunk, &self.dialog) {
            let relative = state.relative.clone();
            self.git.lists.lists.move_stretch(&relative, &h, to);
            if let Some(root) = self.git.lists.root.clone() {
                let _ = self.git.lists.lists.save(&root);
            }
            self.lists_after_status();
            let name = self.git.lists.lists.lists[to].name.clone();
            self.git.said = Some((crate::i18n::tf!("Moved to {name}"), false, Instant::now()));
        }
        close |= self.quick_diff_act(stage, undo, step);
        if close {
            self.close_dialog();
        }
        true
    }
}

#[cfg(test)]
#[path = "git_diff_host_tests.rs"]
mod git_diff_host_tests;
