//! The person's own keys: a layer over Limoniter's built-in shortcuts, kept beside the settings, with keymap presets
//! (Limoniter's own, which follow VS Code; UltraEdit; Notepad++; Sublime Text; JetBrains) and a Keyboard shortcuts
//! editor in Settings (see `app::keys_host`). A command is named as the toolbar names it: its place in the menus, in
//! English.
//!
//! The layer is only logic: which key goes to which command, and which built-in keys have been moved away. The key
//! handling in `app::keys_host` asks it for a `Plan` each frame and acts on it before the built-in tables.
//! comingfrom20 hands it keys found in another editor through `import`.
//!
//! What a preset is: a table of command -> key written over Limoniter's built-in keys. A command in the table has
//! its built-in keys taken away (they moved); a built-in key the table gives to another command goes to that one.
//! Whatever the table doesn't mention keeps its built-in key. F9 stays Run on machine in every keymap.

use crate::egui::{Key, Modifiers};
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::OnceLock;

/// A keymap to start from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Preset {
    /// Limoniter's own keys, which follow VS Code's where they clash (F9 stays Run).
    #[default]
    Limoniter,
    UltraEdit,
    NotepadPlusPlus,
    SublimeText,
    JetBrains,
    /// Limoniter's own keys, with Vim's modes for the text (see `vim`): normal, insert and visual.
    Vim,
}

impl Preset {
    pub const ALL: [Preset; 6] = [Preset::Limoniter, Preset::UltraEdit, Preset::NotepadPlusPlus, Preset::SublimeText, Preset::JetBrains, Preset::Vim];

    /// What the side file calls it.
    pub fn id(self) -> &'static str {
        match self {
            Preset::Limoniter => "limoniter",
            Preset::UltraEdit => "ultraedit",
            Preset::NotepadPlusPlus => "notepad++",
            Preset::SublimeText => "sublime",
            Preset::JetBrains => "jetbrains",
            Preset::Vim => "vim",
        }
    }

    pub fn from_id(id: &str) -> Option<Preset> {
        Self::ALL.into_iter().find(|preset| preset.id() == id.trim().to_lowercase())
    }

    /// Its name, in English (the caller passes it through `tr`).
    pub fn name(self) -> &'static str {
        match self {
            Preset::Limoniter => "Limoniter",
            Preset::UltraEdit => "UltraEdit",
            Preset::NotepadPlusPlus => "Notepad++",
            Preset::SublimeText => "Sublime Text",
            Preset::JetBrains => "JetBrains (IntelliJ)",
            Preset::Vim => "Vim",
        }
    }

    /// The keys it gives, as (command, key).
    pub fn table(self) -> &'static [(&'static str, &'static str)] {
        match self {
            // Vim's keys are the modes, which `vim` does: what is left in the box is Limoniter's own.
            Preset::Limoniter | Preset::Vim => &[],
            Preset::UltraEdit => ULTRAEDIT,
            Preset::NotepadPlusPlus => NOTEPAD_PLUS_PLUS,
            Preset::SublimeText => SUBLIME_TEXT,
            Preset::JetBrains => JETBRAINS,
        }
    }
}

/// One key for one command: `command` as the toolbar names it (its place in the menus, in English, e.g.
/// "Edit › Duplicate line"); `chord` as Limoniter writes keys ("Ctrl+Shift+D", or a chord such as "Ctrl+K Ctrl+C").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    pub command: String,
    pub chord: String,
}

// ---------- The presets ----------
//
// Written from each editor's published default keymap for Windows (the sources are in NOTES.md). Only commands
// Limoniter has are listed, and only keys that are certain; none of them uses F9, which stays Run on machine.

const ULTRAEDIT: &[(&str, &str)] = &[
    ("File › New", "Ctrl+N"),
    ("File › Open…", "Ctrl+O"),
    ("File › Save", "Ctrl+S"),
    ("File › Save as…", "F12"),
    ("File › Save all", "Alt+F12"),
    ("File › Close", "Ctrl+F4"),
    ("File › Close all", "Ctrl+Shift+F4"),
    ("File › Print…", "Ctrl+P"),
    ("Edit › Undo", "Ctrl+Z"),
    ("Edit › Redo", "Ctrl+Y"),
    ("Edit › Cut", "Ctrl+X"),
    ("Edit › Copy", "Ctrl+C"),
    ("Edit › Paste", "Ctrl+V"),
    ("Edit › Select all", "Ctrl+A"),
    ("Edit › Delete › Around › Line", "Ctrl+E"),
    ("Edit › Lines › Join", "Ctrl+J"),
    ("Edit › Change case › lower case", "Ctrl+F5"),
    ("Edit › Change case › UPPER CASE", "Alt+F5"),
    ("Edit › Insert › Date and time", "F7"),
    ("Search › Find…", "Ctrl+F"),
    ("Search › Replace…", "Ctrl+R"),
    ("Search › Find next", "F3"),
    ("Search › Find previous", "Ctrl+F3"),
    ("Search › Find in files…", "Ctrl+Shift+F"),
    ("Search › Go to line…", "Ctrl+G"),
    ("Search › Go to the matching bracket", "Ctrl+B"),
    ("Search › Bookmarks › Set or clear", "Ctrl+F2"),
    ("Search › Bookmarks › Next", "F2"),
    ("View › Word wrap", "Ctrl+W"),
    ("View › Show as › Hex › As hex", "Ctrl+H"),
    ("Tools › Automate › Macros › Play", "Ctrl+M"),
    ("Window › Next tab", "Ctrl+F6"),
    ("Window › Previous tab", "Ctrl+Shift+F6"),
];

const NOTEPAD_PLUS_PLUS: &[(&str, &str)] = &[
    ("File › New", "Ctrl+N"),
    ("File › Open…", "Ctrl+O"),
    ("File › Save", "Ctrl+S"),
    ("File › Save as…", "Ctrl+Alt+S"),
    ("File › Save all", "Ctrl+Shift+S"),
    ("File › Open recent › Reopen closed tab", "Ctrl+Shift+T"),
    ("File › Close", "Ctrl+W"),
    ("File › Close all", "Ctrl+Shift+W"),
    ("File › Print…", "Ctrl+P"),
    ("Edit › Undo", "Ctrl+Z"),
    ("Edit › Redo", "Ctrl+Y"),
    ("Edit › Cut", "Ctrl+X"),
    ("Edit › Copy", "Ctrl+C"),
    ("Edit › Paste", "Ctrl+V"),
    ("Edit › Select all", "Ctrl+A"),
    ("Edit › Delete › Around › Line", "Ctrl+Shift+L"),
    ("Edit › Select › To the matching bracket", "Ctrl+Alt+B"),
    ("Edit › Lines › Duplicate", "Ctrl+D"),
    ("Edit › Lines › Move up", "Ctrl+Shift+Up"),
    ("Edit › Lines › Move down", "Ctrl+Shift+Down"),
    ("Edit › Lines › Join", "Ctrl+J"),
    ("Edit › Change case › UPPER CASE", "Ctrl+Shift+U"),
    ("Edit › Change case › lower case", "Ctrl+U"),
    ("Format › Comment out", "Ctrl+K"),
    ("Format › Uncomment", "Ctrl+Shift+K"),
    ("Search › Find…", "Ctrl+F"),
    ("Search › Replace…", "Ctrl+H"),
    ("Search › Find next", "F3"),
    ("Search › Find previous", "Shift+F3"),
    ("Search › Find in files…", "Ctrl+Shift+F"),
    ("Search › Go to line…", "Ctrl+G"),
    ("Search › Go to the matching bracket", "Ctrl+B"),
    ("Search › Bookmarks › Set or clear", "Ctrl+F2"),
    ("Search › Bookmarks › Next", "F2"),
    ("Search › Bookmarks › Previous", "Shift+F2"),
    ("View › Folding › Fold everything", "Alt+0"),
    ("View › Folding › Unfold everything", "Shift+Alt+0"),
    ("View › Full screen", "F11"),
    ("Tools › Automate › Macros › Record or stop", "Ctrl+Shift+R"),
    ("Tools › Automate › Macros › Play", "Ctrl+Shift+P"),
    ("Window › Next tab", "Ctrl+PageDown"),
    ("Window › Previous tab", "Ctrl+PageUp"),
];

const SUBLIME_TEXT: &[(&str, &str)] = &[
    ("File › New", "Ctrl+N"),
    ("File › Open…", "Ctrl+O"),
    ("Search › Go to file…", "Ctrl+P"),
    ("File › Save", "Ctrl+S"),
    ("File › Save as…", "Ctrl+Shift+S"),
    ("File › Open recent › Reopen closed tab", "Ctrl+Shift+T"),
    ("File › Close", "Ctrl+W"),
    ("Edit › Undo", "Ctrl+Z"),
    ("Edit › Redo", "Ctrl+Y"),
    ("Edit › Cut", "Ctrl+X"),
    ("Edit › Copy", "Ctrl+C"),
    ("Edit › Paste", "Ctrl+V"),
    ("Edit › Select all", "Ctrl+A"),
    ("Edit › Select › Next copy of the selection", "Ctrl+D"),
    ("Edit › Select › Skip this copy, take the next", "Ctrl+K Ctrl+D"),
    ("Edit › Select › Every copy of the selection", "Alt+F3"),
    ("Edit › Select › Cursor on the line above", "Ctrl+Alt+Up"),
    ("Edit › Select › Cursor on the line below", "Ctrl+Alt+Down"),
    ("Edit › Delete › Around › Line", "Ctrl+Shift+K"),
    ("Edit › Lines › Duplicate", "Ctrl+Shift+D"),
    ("Edit › Lines › Move up", "Ctrl+Shift+Up"),
    ("Edit › Lines › Move down", "Ctrl+Shift+Down"),
    // Ctrl+J is only the first key of a chord in Sublime's own file; joining is Ctrl+Shift+J.
    ("Edit › Lines › Join", "Ctrl+Shift+J"),
    ("Edit › Lines › Indent", "Ctrl+]"),
    ("Edit › Lines › Outdent", "Ctrl+["),
    ("Edit › Change case › UPPER CASE", "Ctrl+K Ctrl+U"),
    ("Edit › Change case › lower case", "Ctrl+K Ctrl+L"),
    ("Format › Comment out", "Ctrl+/"),
    ("Search › Find…", "Ctrl+F"),
    ("Search › Replace…", "Ctrl+H"),
    ("Search › Find next", "F3"),
    ("Search › Find previous", "Shift+F3"),
    ("Search › Find in files…", "Ctrl+Shift+F"),
    ("Search › Go to line…", "Ctrl+G"),
    ("Search › Go to symbol in this file…", "Ctrl+R"),
    ("Search › Go to symbol in the folder…", "Ctrl+Shift+R"),
    ("Search › Go to the matching bracket", "Ctrl+M"),
    ("Search › Go to definition", "F12"),
    ("Search › Find all uses", "Shift+F12"),
    ("Search › Back", "Alt+-"),
    ("Search › Forward", "Shift+Alt+-"),
    ("Search › Bookmarks › Set or clear", "Ctrl+F2"),
    ("Search › Bookmarks › Next", "F2"),
    ("Search › Bookmarks › Previous", "Shift+F2"),
    ("View › Folding › Unfold everything", "Ctrl+K Ctrl+J"),
    ("View › Full screen", "F11"),
    ("Help › Find a command…", "Ctrl+Shift+P"),
    ("Code › Tasks › Build", "Ctrl+B"),
    ("Tools › Automate › Macros › Record or stop", "Ctrl+Q"),
    ("Tools › Automate › Macros › Play", "Ctrl+Shift+Q"),
    ("Window › Next tab", "Ctrl+PageDown"),
    ("Window › Previous tab", "Ctrl+PageUp"),
];

const JETBRAINS: &[(&str, &str)] = &[
    ("Search › Go to file…", "Ctrl+Shift+N"),
    // IntelliJ saves everything on Ctrl+S.
    ("File › Save all", "Ctrl+S"),
    ("File › Save as…", "Ctrl+Shift+S"),
    ("File › Close", "Ctrl+F4"),
    ("Edit › Undo", "Ctrl+Z"),
    ("Edit › Redo", "Ctrl+Shift+Z"),
    ("Edit › Cut", "Ctrl+X"),
    ("Edit › Copy", "Ctrl+C"),
    ("Edit › Paste", "Ctrl+V"),
    ("Edit › Select all", "Ctrl+A"),
    ("Edit › Select › Next copy of the selection", "Alt+J"),
    ("Edit › Select › Every copy of the selection", "Ctrl+Shift+Alt+J"),
    ("Edit › Delete › Around › Line", "Ctrl+Y"),
    ("Edit › Lines › Duplicate", "Ctrl+D"),
    ("Edit › Lines › Move up", "Shift+Alt+Up"),
    ("Edit › Lines › Move down", "Shift+Alt+Down"),
    ("Edit › Lines › Join", "Ctrl+Shift+J"),
    ("Format › Format document", "Ctrl+Alt+L"),
    ("Format › Comment out", "Ctrl+/"),
    ("Search › Find…", "Ctrl+F"),
    ("Search › Replace…", "Ctrl+R"),
    ("Search › Find next", "F3"),
    ("Search › Find previous", "Shift+F3"),
    ("Search › Find in files…", "Ctrl+Shift+F"),
    ("Search › Replace in the folder's files…", "Ctrl+Shift+R"),
    ("Search › Go to line…", "Ctrl+G"),
    ("Search › Go to symbol in this file…", "Ctrl+F12"),
    ("Search › Go to symbol in the folder…", "Ctrl+Shift+Alt+N"),
    ("Search › Go to definition", "Ctrl+B"),
    ("Search › Peek definition", "Ctrl+Shift+I"),
    ("Search › Find all uses", "Alt+F7"),
    ("Search › Quick fix…", "Alt+Enter"),
    ("Search › Rename…", "Shift+F6"),
    ("Search › Go to the matching bracket", "Ctrl+Shift+M"),
    ("Search › Back", "Ctrl+Alt+Left"),
    ("Search › Forward", "Ctrl+Alt+Right"),
    ("Search › Bookmarks › Set or clear", "F11"),
    ("View › Folding › Fold everything", "Ctrl+Shift+-"),
    ("View › Folding › Unfold everything", "Ctrl+Shift+="),
    ("Help › Find a command…", "Ctrl+Shift+A"),
    ("View › Panels › Terminal", "Alt+F12"),
    ("Tools › Settings › Settings…", "Ctrl+Alt+S"),
    ("Code › Tasks › Build", "Ctrl+F9"),
    ("Code › Run › Debug (Python, PHP, C, C++, Rust)", "Shift+F9"),
    ("Code › Run › Stop it", "Ctrl+F2"),
    ("Window › Next tab", "Alt+Right"),
    ("Window › Previous tab", "Alt+Left"),
];

/// Built-in keys that aren't in the menus' key column: a second key for a command, as the key handling in `app.rs`
/// has them. They move with their command.
const EXTRA_KEYS: &[(&str, &str)] = &[
    ("Edit › Redo", "Ctrl+Shift+Z"),
    ("Search › Replace…", "Ctrl+R"),
    ("Search › Go to file…", "Ctrl+E"),
    ("Help › Find a command…", "F1"),
    ("Search › Rename…", "Ctrl+F12"),
    ("Edit › Select › Every copy of the selection", "Ctrl+F2"),
];

/// Keys that stay as they are in every keymap: the command, and its key.
const RESERVED: &[(&str, &str)] = &[("Retro › Run on machine", "F9")];

// ---------- Keys ----------

/// One key press with its modifiers. Ctrl is Cmd on a Mac.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stroke {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub key: Key,
}

impl Stroke {
    pub fn parse(text: &str) -> Option<Stroke> {
        let mut rest = text.trim();
        let (mut ctrl, mut shift, mut alt) = (false, false, false);
        while let Some((head, tail)) = rest.split_once('+') {
            if tail.is_empty() {
                break;
            }
            match head.trim().to_lowercase().as_str() {
                "ctrl" | "control" | "cmd" | "command" => ctrl = true,
                "shift" => shift = true,
                "alt" | "option" => alt = true,
                _ => return None,
            }
            rest = tail;
        }
        let mut name = rest.to_string();
        if name.chars().count() == 1 {
            name = name.to_uppercase();
        }
        let key = match name.as_str() {
            "PgUp" => Key::PageUp,
            "PgDn" => Key::PageDown,
            "Ins" => Key::Insert,
            "Del" => Key::Delete,
            _ => Key::from_name(&name)?,
        };
        Some(Stroke { ctrl, shift, alt, key })
    }

    /// As Limoniter writes it: Ctrl, Shift, Alt, then the key.
    pub fn text(self) -> String {
        let mut out = String::new();
        if self.ctrl {
            out += "Ctrl+";
        }
        if self.shift {
            out += "Shift+";
        }
        if self.alt {
            out += "Alt+";
        }
        out + key_text(self.key)
    }

    pub fn modifiers(self) -> Modifiers {
        let mut modifiers = Modifiers::NONE;
        if self.ctrl {
            modifiers |= Modifiers::COMMAND;
        }
        if self.shift {
            modifiers |= Modifiers::SHIFT;
        }
        if self.alt {
            modifiers |= Modifiers::ALT;
        }
        modifiers
    }

    /// A key that types something, or edits (Enter, Delete, arrows...), when pressed with no Ctrl or Alt: giving it
    /// to a command would stop it working in the text.
    fn is_typing(self) -> bool {
        if self.ctrl || self.alt {
            return false;
        }
        let name = key_text(self.key);
        name.chars().count() == 1 || matches!(self.key, Key::Escape | Key::Space | Key::Enter | Key::Tab | Key::Backspace | Key::Delete | Key::Insert | Key::Home | Key::End | Key::PageUp | Key::PageDown | Key::ArrowUp | Key::ArrowDown | Key::ArrowLeft | Key::ArrowRight)
    }
}

/// A key as the menus write it: the sign for a punctuation mark, else its name.
fn key_text(key: Key) -> &'static str {
    match key {
        Key::Comma => ",",
        Key::Period => ".",
        Key::Minus => "-",
        Key::Plus => "+",
        Key::Equals => "=",
        Key::Semicolon => ";",
        Key::Colon => ":",
        Key::Backslash => "\\",
        Key::Slash => "/",
        Key::Backtick => "`",
        Key::OpenBracket => "[",
        Key::CloseBracket => "]",
        Key::Quote => "'",
        Key::Pipe => "|",
        other => other.name(),
    }
}

/// A chord: one stroke, or two ("Ctrl+K Ctrl+C").
pub fn parse_chord(text: &str) -> Option<Vec<Stroke>> {
    let strokes: Vec<Stroke> = text.split_whitespace().map(Stroke::parse).collect::<Option<_>>()?;
    (!strokes.is_empty() && strokes.len() <= 2).then_some(strokes)
}

/// A chord in the one way Limoniter writes it, or None if it can't be read.
pub fn normalise(text: &str) -> Option<String> {
    Some(parse_chord(text)?.iter().map(|stroke| stroke.text()).collect::<Vec<_>>().join(" "))
}

// ---------- The commands ----------

struct Known {
    path: String,
    shortcut: &'static str,
    /// The first place in the menus that has the same command.
    canon: String,
}

fn catalogue() -> &'static [Known] {
    static ALL: OnceLock<Vec<Known>> = OnceLock::new();
    ALL.get_or_init(|| crate::app::menus::english_keys().into_iter().map(|(path, shortcut, canon)| Known { path, shortcut, canon }).collect())
}

/// The place in the menus that names a command, in the form the layer keeps it, if there is one.
pub fn canonical(command: &str) -> Option<String> {
    if crate::section_keys::find(command).is_some() {
        return Some(command.trim().to_string());
    }
    // A place from an older release (a key file brought from another computer, say) is the command's new place.
    let command = crate::app::menus::place_now(command);
    catalogue().iter().find(|known| known.path == command).map(|known| known.canon.clone())
}

/// Whether the menus have a command of that name.
#[cfg(test)]
pub fn command_exists(command: &str) -> bool {
    canonical(command).is_some()
}

/// A command's built-in keys: the one the menus show, and any second one.
fn built_in(path: &str) -> Vec<String> {
    let mut keys = Vec::new();
    if let Some(known) = catalogue().iter().find(|known| known.canon == path && !known.shortcut.is_empty()) {
        keys.push(known.shortcut.to_string());
    }
    keys.extend(EXTRA_KEYS.iter().filter(|(command, _)| *command == path).map(|(_, key)| key.to_string()));
    keys
}

fn reserved_key(chord: &str) -> Option<&'static str> {
    RESERVED.iter().find(|(_, key)| *key == chord).map(|(command, _)| *command)
}

// ---------- The layer ----------

/// The person's keys: a preset, and what they changed on top of it. A binding with no key means the command has
/// none at all (its built-in key was taken away).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Layer {
    preset: Preset,
    given: Vec<Binding>,
    /// The keys given to Paint's and the debugger's actions (see `section_keys`).
    sections: Vec<Binding>,
    revision: u64,
}

impl Layer {
    pub fn preset(&self) -> Preset {
        self.preset
    }

    /// Changes whenever the keys do.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Whether the keys are Limoniter's own with nothing changed.
    pub fn is_plain(&self) -> bool {
        self.preset == Preset::Limoniter && self.given.is_empty() && self.sections.is_empty()
    }

    /// The keys given to the actions of Paint and the debugger.
    pub fn sections(&self) -> &[Binding] {
        &self.sections
    }

    /// Whether the text is edited as Vim does.
    pub fn is_vim(&self) -> bool {
        self.preset == Preset::Vim
    }

    /// Starts again from a preset: what the person changed on top of the old one goes.
    pub fn choose_preset(&mut self, preset: Preset) {
        self.preset = preset;
        self.given.clear();
        self.revision += 1;
    }

    /// Back to Limoniter's own keys.
    pub fn reset_all(&mut self) {
        self.choose_preset(Preset::Limoniter);
        self.sections.clear();
    }

    /// The keys that work now through the layer, as (command, key). Commands the menus no longer have are kept in
    /// the file (they may come back) but not listed here.
    #[cfg(test)]
    pub fn entries(&self) -> Vec<Binding> {
        self.resolve().0
    }

    /// The commands whose built-in keys have moved.
    fn resolve(&self) -> (Vec<Binding>, HashSet<String>) {
        let mut entries: Vec<Binding> = Vec::new();
        let mut moved = HashSet::new();
        let preset = self.preset.table().iter().map(|(command, chord)| Binding { command: command.to_string(), chord: chord.to_string() });
        for binding in preset.chain(self.given.iter().cloned()) {
            let Some(command) = canonical(&binding.command) else { continue };
            let chord = normalise(&binding.chord).unwrap_or_default();
            moved.insert(command.clone());
            entries.retain(|each| each.command != command && (chord.is_empty() || each.chord != chord));
            if !chord.is_empty() {
                entries.push(Binding { command, chord });
            }
        }
        (entries, moved)
    }

    /// The key a command has now, written as the menus write them.
    pub fn key_of(&self, command: &str) -> Option<String> {
        if crate::section_keys::find(command).is_some() {
            return crate::section_keys::key_of(&self.sections, command.trim());
        }
        let command = canonical(command)?;
        let (entries, moved) = self.resolve();
        if let Some(entry) = entries.iter().find(|entry| entry.command == command) {
            return Some(entry.chord.clone());
        }
        if moved.contains(&command) {
            return None;
        }
        built_in(&command).into_iter().find(|key| !entries.iter().any(|entry| &entry.chord == key))
    }

    /// Who has a key, among what a command could have it taken from: the commands, or if it is one of Paint's or the
    /// debugger's actions, the others of its part.
    pub fn holder_for(&self, command: &str, chord: &str) -> Option<String> {
        if crate::section_keys::find(command).is_some() {
            return crate::section_keys::holder(&self.sections, command.trim(), chord);
        }
        self.holder(chord)
    }

    /// The command that has a key now, if any: through the layer, or built in and not moved.
    pub fn holder(&self, chord: &str) -> Option<String> {
        let chord = normalise(chord)?;
        let (entries, moved) = self.resolve();
        if let Some(entry) = entries.iter().find(|entry| entry.chord == chord) {
            return Some(entry.command.clone());
        }
        if let Some(command) = reserved_key(&chord) {
            return Some(command.to_string());
        }
        catalogue().iter().filter(|known| known.path == known.canon && !moved.contains(&known.path)).find(|known| built_in(&known.path).contains(&chord)).map(|known| known.path.clone())
    }

    /// Gives a command a key. Says which command had the key, if one did and it isn't this one (it loses it), or why
    /// the key can't be given.
    pub fn assign(&mut self, command: &str, chord: &str) -> Result<Option<String>, String> {
        if crate::section_keys::find(command).is_some() {
            let displaced = crate::section_keys::assign(&mut self.sections, command.trim(), chord)?;
            self.revision += 1;
            return Ok(displaced);
        }
        let Some(command) = canonical(command) else {
            return Err(crate::i18n::tf!("There is no command called {command}"));
        };
        if let Some(reserved) = RESERVED.iter().find(|(name, _)| *name == command) {
            return Err(crate::i18n::tf!("{} keeps {}", own_name(reserved.0), reserved.1));
        }
        let Some(strokes) = parse_chord(chord) else {
            return Err(crate::i18n::tf!("Limoniter can't read {chord} as a key"));
        };
        let chord = strokes.iter().map(|stroke| stroke.text()).collect::<Vec<_>>().join(" ");
        if let Some(reserved) = reserved_key(&chord) {
            return Err(crate::i18n::tf!("{chord} stays {}", own_name(reserved)));
        }
        if strokes[0].is_typing() {
            return Err(crate::i18n::tf!("{} on its own is for typing: add Ctrl or Alt", strokes[0].text()));
        }
        let displaced = self.holder(&chord).filter(|holder| *holder != command);
        self.given.retain(|each| canonical(&each.command).as_deref() != Some(command.as_str()) && each.chord != chord);
        self.given.push(Binding { command, chord });
        self.revision += 1;
        Ok(displaced)
    }

    /// Takes a command's keys away, built-in ones too.
    pub fn remove(&mut self, command: &str) -> Result<(), String> {
        if crate::section_keys::find(command).is_some() {
            crate::section_keys::remove(&mut self.sections, command.trim())?;
            self.revision += 1;
            return Ok(());
        }
        let Some(command) = canonical(command) else {
            return Err(crate::i18n::tf!("There is no command called {command}"));
        };
        if let Some(reserved) = RESERVED.iter().find(|(name, _)| *name == command) {
            return Err(crate::i18n::tf!("{} keeps {}", own_name(reserved.0), reserved.1));
        }
        self.given.retain(|each| canonical(&each.command).as_deref() != Some(command.as_str()));
        self.given.push(Binding { command, chord: String::new() });
        self.revision += 1;
        Ok(())
    }

    /// Puts a command's key back to what the preset (or Limoniter) gives it.
    pub fn reset(&mut self, command: &str) {
        if crate::section_keys::find(command).is_some() {
            crate::section_keys::reset(&mut self.sections, command.trim());
            self.revision += 1;
            return;
        }
        if let Some(command) = canonical(command) {
            self.given.retain(|each| canonical(&each.command).as_deref() != Some(command.as_str()));
            self.revision += 1;
        }
    }

    /// Whether a command's key is different from what the preset gives it.
    pub fn is_changed(&self, command: &str) -> bool {
        if crate::section_keys::find(command).is_some() {
            return crate::section_keys::is_changed(&self.sections, command.trim());
        }
        canonical(command).is_some_and(|command| self.given.iter().any(|each| canonical(&each.command).as_deref() == Some(command.as_str())))
    }

    // ----- The side file -----

    /// One `chord = command` a line; `none = command` for a command that has no key; `@preset = id`.
    pub fn to_text(&self) -> String {
        let mut text = String::from("# Your keys for Limoniter: one `key = command` a line. `none = command` takes a command's keys away.\n");
        text += &format!("@preset = {}\n", self.preset.id());
        for binding in self.given.iter().chain(&self.sections) {
            text += &format!("{} = {}\n", if binding.chord.is_empty() { "none" } else { binding.chord.as_str() }, binding.command);
        }
        text
    }

    pub fn from_text(text: &str) -> Layer {
        let mut layer = Layer::default();
        for line in text.lines().map(str::trim).filter(|line| !line.is_empty() && !line.starts_with('#')) {
            let Some((left, right)) = line.split_once(" = ") else { continue };
            let (left, right) = (left.trim(), right.trim());
            if left == "@preset" {
                layer.preset = Preset::from_id(right).unwrap_or_default();
            } else if crate::section_keys::find(right).is_some() {
                // A key of Paint's or the debugger's (`r = Paint keys › Rectangle, outline`).
                let chord = if left == "none" { String::new() } else { crate::section_keys::Key::parse(left).map(crate::section_keys::Key::text).unwrap_or_default() };
                if left == "none" || !chord.is_empty() {
                    layer.sections.push(Binding { command: right.to_string(), chord });
                }
            } else if left == "none" {
                // A command kept by an older Limoniter that has moved since is kept at its new place.
                layer.given.push(Binding { command: crate::app::menus::place_now(right), chord: String::new() });
            } else if let Some(chord) = normalise(left) {
                layer.given.push(Binding { command: crate::app::menus::place_now(right), chord });
            }
        }
        layer
    }

    // ----- What the key handling does -----

    /// What to do with the keys, longest-modifier first (Ctrl+S also matches Ctrl+Shift+S, so Shift comes first).
    pub fn plan(&self) -> Plan {
        let (entries, moved) = self.resolve();
        let mut items: Vec<PlanItem> = entries.iter().filter_map(|entry| Some(PlanItem { strokes: parse_chord(&entry.chord)?, command: Some(entry.command.clone()) })).collect();
        // Built-in keys of commands that moved, and aren't given to anything: they do nothing now. A key
        // another command that hasn't moved also has (Ctrl+Enter in a notebook and in SQL) is left alone.
        let mut dead: Vec<String> = Vec::new();
        for command in &moved {
            for key in built_in(command) {
                let shared = catalogue().iter().any(|known| known.path == known.canon && known.path != *command && !moved.contains(&known.path) && built_in(&known.path).contains(&key));
                if !shared && !entries.iter().any(|entry| entry.chord == key) && reserved_key(&key).is_none() && !dead.contains(&key) {
                    dead.push(key);
                }
            }
        }
        // The built-in chords of two keys (Ctrl+K S) are put out as well as the single ones.
        for key in dead {
            if let Some(strokes) = parse_chord(&key) {
                items.push(PlanItem { strokes, command: None });
            }
        }
        items.sort_by_key(|item| (!item.strokes[0].shift, !item.strokes[0].alt));
        Plan { items }
    }
}

fn own_name(path: &str) -> &str {
    path.rsplit('\u{203A}').next().unwrap_or(path).trim()
}

/// What the key handling does each frame.
#[derive(Clone, Debug, Default)]
pub struct Plan {
    pub items: Vec<PlanItem>,
}

#[derive(Clone, Debug)]
pub struct PlanItem {
    pub strokes: Vec<Stroke>,
    /// The command to run, or None for a built-in key that has moved away and now does nothing.
    pub command: Option<String>,
}

// ---------- The one in use ----------

thread_local! {
    static LAYER: RefCell<Layer> = RefCell::new(Layer::default());
    static PLAN: RefCell<Option<(u64, Rc<Plan>)>> = const { RefCell::new(None) };
}

/// Puts the keys read from the side file in use.
pub fn load(text: &str) {
    let mut layer = Layer::from_text(text);
    LAYER.with(|each| {
        layer.revision = each.borrow().revision + 1;
        *each.borrow_mut() = layer;
    });
}

/// Looks at the keys in use.
pub fn with<R>(look: impl FnOnce(&Layer) -> R) -> R {
    LAYER.with(|layer| look(&layer.borrow()))
}

/// Changes the keys in use.
pub fn change<R>(act: impl FnOnce(&mut Layer) -> R) -> R {
    LAYER.with(|layer| act(&mut layer.borrow_mut()))
}

/// The plan for the keys in use, made again only when they've changed.
pub fn plan() -> Rc<Plan> {
    let revision = with(Layer::revision);
    PLAN.with(|kept| {
        if let Some((at, plan)) = &*kept.borrow()
            && *at == revision
        {
            return plan.clone();
        }
        let plan = Rc::new(with(Layer::plan));
        *kept.borrow_mut() = Some((revision, plan.clone()));
        plan
    })
}

/// The key a command shows in the menus, the command box and the ribbon's tips: the layer's, else `built_in`.
pub fn shown(command: &str, built_in_key: &str) -> String {
    with(|layer| if layer.is_plain() { built_in_key.to_string() } else { layer.key_of(command).unwrap_or_default() })
}

/// Takes keys found in another editor (Coming from…): the preset to start from, if one fits, and the bindings on
/// top of it. Gives how many were taken, and a line for each that wasn't (an unknown command, a key Limoniter can't
/// read, one that clashes with a key kept for something else).
pub fn import(preset: Option<Preset>, bindings: &[Binding]) -> (usize, Vec<String>) {
    change(|layer| import_into(layer, preset, bindings))
}

/// `import`, on keys of your own.
pub fn import_into(layer: &mut Layer, preset: Option<Preset>, bindings: &[Binding]) -> (usize, Vec<String>) {
    if let Some(preset) = preset {
        layer.choose_preset(preset);
    }
    let mut taken = 0;
    let mut problems = Vec::new();
    for binding in bindings {
        if canonical(&binding.command).is_none() {
            problems.push(crate::i18n::tf!("{}: Limoniter has no command by that name", binding.command));
            continue;
        }
        if normalise(&binding.chord).is_none() {
            problems.push(crate::i18n::tf!("{}: Limoniter can't read {} as a key", binding.command, binding.chord));
            continue;
        }
        match layer.assign(&binding.command, &binding.chord) {
            Ok(_) => taken += 1,
            Err(why) => problems.push(format!("{}: {why}", binding.command)),
        }
    }
    (taken, problems)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(command: &str, chord: &str) -> Binding {
        Binding { command: command.into(), chord: chord.into() }
    }

    #[test]
    fn keys_are_read_and_written_in_one_way() {
        assert_eq!(normalise("ctrl+shift+d").as_deref(), Some("Ctrl+Shift+D"));
        assert_eq!(normalise("Shift+Alt+Down").as_deref(), Some("Shift+Alt+Down"));
        assert_eq!(normalise("Alt+Shift+Down").as_deref(), Some("Shift+Alt+Down"));
        assert_eq!(normalise("Ctrl+K  Ctrl+C").as_deref(), Some("Ctrl+K Ctrl+C"));
        assert_eq!(normalise("Ctrl+,").as_deref(), Some("Ctrl+,"));
        assert_eq!(normalise("Ctrl+`").as_deref(), Some("Ctrl+`"));
        assert_eq!(normalise("Ctrl++").as_deref(), Some("Ctrl++"));
        assert_eq!(normalise("Ctrl+PageDown").as_deref(), Some("Ctrl+PageDown"));
        assert_eq!(normalise("F12").as_deref(), Some("F12"));
        assert_eq!(normalise("Ctrl+Banana"), None);
        assert_eq!(normalise("Hyper+A"), None);
        assert_eq!(normalise(""), None);
        assert_eq!(normalise("Ctrl+A Ctrl+B Ctrl+C"), None, "two keys at most");
    }

    #[test]
    fn every_key_the_menus_show_can_be_read_back() {
        for known in catalogue().iter().filter(|known| !known.shortcut.is_empty()) {
            assert_eq!(normalise(known.shortcut).as_deref(), Some(known.shortcut), "{}", known.path);
        }
        for (command, key) in EXTRA_KEYS {
            assert!(command_exists(command), "{command}");
            assert_eq!(normalise(key).as_deref(), Some(*key));
        }
    }

    #[test]
    fn keys_kept_by_an_older_limoniter_follow_their_commands_to_their_new_places() {
        // As 0.21 kept them: Go to file was in File, distraction-free writing at View's top, Macros in Tools.
        let layer = Layer::from_text("Ctrl+Alt+G = File \u{203A} Go to file\u{2026}\nnone = View \u{203A} Distraction-free writing\nCtrl+M = Tools \u{203A} Macros \u{203A} Play\n");
        let commands: Vec<&str> = layer.given.iter().map(|binding| binding.command.as_str()).collect();
        assert_eq!(commands, ["Search \u{203A} Go to file\u{2026}", "View \u{203A} Writing \u{203A} Distraction-free writing", "Tools \u{203A} Automate \u{203A} Macros \u{203A} Play"]);
        assert_eq!(layer.key_of("Search \u{203A} Go to file\u{2026}").as_deref(), Some("Ctrl+Alt+G"));
        assert_eq!(layer.key_of("View \u{203A} Writing \u{203A} Distraction-free writing"), None);
        assert_eq!(layer.holder("Ctrl+M").as_deref(), Some("Tools \u{203A} Automate \u{203A} Macros \u{203A} Play"));
        // Written back at the new places, and an old place asked for by name is the same command.
        assert!(layer.to_text().contains("Ctrl+Alt+G = Search \u{203A} Go to file\u{2026}\n"));
        assert_eq!(canonical("File \u{203A} Go to file\u{2026}").as_deref(), Some("Search \u{203A} Go to file\u{2026}"));
    }

    #[test]
    fn the_side_file_round_trips() {
        let mut layer = Layer::default();
        layer.choose_preset(Preset::SublimeText);
        layer.assign("Edit › Lines › Duplicate", "Ctrl+Alt+D").unwrap();
        layer.assign("File › Print…", "Ctrl+K Ctrl+P").unwrap();
        layer.remove("Edit › Redo").unwrap();
        let text = layer.to_text();
        assert!(text.contains("@preset = sublime"));
        assert!(text.contains("Ctrl+Alt+D = Edit › Lines › Duplicate"));
        assert!(text.contains("none = Edit › Redo"));
        let again = Layer::from_text(&text);
        assert_eq!(again.preset(), Preset::SublimeText);
        assert_eq!(again.given, layer.given);
        assert_eq!(again.entries(), layer.entries());
        // Rubbish and unknown presets are passed over.
        let odd = Layer::from_text("# note\n\nnonsense\n@preset = emacs\nCtrl+Banana = File › New\nCtrl+Alt+Q = File › Close\n");
        assert_eq!(odd.preset(), Preset::Limoniter);
        assert_eq!(odd.given.len(), 1);
        // A key that has gone out of the menus stays in the file, but isn't listed.
        let gone = Layer::from_text("Ctrl+Alt+Q = Edit › Nothing like it\n");
        assert_eq!(gone.to_text().matches("Nothing like it").count(), 1);
        assert!(gone.entries().is_empty());
    }

    #[test]
    fn a_moved_key_is_the_new_one_and_the_old_key_is_free() {
        let mut layer = Layer::default();
        assert!(layer.is_plain());
        assert_eq!(layer.key_of("Edit › Lines › Duplicate").as_deref(), Some("Shift+Alt+Down"));
        assert_eq!(layer.assign("Edit › Lines › Duplicate", "ctrl+shift+d"), Ok(None));
        assert_eq!(layer.key_of("Edit › Lines › Duplicate").as_deref(), Some("Ctrl+Shift+D"));
        assert!(layer.is_changed("Edit › Lines › Duplicate"));
        // Its old key goes to nothing: it's a dead key in the plan, and nothing else has it now.
        let plan = layer.plan();
        assert!(plan.items.iter().any(|item| item.command.is_none() && item.strokes[0].text() == "Shift+Alt+Down"));
        assert_eq!(layer.holder("Shift+Alt+Down"), None);
        assert_eq!(layer.holder("Ctrl+Shift+D").as_deref(), Some("Edit › Lines › Duplicate"));
        layer.reset("Edit › Lines › Duplicate");
        assert!(layer.is_plain());
        assert_eq!(layer.key_of("Edit › Lines › Duplicate").as_deref(), Some("Shift+Alt+Down"));
    }

    #[test]
    fn a_clash_says_who_had_the_key_and_the_key_goes_to_the_new_command() {
        let mut layer = Layer::default();
        assert_eq!(layer.holder("Ctrl+S").as_deref(), Some("File › Save"));
        let displaced = layer.assign("File › Print…", "Ctrl+S").unwrap();
        assert_eq!(displaced.as_deref(), Some("File › Save"));
        assert_eq!(layer.holder("Ctrl+S").as_deref(), Some("File › Print…"));
        assert_eq!(layer.key_of("File › Save"), None, "Save has lost its key");
        // A command given the key it has already isn't a clash.
        assert_eq!(layer.assign("File › Print…", "Ctrl+S"), Ok(None));
        // The key a second command had because the first moved is free.
        assert_eq!(layer.holder("Ctrl+Alt+P"), None);
    }

    #[test]
    fn f9_stays_run_and_typing_keys_are_kept_for_typing() {
        let mut layer = Layer::default();
        assert!(layer.assign("File › Print…", "F9").is_err());
        assert!(layer.assign("Retro › Run on machine", "Ctrl+F9").is_err());
        assert!(layer.remove("Retro › Run on machine").is_err());
        assert!(layer.assign("File › Print…", "A").is_err());
        assert!(layer.assign("File › Print…", "Enter").is_err());
        assert!(layer.assign("File › Print…", "Ctrl+Banana").is_err());
        assert!(layer.assign("Edit › Nothing", "Ctrl+Alt+Q").is_err());
        assert!(layer.assign("File › Print…", "Shift+F7").is_ok());
        for preset in Preset::ALL {
            let mut layer = Layer::default();
            layer.choose_preset(preset);
            assert_eq!(layer.key_of("Retro › Run on machine").as_deref(), Some("F9"), "{preset:?}");
            assert_eq!(layer.holder("F9").as_deref(), Some("Retro › Run on machine"));
            assert!(layer.plan().items.iter().all(|item| item.strokes[0].text() != "F9"));
        }
    }

    #[test]
    fn a_removed_key_stays_removed_and_resets() {
        let mut layer = Layer::default();
        layer.remove("Edit › Redo").unwrap();
        assert_eq!(layer.key_of("Edit › Redo"), None);
        assert_eq!(layer.holder("Ctrl+Y"), None);
        assert_eq!(layer.holder("Ctrl+Shift+Z"), None, "its second key goes too");
        let dead: Vec<String> = layer.plan().items.iter().filter(|item| item.command.is_none()).map(|item| item.strokes[0].text()).collect();
        assert!(dead.contains(&"Ctrl+Y".to_string()) && dead.contains(&"Ctrl+Shift+Z".to_string()));
        layer.reset("Edit › Redo");
        assert_eq!(layer.key_of("Edit › Redo").as_deref(), Some("Ctrl+Y"));
    }

    #[test]
    fn every_preset_names_real_commands_with_readable_distinct_keys() {
        for preset in Preset::ALL {
            let table = preset.table();
            let mut seen: Vec<String> = Vec::new();
            let mut commands: Vec<&str> = Vec::new();
            for (command, chord) in table {
                assert!(command_exists(command), "{preset:?}: the menus have no {command}");
                assert_eq!(canonical(command).as_deref(), Some(*command), "{preset:?}: {command} is another place's second name");
                let strokes = parse_chord(chord).unwrap_or_else(|| panic!("{preset:?}: {chord} can't be read"));
                assert_eq!(normalise(chord).as_deref(), Some(*chord), "{preset:?}: write {chord} the usual way");
                assert!(!strokes[0].is_typing(), "{preset:?}: {chord} is for typing");
                assert!(!seen.contains(&chord.to_string()), "{preset:?}: {chord} is given twice");
                assert!(!commands.contains(command), "{preset:?}: {command} is given twice");
                assert_ne!(*chord, "F9", "{preset:?}: F9 stays Run");
                seen.push(chord.to_string());
                commands.push(command);
            }
        }
        assert!(Preset::UltraEdit.table().len() > 15 && Preset::JetBrains.table().len() > 30);
    }

    #[test]
    fn a_preset_moves_the_keys_it_names_and_leaves_the_rest() {
        let mut layer = Layer::default();
        layer.choose_preset(Preset::UltraEdit);
        assert_eq!(layer.key_of("View › Show as › Hex › As hex").as_deref(), Some("Ctrl+H"));
        assert_eq!(layer.key_of("Search › Replace…").as_deref(), Some("Ctrl+R"));
        assert_eq!(layer.key_of("File › Print…").as_deref(), Some("Ctrl+P"));
        // Go to file lost Ctrl+P to Print, and its second key Ctrl+E to UltraEdit's Delete line.
        assert_eq!(layer.key_of("Search › Go to file…"), None);
        assert_eq!(layer.holder("Ctrl+E").as_deref(), Some("Edit › Delete › Around › Line"));
        // Not named: its own key stays.
        assert_eq!(layer.key_of("Search › Find all uses").as_deref(), Some("Shift+F12"));
        // Save as takes F12 from Go to definition.
        assert_eq!(layer.key_of("File › Save as…").as_deref(), Some("F12"));
        assert_eq!(layer.key_of("Search › Go to definition"), None);
        // Bookmarks are UltraEdit's.
        assert_eq!(layer.key_of("Search › Bookmarks › Next").as_deref(), Some("F2"));
        assert_eq!(layer.holder("F2").as_deref(), Some("Search › Bookmarks › Next"));
        // Picking another preset starts again.
        layer.choose_preset(Preset::Limoniter);
        assert!(layer.is_plain());
        assert_eq!(layer.key_of("Search › Replace…").as_deref(), Some("Ctrl+H"));
    }

    #[test]
    fn each_editors_best_known_keys_are_where_it_puts_them() {
        let key = |preset: Preset, command: &str| {
            let mut layer = Layer::default();
            layer.choose_preset(preset);
            layer.key_of(command)
        };
        let line = "Edit › Delete › Around › Line";
        assert_eq!(key(Preset::NotepadPlusPlus, "Edit › Lines › Duplicate").as_deref(), Some("Ctrl+D"));
        assert_eq!(key(Preset::NotepadPlusPlus, "Search › Replace…").as_deref(), Some("Ctrl+H"));
        assert_eq!(key(Preset::NotepadPlusPlus, line).as_deref(), Some("Ctrl+Shift+L"));
        assert_eq!(key(Preset::SublimeText, line).as_deref(), Some("Ctrl+Shift+K"));
        assert_eq!(key(Preset::SublimeText, "Edit › Lines › Duplicate").as_deref(), Some("Ctrl+Shift+D"));
        assert_eq!(key(Preset::SublimeText, "Help › Find a command…").as_deref(), Some("Ctrl+Shift+P"));
        assert_eq!(key(Preset::JetBrains, line).as_deref(), Some("Ctrl+Y"));
        assert_eq!(key(Preset::JetBrains, "Edit › Lines › Duplicate").as_deref(), Some("Ctrl+D"));
        assert_eq!(key(Preset::JetBrains, "Edit › Redo").as_deref(), Some("Ctrl+Shift+Z"));
        assert_eq!(key(Preset::UltraEdit, line).as_deref(), Some("Ctrl+E"));
        assert_eq!(key(Preset::UltraEdit, "File › Save as…").as_deref(), Some("F12"));
        assert_eq!(key(Preset::UltraEdit, "View › Word wrap").as_deref(), Some("Ctrl+W"));
        assert_eq!(key(Preset::UltraEdit, "Search › Find in files…").as_deref(), Some("Ctrl+Shift+F"));
        // Save all and Reopen closed tab, where each editor really has them.
        assert_eq!(key(Preset::NotepadPlusPlus, "File › Save all").as_deref(), Some("Ctrl+Shift+S"));
        assert_eq!(key(Preset::NotepadPlusPlus, "File › Open recent › Reopen closed tab").as_deref(), Some("Ctrl+Shift+T"));
        assert_eq!(key(Preset::SublimeText, "File › Open recent › Reopen closed tab").as_deref(), Some("Ctrl+Shift+T"));
        assert_eq!(key(Preset::JetBrains, "File › Save all").as_deref(), Some("Ctrl+S"));
        assert_eq!(key(Preset::UltraEdit, "File › Save all").as_deref(), Some("Alt+F12"));
        // Limoniter's own: VS Code's.
        assert_eq!(key(Preset::Limoniter, "File › Save all").as_deref(), Some("Ctrl+K S"));
        assert_eq!(key(Preset::Limoniter, "File › Open recent › Reopen closed tab").as_deref(), Some("Ctrl+Shift+T"));
        assert_eq!(key(Preset::Limoniter, "Code › Tasks › Test").as_deref(), Some("Ctrl+; A"));
    }

    #[test]
    fn ctrl_semicolon_reads_and_writes_as_a_chord_start() {
        assert_eq!(normalise("ctrl+; a").as_deref(), Some("Ctrl+; A"));
        assert_eq!(normalise("Ctrl+K S").as_deref(), Some("Ctrl+K S"));
        let first = parse_chord("Ctrl+; A").unwrap()[0];
        assert_eq!(first.key, Key::Semicolon);
        assert_eq!(first.modifiers(), Modifiers::COMMAND);
    }

    #[test]
    fn chords_are_kept_as_two_keys() {
        let mut layer = Layer::default();
        layer.choose_preset(Preset::SublimeText);
        assert_eq!(layer.key_of("Edit › Change case › UPPER CASE").as_deref(), Some("Ctrl+K Ctrl+U"));
        let plan = layer.plan();
        let item = plan.items.iter().find(|item| item.command.as_deref() == Some("Edit › Change case › UPPER CASE")).unwrap();
        assert_eq!(item.strokes.len(), 2);
        assert_eq!(item.strokes[0].text(), "Ctrl+K");
    }

    #[test]
    fn import_takes_what_it_can_and_says_what_it_could_not() {
        let mut layer = Layer::default();
        let found = [
            b("Edit › Lines › Duplicate", "Ctrl+Shift+D"),
            b("Search › Find…", "ctrl+f"),
            b("Edit › Made up", "Ctrl+Alt+Q"),
            b("File › Close", "Ctrl+Banana"),
            b("File › Print…", "F9"),
            b("File › Save", "S"),
            b("Tools › Settings › Settings…", "Ctrl+K Ctrl+S"),
        ];
        let (taken, problems) = import_into(&mut layer, Some(Preset::NotepadPlusPlus), &found);
        assert_eq!(taken, 3);
        assert_eq!(problems.len(), 4, "{problems:?}");
        assert!(problems.iter().any(|line| line.contains("Edit › Made up") && line.contains("no command")));
        assert!(problems.iter().any(|line| line.contains("Ctrl+Banana")));
        assert!(problems.iter().any(|line| line.contains("F9")));
        assert!(problems.iter().any(|line| line.contains("typing")));
        assert_eq!(layer.preset(), Preset::NotepadPlusPlus);
        assert_eq!(layer.key_of("Edit › Lines › Duplicate").as_deref(), Some("Ctrl+Shift+D"), "on top of the preset's Ctrl+D");
        assert_eq!(layer.key_of("Tools › Settings › Settings…").as_deref(), Some("Ctrl+K Ctrl+S"));
        // Without a preset, what's there stays.
        let (taken, problems) = import_into(&mut layer, None, &[b("File › Close", "Ctrl+F4")]);
        assert_eq!((taken, problems.len()), (1, 0));
        assert_eq!(layer.preset(), Preset::NotepadPlusPlus);
    }

    #[test]
    fn import_through_the_keys_in_use_is_seen_by_the_menus() {
        load("");
        let before = with(Layer::revision);
        let (taken, _) = import(Some(Preset::JetBrains), &[b("Search › Find…", "Ctrl+Alt+F")]);
        assert_eq!(taken, 1);
        assert!(with(Layer::revision) > before);
        assert_eq!(shown("Search › Find…", "Ctrl+F"), "Ctrl+Alt+F");
        assert_eq!(shown("Search › Replace…", "Ctrl+H"), "Ctrl+R");
        assert!(!plan().items.is_empty());
        load("");
        assert_eq!(shown("Search › Find…", "Ctrl+F"), "Ctrl+F");
        assert!(plan().items.is_empty());
    }
}
