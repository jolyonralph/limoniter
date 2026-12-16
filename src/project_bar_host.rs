//! The window's side of several projects open at once: the project bar above the tabs (a button for each open
//! project, in its own colour, and All), bringing a project to the front, which shows its tabs and hides the
//! others' (hidden, not closed: unsaved changes, undo, the cursor and the scroll all stay as they were), and
//! everything else that follows the project in front: the Explorer, Go to file and its symbols, the Search panel,
//! Git, tasks, terminals, the AI agents' sessions and the team.
//!
//! The project in front is `self.project`, as it always was, so everything that works on "the project" works on the
//! one in front. The others wait in `self.project_bar.behind`, each with what it had of its own while it was in
//! front. Which project a tab belongs to, and the side file that remembers the open projects, are `project_bar`.

use super::*;
use crate::project_bar::{self, Owner, same};
use std::collections::{HashMap, HashSet};

/// A project open behind the one in front, with everything of its own put away while it waits there.
pub(super) struct Behind {
    pub project: Project,
    /// Its tabs, hidden, each with the place it had among the tabs when it went.
    pub docs: Vec<(usize, Document)>,
    /// The tab that was in front when the project was left, to come back in front.
    pub front_doc: Option<u64>,
    /// Its Explorer as it was left: the folders opened, the scroll, the filter.
    pub panel: crate::project::PanelState,
    /// Its index of files and their symbols, for Go to file, and anything still being worked out.
    pub indexing: workspace_host::Indexing,
    pub symbols: workspace_host::Symbols,
    /// Its team, whose engine keeps running behind (None when a team was put in front by hand: it stays there).
    pub team: Option<crate::team::Team>,
    pub teams: Option<team_host::TeamHost>,
    /// Its terminals, still running, and the one that was in front.
    pub terminals: Vec<(u32, Box<crate::terminal::Terminal>)>,
    pub terminal_front: Option<u32>,
    pub remote_project: Option<remote_project_host::RemoteProject>,
    /// The tabs closed while it was in front, for Reopen closed tab.
    pub closed_tabs: Vec<closed_tabs_host::ClosedTab>,
    /// The agents' session that was in front of the panel.
    pub agent_front: Option<u64>,
}

/// Everything the window keeps about the open projects beyond the one in front.
#[derive(Default)]
pub(super) struct Bar {
    pub behind: Vec<Behind>,
    /// Every open project, the one in front too, in the bar's order.
    pub order: Vec<PathBuf>,
    /// Every project's tabs are showing, each with a stripe of its project's colour.
    pub all: bool,
    /// The side file as read at start, and each project's colour since.
    pub kept: project_bar::Kept,
    /// What was last written to the side file.
    written: Option<String>,
    /// Which project each terminal and each agents' session belongs to, by their numbers.
    pub terminal_owner: HashMap<u32, Owner>,
    pub agent_owner: HashMap<u64, Owner>,
    /// Whether each session was busy, and had ended, at the last look; and those of projects behind that have
    /// finished since, which the bar marks until their project comes to the front.
    agent_state: HashMap<u64, (bool, bool)>,
    pub unseen: HashSet<u64>,
    /// Changes a session behind asked to make, to be shown for review once its project is in front.
    pub deferred: Vec<(u64, crate::agent_session::Permission)>,
    /// The window is closing, every tab settled: nothing is hidden again, and the side file stays as it was.
    pub quitting: bool,
    /// For a picture: the right-click menu of this project's button, drawn open; and a project marked as needing
    /// the person.
    pub menu_for_picture: Option<PathBuf>,
    pub dot_for_picture: Option<PathBuf>,
}

/// Where the open projects are kept: beside the settings, as the encodings and keys are.
fn side_file() -> Option<PathBuf> {
    settings_path().map(|path| path.with_file_name(format!("{}.projects", path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()))))
}

impl Bar {
    /// At start: what the side file says, for opening the projects again and for their colours.
    pub(super) fn load() -> Self {
        let kept = side_file().and_then(|path| std::fs::read_to_string(path).ok()).map(|text| project_bar::Kept::from_text(&text)).unwrap_or_default();
        Bar { kept, ..Bar::default() }
    }

    /// The hidden tabs of every project behind, for their recovery copies, which have to go on being kept.
    pub(super) fn hidden_docs_mut(&mut self) -> impl Iterator<Item = &mut Document> {
        self.behind.iter_mut().flat_map(|behind| behind.docs.iter_mut().map(|(_, doc)| doc))
    }

    pub(super) fn hidden_docs(&self) -> impl Iterator<Item = &Document> {
        self.behind.iter().flat_map(|behind| behind.docs.iter().map(|(_, doc)| doc))
    }
}

/// What's asked of the bar.
enum BarAct {
    Front(PathBuf),
    /// No project in front.
    NoProject,
    All,
    Rename(PathBuf),
    Colour(PathBuf, [u8; 3]),
    Close(PathBuf),
    Show(PathBuf),
}

/// The bar's boxes: renaming a project, and choosing one to switch to.
pub(super) enum BarDialog {
    Rename { project: PathBuf, name: String, focus: bool },
    Switch { query: String, chosen: usize, focus: bool },
}

/// What the person did in a box.
enum Outcome {
    Open,
    Cancel,
    Rename(PathBuf, String),
    Switch(PathBuf),
}

/// An open project as the bar and its boxes show it.
struct Shown {
    path: PathBuf,
    name: String,
    folder: String,
    colour: egui::Color32,
    front: bool,
    needs_you: bool,
}

fn colour32(colour: [u8; 3]) -> egui::Color32 {
    egui::Color32::from_rgb(colour[0], colour[1], colour[2])
}

/// Whether a session is waiting for the person: a change or a command to allow, or questions to answer.
fn session_waits(session: &crate::agent_session::Session) -> bool {
    !session.waiting().is_empty() || session.items.iter().any(|item| matches!(item, crate::agent_session::Item::Ask { state: crate::agent_flow::AskState::Waiting, .. }))
}

impl Limoniter {
    // ---------- Which projects are open, and whose things are whose ----------

    /// The project in front's file.
    pub(super) fn front_project(&self) -> Option<PathBuf> {
        self.project.as_ref().map(|project| project.path.clone())
    }

    /// Every open project: the one in front first, then those behind.
    fn open_projects(&self) -> impl Iterator<Item = &Project> {
        self.project.iter().chain(self.project_bar.behind.iter().map(|behind| &behind.project))
    }

    pub(super) fn open_project_count(&self) -> usize {
        self.open_projects().count()
    }

    pub(super) fn project_is_open(&self, path: &Path) -> bool {
        self.open_projects().any(|project| same(&project.path, path))
    }

    fn is_behind(&self, path: &Path) -> bool {
        self.project_bar.behind.iter().any(|behind| same(&behind.project.path, path))
    }

    /// The open projects that hold a file, each with how deep its folder is: a folder project holds what's in its
    /// folder, any other the files listed in it.
    fn holders_of(&self, path: &Path) -> Vec<(PathBuf, usize)> {
        let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        self.open_projects()
            .filter(|project| match &project.root {
                Some(root) => project_close_host::inside(root, &path),
                None => project.contains(&path),
            })
            .map(|project| (project.path.clone(), project.folder().components().count()))
            .collect()
    }

    /// Who a tab belongs to, looking at it now.
    fn decide_owner(&self, doc: &Document) -> Owner {
        if doc.placeholder {
            return Owner::Loose;
        }
        let holders = match (&doc.path, doc.compare.as_deref()) {
            (Some(path), _) => self.holders_of(path),
            // A comparison is the project's that holds either side (a review of an agent's change, say).
            (None, Some(compare_host::CompareTab::Files(files))) => files.names.iter().flat_map(|name| self.holders_of(Path::new(name.trim_end_matches(" (proposed)")))).collect(),
            _ => Vec::new(),
        };
        project_bar::decide(&holders, self.project.as_ref().map(|project| project.path.as_path()))
    }

    /// The project a terminal belongs to, by its number, once that's been looked at.
    pub(super) fn terminal_owner(&self, number: u32) -> Option<&Owner> {
        self.project_bar.terminal_owner.get(&number)
    }

    /// The numbers of the terminals here (not those put away with a project behind).
    fn terminal_numbers(&self) -> Vec<u32> {
        self.terminal.iter().map(|_| self.terminal_number).chain(self.terminals_behind.iter().map(|(n, _)| *n)).collect()
    }

    /// Decides whose each new tab, terminal and session is: a tab by its file's folder, or else the project in
    /// front when it was made, as is a terminal or a session. Made with no project open, it's loose. A tab saved
    /// under another name is looked at again, and moves only if another project's folder holds it now.
    pub(super) fn settle_owners(&mut self) {
        let decided: Vec<(usize, Owner)> = (0..self.docs.len())
            .filter_map(|i| {
                let doc = &self.docs[i];
                let moved = doc.path.is_some() && doc.owner_for != doc.path;
                if doc.owner != Owner::Unsettled && !moved {
                    return None;
                }
                let held = doc.path.as_deref().is_some_and(|path| !self.holders_of(path).is_empty());
                let owner = if doc.owner != Owner::Unsettled && !held { doc.owner.clone() } else { self.decide_owner(doc) };
                Some((i, owner))
            })
            .collect();
        for (i, owner) in decided {
            self.docs[i].owner = owner;
            self.docs[i].owner_for = self.docs[i].path.clone();
        }
        let front = self.front_project().map_or(Owner::Loose, Owner::Project);
        let numbers = self.terminal_numbers();
        for &number in &numbers {
            self.project_bar.terminal_owner.entry(number).or_insert_with(|| front.clone());
        }
        let away: HashSet<u32> = self.project_bar.behind.iter().flat_map(|behind| behind.terminals.iter().map(|(n, _)| *n)).collect();
        self.project_bar.terminal_owner.retain(|number, _| numbers.contains(number) || away.contains(number));
        let sessions: Vec<u64> = self.agents.tabs.iter().map(|tab| tab.number).collect();
        for &number in &sessions {
            self.project_bar.agent_owner.entry(number).or_insert_with(|| front.clone());
        }
        self.project_bar.agent_owner.retain(|number, _| sessions.contains(number));
        self.project_bar.agent_state.retain(|number, _| sessions.contains(number));
        self.project_bar.unseen.retain(|number| sessions.contains(number));
    }

    /// Whether what belongs to `owner` shows: everything does in All; otherwise what's the front project's, and
    /// anything loose (or whose project has closed).
    pub(super) fn owner_shows(&self, owner: &Owner) -> bool {
        self.project_bar.all || owner.project().is_none_or(|project| !self.is_behind(project))
    }

    /// Whether an agents' session shows in the panel, by its number.
    pub(super) fn agent_shown(&self, number: u64) -> bool {
        self.project_bar.agent_owner.get(&number).is_none_or(|owner| self.owner_shows(owner))
    }

    /// Makes sure the session in front of the panel is one that shows, if any does. Says whether one does.
    pub(super) fn agent_front_shown(&mut self) -> bool {
        if self.agents.tabs.get(self.agents.active).is_some_and(|tab| self.agent_shown(tab.number)) {
            return true;
        }
        match self.agents.tabs.iter().position(|tab| self.agent_shown(tab.number)) {
            Some(at) => {
                self.agents.active = at;
                true
            }
            None => false,
        }
    }

    /// Whether an agents' session belongs to a project behind, which keeps a change it asks to make until then.
    pub(super) fn agent_session_hidden(&self, number: u64) -> bool {
        !self.agent_shown(number)
    }

    /// A review tab opened for a session's change belongs to the session's project.
    pub(super) fn review_belongs_with(&mut self, tab: u64, session: u64) {
        let owner = self.project_bar.agent_owner.get(&session).cloned();
        if let Some(owner) = owner
            && let Some(doc) = self.docs.iter_mut().find(|doc| doc.id == tab)
        {
            doc.owner = owner;
            doc.owner_for = doc.path.clone();
        }
    }

    /// The colour of a tab's project, for its stripe, when every project's tabs are showing.
    pub(super) fn tab_project_stripe(&self, index: usize) -> Option<egui::Color32> {
        if !self.project_bar.all || self.open_project_count() < 2 {
            return None;
        }
        let project = self.docs.get(index)?.owner.project()?;
        self.project_is_open(project).then(|| self.project_colour(project))
    }

    /// Paints a project's stripe down the left of a tab.
    pub(super) fn paint_project_stripe(ui: &Ui, rect: egui::Rect, colour: egui::Color32) {
        let band = egui::Rect::from_min_max(egui::pos2(rect.min.x + 1.0, rect.min.y + 4.0), egui::pos2(rect.min.x + 4.0, rect.max.y - 3.0));
        ui.painter().rect_filled(band, 1.5, colour);
    }

    /// The colour a project's button and stripes have.
    pub(super) fn project_colour(&self, project: &Path) -> egui::Color32 {
        colour32(self.project_bar.kept.colour_of(project).unwrap_or(project_bar::COLOURS[0]))
    }

    /// Whether a session of the project is waiting for the person, or has finished out of sight.
    pub(super) fn project_needs_you(&self, project: &Path) -> bool {
        self.agents.tabs.iter().any(|tab| self.project_bar.agent_owner.get(&tab.number).is_some_and(|owner| owner.is(project)) && (session_waits(&tab.session) || self.project_bar.unseen.contains(&tab.number)))
    }

    // ---------- Each frame ----------

    /// Each frame: whose new things are whose; a tab of a project behind that has come to the front (opened from
    /// elsewhere, say) brings its project forward; anything else of a project behind goes out of sight; and the
    /// sessions behind are watched for finishing.
    pub(super) fn project_bar_tick(&mut self) {
        if self.project_bar.quitting {
            return;
        }
        self.settle_owners();
        if self.project_bar.behind.is_empty() {
            self.project_bar.all &= self.open_project_count() > 1;
            return;
        }
        let came_forward = self.docs.get(self.active).and_then(|doc| doc.owner.project()).filter(|project| self.is_behind(project)).map(Path::to_path_buf);
        if let Some(project) = came_forward {
            self.switch_project(&project, false, true);
        } else if !self.project_bar.all && self.anything_to_hide() {
            self.arrange(None);
        }
        self.watch_sessions_behind();
        // Each project's team engine keeps running behind.
        for behind in &mut self.project_bar.behind {
            if let Some(team) = &mut behind.team {
                team.tick();
            }
        }
    }

    /// Whether a tab or a terminal of a project behind is among those showing.
    fn anything_to_hide(&self) -> bool {
        let behind = |owner: Option<&Owner>| owner.and_then(Owner::project).is_some_and(|project| self.is_behind(project));
        self.docs.iter().any(|doc| behind(Some(&doc.owner))) || self.terminal_numbers().into_iter().any(|number| behind(self.terminal_owner(number)))
    }

    /// Notes the sessions of projects behind that have finished their work, or ended, since the last look.
    fn watch_sessions_behind(&mut self) {
        let states: Vec<(u64, (bool, bool), bool)> = self.agents.tabs.iter().map(|tab| (tab.number, (tab.session.busy, tab.session.finished.is_some()), !self.agent_shown(tab.number))).collect();
        for (number, now, hidden) in states {
            let was = self.project_bar.agent_state.insert(number, now);
            if hidden && was.is_some_and(|(busy, ended)| (busy && !now.0) || (!ended && now.1)) {
                self.project_bar.unseen.insert(number);
            }
        }
    }

    // ---------- Bringing a project to the front ----------

    /// Brings an open project to the front. `leave_all` goes back to showing only its own tabs (as a click on its
    /// button does); `keep_active` leaves the tab in front where it is (it's what brought the project forward),
    /// where otherwise the tab that was in front when the project was left comes back.
    pub(super) fn switch_project(&mut self, target: &Path, leave_all: bool, keep_active: bool) {
        self.settle_owners();
        if leave_all {
            self.project_bar.all = false;
        }
        // A search under way was in a tab that may be going out of sight.
        if self.pending.take().is_some() {
            self.find.status.clear();
        }
        let Some(at) = self.project_bar.behind.iter().position(|behind| same(&behind.project.path, target)) else {
            // In front already.
            return self.arrange(None);
        };
        let entering = self.project_bar.behind.remove(at);
        if let Some(leaving) = self.take_front_away() {
            self.project_bar.behind.push(leaving);
        }
        let prefer = if keep_active { None } else { entering.front_doc };
        self.bring_in(entering, prefer);
    }

    /// No project in front: the one there goes behind with its tabs, terminals and sessions, still open, and what
    /// belongs to no project shows. A file made now belongs to none; the projects come back from the bar or the
    /// Project menu.
    pub(super) fn switch_to_no_project(&mut self) {
        if self.project.is_none() {
            return;
        }
        self.settle_owners();
        self.project_bar.all = false;
        if self.pending.take().is_some() {
            self.find.status.clear();
        }
        if let Some(leaving) = self.take_front_away() {
            self.project_bar.behind.push(leaving);
        }
        self.arrange(None);
        self.teams.dirty = true;
    }

    /// The places the bar has: each open project, and No project when some project is open and either none is in
    /// front or there are files of no project open.
    fn bar_places(&self) -> usize {
        let projects = self.open_project_count();
        projects + usize::from(projects > 0 && self.no_project_place())
    }

    /// Whether No project is a place on the bar: none is in front, or files of no project are open.
    fn no_project_place(&self) -> bool {
        self.project.is_none() || self.docs.iter().any(|doc| doc.owner == Owner::Loose && !doc.placeholder)
    }

    /// Puts a project that was behind in front, with its tabs and terminals.
    fn bring_in(&mut self, entering: Behind, prefer: Option<u64>) {
        let (docs, terminals, terminal_front) = self.put_in_front(entering);
        self.return_tabs(docs);
        self.terminals_behind.extend(terminals);
        self.promote_terminal();
        self.arrange(prefer);
        if let Some(number) = terminal_front {
            self.terminal_to_front(number);
        }
        self.pending_focus = true;
        self.teams.dirty = true;
        // What its sessions did out of sight has been seen now.
        if let Some(project) = self.front_project() {
            let mine: Vec<u64> = self.project_bar.agent_owner.iter().filter(|(_, owner)| owner.is(&project)).map(|(n, _)| *n).collect();
            for number in mine {
                self.project_bar.unseen.remove(&number);
            }
        }
    }

    /// The project in front goes behind, taking what's its own; what's left is fresh, for the next one.
    fn take_front_away(&mut self) -> Option<Behind> {
        let project = self.project.take()?;
        let mine = |owner: &Owner| owner.is(&project.path);
        let front_doc = self.docs.get(self.active).filter(|doc| mine(&doc.owner)).map(|doc| doc.id);
        let agent_front = self.agents.tabs.get(self.agents.active).map(|tab| tab.number).filter(|number| self.project_bar.agent_owner.get(number).is_some_and(mine));
        // The Explorer's order is the person's own, the same for every project.
        let order = self.panels.project_panel.explorer.order;
        let panel = std::mem::take(&mut self.panels.project_panel);
        self.panels.project_panel.explorer.order = order;
        let (team, teams) = if self.teams.held {
            (None, None)
        } else {
            let prefs = std::mem::take(&mut self.teams.prefs);
            let teams = std::mem::replace(&mut self.teams, team_host::TeamHost::keeping_prefs(prefs));
            (self.team.take(), Some(teams))
        };
        Some(Behind {
            project,
            docs: Vec::new(),
            front_doc,
            panel,
            indexing: std::mem::take(&mut self.indexing),
            symbols: std::mem::take(&mut self.symbols),
            team,
            teams,
            terminals: Vec::new(),
            terminal_front: None,
            remote_project: self.remote_project.take(),
            closed_tabs: std::mem::take(&mut self.closed_tabs),
            agent_front,
        })
    }

    /// What a project kept behind takes back in front; its tabs and terminals are handed back to be put in place.
    fn put_in_front(&mut self, entering: Behind) -> (Vec<(usize, Document)>, Vec<(u32, Box<crate::terminal::Terminal>)>, Option<u32>) {
        let Behind { project, docs, front_doc: _, panel, indexing, symbols, team, teams, terminals, terminal_front, remote_project, closed_tabs, agent_front } = entering;
        self.project = Some(project);
        let order = self.panels.project_panel.explorer.order;
        self.panels.project_panel = panel;
        self.panels.project_panel.explorer.order = order;
        self.indexing = indexing;
        self.symbols = symbols;
        if let Some(mut teams) = teams {
            // A team that was open for no project in particular is let go: this project's own takes its place.
            if self.team.is_some() {
                self.team_save_seen(true);
                self.team_let_go();
            }
            teams.prefs = std::mem::take(&mut self.teams.prefs);
            self.teams = teams;
            self.team = team;
        }
        self.remote_project = remote_project;
        self.closed_tabs = closed_tabs;
        if let Some(at) = agent_front.and_then(|number| self.agents.tabs.iter().position(|tab| tab.number == number)) {
            self.agents.active = at;
        }
        (docs, terminals, terminal_front)
    }

    /// Puts a project's hidden tabs back among the tabs, each at the place it had.
    fn return_tabs(&mut self, mut docs: Vec<(usize, Document)>) {
        if docs.is_empty() {
            return;
        }
        // The stand-in for no file gives way to them.
        self.docs.retain(|doc| !doc.placeholder);
        docs.sort_by_key(|(at, _)| *at);
        for (at, doc) in docs {
            let at = at.min(self.docs.len());
            self.docs.insert(at, doc);
        }
    }

    /// With no terminal in front, the newest of the others comes forward.
    fn promote_terminal(&mut self) {
        if self.terminal.is_none()
            && let Some(at) = (0..self.terminals_behind.len()).max_by_key(|&i| self.terminals_behind[i].0)
        {
            let (number, terminal) = self.terminals_behind.remove(at);
            self.terminal = Some(terminal);
            self.terminal_number = number;
        }
    }

    /// Brings a terminal here to the front, by its number.
    fn terminal_to_front(&mut self, number: u32) {
        if self.terminal.is_some() {
            if self.terminal_number != number {
                self.switch_terminal(number);
            }
        } else if let Some(at) = self.terminals_behind.iter().position(|(n, _)| *n == number) {
            let (number, terminal) = self.terminals_behind.remove(at);
            self.terminal = Some(terminal);
            self.terminal_number = number;
        }
    }

    /// Shows and hides as the view says: in All, every project's tabs and terminals come back; otherwise those of
    /// projects behind go to them. Then the tab in front is `prefer` if it's showing, or the one that was, or the
    /// nearest; and the window shows no file rather than nothing at all.
    pub(super) fn arrange(&mut self, prefer: Option<u64>) {
        let had_docs = !self.docs.is_empty();
        let active_id = self.docs.get(self.active).map(|doc| doc.id);
        let old_active = self.active;
        if self.project_bar.all {
            let mut back: Vec<Document> = Vec::new();
            let mut terminals = Vec::new();
            for behind in &mut self.project_bar.behind {
                back.extend(std::mem::take(&mut behind.docs).into_iter().map(|(_, doc)| doc));
                terminals.extend(std::mem::take(&mut behind.terminals));
                behind.terminal_front = None;
            }
            if !back.is_empty() {
                self.docs.retain(|doc| !doc.placeholder);
                self.docs.extend(back);
            }
            self.terminals_behind.extend(terminals);
            self.promote_terminal();
        } else {
            let places: Vec<PathBuf> = self.project_bar.behind.iter().map(|behind| behind.project.path.clone()).collect();
            let place_of = |owner: Option<&Owner>| owner.and_then(Owner::project).and_then(|project| places.iter().position(|path| same(path, project)));
            let mut staying = Vec::with_capacity(self.docs.len());
            for (at, doc) in std::mem::take(&mut self.docs).into_iter().enumerate() {
                match place_of(Some(&doc.owner)) {
                    Some(behind) => self.project_bar.behind[behind].docs.push((at, doc)),
                    None => staying.push(doc),
                }
            }
            self.docs = staying;
            // The terminal in front, then the others.
            if self.terminal.is_some()
                && let Some(behind) = place_of(self.project_bar.terminal_owner.get(&self.terminal_number))
                && let Some(terminal) = self.terminal.take()
            {
                self.project_bar.behind[behind].terminals.push((self.terminal_number, terminal));
                self.project_bar.behind[behind].terminal_front = Some(self.terminal_number);
            }
            let mut staying = Vec::new();
            for (number, terminal) in std::mem::take(&mut self.terminals_behind) {
                match place_of(self.project_bar.terminal_owner.get(&number)) {
                    Some(behind) => self.project_bar.behind[behind].terminals.push((number, terminal)),
                    None => staying.push((number, terminal)),
                }
            }
            self.terminals_behind = staying;
            self.promote_terminal();
        }
        if self.docs.len() > 1 {
            self.docs.retain(|doc| !doc.placeholder);
        }
        if self.docs.is_empty() && had_docs {
            // Nothing takes their place: the window shows no file until one is opened or made.
            let mut none = Document::new(String::new());
            none.placeholder = true;
            none.owner = Owner::Loose;
            self.docs.push(none);
        }
        if !self.docs.is_empty() {
            let place = |id: u64| self.docs.iter().position(|doc| doc.id == id);
            self.active = prefer.and_then(place).or_else(|| active_id.and_then(place)).unwrap_or_else(|| old_active.min(self.docs.len() - 1));
        }
        self.pending_focus = true;
        self.cycle = None;
        let present = |id: u64| self.docs.iter().any(|doc| doc.id == id);
        if self.beside.as_ref().is_some_and(|beside| !present(beside.other) || !present(beside.front)) {
            self.beside = None;
        }
        self.agent_front_shown();
    }

    /// Before another project opens: the one in front goes behind, with everything of its own.
    pub(super) fn make_room_for_project(&mut self) {
        self.settle_owners();
        if let Some(leaving) = self.take_front_away() {
            self.project_bar.behind.push(leaving);
            self.arrange(None);
        }
    }

    /// A project has just opened in front: it goes on the bar, with a colour of its own (the one it had before, if
    /// it's been open before).
    pub(super) fn project_joined(&mut self) {
        let Some(path) = self.front_project() else { return };
        if !self.project_bar.order.iter().any(|open| same(open, &path)) {
            self.project_bar.order.push(path.clone());
        }
        if self.project_bar.kept.colour_of(&path).is_none() {
            let used: Vec<[u8; 3]> = self.project_bar.order.iter().filter(|open| !same(open, &path)).filter_map(|open| self.project_bar.kept.colour_of(open)).collect();
            self.project_bar.kept.set_colour(&path, project_bar::first_free(&used));
        }
    }

    /// The project in front has closed: what of it stays open (tabs not closed with it, its terminals and sessions)
    /// is loose now, and the project most lately in front comes forward in its place.
    pub(super) fn project_left(&mut self, path: &Path) {
        for doc in &mut self.docs {
            if doc.owner.is(path) {
                doc.owner = Owner::Loose;
            }
        }
        for owner in self.project_bar.terminal_owner.values_mut().chain(self.project_bar.agent_owner.values_mut()) {
            if owner.is(path) {
                *owner = Owner::Loose;
            }
        }
        self.project_bar.order.retain(|open| !same(open, path));
        if let Some(entering) = self.project_bar.behind.pop() {
            let prefer = entering.front_doc;
            self.bring_in(entering, prefer);
        }
        if self.open_project_count() < 2 {
            self.project_bar.all = false;
        }
    }

    /// A file a project behind has open in a tab: that project comes to the front, so the tab shows. Says whether
    /// there was one.
    pub(super) fn reveal_hidden_path(&mut self, path: &Path) -> bool {
        let holder = self.project_bar.behind.iter().find(|behind| behind.docs.iter().any(|(_, doc)| doc.path.as_deref().is_some_and(|p| same_path(p, path)))).map(|behind| behind.project.path.clone());
        match holder {
            Some(project) => {
                self.switch_project(&project, false, true);
                true
            }
            None => false,
        }
    }

    /// A file brought back from before a crash or a quit that a project behind has open, untouched, in a tab: it takes
    /// that tab's place there, out of sight. Handed back when there's no such tab.
    pub(super) fn recovered_into_hidden(&mut self, doc: Document) -> Option<Document> {
        let Some(path) = doc.path.clone() else { return Some(doc) };
        for behind in &mut self.project_bar.behind {
            if let Some(slot) = behind.docs.iter_mut().find(|(_, open)| !open.is_modified() && open.path.as_deref().is_some_and(|p| same_path(p, &path))) {
                let was = slot.1.id;
                let mut doc = doc;
                doc.owner = Owner::Project(behind.project.path.clone());
                doc.owner_for = Some(path);
                slot.1 = doc;
                if behind.front_doc == Some(was) {
                    behind.front_doc = Some(slot.1.id);
                }
                return None;
            }
        }
        Some(doc)
    }

    // ---------- Quitting, and starting again ----------

    /// Quitting: every project's tabs come back among the tabs, so those of projects behind are asked about (or
    /// kept for the next start) too.
    pub(super) fn bring_every_tab_back(&mut self) {
        let mut back = Vec::new();
        for behind in &mut self.project_bar.behind {
            back.extend(std::mem::take(&mut behind.docs).into_iter().map(|(_, doc)| doc));
        }
        if back.is_empty() {
            return;
        }
        self.docs.retain(|doc| !doc.placeholder);
        self.docs.extend(back);
        self.active = self.active.min(self.docs.len() - 1);
    }

    /// Quitting was cancelled: the tabs are put back as they were, with the project of the one asked about in front.
    pub(super) fn quit_cancelled(&mut self) {
        let asked = self.docs.get(self.active).and_then(|doc| doc.owner.project()).filter(|project| self.is_behind(project)).map(Path::to_path_buf);
        match asked {
            Some(project) => self.switch_project(&project, false, true),
            None => self.arrange(None),
        }
    }

    /// Quitting: each project behind notes its tabs, as the one in front does, and is saved; its team is let go.
    pub(super) fn close_projects_behind(&mut self, reopen: bool) {
        for mut behind in std::mem::take(&mut self.project_bar.behind) {
            let path = behind.project.path.clone();
            if reopen {
                let docs: Vec<&Document> = behind.docs.iter().map(|(_, doc)| doc).chain(self.docs.iter().filter(|doc| doc.owner.is(&path))).filter(|doc| Self::doc_in_project_folder(doc, &behind.project)).collect();
                let (state, front) = project_close_host::tabs_kept(&docs, behind.front_doc);
                project_close_host::keep_tabs(&mut behind.project, state, front);
                behind.project.open_terminals = self.terminals_left_open(&self.terminal_numbers_of(&behind.project), &behind.project.folder());
            } else {
                project_close_host::keep_tabs(&mut behind.project, Vec::new(), None);
                behind.project.open_terminals.clear();
            }
            // Nobody's left to be told about a failure, as the window is going.
            let _ = behind.project.save();
            if let Some(team) = behind.team.take() {
                std::thread::spawn(move || drop(team));
            }
        }
    }

    /// Whether a file is one the project keeps open with it: in its folder, or listed in it.
    fn doc_in_project_folder(doc: &Document, project: &Project) -> bool {
        doc.path.as_deref().is_some_and(|path| match &project.root {
            Some(root) => project_close_host::inside(root, path),
            None => project.contains(path),
        })
    }

    /// The side file as things are now.
    pub(super) fn open_projects_text(&self) -> String {
        let kept = project_bar::Kept { open: self.project_bar.order.clone(), front: self.front_project(), all: self.project_bar.all, colours: self.project_bar.kept.colours.clone() };
        kept.to_text()
    }

    /// Writes the side file when what it says has changed (with the settings, so never for a picture or a test).
    pub(super) fn save_open_projects(&mut self) {
        if self.project_bar.quitting {
            return;
        }
        let text = self.open_projects_text();
        if self.project_bar.written.as_deref() == Some(text.as_str()) {
            return;
        }
        if let Some(path) = side_file()
            && std::fs::write(&path, &text).is_ok()
        {
            self.project_bar.written = Some(text);
        }
    }

    /// At start: the projects that were open, `last` (the one the settings say was in front) opening last, so it's
    /// in front; and the bar in its old order.
    pub(super) fn reopen_last_projects(&mut self, last: &Path) {
        let kept = self.project_bar.kept.clone();
        for path in kept.to_reopen(last).iter().filter(|path| path.exists()) {
            self.open_project(path);
        }
        let mut order: Vec<PathBuf> = kept.open.iter().filter(|path| self.project_bar.order.iter().any(|open| same(open, path))).cloned().collect();
        for open in &self.project_bar.order {
            if !order.iter().any(|path| same(path, open)) {
                order.push(open.clone());
            }
        }
        self.project_bar.order = order;
        if kept.all && self.open_project_count() > 1 {
            self.project_bar.all = true;
            self.arrange(None);
        }
        // Files still opening behind the box bring their project forward as they open; the one that was in front
        // comes back once they're all open.
        if self.busy.waiting() && self.project_is_open(last) {
            let front = last.to_path_buf();
            self.busy.put_off(crate::i18n::tr("Opening the project's files\u{2026}"), move |app: &mut Limoniter| app.switch_project(&front, false, false));
        }
    }

    /// For a step opening a project's files behind the box: whether that project is still open, brought to the front
    /// if it's behind. With no project, whether none is open still.
    pub(super) fn project_still_open(&mut self, project: Option<&Path>) -> bool {
        match project {
            None => self.project.is_none(),
            Some(path) if self.front_project().is_some_and(|front| same(&front, path)) => true,
            Some(path) if self.is_behind(path) => {
                self.switch_project(path, false, true);
                true
            }
            Some(_) => false,
        }
    }

    // ---------- Commands ----------

    /// Ctrl+Alt+O: the next project along the bar comes to the front.
    pub(super) fn next_project(&mut self) {
        if let Some(next) = project_bar::next_after(&self.project_bar.order, self.front_project().as_deref()) {
            self.switch_project(&next, true, false);
        }
    }

    /// Every project's tabs showing, or back to the front project's alone.
    pub(super) fn toggle_all_projects(&mut self) {
        self.project_bar.all = !self.project_bar.all && self.open_project_count() > 1;
        self.arrange(None);
    }

    /// The box for choosing a project to switch to.
    pub(super) fn ask_switch_project(&mut self) {
        if self.open_project_count() > 0 {
            self.dialog = Dialog::ProjectBar(Box::new(BarDialog::Switch { query: String::new(), chosen: 0, focus: true }));
        }
    }

    /// Gives an open project another name, keeping it in its own file.
    fn rename_project(&mut self, path: &Path, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        self.recent_lists.forget(path);
        if self.front_project().is_some_and(|front| same(&front, path)) {
            if let Some(project) = &mut self.project {
                project.name = name.to_string();
            }
            return self.save_project();
        }
        if let Some(behind) = self.project_bar.behind.iter_mut().find(|behind| same(&behind.project.path, path)) {
            behind.project.name = name.to_string();
            if let Err(problem) = behind.project.save() {
                self.message("Project", crate::i18n::tf!("Couldn't save {}.\n\n{problem}", path.display()));
            }
        }
    }

    // ---------- The bar ----------

    /// The open projects as the bar shows them, in its order.
    fn shown_projects(&self) -> Vec<Shown> {
        let front = self.front_project();
        self.project_bar
            .order
            .iter()
            .filter_map(|path| {
                let project = self.open_projects().find(|project| same(&project.path, path))?;
                let is_front = front.as_deref().is_some_and(|front| same(front, path));
                let needs_you = !is_front && (self.project_needs_you(path) || self.project_bar.dot_for_picture.as_deref().is_some_and(|marked| same(marked, path)));
                Some(Shown { path: path.clone(), name: project.name.clone(), folder: project.folder().display().to_string(), colour: self.project_colour(path), front: is_front, needs_you })
            })
            .collect()
    }

    /// Whether the bar shows: as Settings, Files, Projects says, by how many projects are open.
    pub(super) fn project_bar_showing(&self) -> bool {
        self.prefs.bar.shown.shows(self.bar_places())
    }

    /// The project bar, above the tabs.
    pub(super) fn project_bar_panel(&mut self, ui: &mut Ui) {
        if !self.project_bar_showing() {
            return;
        }
        Panel::top("project-bar").show_separator_line(false).frame(egui::Frame::new().fill(theme::window()).inner_margin(egui::Margin { left: 8, right: 8, top: 5, bottom: 1 })).show(ui, |ui| {
            self.project_bar(ui);
        });
    }

    fn project_bar(&mut self, ui: &mut Ui) {
        let shown = self.shown_projects();
        let all = self.project_bar.all;
        let several = shown.len() > 1;
        let picture_menu = self.project_bar.menu_for_picture.clone();
        let mut act = None;
        let no_project = self.no_project_place();
        let none_in_front = self.project.is_none();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if no_project {
                let response = project_button(ui, crate::i18n::tr("No project"), theme::text_faint(), none_in_front && !all, false)
                    .on_hover_text(crate::i18n::tr("Files that belong to no project. The projects stay open behind"));
                if response.clicked() {
                    act = Some(BarAct::NoProject);
                }
            }
            for project in &shown {
                let response = project_button(ui, &project.name, project.colour, project.front && !all, project.needs_you);
                let hover = if project.needs_you { format!("{}\n{}", project.folder, crate::i18n::tr("An agent's session here needs you, or has finished")) } else { project.folder.clone() };
                let response = response.on_hover_text(hover);
                if response.clicked() {
                    act = Some(BarAct::Front(project.path.clone()));
                }
                crate::fit::context_menu(&response, |ui| {
                    if let Some(chosen) = bar_menu(ui, &project.path, project.colour) {
                        act = Some(chosen);
                    }
                });
                if picture_menu.as_deref().is_some_and(|path| same(path, &project.path)) {
                    egui::Area::new(egui::Id::unique("project-bar-menu-picture")).order(egui::Order::Foreground).fixed_pos(response.rect.left_bottom() + egui::vec2(4.0, 2.0)).show(ui.ctx(), |ui| {
                        egui::Frame::menu(ui.style()).show(ui, |ui| {
                            ui.set_min_width(170.0);
                            ui.visuals_mut().button_frame = false;
                            bar_menu(ui, &project.path, project.colour);
                        });
                    });
                }
            }
            if several {
                ui.add_space(6.0);
                let response = ui.selectable_label(all, egui::RichText::new(crate::i18n::tr("All")).size(12.5)).on_hover_text(crate::i18n::tr("Every project's tabs, each with a stripe of its project's colour"));
                if response.clicked() {
                    act = Some(BarAct::All);
                }
            }
        });
        if let Some(act) = act {
            self.bar_act(act);
        }
    }

    fn bar_act(&mut self, act: BarAct) {
        match act {
            BarAct::Front(path) => self.switch_project(&path, true, false),
            BarAct::NoProject => {
                self.project_bar.all = false;
                if self.project.is_some() {
                    self.switch_to_no_project();
                } else {
                    self.arrange(None);
                }
            }
            BarAct::All => self.toggle_all_projects(),
            BarAct::Rename(path) => {
                let name = self.open_projects().find(|project| same(&project.path, &path)).map(|project| project.name.clone()).unwrap_or_default();
                self.dialog = Dialog::ProjectBar(Box::new(BarDialog::Rename { project: path, name, focus: true }));
            }
            BarAct::Colour(path, colour) => self.project_bar.kept.set_colour(&path, colour),
            BarAct::Close(path) => {
                self.switch_project(&path, true, false);
                self.close_project_then(project_close_host::After::Nothing);
            }
            BarAct::Show(path) => {
                let folder = self.open_projects().find(|project| same(&project.path, &path)).map(Project::folder);
                if let Some(folder) = folder
                    && let Err(problem) = crate::platform::open_folder(&folder)
                {
                    self.message("Project", problem);
                }
            }
        }
    }

    /// The bar's boxes, when one is open. Says whether one is.
    pub(super) fn project_bar_dialog(&mut self, ctx: &Context) -> bool {
        if !matches!(self.dialog, Dialog::ProjectBar(_)) {
            return false;
        }
        let shown = self.shown_projects();
        let Dialog::ProjectBar(state) = &mut self.dialog else { return false };
        match dialog_window(ctx, state, &shown) {
            Outcome::Open => {}
            Outcome::Cancel => self.close_dialog(),
            Outcome::Rename(path, name) => {
                self.close_dialog();
                self.rename_project(&path, &name);
            }
            Outcome::Switch(path) => {
                self.close_dialog();
                self.switch_project(&path, true, false);
            }
        }
        true
    }

    /// For a picture (LIMONITER_SHOT_STEPS="projects:…"): two made-up folder projects with a few files each, the
    /// second in front; "all" shows every tab, "menu" the first one's right-click menu (and its dot, as if a session
    /// there were waiting), "switch" the box for switching.
    pub(super) fn project_bar_screenshot_step(&mut self, value: &str) {
        let base = std::env::temp_dir().join("limoniter-shot-projects");
        let made = [("mindat", &[("src/minerals.rs", "pub struct Mineral {\n    pub name: String,\n    pub formula: String,\n}\n"), ("README.md", "# mindat\n\nThe mineral database.\n")][..]), ("Limoniter", &[("src/app.rs", "fn main() {\n    println!(\"Limoniter\");\n}\n"), ("src/project_bar.rs", "//! The project bar.\n"), ("NOTES.md", "# Notes\n")][..])];
        for (name, files) in made {
            let root = base.join(name);
            for (file, text) in files {
                let path = root.join(file);
                let _ = std::fs::create_dir_all(path.parent().unwrap_or(&root));
                let _ = std::fs::write(&path, text);
            }
            // The folder's own project file, so nothing is written beside the settings.
            let own = root.join(format!("{name}.{}", project::EXTENSION));
            if !own.is_file() {
                let _ = Project::of_folder(&own, &root).save();
            }
            self.open_folder(&root);
            for (file, _) in files {
                self.open_path(&root.join(file));
            }
            self.settle_owners();
        }
        // A file of neither, and a new tab, made with the second in front.
        self.new_document();
        self.settle_owners();
        match value {
            "all" => self.toggle_all_projects(),
            "menu" => {
                let first = base.join("mindat").join(format!("mindat.{}", project::EXTENSION));
                self.project_bar.menu_for_picture = Some(first.clone());
                self.project_bar.dot_for_picture = Some(first);
            }
            "switch" => self.ask_switch_project(),
            _ => {}
        }
    }
}

/// A project's button: a spot of its colour, its name, and a dot when one of its sessions needs the person. The one in
/// front is framed in its colour.
fn project_button(ui: &mut Ui, name: &str, colour: egui::Color32, front: bool, needs_you: bool) -> egui::Response {
    let font = egui::FontId::proportional(12.5);
    let text_colour = if front { theme::text() } else { theme::text_dim() };
    let galley = ui.painter().layout_no_wrap(name.to_string(), font, text_colour);
    let dot_room = if needs_you { 12.0 } else { 0.0 };
    let size = egui::vec2(galley.size().x + 32.0 + dot_room, 24.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let painter = ui.painter();
    if front {
        painter.rect_filled(rect, 6.0, theme::field());
        painter.rect_stroke(rect, 6.0, egui::Stroke::new(1.5, colour), egui::StrokeKind::Inside);
    } else if response.hovered() {
        painter.rect_filled(rect, 6.0, theme::hover());
    }
    painter.circle_filled(egui::pos2(rect.min.x + 12.0, rect.center().y), 4.5, colour);
    painter.galley(egui::pos2(rect.min.x + 22.0, rect.center().y - galley.size().y / 2.0), galley, text_colour);
    if needs_you {
        painter.circle_filled(egui::pos2(rect.max.x - 10.0, rect.center().y), 3.5, theme::accent());
    }
    let spoken = if needs_you { crate::i18n::tf!("{name}, which needs you") } else { name.to_string() };
    crate::access::chosen(&response, egui::Role::Tab, front, &spoken);
    response
}

/// A project button's right-click menu.
fn bar_menu(ui: &mut Ui, path: &Path, colour: egui::Color32) -> Option<BarAct> {
    let mut chosen = None;
    if ui.button(crate::i18n::tr("Rename\u{2026}")).clicked() {
        chosen = Some(BarAct::Rename(path.to_path_buf()));
        ui.close();
    }
    crate::fit::menu_button(ui, crate::i18n::tr("Colour"), |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.set_max_width(150.0);
            for choice in project_bar::COLOURS {
                let shown = colour32(choice);
                let (rect, response) = ui.allocate_exact_size(egui::vec2(20.0, 20.0), egui::Sense::click());
                ui.painter().circle_filled(rect.center(), 7.5, shown);
                if shown == colour {
                    ui.painter().circle_stroke(rect.center(), 9.5, egui::Stroke::new(1.5, theme::text()));
                }
                let response = response.on_hover_text(project_bar::to_hex(choice));
                if response.clicked() {
                    chosen = Some(BarAct::Colour(path.to_path_buf(), choice));
                    ui.close();
                }
            }
        });
    });
    if ui.button(crate::i18n::tr("Close project")).clicked() {
        chosen = Some(BarAct::Close(path.to_path_buf()));
        ui.close();
    }
    if ui.button(crate::i18n::tr(crate::platform::SHOW_IN_FILE_MANAGER)).clicked() {
        chosen = Some(BarAct::Show(path.to_path_buf()));
        ui.close();
    }
    chosen
}

/// The open projects whose name or folder has the letters typed in it.
fn matching<'a>(shown: &'a [Shown], query: &str) -> Vec<&'a Shown> {
    let query = query.trim().to_lowercase();
    shown.iter().filter(|project| query.is_empty() || project.name.to_lowercase().contains(&query) || project.folder.to_lowercase().contains(&query)).collect()
}

/// Draws the box that's open: renaming a project, or choosing one to switch to.
fn dialog_window(ctx: &Context, state: &mut BarDialog, shown: &[Shown]) -> Outcome {
    let escape = ctx.input(|i| i.key_pressed(Key::Escape));
    let enter = ctx.input(|i| i.key_pressed(Key::Enter));
    let mut outcome = if escape { Outcome::Cancel } else { Outcome::Open };
    match state {
        BarDialog::Rename { project, name, focus } => {
            crate::fit::Dialog::new(crate::i18n::tr("Rename project")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
                ui.label(crate::i18n::tr("The name the project is shown by, on the bar and in the Project panel. Its folder keeps its own name."));
                let response = ui.add(egui::TextEdit::singleline(name).desired_width(280.0));
                if std::mem::take(focus) {
                    response.request_focus();
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button(crate::i18n::tr("Rename")).clicked() || (enter && !name.trim().is_empty()) {
                        outcome = Outcome::Rename(project.clone(), name.clone());
                    }
                    if ui.button(crate::i18n::tr("Cancel")).clicked() {
                        outcome = Outcome::Cancel;
                    }
                });
            });
        }
        BarDialog::Switch { query, chosen, focus } => {
            let (down, up) = ctx.input(|i| (i.key_pressed(Key::ArrowDown), i.key_pressed(Key::ArrowUp)));
            crate::fit::Dialog::new(crate::i18n::tr("Switch to project")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_TOP, [0.0, 80.0]).show(ctx, |ui| {
                ui.set_min_width(360.0);
                let response = ui.add(egui::TextEdit::singleline(query).hint_text(crate::i18n::tr("Type to find a project")).desired_width(f32::INFINITY));
                if std::mem::take(focus) {
                    response.request_focus();
                }
                if response.changed() {
                    *chosen = 0;
                }
                let found = matching(shown, query);
                if down {
                    *chosen = (*chosen + 1).min(found.len().saturating_sub(1));
                }
                if up {
                    *chosen = chosen.saturating_sub(1);
                }
                ui.add_space(4.0);
                if found.is_empty() {
                    ui.label(egui::RichText::new(crate::i18n::tr("No open project has that in its name.")).color(theme::text_faint()));
                }
                for (at, project) in found.iter().enumerate() {
                    ui.horizontal(|ui| {
                        let (spot, _) = ui.allocate_exact_size(egui::vec2(12.0, 18.0), egui::Sense::hover());
                        ui.painter().circle_filled(spot.center(), 4.5, project.colour);
                        let label = if project.front { crate::i18n::tf!("{} (in front)", project.name) } else { project.name.clone() };
                        let row = ui.selectable_label(at == *chosen, label).on_hover_text(&project.folder);
                        if row.clicked() {
                            outcome = Outcome::Switch(project.path.clone());
                        }
                        ui.label(egui::RichText::new(&project.folder).color(theme::text_faint()).size(11.5));
                    });
                }
                if enter && let Some(project) = found.get(*chosen) {
                    outcome = Outcome::Switch(project.path.clone());
                }
            });
        }
    }
    outcome
}
