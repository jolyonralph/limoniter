//! The window's side of closing a project: asking whether its tabs go too, closing them (through the usual
//! prompts for anything unsaved), and recording how they were so that opening the project again brings them
//! back. Closing acts on the project in front; another open project then comes forward (see `project_bar_host`).

use super::*;

/// What is done once the project that's open has been dealt with. Opening another project used to close the one
/// open first; now it joins it, so nothing more is left to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum After {
    Nothing,
}

/// The question as it's on the screen.
pub(super) struct Ask {
    pub name: String,
    pub count: usize,
    pub close_tabs: bool,
    pub reopen: bool,
    pub dont_ask: bool,
    pub then: After,
}

#[derive(PartialEq, Eq, Debug)]
pub(super) enum Answer {
    Open,
    Cancel,
    Close,
}

pub(super) fn window(ctx: &Context, ask: &mut Ask) -> Answer {
    let mut answer = if ctx.input(|i| i.key_pressed(egui::Key::Escape)) { Answer::Cancel } else { Answer::Open };
    let title = crate::i18n::tf!("Close the project \"{}\"?", ask.name);
    crate::fit::Dialog::new(title).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
        let tabs = if ask.count == 1 { crate::i18n::tr("Also close its tab (a file in the project, a comparison, a terminal)").to_string() } else { crate::i18n::tf!("Also close its {} tabs (files in the project, its comparisons, its terminals)", ask.count) };
        ui.checkbox(&mut ask.close_tabs, tabs);
        ui.checkbox(&mut ask.reopen, crate::i18n::tr("Reopen these tabs next time the project is opened")).on_hover_text(crate::i18n::tr("The files, in the order they are in, with the cursor and scroll of each and the one in front, and the terminals, each in its folder. Kept in your own project file, not in the folder."));
        ui.checkbox(&mut ask.dont_ask, crate::i18n::tr("Don't ask again (Settings, Projects)"));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button(crate::i18n::tr("Close project")).clicked() {
                answer = Answer::Close;
            }
            if ui.button(crate::i18n::tr("Cancel")).clicked() {
                answer = Answer::Cancel;
            }
        });
    });
    answer
}

/// Whether `path` is `root` or something inside it (Windows doesn't mind the case).
pub(super) fn inside(root: &Path, path: &Path) -> bool {
    if cfg!(windows) { path.to_string_lossy().to_lowercase().replace('\\', "/").starts_with(&root.to_string_lossy().to_lowercase().replace('\\', "/")) } else { path.starts_with(root) }
}

impl Limoniter {
    /// Whether a tab belongs to the project: a file in it, or a comparison with a side in it.
    fn doc_in_project(doc: &Document, project: &Project) -> bool {
        if doc.placeholder {
            return false;
        }
        let in_it = |path: &Path| match &project.root {
            Some(root) => inside(root, path),
            None => project.contains(path),
        };
        if let Some(path) = &doc.path {
            return in_it(path);
        }
        match doc.compare.as_deref() {
            Some(compare_host::CompareTab::Files(files)) => files.names.iter().any(|name| in_it(Path::new(name))),
            _ => false,
        }
    }

    /// The tabs that belong to the open project, by their places: in its folder, and not another open project's
    /// (one whose folder is inside this one's, or showing beside it in All).
    pub(super) fn project_tab_places(&self) -> Vec<usize> {
        let Some(project) = &self.project else { return Vec::new() };
        let its_own = |doc: &Document| doc.owner == crate::project_bar::Owner::Unsettled || doc.owner.is(&project.path);
        (0..self.docs.len()).filter(|&i| Self::doc_in_project(&self.docs[i], project) && its_own(&self.docs[i])).collect()
    }

    /// The terminals that belong to the open project: those it keeps, and those working in its folder (and not
    /// another open project's).
    fn project_terminal_numbers(&self) -> Vec<u32> {
        self.project.as_ref().map_or_else(Vec::new, |project| self.terminal_numbers_of(project))
    }

    /// The terminals that belong to a project, in front or behind: as `project_terminal_numbers`.
    pub(super) fn terminal_numbers_of(&self, project: &Project) -> Vec<u32> {
        let root = project.root.clone();
        let belongs = |t: &crate::terminal::Terminal| t.extras.kept.is_some() || (t.ssh.is_none() && root.as_deref().is_some_and(|root| inside(root, &t.folder)));
        let its_own = |number: u32| self.terminal_owner(number).is_none_or(|owner| owner.is(&project.path));
        let mut numbers: Vec<u32> = self.terminal.iter().filter(|t| belongs(t)).map(|_| self.terminal_number).filter(|&n| its_own(n)).collect();
        numbers.extend(self.terminals_behind.iter().filter(|(n, t)| belongs(t) && its_own(*n)).map(|(n, _)| *n));
        numbers
    }

    /// Closes the project, or first asks about its tabs; then does `then`.
    pub(super) fn close_project_then(&mut self, then: After) {
        // Which tabs are whose is settled first: those opened since the last frame are the project's too.
        self.settle_owners();
        let Some(project) = &self.project else {
            return self.after_closing(then);
        };
        let count = self.project_tab_places().len() + self.project_terminal_numbers().len();
        if count == 0 || !self.prefs.close_project_ask {
            let close = count > 0 && self.prefs.close_project_tabs;
            let reopen = self.prefs.reopen_project_tabs;
            return self.finish_closing_project(close, reopen, then);
        }
        self.dialog = Dialog::CloseProject(Box::new(Ask { name: project.name.clone(), count, close_tabs: self.prefs.close_project_tabs, reopen: self.prefs.reopen_project_tabs, dont_ask: false, then }));
    }

    /// What was ticked in the question: remembered if asked to, and done.
    pub(super) fn answered_close_project(&mut self, ask: Ask) {
        self.prefs.close_project_tabs = ask.close_tabs;
        self.prefs.reopen_project_tabs = ask.reopen;
        if ask.dont_ask {
            self.prefs.close_project_ask = false;
        }
        self.save_settings_if_changed();
        self.finish_closing_project(ask.close_tabs, ask.reopen, ask.then);
    }

    fn finish_closing_project(&mut self, close_tabs: bool, reopen: bool, then: After) {
        // How the tabs are now is noted first, as closing them is what changes it.
        self.note_open_tabs(reopen);
        if close_tabs && !self.close_project_tabs() {
            // Cancel at a prompt for something unsaved: nothing more is closed, and the project stays open.
            return;
        }
        // Noted already, before the tabs went.
        self.drop_project();
        self.after_closing(then);
    }

    fn after_closing(&mut self, then: After) {
        // Nothing follows now that another project opens beside the one in front rather than in its place.
        let After::Nothing = then;
    }

    /// Closes the open project's tabs and terminals, from the last back, asking about anything unsaved as Close does.
    /// False if that was cancelled.
    fn close_project_tabs(&mut self) -> bool {
        for index in self.project_tab_places().into_iter().rev() {
            if !self.mac_tab_can_close(index) || !self.confirm_close(index) {
                return false;
            }
            self.remove_tab(index);
        }
        for number in self.project_terminal_numbers() {
            self.drop_terminal(number);
        }
        true
    }

    /// Notes the project's open files, as they are, for it to open again: in the order they're in, the cursor and
    /// scroll of each, and the one in front; and the terminals open in it that it doesn't keep. Nothing when the
    /// project isn't to bring them back.
    fn note_open_tabs(&mut self, reopen: bool) {
        let places = if reopen { self.project_tab_places() } else { Vec::new() };
        let docs: Vec<&Document> = places.iter().map(|&i| &self.docs[i]).collect();
        let front = self.docs.get(self.active).map(|doc| doc.id);
        let (state, front) = tabs_kept(&docs, front);
        let left = match (&self.project, reopen) {
            (Some(project), true) => self.terminals_left_open(&self.project_terminal_numbers(), &project.folder()),
            _ => Vec::new(),
        };
        let popouts = if reopen { self.popouts_kept() } else { Vec::new() };
        if let Some(project) = &mut self.project {
            keep_tabs(project, state, front);
            project.open_terminals = left;
            project.popouts = popouts;
        }
    }

    /// Closes the project, keeping what was noted of its tabs, or nothing of them. Its terminals go on running, no
    /// longer kept by it.
    pub(super) fn close_project_keeping(&mut self, reopen: bool) {
        self.note_open_tabs(reopen);
        self.drop_project();
    }

    /// Lets go of the project, saving it as it is. Another open project, the one most lately in front, comes
    /// forward in its place.
    fn drop_project(&mut self) {
        let closing = self.project.as_ref().map(|project| project.path.clone());
        if let Some(path) = &closing {
            self.settle_owners();
            let front = self.terminal.is_some().then_some(self.terminal_number);
            let mine: Vec<u32> = front.into_iter().chain(self.terminals_behind.iter().map(|(n, _)| *n)).filter(|&n| self.terminal_owner(n).is_none_or(|owner| owner.is(path))).collect();
            for (number, terminal) in self.terminal.iter_mut().map(|t| (front.unwrap_or_default(), t)).chain(self.terminals_behind.iter_mut().map(|(n, t)| (*n, t))) {
                if mine.contains(&number) {
                    terminal.extras.kept = None;
                }
            }
            self.save_project();
            self.project = None;
        }
        self.remote_project = None;
        if let Some(path) = closing {
            self.project_left(&path);
        }
    }

    /// Opens the files a project had open when it was closed, as they were left: one at a time behind the "Please
    /// wait…" box, with a bar, when they'd take a while.
    pub(super) fn reopen_project_tabs(&mut self) {
        let Some(project) = &self.project else { return };
        let (state, front) = (project.tab_state.clone(), project.front_file.clone());
        let files: Vec<PathBuf> = project.open_files.iter().filter(|file| file.exists()).cloned().collect();
        self.reopen_files_busy(files, move |app| app.place_project_tabs(&state, front));
    }

    /// Puts the project's files back where they were left, and the one that was in front in front again.
    fn place_project_tabs(&mut self, state: &[crate::project_tabs::TabKept], front: Option<PathBuf>) {
        for tab in state {
            if let Some(doc) = self.docs.iter_mut().find(|doc| doc.path.as_deref() == Some(tab.path.as_path())) && !doc.hex_mode {
                doc.text.move_caret_to_char(tab.line, tab.column);
                doc.text_state.top = tab.top;
            }
        }
        if let Some(at) = front.and_then(|front| self.docs.iter().position(|doc| doc.path.as_deref() == Some(front.as_path()))) {
            self.active = at;
            self.pending_focus = true;
        }
        // The windows the project had, put as they were.
        let popouts = self.project.as_ref().map(|project| project.popouts.clone()).unwrap_or_default();
        self.restore_popouts(&popouts);
    }
}

/// How a project's tabs are left, for opening them again: each file's cursor and scroll, in the order given, and the
/// file of `front` if that's one of them.
pub(super) fn tabs_kept(docs: &[&Document], front: Option<u64>) -> (Vec<crate::project_tabs::TabKept>, Option<PathBuf>) {
    let front = docs.iter().find(|doc| Some(doc.id) == front).and_then(|doc| doc.path.clone());
    let state = docs
        .iter()
        .filter_map(|doc| {
            let path = doc.path.clone()?;
            let (line, column) = if doc.hex_mode { (0, 0) } else { doc.text.caret_char_position() };
            Some(crate::project_tabs::TabKept { path, line, column, top: doc.text_state.top })
        })
        .collect();
    (state, front)
}

/// Writes what `tabs_kept` found into the project, for it to keep.
pub(super) fn keep_tabs(project: &mut Project, state: Vec<crate::project_tabs::TabKept>, front: Option<PathBuf>) {
    project.open_files = state.iter().map(|t| t.path.clone()).collect();
    project.tab_state = state;
    project.front_file = front;
}
