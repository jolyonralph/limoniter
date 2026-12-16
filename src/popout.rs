//! Pop-out windows: a tab or panel moved into a window of Limoniter's own, which can be dragged to any monitor.
//!
//! This is the plain part. It knows what's popped out, where each window was put, and how that's kept in a project
//! (or beside the settings, with no project) so the layout opens again. Drawing is in `popout_host.rs`.

use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// What a pop-out holds. A document is held by its number, which stays the same as tabs come and go; a panel is
/// held by its kind. Each is drawn in one place at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Held {
    Doc(u64),
    /// All the terminals, as the panel that holds their tabs.
    Terminals,
    /// The built-in machine run from a document (held by the document's number), with its screen and controls.
    Machine(u64),
    /// The debugger's panel.
    Debugger,
}

/// Where a window was put, in whole points of the desktop. Nothing is known about a window until it has been seen,
/// and the desktop chooses for it (as Wayland always does).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Place {
    pub position: Option<[i32; 2]>,
    pub size: Option<[i32; 2]>,
    pub maximised: bool,
    pub full_screen: bool,
}

/// One window that's open.
#[derive(Clone, Debug, PartialEq)]
pub struct Popout {
    pub held: Held,
    pub place: Place,
    /// Set once the window has had the keyboard asked for it, so that it's asked for only when it's new.
    pub focused: bool,
}

/// Every open pop-out, in the order they were made.
#[derive(Clone, Debug, Default)]
pub struct Popouts {
    pub list: Vec<Popout>,
}

impl Popouts {
    pub fn holds(&self, held: Held) -> bool {
        self.list.iter().any(|p| p.held == held)
    }

    pub fn holds_doc(&self, id: u64) -> bool {
        self.holds(Held::Doc(id))
    }

    pub fn holds_machine(&self, id: u64) -> bool {
        self.holds(Held::Machine(id))
    }

    /// Moves something out into a window. False if it already was.
    pub fn add(&mut self, held: Held, place: Place) -> bool {
        if self.holds(held) {
            return false;
        }
        self.list.push(Popout { held, place, focused: false });
        true
    }

    /// Puts something back, returning where its window was.
    pub fn remove(&mut self, held: Held) -> Option<Place> {
        let at = self.list.iter().position(|p| p.held == held)?;
        Some(self.list.remove(at).place)
    }

    /// Lets go of every window whose document has gone, or whose terminals, machine or debugger have, so no window is
    /// left holding nothing. True if any went.
    pub fn retain(&mut self, doc_exists: impl Fn(u64) -> bool, machine_runs: impl Fn(u64) -> bool, terminals: bool, debugging: bool) -> bool {
        let before = self.list.len();
        self.list.retain(|p| match p.held {
            Held::Doc(id) => doc_exists(id),
            Held::Machine(id) => doc_exists(id) && machine_runs(id),
            Held::Terminals => terminals,
            Held::Debugger => debugging,
        });
        self.list.len() != before
    }
}

/// What a kept window holds: a file, found again by its name, or the terminals. A machine or the debugger is only there
/// while it runs, so those aren't kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeptWhat {
    File(PathBuf),
    Terminals,
}

/// A window as it's kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kept {
    pub what: KeptWhat,
    pub place: Place,
}

fn pair(value: Option<&Value>) -> Option<[i32; 2]> {
    let items = value?.as_array()?;
    Some([items.first()?.as_i64()? as i32, items.get(1)?.as_i64()? as i32])
}

/// The windows kept as JSON. `base` is the project's folder, which paths are kept relative to; None writes them whole.
pub fn to_json(list: &[Kept], base: Option<&Path>) -> Value {
    Value::Array(
        list.iter()
            .map(|k| {
                let mut item = match &k.what {
                    KeptWhat::File(file) => json!({ "file": base.map_or_else(|| file.to_string_lossy().replace('\\', "/"), |b| crate::project::stored(b, file)) }),
                    KeptWhat::Terminals => json!({ "panel": "terminals" }),
                };
                if let Some(p) = k.place.position {
                    item["position"] = json!(p);
                }
                if let Some(s) = k.place.size {
                    item["size"] = json!(s);
                }
                if k.place.maximised {
                    item["maximised"] = json!(true);
                }
                if k.place.full_screen {
                    item["full_screen"] = json!(true);
                }
                item
            })
            .collect(),
    )
}

pub fn from_json(value: Option<&Value>, base: Option<&Path>) -> Vec<Kept> {
    let Some(items) = value.and_then(Value::as_array) else { return Vec::new() };
    items
        .iter()
        .filter_map(|item| {
            let what = match item.get("file").and_then(Value::as_str) {
                Some(text) => KeptWhat::File(base.map_or_else(|| PathBuf::from(text), |b| crate::project::resolved(b, text))),
                None if item.get("panel").and_then(Value::as_str) == Some("terminals") => KeptWhat::Terminals,
                None => return None,
            };
            let flag = |key: &str| item.get(key).and_then(Value::as_bool).unwrap_or(false);
            Some(Kept { what, place: Place { position: pair(item.get("position")), size: pair(item.get("size")), maximised: flag("maximised"), full_screen: flag("full_screen") } })
        })
        .collect()
}

/// Whether the desktop is Wayland's, where a program can't choose where its windows go.
pub fn on_wayland() -> bool {
    cfg!(unix) && !cfg!(target_os = "macos") && std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thing_is_in_one_window_at_a_time_and_goes_back() {
        let mut p = Popouts::default();
        assert!(p.add(Held::Doc(4), Place::default()));
        assert!(!p.add(Held::Doc(4), Place::default()), "not twice");
        assert!(p.holds_doc(4) && !p.holds_doc(5));
        let place = Place { position: Some([10, 20]), ..Place::default() };
        p.list[0].place = place;
        assert_eq!(p.remove(Held::Doc(4)), Some(place));
        assert!(p.remove(Held::Doc(4)).is_none());
    }

    #[test]
    fn a_window_whose_document_has_gone_is_let_go() {
        let mut p = Popouts::default();
        p.add(Held::Doc(1), Place::default());
        p.add(Held::Doc(2), Place::default());
        assert!(p.retain(|id| id == 2, |_| true, true, true));
        assert!(!p.holds_doc(1) && p.holds_doc(2));
        assert!(!p.retain(|id| id == 2, |_| true, true, true), "nothing more to let go");
        p.add(Held::Machine(2), Place::default());
        p.add(Held::Terminals, Place::default());
        p.add(Held::Debugger, Place::default());
        assert!(p.retain(|id| id == 2, |_| false, false, false));
        assert!(p.holds_doc(2) && p.list.len() == 1, "a machine that has stopped, terminals that are shut and a debugger that's ended go too");
    }

    #[test]
    fn places_are_kept_relative_to_the_project_and_read_back() {
        let base = Path::new("/work/p");
        let list = vec![
            Kept { what: KeptWhat::File(base.join("src").join("a.rs")), place: Place { position: Some([1920, 40]), size: Some([800, 600]), maximised: true, full_screen: false } },
            Kept { what: KeptWhat::File(PathBuf::from("/elsewhere/b.txt")), place: Place { full_screen: true, ..Place::default() } },
            Kept { what: KeptWhat::Terminals, place: Place { size: Some([900, 300]), ..Place::default() } },
        ];
        let json = to_json(&list, Some(base));
        assert_eq!(json[0]["file"], "src/a.rs");
        assert_eq!(from_json(Some(&json), Some(base)), list);
        let loose = to_json(&list, None);
        assert_eq!(from_json(Some(&loose), None), list);
        assert!(from_json(None, None).is_empty());
        assert!(from_json(Some(&serde_json::json!([{ "size": [1, 2] }])), None).is_empty());
    }
}
