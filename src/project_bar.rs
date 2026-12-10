//! Several projects open in one window: which project a tab, a terminal or an agent's session belongs to, the
//! colours of the project bar's buttons, when the bar shows, and the side file beside the settings that remembers
//! which projects were open, in the bar's order, and which one was in front.
//!
//! The window's side (switching, hiding tabs, the bar itself) is in `project_bar_host`.

use std::path::{Path, PathBuf};

/// Which open project something belongs to: a tab, a terminal, an agent's session.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Owner {
    /// Not looked at yet: decided at the next look, from where its file is and which project is in front.
    #[default]
    Unsettled,
    /// Made while no project was open: it shows whichever project is in front.
    Loose,
    /// The project, known by the path of its project file.
    Project(PathBuf),
}

impl Owner {
    /// The project's file, when it belongs to one.
    pub fn project(&self) -> Option<&Path> {
        match self {
            Owner::Project(path) => Some(path),
            _ => None,
        }
    }

    /// Whether it belongs to this project.
    pub fn is(&self, project: &Path) -> bool {
        self.project().is_some_and(|path| same(path, project))
    }
}

/// Whether two paths name the same file (Windows doesn't mind the case or the way the slashes lean).
pub fn same(a: &Path, b: &Path) -> bool {
    if cfg!(windows) { a.to_string_lossy().to_lowercase().replace('\\', "/") == b.to_string_lossy().to_lowercase().replace('\\', "/") } else { a == b }
}

/// Who something new belongs to. `holders` are the open projects whose folders hold its file, each with how deep
/// its folder is: the deepest holds it most nearly (a project inside another's folder), and the one in front wins a
/// tie. Held by none, it's the front project's, as it was made while that was in front; with none open, it's loose.
pub fn decide(holders: &[(PathBuf, usize)], front: Option<&Path>) -> Owner {
    let is_front = |path: &Path| front.is_some_and(|front| same(front, path));
    let best = holders.iter().max_by_key(|(path, depth)| (*depth, is_front(path)));
    match (best, front) {
        (Some((path, _)), _) => Owner::Project(path.clone()),
        (None, Some(front)) => Owner::Project(front.to_path_buf()),
        (None, None) => Owner::Loose,
    }
}

/// When the project bar shows: with two or more projects open, always (with one or more), or never.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BarShown {
    #[default]
    WhenTwo,
    Always,
    Never,
}

impl BarShown {
    pub const ALL: [BarShown; 3] = [BarShown::WhenTwo, BarShown::Always, BarShown::Never];

    pub fn id(self) -> &'static str {
        match self {
            BarShown::WhenTwo => "two",
            BarShown::Always => "always",
            BarShown::Never => "never",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            BarShown::WhenTwo => "When two or more projects are open",
            BarShown::Always => "Always, while a project is open",
            BarShown::Never => "Never",
        }
    }

    /// Whether the bar shows with this many projects open.
    pub fn shows(self, open: usize) -> bool {
        match self {
            BarShown::WhenTwo => open >= 2,
            BarShown::Always => open >= 1,
            BarShown::Never => false,
        }
    }
}

/// What's kept in the settings about the project bar, in a group of its own so that an older Limoniter, which
/// rewrites what it knows, loses nothing else.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BarPrefs {
    pub shown: BarShown,
}

impl BarPrefs {
    pub fn to_settings(self) -> String {
        format!("project_bar={}\n", self.shown.id())
    }

    /// Takes one line of the settings file if it's this group's.
    pub fn read(&mut self, name: &str, value: &str) -> bool {
        if name == "project_bar" {
            if let Some(shown) = BarShown::ALL.into_iter().find(|shown| shown.id() == value) {
                self.shown = shown;
            }
            return true;
        }
        false
    }
}

/// The colours a project's button is given, in the order they're handed out: each new project takes the first that
/// no open project has.
pub const COLOURS: [[u8; 3]; 10] = [
    [0x3b, 0x82, 0xf6], // blue
    [0xf5, 0x9e, 0x0b], // amber
    [0x10, 0xb9, 0x81], // green
    [0xec, 0x48, 0x99], // pink
    [0x8b, 0x5c, 0xf6], // violet
    [0xef, 0x44, 0x44], // red
    [0x06, 0xb6, 0xd4], // cyan
    [0x84, 0xcc, 0x16], // lime
    [0xa1, 0x62, 0x07], // brown
    [0x64, 0x74, 0x8b], // slate
];

/// The colour for a project joining those using `used`: the first of the list none of them has, or, when every one
/// is taken, the one after the last handed out.
pub fn first_free(used: &[[u8; 3]]) -> [u8; 3] {
    COLOURS.into_iter().find(|colour| !used.contains(colour)).unwrap_or(COLOURS[used.len() % COLOURS.len()])
}

/// A colour as #rrggbb, and back.
pub fn to_hex(colour: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", colour[0], colour[1], colour[2])
}

pub fn from_hex(text: &str) -> Option<[u8; 3]> {
    let digits = text.trim().strip_prefix('#')?;
    if digits.len() != 6 || !digits.is_ascii() {
        return None;
    }
    let byte = |at: usize| u8::from_str_radix(&digits[at..at + 2], 16).ok();
    Some([byte(0)?, byte(2)?, byte(4)?])
}

/// The project after `front` in the bar's order, round to the first after the last.
pub fn next_after(order: &[PathBuf], front: Option<&Path>) -> Option<PathBuf> {
    if order.is_empty() {
        return None;
    }
    let at = front.and_then(|front| order.iter().position(|path| same(path, front)));
    let next = at.map_or(0, |at| (at + 1) % order.len());
    order.get(next).filter(|path| front.is_none_or(|front| !same(path, front))).cloned()
}

/// How many colours are remembered for projects that aren't open, so the list can't grow for ever.
const MOST_REMEMBERED: usize = 60;

/// The side file: the open projects in the bar's order, the one in front, whether every project's tabs were
/// showing, and each project's colour (remembered after it closes, so it has the same one when it opens again).
/// Kept beside the settings rather than in them, so an older Limoniter that rewrites the settings loses none of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Kept {
    pub open: Vec<PathBuf>,
    pub front: Option<PathBuf>,
    pub all: bool,
    pub colours: Vec<(PathBuf, [u8; 3])>,
}

impl Kept {
    pub fn to_text(&self) -> String {
        let mut text = String::from("# The projects Limoniter had open, for opening them again. Kept apart from the settings on purpose.\n");
        for path in &self.open {
            text.push_str(&format!("project={}\n", path.display()));
        }
        if let Some(front) = &self.front {
            text.push_str(&format!("front={}\n", front.display()));
        }
        text.push_str(&format!("all={}\n", self.all));
        for (path, colour) in self.colours.iter().take(MOST_REMEMBERED) {
            text.push_str(&format!("colour={}\t{}\n", to_hex(*colour), path.display()));
        }
        text
    }

    /// Reads the side file; anything it doesn't know is left out.
    pub fn from_text(text: &str) -> Self {
        let mut kept = Kept::default();
        for line in text.lines() {
            let Some((name, value)) = line.split_once('=') else { continue };
            match name.trim() {
                "project" if !value.trim().is_empty() => kept.open.push(PathBuf::from(value.trim())),
                "front" if !value.trim().is_empty() => kept.front = Some(PathBuf::from(value.trim())),
                "all" => kept.all = value.trim() == "true",
                "colour" => {
                    if let Some((colour, path)) = value.split_once('\t')
                        && let Some(colour) = from_hex(colour)
                        && !path.trim().is_empty()
                    {
                        kept.colours.push((PathBuf::from(path.trim()), colour));
                    }
                }
                _ => {}
            }
        }
        kept
    }

    /// The colour kept for a project, if it has one.
    pub fn colour_of(&self, project: &Path) -> Option<[u8; 3]> {
        self.colours.iter().find(|(path, _)| same(path, project)).map(|(_, colour)| *colour)
    }

    /// Keeps a project's colour, the latest first.
    pub fn set_colour(&mut self, project: &Path, colour: [u8; 3]) {
        self.colours.retain(|(path, _)| !same(path, project));
        self.colours.insert(0, (project.to_path_buf(), colour));
        self.colours.truncate(MOST_REMEMBERED);
    }

    /// The projects to open when Limoniter starts, in the order they're opened, the one that was in front last
    /// (so it ends up in front). `last` is the project the settings say was open: when the side file agrees with
    /// it, every project it lists opens; when it doesn't (an older Limoniter ran in between and changed it), only
    /// `last` does, as before.
    pub fn to_reopen(&self, last: &Path) -> Vec<PathBuf> {
        if !self.front.as_deref().is_some_and(|front| same(front, last)) {
            return vec![last.to_path_buf()];
        }
        let mut order: Vec<PathBuf> = self.open.iter().filter(|path| !same(path, last)).cloned().collect();
        order.push(last.to_path_buf());
        order
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_deepest_project_holds_a_file_and_the_front_one_takes_the_rest() {
        let (outer, inner) = (PathBuf::from("/w/outer.limproj"), PathBuf::from("/w/in/inner.limproj"));
        assert_eq!(decide(&[(outer.clone(), 2), (inner.clone(), 3)], Some(&outer)), Owner::Project(inner.clone()), "the project inside the other's folder");
        assert_eq!(decide(&[(outer.clone(), 2)], Some(&inner)), Owner::Project(outer.clone()), "a file in a project behind is still that project's");
        assert_eq!(decide(&[], Some(&inner)), Owner::Project(inner.clone()), "a file in neither is the front one's");
        assert_eq!(decide(&[], None), Owner::Loose, "with no project open, it's loose");
        let other = PathBuf::from("/x/other.limproj");
        assert_eq!(decide(&[(other.clone(), 2), (outer.clone(), 2)], Some(&outer)), Owner::Project(outer.clone()), "a tie goes to the one in front");
        assert!(Owner::Project(outer.clone()).is(&outer) && !Owner::Loose.is(&outer) && !Owner::Unsettled.is(&outer));
    }

    #[test]
    fn the_bar_shows_as_the_setting_says_and_the_setting_reads_back() {
        assert!(!BarShown::WhenTwo.shows(1) && BarShown::WhenTwo.shows(2));
        assert!(BarShown::Always.shows(1) && !BarShown::Always.shows(0));
        assert!(!BarShown::Never.shows(5));
        for shown in BarShown::ALL {
            let text = BarPrefs { shown }.to_settings();
            let mut read = BarPrefs::default();
            let (name, value) = text.trim().split_once('=').unwrap();
            assert!(read.read(name, value));
            assert_eq!(read.shown, shown);
        }
        let mut read = BarPrefs { shown: BarShown::Never };
        assert!(read.read("project_bar", "sideways"), "its line, though not a value it knows");
        assert_eq!(read.shown, BarShown::Never, "which leaves it as it was");
        assert!(!read.read("git_fetch_minutes", "5"));
    }

    #[test]
    fn each_project_gets_a_colour_no_other_has() {
        assert_eq!(first_free(&[]), COLOURS[0]);
        assert_eq!(first_free(&[COLOURS[0], COLOURS[2]]), COLOURS[1]);
        assert_eq!(first_free(&COLOURS), COLOURS[0], "round again once every one is taken");
        assert_eq!(from_hex(&to_hex([0x12, 0xab, 0xff])), Some([0x12, 0xab, 0xff]));
        assert_eq!(from_hex("#12ab"), None);
        assert_eq!(from_hex("12abff"), None);
    }

    #[test]
    fn the_next_project_goes_round_the_bar() {
        let order = [PathBuf::from("/a.limproj"), PathBuf::from("/b.limproj"), PathBuf::from("/c.limproj")];
        assert_eq!(next_after(&order, Some(Path::new("/a.limproj"))), Some(order[1].clone()));
        assert_eq!(next_after(&order, Some(Path::new("/c.limproj"))), Some(order[0].clone()));
        assert_eq!(next_after(&order, None), Some(order[0].clone()));
        assert_eq!(next_after(&order[..1], Some(Path::new("/a.limproj"))), None, "with one open there's nowhere to go");
        assert_eq!(next_after(&[], None), None);
    }

    #[test]
    fn the_side_file_reads_back_and_says_what_opens_at_start() {
        let mut kept = Kept { open: vec![PathBuf::from("/a.limproj"), PathBuf::from("/b b.limproj")], front: Some(PathBuf::from("/a.limproj")), all: true, colours: Vec::new() };
        kept.set_colour(Path::new("/b b.limproj"), [1, 2, 3]);
        kept.set_colour(Path::new("/a.limproj"), [4, 5, 6]);
        kept.set_colour(Path::new("/b b.limproj"), [7, 8, 9]);
        let read = Kept::from_text(&kept.to_text());
        assert_eq!(read, kept);
        assert_eq!(read.colour_of(Path::new("/b b.limproj")), Some([7, 8, 9]), "the latest colour, once");
        assert_eq!(read.colours.len(), 2);
        assert_eq!(read.to_reopen(Path::new("/a.limproj")), [PathBuf::from("/b b.limproj"), PathBuf::from("/a.limproj")], "the one in front opens last");
        assert_eq!(read.to_reopen(Path::new("/c.limproj")), [PathBuf::from("/c.limproj")], "the settings changed since: only what they say");
        assert_eq!(Kept::from_text(""), Kept::default());
        assert_eq!(Kept::from_text("colour=nonsense\tx\nproject=\nwhatever=1\n"), Kept::default());
    }
}
