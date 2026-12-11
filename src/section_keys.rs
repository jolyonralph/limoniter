//! The keys of the parts that read the keyboard themselves: Limonite Paint's and the debugger's. Each is a
//! section, a list of actions with a key apiece, which the Keyboard shortcuts box lists after the commands.
//!
//! Paint reads most of its keys as typed characters (`r` is the outline rectangle, capital `R` the filled one), so
//! a key here is either a typed character or a key with Ctrl, Alt or Shift held, or one of the function keys. The
//! parts keep their own key handling: it is given the keys as they were before, by turning the key typed into the
//! one the action has by default (`Remap`). So no key handling had to be rewritten, and what isn't listed here
//! (Esc, Enter, Space, the arrows, the keys of a text being typed) stays as it is.
//!
//! The keys the person gave are kept with the others, in `user_keys`' side file.

use crate::user_keys::{Binding, Stroke};

/// A part's actions: their English names, and the key each has until changed.
pub struct Section {
    pub id: &'static str,
    pub title: &'static str,
    pub actions: &'static [(&'static str, &'static str)],
}

pub const PAINT: &str = "paint";
pub const DEBUGGER: &str = "debugger";

pub static SECTIONS: [Section; 2] = [
    Section {
        id: PAINT,
        title: "Paint keys",
        actions: &[
            ("Freehand, dotted", "s"),
            ("Freehand, continuous", "d"),
            ("Freehand, filled", "Shift+D"),
            ("Freehand, filled and outlined", "Alt+D"),
            ("Line", "v"),
            ("Curve", "q"),
            ("Fill", "f"),
            ("Rectangle, outline", "r"),
            ("Rectangle, filled", "Shift+R"),
            ("Rectangle, filled and outlined", "Alt+R"),
            ("Circle, outline", "c"),
            ("Circle, filled", "Shift+C"),
            ("Circle, filled and outlined", "Alt+C"),
            ("Ellipse, outline", "e"),
            ("Ellipse, filled", "Shift+E"),
            ("Ellipse, filled and outlined", "Alt+E"),
            ("Text", "t"),
            ("Pick up a brush", "b"),
            ("Grid on or off", "g"),
            ("Symmetry on or off", "/"),
            ("Pick the colour under the cursor", ","),
            ("The one-pixel brush", "."),
            ("Smaller brush", "-"),
            ("Bigger brush", "="),
            ("Much smaller brush", "_"),
            ("Undo and redo, as Deluxe Paint does", "u"),
            ("Clear the picture", "Shift+K"),
            ("Dither on or off", "i"),
            ("Dither inverted", "Shift+I"),
            ("Previous colour", "["),
            ("Next colour", "]"),
            ("Previous background colour", "{"),
            ("Next background colour", "}"),
            ("Magnify", "m"),
            ("Zoom in", ">"),
            ("Zoom out", "<"),
            ("Show the pointer's coordinates", "|"),
            ("Show the whole page", "Shift+S"),
            ("Centre the picture here", "n"),
            ("Fill type", "Shift+F"),
            ("Font", "Shift+T"),
            ("Brush: back to the one picked up", "Shift+B"),
            ("Brush: half size", "h"),
            ("Brush: double size", "Shift+H"),
            ("Brush: twice as wide", "Shift+X"),
            ("Brush: twice as high", "Shift+Y"),
            ("Brush: flip across", "x"),
            ("Brush: flip down", "y"),
            ("Brush: turn a quarter", "z"),
            ("Brush: outline", "o"),
            ("Brush: trim", "Shift+O"),
            ("Brush: bend and shear", "Shift+Z"),
            ("Brush: keep in the spare", "Alt+N"),
            ("Brush: swap with the spare", "Alt+B"),
            ("Undo", "Ctrl+Z"),
            ("Redo", "Ctrl+Shift+Z"),
            ("Redo, the other key", "Ctrl+Y"),
            ("Layers", "Ctrl+L"),
            ("Effects", "Ctrl+E"),
            ("Reference picture", "Ctrl+Shift+R"),
            ("Select everything", "Ctrl+A"),
            ("Select nothing", "Ctrl+D"),
            ("Invert the selection", "Ctrl+Shift+I"),
            ("Transform", "Ctrl+T"),
            ("Copy", "Ctrl+C"),
            ("Cut", "Ctrl+X"),
            ("Paste", "Ctrl+V"),
            ("Find a command", "Ctrl+Shift+P"),
            ("Mode: matte", "F1"),
            ("Mode: colour", "F2"),
            ("Mode: replace", "F3"),
            ("Hide or show the title", "F9"),
            ("Hide or show the toolbox", "F10"),
            ("Hide or show every panel", "Shift+F10"),
        ],
    },
    Section {
        id: DEBUGGER,
        title: "Debugger keys",
        actions: &[("Continue", "F5"), ("Stop", "Shift+F5"), ("Step over", "F10"), ("Step into", "F11"), ("Step out", "Shift+F11"), ("Step back", "Shift+F10")],
    },
];

/// Keys Paint can't give away, because they work in every tab.
const PAINT_SHARED: [&str; 9] = ["Ctrl+,", "Ctrl+Q", "Ctrl+Shift+Tab", "Ctrl+Tab", "Ctrl+Shift+S", "Ctrl+N", "Ctrl+O", "Ctrl+S", "Ctrl+W"];

/// A key of a section: a character typed, or a key pressed with Ctrl or Alt held, or one that types nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Stroke(Stroke),
}

impl Key {
    /// `r`, `Shift+R` (a capital R), `/`, `Ctrl+Z`, `F1`. A letter in capitals is the same as Shift and the letter.
    pub fn parse(text: &str) -> Option<Key> {
        let text = text.trim();
        let mut chars = text.chars();
        if let (Some(c), None) = (chars.next(), chars.next()) {
            return Some(Key::Char(c));
        }
        let stroke = Stroke::parse(text)?;
        // Shift and a letter, with nothing else, is the capital letter typed.
        if stroke.shift && !stroke.ctrl && !stroke.alt {
            let name = stroke.text();
            let letter = name.strip_prefix("Shift+").unwrap_or("");
            let mut letters = letter.chars();
            if let (Some(c), None) = (letters.next(), letters.next())
                && c.is_ascii_alphabetic()
            {
                return Some(Key::Char(c.to_ascii_uppercase()));
            }
        }
        Some(Key::Stroke(stroke))
    }

    pub fn text(self) -> String {
        match self {
            Key::Char(c) if c.is_ascii_uppercase() => format!("Shift+{c}"),
            Key::Char(c) => c.to_string(),
            Key::Stroke(stroke) => stroke.text(),
        }
    }
}

/// What an action is called in the box: its part's title, then the action, both in the language chosen.
pub fn shown_name(path: &str) -> String {
    match find(path) {
        Some((section, name, _)) => format!("{} \u{203A} {}", crate::i18n::tr(section.title), crate::i18n::tr(name)),
        None => path.to_string(),
    }
}

/// The place an action goes by, in English, as commands do: its part, then it.
pub fn path_of(section: &Section, name: &str) -> String {
    format!("{} \u{203A} {name}", section.title)
}

/// Every action's path, in the order of the tables.
pub fn all_paths() -> Vec<String> {
    SECTIONS.iter().flat_map(|section| section.actions.iter().map(|(name, _)| path_of(section, name))).collect()
}

/// The section, the action's name and its key by default, for a path.
pub fn find(path: &str) -> Option<(&'static Section, &'static str, &'static str)> {
    let path = path.trim();
    SECTIONS.iter().find_map(|section| section.actions.iter().find(|(name, _)| path_of(section, name) == path).map(|(name, key)| (section, *name, *key)))
}

fn section_of(path: &str) -> Option<&'static Section> {
    find(path).map(|(section, _, _)| section)
}

/// The key an action has now.
pub fn key_of(given: &[Binding], path: &str) -> Option<String> {
    let (_, _, default) = find(path)?;
    match given.iter().rev().find(|each| each.command == path) {
        Some(each) if each.chord.is_empty() => None,
        Some(each) => Key::parse(&each.chord).map(Key::text),
        None => Key::parse(default).map(Key::text),
    }
}

/// The action of the same part that has a key now.
pub fn holder(given: &[Binding], like: &str, key: &str) -> Option<String> {
    let section = section_of(like)?;
    let wanted = Key::parse(key)?.text();
    section.actions.iter().map(|(name, _)| path_of(section, name)).find(|path| key_of(given, path).as_deref() == Some(wanted.as_str()))
}

pub fn is_changed(given: &[Binding], path: &str) -> bool {
    given.iter().any(|each| each.command == path)
}

/// Gives an action a key, taking it from the action that has it. Says which that was, or why it can't be.
pub fn assign(given: &mut Vec<Binding>, path: &str, key: &str) -> Result<Option<String>, String> {
    let Some((section, ..)) = find(path) else {
        return Err(crate::i18n::tf!("There is no command called {path}"));
    };
    let Some(parsed) = Key::parse(key) else {
        return Err(crate::i18n::tf!("Limoniter can't read {key} as a key"));
    };
    if section.id == PAINT {
        // Paint's tabs share these with every other tab (Save, New, Close...): they stay what they are.
        if let Key::Stroke(stroke) = parsed
            && PAINT_SHARED.iter().any(|shared| Stroke::parse(shared) == Some(stroke))
        {
            return Err(crate::i18n::tf!("{} works in every tab, so Paint can't have it", stroke.text()));
        }
        if parsed == Key::Char(' ') {
            return Err(crate::i18n::tr("Space is held for panning the picture").to_string());
        }
    }
    let text = parsed.text();
    let displaced = holder(given, path, &text).filter(|other| other != path);
    given.retain(|each| each.command != path);
    if let Some(other) = &displaced {
        // The one that had it goes without, unless it was given another key itself.
        given.retain(|each| each.command != *other);
        given.push(Binding { command: other.clone(), chord: String::new() });
    }
    given.push(Binding { command: path.to_string(), chord: text });
    Ok(displaced)
}

pub fn remove(given: &mut Vec<Binding>, path: &str) -> Result<(), String> {
    if find(path).is_none() {
        return Err(crate::i18n::tf!("There is no command called {path}"));
    }
    given.retain(|each| each.command != path);
    given.push(Binding { command: path.to_string(), chord: String::new() });
    Ok(())
}

pub fn reset(given: &mut Vec<Binding>, path: &str) {
    given.retain(|each| each.command != path);
}

/// What to do with a key typed in a section, as the part's own handling knows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mapped {
    /// Not changed: as it is.
    Same,
    /// An action's old key, which has moved: it does nothing now.
    Dropped,
    /// A key given to an action: act as its old key does.
    To(Key),
}

/// A section's keys that differ from the default ones.
#[derive(Clone, Debug, Default)]
pub struct Remap {
    to: Vec<(Key, Key)>,
    dead: Vec<Key>,
}

impl Remap {
    pub fn is_empty(&self) -> bool {
        self.to.is_empty() && self.dead.is_empty()
    }

    pub fn map(&self, key: Key) -> Mapped {
        if let Some((_, old)) = self.to.iter().find(|(new, _)| *new == key) {
            return Mapped::To(*old);
        }
        if self.dead.contains(&key) { Mapped::Dropped } else { Mapped::Same }
    }
}

/// The remap for a part, from the keys given.
pub fn remap(given: &[Binding], section_id: &str) -> Remap {
    let mut out = Remap::default();
    let Some(section) = SECTIONS.iter().find(|section| section.id == section_id) else { return out };
    let mut left = Vec::new();
    for (name, default) in section.actions {
        let path = path_of(section, name);
        let Some(entry) = given.iter().rev().find(|each| each.command == path) else { continue };
        let Some(old) = Key::parse(default) else { continue };
        match Key::parse(&entry.chord) {
            Some(new) if new == old => {}
            Some(new) => {
                out.to.push((new, old));
                left.push(old);
            }
            None => left.push(old),
        }
    }
    // The old key of a changed action does nothing, unless it was given to another action.
    out.dead = left.into_iter().filter(|old| !out.to.iter().any(|(new, _)| new == old)).collect();
    out
}

/// The key an action of a part has now, as a stroke (for the parts that read strokes, as the debugger does).
pub fn stroke_of(given: &[Binding], section_id: &str, name: &str) -> Option<Stroke> {
    let section = SECTIONS.iter().find(|section| section.id == section_id)?;
    match Key::parse(&key_of(given, &path_of(section, name))?)? {
        Key::Stroke(stroke) => Some(stroke),
        Key::Char(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_read_and_written_one_way() {
        assert_eq!(Key::parse("r"), Some(Key::Char('r')));
        assert_eq!(Key::parse("Shift+R"), Some(Key::Char('R')));
        assert_eq!(Key::parse("R"), Some(Key::Char('R')));
        assert_eq!(Key::Char('R').text(), "Shift+R");
        assert_eq!(Key::parse("/"), Some(Key::Char('/')));
        assert_eq!(Key::parse("Ctrl+Z").map(Key::text).as_deref(), Some("Ctrl+Z"));
        assert_eq!(Key::parse("F1").map(Key::text).as_deref(), Some("F1"));
        assert_eq!(Key::parse("Shift+F10").map(Key::text).as_deref(), Some("Shift+F10"));
        assert!(Key::parse("Ctrl+Nonsense").is_none());
    }

    #[test]
    fn every_default_key_reads_and_no_part_has_one_twice() {
        for section in &SECTIONS {
            let mut seen = Vec::new();
            for (name, key) in section.actions {
                let parsed = Key::parse(key).unwrap_or_else(|| panic!("{name}: {key}"));
                assert_eq!(parsed.text(), *key, "{name}");
                assert!(!seen.contains(&parsed), "{name}: {key} twice");
                seen.push(parsed);
            }
        }
        assert_eq!(all_paths().len(), SECTIONS.iter().map(|s| s.actions.len()).sum::<usize>());
    }

    #[test]
    fn giving_a_key_takes_it_from_its_holder() {
        let mut given = Vec::new();
        let rect = "Paint keys \u{203A} Rectangle, outline";
        let line = "Paint keys \u{203A} Line";
        assert_eq!(key_of(&given, rect).as_deref(), Some("r"));
        assert_eq!(assign(&mut given, rect, "w"), Ok(None));
        assert_eq!(key_of(&given, rect).as_deref(), Some("w"));
        // `r` is nobody's now; giving `v` to the rectangle takes it from the line.
        assert_eq!(assign(&mut given, rect, "v"), Ok(Some(line.to_string())));
        assert_eq!(key_of(&given, line), None);
        assert_eq!(holder(&given, rect, "v").as_deref(), Some(rect));
        assert!(is_changed(&given, line));
        reset(&mut given, line);
        assert_eq!(key_of(&given, line).as_deref(), Some("v"));
        remove(&mut given, rect).unwrap();
        assert_eq!(key_of(&given, rect), None);
        assert!(assign(&mut given, rect, "Ctrl+Nonsense").is_err());
        assert!(assign(&mut given, "Paint keys \u{203A} Nothing", "x").is_err());
    }

    #[test]
    fn keys_that_work_in_every_tab_are_refused_in_paint_only() {
        let mut given = Vec::new();
        let layers = "Paint keys \u{203A} Layers";
        assert!(assign(&mut given, layers, "Ctrl+S").is_err());
        assert!(assign(&mut given, layers, "Ctrl+Shift+S").is_err());
        assert!(assign(&mut given, layers, "Ctrl+K").is_ok());
        assert!(assign(&mut given, "Debugger keys \u{203A} Continue", "Ctrl+S").is_ok());
    }

    #[test]
    fn a_remap_turns_the_new_key_into_the_old_one() {
        let rect = "Paint keys \u{203A} Rectangle, outline";
        let mut given = Vec::new();
        assign(&mut given, rect, "w").unwrap();
        let changed = remap(&given, PAINT);
        assert_eq!(changed.map(Key::Char('w')), Mapped::To(Key::Char('r')));
        assert_eq!(changed.map(Key::Char('r')), Mapped::Dropped);
        assert_eq!(changed.map(Key::Char('s')), Mapped::Same);
        // Two actions swapped: neither old key is lost.
        let mut given = Vec::new();
        assign(&mut given, "Paint keys \u{203A} Line", "q").unwrap();
        assign(&mut given, "Paint keys \u{203A} Curve", "v").unwrap();
        let swapped = remap(&given, PAINT);
        assert_eq!(swapped.map(Key::Char('q')), Mapped::To(Key::Char('v')));
        assert_eq!(swapped.map(Key::Char('v')), Mapped::To(Key::Char('q')));
        assert!(remap(&[], PAINT).is_empty());
    }

    #[test]
    fn the_debugger_reads_its_strokes_from_the_keys_given() {
        let mut given = Vec::new();
        let cont = "Debugger keys \u{203A} Continue";
        assert_eq!(stroke_of(&given, DEBUGGER, "Continue").map(Stroke::text).as_deref(), Some("F5"));
        assign(&mut given, cont, "Ctrl+F5").unwrap();
        assert_eq!(stroke_of(&given, DEBUGGER, "Continue").map(Stroke::text).as_deref(), Some("Ctrl+F5"));
        remove(&mut given, cont).unwrap();
        assert_eq!(stroke_of(&given, DEBUGGER, "Continue"), None);
    }
}
