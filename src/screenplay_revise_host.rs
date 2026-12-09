//! The window's side of locking and revising a script (see `screenplay_revise`): Tools, Screenplay, Lock the script,
//! Unlock it, and Issue a revision.
//!
//! The script as it was at the last lock or revision is kept beside it, in a file with `.rev` added to its name
//! (`play.fountain.rev`), so that the next revision can find what changed.

use super::*;
use crate::screenplay_revise as revise;
use std::sync::Mutex;

/// The box that asks for a revision's name and date, while it's open.
struct Ask {
    name: String,
    date: String,
    error: String,
}

static ASK: Mutex<Option<Ask>> = Mutex::new(None);

/// Where the script as it was at the last lock or revision is kept.
fn baseline_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".rev");
    PathBuf::from(name)
}

impl Limoniter {
    fn script_text_now(&self) -> String {
        self.docs[self.active].text.all_lines().iter().map(|l| l.to_string()).collect::<Vec<_>>().join("\n")
    }

    /// Puts new text in the script as one step that can be undone, leaving the caret where it was.
    fn put_script_text(&mut self, text: &str) {
        let doc = &mut self.docs[self.active];
        let (line, column) = (doc.text.caret_line, doc.text.caret_col);
        let rows: Vec<String> = text.split('\n').map(str::to_string).collect();
        let last = doc.text.line_count().saturating_sub(1);
        doc.text.replace_lines(0, last, rows);
        let line = line.min(doc.text.line_count().saturating_sub(1));
        doc.text.move_caret(line, column, false);
    }

    fn remember_baseline(&mut self, text: &str) {
        if let Some(path) = self.docs[self.active].path.as_deref()
            && let Err(e) = std::fs::write(baseline_path(path), text)
        {
            self.docs[self.active].text.notice = Some(crate::i18n::tf!("Couldn't keep the script as it is now, for the next revision to compare with: {e}"));
        }
    }

    /// Tools, Screenplay: Lock, Unlock, Issue a revision.
    pub(super) fn revision_command(&mut self, action: super::fountain_host::Action) {
        use super::fountain_host::Action;
        let doc = &self.docs[self.active];
        if doc.text.is_disk_backed() {
            return;
        }
        let text = self.script_text_now();
        let script = crate::screenplay::parse(&text);
        match action {
            Action::Lock => {
                if revise::locked(&script) {
                    self.docs[self.active].text.notice = Some(crate::i18n::tr("The script is already locked.").to_string());
                    return;
                }
                let locked = revise::lock(&text, &self.script_options());
                self.put_script_text(&locked);
                self.remember_baseline(&locked);
                let pages = crate::screenplay_pages::layout(&crate::screenplay::parse(&locked), &self.script_options()).script_pages();
                self.docs[self.active].text.notice = Some(crate::i18n::tf!("Locked: the scenes are numbered, and the script's {pages} pages. New scenes and pages will be lettered (12A) and nothing is renumbered."));
            }
            Action::Unlock => {
                if !revise::locked(&script) {
                    self.docs[self.active].text.notice = Some(crate::i18n::tr("The script isn't locked.").to_string());
                    return;
                }
                let unlocked = revise::unlock(&text);
                self.put_script_text(&unlocked);
                self.docs[self.active].text.notice = Some(crate::i18n::tr("Unlocked. The scene numbers are kept; the page numbers are gone.").to_string());
            }
            _ => {
                if doc.path.is_none() {
                    self.docs[self.active].text.notice = Some(crate::i18n::tr("Save the script first: a revision compares it with the file's own record of the last one.").to_string());
                    return;
                }
                let date = revise::today();
                *ASK.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Ask { name: revise::next_name(&script), date, error: String::new() });
            }
        }
    }

    /// The box that asks for the revision's name and date, while it's open.
    pub(super) fn revision_window(&mut self, ctx: &egui::Context) {
        let mut held = ASK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(ask) = held.as_mut() else { return };
        let (mut open, mut go, mut cancel) = (true, false, false);
        crate::fit::Dialog::new(crate::i18n::tr("Issue a revision")).open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
            ui.label(crate::i18n::tr("Everything changed since the last lock or revision is marked with a * in the margin, and the pages that changed carry this colour and date."));
            ui.add_space(4.0);
            egui::Grid::new("revision-ask").num_columns(2).show(ui, |ui| {
                ui.label(crate::i18n::tr("Colour:"));
                ui.add(egui::TextEdit::singleline(&mut ask.name).desired_width(200.0));
                ui.end_row();
                ui.label(crate::i18n::tr("Date:"));
                ui.add(egui::TextEdit::singleline(&mut ask.date).desired_width(200.0));
                ui.end_row();
            });
            ui.label(RichText::new(crate::i18n::tr("The order is Blue, Pink, Yellow, Green, Goldenrod, Buff, Salmon, Cherry, then the same again (2nd Blue).")).color(theme::text_faint()).size(12.0));
            if !ask.error.is_empty() {
                ui.label(RichText::new(ask.error.as_str()).color(theme::rainbow_mistake()));
            }
            ui.horizontal(|ui| {
                if ui.button(crate::i18n::tr("Issue")).clicked() {
                    go = true;
                }
                if ui.button(crate::i18n::tr("Cancel")).clicked() {
                    cancel = true;
                }
            });
        });
        if !open || cancel {
            *held = None;
            return;
        }
        if !go {
            return;
        }
        let (name, date) = (ask.name.trim().to_string(), ask.date.trim().to_string());
        if name.is_empty() {
            ask.error = crate::i18n::tr("Give the revision a colour.").to_string();
            return;
        }
        let Some(path) = self.docs[self.active].path.clone() else { return };
        let Ok(base) = std::fs::read_to_string(baseline_path(&path)) else {
            ask.error = crate::i18n::tr("There's no record of the script as it was at its last lock or revision to compare with. Lock the script first.").to_string();
            return;
        };
        *held = None;
        drop(held);
        let text = self.script_text_now();
        match revise::issue(&text, &base, &name, &date) {
            Some(revised) => {
                self.put_script_text(&revised);
                self.remember_baseline(&revised);
                self.docs[self.active].text.notice = Some(crate::i18n::tf!("Issued the {name} revision: what changed is marked."));
            }
            None => self.docs[self.active].text.notice = Some(crate::i18n::tr("Nothing has changed since the last lock or revision.").to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::app_with;
    use super::*;

    const SCRIPT: &str = "Title: Kettle\n\nINT. KITCHEN - DAY\n\nMary pours tea.\n\nMARY\nIt is cold.\n\nEXT. GARDEN - DAY\n\nRain falls.\n";

    fn script_app(dir: &Path) -> Limoniter {
        let path = dir.join("kettle.fountain");
        std::fs::write(&path, SCRIPT).unwrap();
        let (mut app, _ctx) = app_with("");
        app.open_path(&path);
        app
    }

    fn lines(app: &Limoniter) -> Vec<String> {
        (0..app.docs[app.active].text.line_count()).map(|i| app.docs[app.active].text.line(i).to_string()).collect()
    }

    #[test]
    fn locking_then_editing_then_issuing_marks_only_what_changed_and_keeps_the_record_beside_the_file() {
        let dir = std::env::temp_dir().join(format!("limoniter-revise-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut app = script_app(&dir);
        app.revision_command(super::super::fountain_host::Action::Lock);
        let text = lines(&app).join("\n");
        assert!(text.contains("Locked: yes") && text.contains("[[page 1]]") && text.contains("#1#") && text.contains("#2#"), "{text}");
        assert!(dir.join("kettle.fountain.rev").exists());
        // Change a line and issue Blue through the box's own steps.
        let edited = text.replace("It is cold.", "It is freezing.");
        app.put_script_text(&edited);
        app.revision_command(super::super::fountain_host::Action::Revise);
        assert!(ASK.lock().unwrap().as_ref().is_some_and(|a| a.name == "Blue"));
        // What the box's Issue button does, without drawing the box.
        let (name, date) = ("Blue".to_string(), "9 Dec 2026".to_string());
        let base = std::fs::read_to_string(dir.join("kettle.fountain.rev")).unwrap();
        let revised = revise::issue(&edited, &base, &name, &date).unwrap();
        app.put_script_text(&revised);
        let script = crate::screenplay::parse(&lines(&app).join("\n"));
        assert_eq!(script.elements.iter().filter(|e| e.revision.is_some()).count(), 1);
        *ASK.lock().unwrap() = None;
        // Unlock takes the page marks away and keeps the numbers.
        app.revision_command(super::super::fountain_host::Action::Unlock);
        let after = lines(&app).join("\n");
        assert!(!after.contains("[[page") && !after.contains("Locked") && after.contains("#1#"), "{after}");
        std::fs::remove_dir_all(&dir).ok();
    }
}
