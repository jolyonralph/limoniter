//! The team as the parts of Limoniter away from the window's own state see it: the Explorer, the tabs, Go to file
//! and the editor's menu (which draw without reaching the window's fields), and the agents' team tools (which the
//! MCP server answers on threads of its own).
//!
//! The window owns the team (`self.team`, see `team_host.rs`) and puts a copy of what it shows here whenever it
//! changes. Agents' tools can't act on the team from their threads, so what they ask for waits here, in a queue the
//! window empties each frame. The drawing code reads a copy kept on the window's own thread, so the tests of the
//! whole program (each on a thread of its own, each with a window of its own) never see one another's team.

use crate::team::{Action, Flag, Member, TeamState};
use eframe::egui::{self, Color32};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::SystemTime;

/// What's known of the team, as last put here by the window.
#[derive(Clone, Debug, Default)]
pub struct View {
    /// The repository the team is for.
    pub root: PathBuf,
    pub state: TeamState,
    /// Whether each member lets the others' agents give their agents tasks, as far as is known. (Mine is in
    /// `state.accept_agent_tasks`; see NOTES.md for where the others' should come from.)
    pub accepting: BTreeMap<String, bool>,
}

impl View {
    /// A repository-relative path, with forward slashes, for a path given either way. None if it's outside.
    pub fn relative(&self, path: &Path) -> Option<String> {
        relative_to(&self.root, path)
    }

    pub fn me(&self) -> Option<&Member> {
        self.state.member(&self.state.me)
    }

    /// A member's name, or their id if they aren't known.
    pub fn name_of(&self, id: &str) -> String {
        self.state.member(id).map_or_else(|| id.to_string(), |m| m.name.clone())
    }

    /// The others' flags on a file that haven't run out, newest first.
    pub fn live_flags_on(&self, relative: &str, now: SystemTime) -> Vec<&Flag> {
        self.state.flags_on(relative).into_iter().filter(|f| f.until.is_none_or(|until| until > now)).collect()
    }

    /// Whether a member lets the others' agents give their agents tasks: None when that isn't known.
    pub fn accepts_agent_tasks(&self, id: &str) -> Option<bool> {
        if id == self.state.me {
            return Some(self.state.accept_agent_tasks);
        }
        self.accepting.get(id).copied()
    }

    /// The members other than me, by name.
    pub fn others(&self) -> Vec<&Member> {
        let mut others: Vec<&Member> = self.state.members.values().filter(|m| m.id != self.state.me).collect();
        others.sort_by_key(|a| a.name.to_lowercase());
        others
    }
}

/// A path inside a repository, with forward slashes; a relative one is taken as it is.
pub fn relative_to(root: &Path, path: &Path) -> Option<String> {
    // has_root, not is_absolute: on Windows a path such as \src\x.rs has a root but no drive, and must still be
    // taken as one that has to be inside the repository.
    let inside = if path.has_root() { path.strip_prefix(root).ok()? } else { path };
    let parts: Vec<String> = inside.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    if parts.is_empty() || parts.iter().any(|p| p == ".." || p.is_empty()) {
        return None;
    }
    Some(parts.into_iter().filter(|p| p != ".").collect::<Vec<_>>().join("/"))
}

thread_local! {
    /// The window's own copy, for drawing.
    static LOCAL: RefCell<Option<Arc<View>>> = const { RefCell::new(None) };
}

/// The copy the agents' tools read and change, from any thread.
static SHARED: LazyLock<Mutex<Option<View>>> = LazyLock::new(|| Mutex::new(None));
/// What the agents' tools have asked the team to do, waiting for the window, with the agent's name.
static QUEUE: LazyLock<Mutex<Vec<Action>>> = LazyLock::new(|| Mutex::new(Vec::new()));

/// The window says what the team is now (or that there's none).
pub fn publish(view: Option<View>) {
    let shared = view.as_ref().map(|v| Arc::new(v.clone()));
    LOCAL.with(|l| *l.borrow_mut() = shared);
    // The tests of the whole program share the agents' copy, and only the tools' own tests (which don't use it) need
    // it; so the window's tests leave it alone.
    if !cfg!(test) {
        *SHARED.lock().unwrap_or_else(|e| e.into_inner()) = view;
    }
}

/// The team as the window last put it, for drawing.
pub fn current() -> Option<Arc<View>> {
    LOCAL.with(|l| l.borrow().clone())
}

/// Whether this window's repository is in a team.
pub fn in_team() -> bool {
    LOCAL.with(|l| l.borrow().is_some())
}

/// Runs something with the agents' copy, which it may change (so an agent sees at once what it just did).
pub fn with_shared<R>(work: impl FnOnce(Option<&mut View>) -> R) -> R {
    let mut shared = SHARED.lock().unwrap_or_else(|e| e.into_inner());
    work(shared.as_mut())
}

/// Something an agent asked for, for the window to send.
pub fn queue(action: Action) {
    QUEUE.lock().unwrap_or_else(|e| e.into_inner()).push(action);
}

/// What's waiting to be sent, taken.
pub fn take_queued() -> Vec<Action> {
    std::mem::take(&mut *QUEUE.lock().unwrap_or_else(|e| e.into_inner()))
}

// ---------- Flags, as the Explorer, the tabs and Go to file show them ----------

/// A small coloured initial: whose flag is on a file, and what they said.
#[derive(Clone, Debug, PartialEq)]
pub struct Badge {
    pub initial: String,
    pub colour: Color32,
    /// Made from uncommitted changes rather than by the person: drawn as a ring rather than a dot.
    pub automatic: bool,
    pub tip: String,
}

/// A member's colour.
pub fn colour_of(member: Option<&Member>) -> Color32 {
    let rgb = member.map_or(0x808080, |m| m.colour);
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// The first letter of a name, as a capital.
pub fn initial_of(name: &str) -> String {
    name.trim().chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_else(|| "?".to_string())
}

/// "20 min ago", "3 h ago", "just now".
pub fn ago(when: SystemTime, now: SystemTime) -> String {
    let seconds = now.duration_since(when).map(|d| d.as_secs()).unwrap_or(0);
    match seconds {
        0..60 => crate::i18n::tr("just now").to_string(),
        60..3600 => crate::i18n::tf!("{} min ago", seconds / 60),
        3600..86400 => crate::i18n::tf!("{} h ago", seconds / 3600),
        _ => crate::i18n::tf!("{} days ago", seconds / 86400),
    }
}

/// What a flag says, in words: "Pavel flagged this 20 min ago: refactoring the parser".
pub fn flag_words(view: &View, flag: &Flag, now: SystemTime) -> String {
    let who = view.name_of(&flag.by);
    if flag.automatic {
        return crate::i18n::tf!("{who} has changes to this file, not yet committed");
    }
    let when = ago(flag.since, now);
    if flag.note.trim().is_empty() { crate::i18n::tf!("{who} flagged this {when}") } else { crate::i18n::tf!("{who} flagged this {when}: {}", flag.note.trim()) }
}

/// The badge for a file in a view, if the others have flagged it.
pub fn badge_in(view: &View, path: &Path, now: SystemTime) -> Option<Badge> {
    let relative = view.relative(path)?;
    let flags = view.live_flags_on(&relative, now);
    // A flag someone made counts for more than one made from their changes.
    let first = flags.iter().find(|f| !f.automatic).or_else(|| flags.first())?;
    let member = view.state.member(&first.by);
    let tip = flags.iter().map(|f| flag_words(view, f, now)).collect::<Vec<_>>().join("\n");
    Some(Badge { initial: initial_of(&view.name_of(&first.by)), colour: colour_of(member), automatic: first.automatic, tip })
}

/// The badge for a file, from the window's copy of the team.
pub fn badge_for(path: &Path) -> Option<Badge> {
    let view = current()?;
    badge_in(&view, path, SystemTime::now())
}

/// Draws a badge: a dot in the member's colour with their initial on it, or a ring for a flag made from changes.
pub fn paint_badge(painter: &egui::Painter, centre: egui::Pos2, radius: f32, badge: &Badge) {
    let font = egui::FontId::proportional(radius * 1.45);
    if badge.automatic {
        painter.circle_stroke(centre, radius - 0.6, egui::Stroke::new(1.4, badge.colour));
        painter.text(centre, egui::Align2::CENTER_CENTER, &badge.initial, font, badge.colour);
    } else {
        painter.circle_filled(centre, radius, badge.colour);
        let [r, g, b, _] = badge.colour.to_array();
        let light = u32::from(r) * 299 + u32::from(g) * 587 + u32::from(b) * 114 > 150_000;
        painter.text(centre, egui::Align2::CENTER_CENTER, &badge.initial, font, if light { Color32::BLACK } else { Color32::WHITE });
    }
}

// ---------- A file's right-click menu ----------

/// What a file's right-click menu (the Explorer's or a tab's) asked of the team.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileAct {
    Flag(PathBuf),
    Unflag(PathBuf),
    /// Send it to a member, or (None) the whole team.
    Send(PathBuf, Option<String>),
}

/// The team's part of a file's right-click menu: flagging it as being worked on, taking my flag back, and sending it.
/// Nothing is drawn when the repository isn't in a team, or the file isn't in it.
pub fn file_menu(ui: &mut egui::Ui, path: &Path) -> Option<FileAct> {
    let view = current()?;
    let relative = view.relative(path)?;
    let mut chosen = None;
    ui.separator();
    let mine = view.state.flags.iter().any(|f| f.path == relative && f.by == view.state.me && !f.automatic);
    if ui.button(crate::i18n::tr("Flag as working on\u{2026}")).on_hover_text(crate::i18n::tr("Tells the team you're working on this file. It never locks it")).clicked() {
        chosen = Some(FileAct::Flag(path.to_path_buf()));
        ui.close();
    }
    if mine && ui.button(crate::i18n::tr("Unflag")).clicked() {
        chosen = Some(FileAct::Unflag(path.to_path_buf()));
        ui.close();
    }
    if !path.is_dir() {
        crate::fit::menu_button(ui, crate::i18n::tr("Send to"), |ui| {
            for member in view.others() {
                if ui.button(member.name.as_str()).clicked() {
                    chosen = Some(FileAct::Send(path.to_path_buf(), Some(member.id.clone())));
                    ui.close();
                }
            }
            ui.separator();
            if ui.button(crate::i18n::tr("The whole team")).clicked() {
                chosen = Some(FileAct::Send(path.to_path_buf(), None));
                ui.close();
            }
        });
    }
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::team::{Action, Team};

    fn member(id: &str, name: &str, colour: u32) -> Member {
        Member { id: id.into(), name: name.into(), colour, utc_offset: 0 }
    }

    #[test]
    fn a_flag_by_someone_else_gives_a_badge_with_their_initial_and_colour() {
        let mut team = Team::loopback("T", member("j", "Jolyon", 0x3366cc), vec![member("p", "pavel", 0xcc3333)]);
        team.act(Action::Flag { path: "src/mine.rs".into(), note: "mine".into(), until: None });
        team.pretend("p", Action::Flag { path: "src/parser.rs".into(), note: "refactoring the parser".into(), until: None });
        team.pretend("p", Action::Flag { path: "src/old.rs".into(), note: "gone".into(), until: Some(SystemTime::now() - std::time::Duration::from_secs(5)) });
        let view = View { root: PathBuf::from("/repo"), state: team.state.clone(), accepting: BTreeMap::new() };
        let now = SystemTime::now() + std::time::Duration::from_secs(20 * 60);
        let badge = badge_in(&view, Path::new("/repo/src/parser.rs"), now).expect("flagged");
        assert_eq!(badge.initial, "P");
        assert_eq!(badge.colour, Color32::from_rgb(0xcc, 0x33, 0x33));
        assert!(!badge.automatic);
        assert_eq!(badge.tip, "pavel flagged this 20 min ago: refactoring the parser");
        assert!(badge_in(&view, Path::new("/repo/src/mine.rs"), now).is_none(), "my own flags aren't shown to me");
        assert!(badge_in(&view, Path::new("/repo/src/old.rs"), now).is_none(), "a flag that has run out is gone");
        assert!(badge_in(&view, Path::new("/elsewhere/src/parser.rs"), now).is_none());
        assert!(badge_in(&view, Path::new("src/parser.rs"), now).is_some(), "a relative path is the repository's");
    }

    #[test]
    fn paths_inside_the_repository_are_made_relative_and_others_refused() {
        assert_eq!(relative_to(Path::new("/r"), Path::new("/r/a/b.rs")).as_deref(), Some("a/b.rs"));
        assert_eq!(relative_to(Path::new("/r"), Path::new("./a/b.rs")).as_deref(), Some("a/b.rs"));
        assert_eq!(relative_to(Path::new("/r"), Path::new("../x")), None);
        assert_eq!(relative_to(Path::new("/r"), Path::new("/s/x")), None);
    }
}
