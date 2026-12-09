//! A screenplay as its elements: what's read from Fountain (and Final Draft), and what the pages, the scene navigator,
//! the characters' counts and Final Draft's files are made from. The elements keep the text as written, emphasis
//! marks (`*italic*`, `**bold**`, `_underline_`) and all; what's laid out reads those.
//!
//! `parse` and `to_fountain` are Fountain's (see `crate::fountain`); the pages and Final Draft's files are made from
//! what they give.

/// A screenplay: its title page and its elements in order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Script {
    /// The title page's keys and values as written (`Title`, `Credit`, `Author`, `Source`, `Draft date`, `Contact`…),
    /// in order; a value of several lines keeps its line breaks.
    pub title: Vec<(String, String)>,
    pub elements: Vec<Element>,
}

/// One element of the script.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Element {
    pub kind: Kind,
    /// The text, without Fountain's forcing marks (`.`, `!`, `@`, `>`, `~`, `^`) or a scene number; lines of an
    /// element of several lines are joined with `\n`.
    pub text: String,
    /// The first line of the source it came from, counting from 0, so the editor can go to it.
    pub line: usize,
    /// A character, parenthetical or dialogue of the second speaker in dual dialogue (Fountain's `^`).
    pub dual: bool,
    /// A scene heading's number, as written (`#12A#`), if it has one.
    pub scene_number: Option<String>,
    /// The name of the revision that last changed this element (`Blue`), if one did: see `crate::screenplay_revise`.
    pub revision: Option<String>,
}

/// The kinds of element a screenplay has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    SceneHeading,
    Action,
    /// The name of who speaks, with any extension: `MARY (V.O.)`.
    Character,
    Parenthetical,
    Dialogue,
    Transition,
    /// Text centred on the page (`> THE END <`).
    Centered,
    Lyrics,
    PageBreak,
    /// An outline section (`#`, `##`…), with its depth; not printed.
    Section(u8),
    /// A scene's summary (`= …`); not printed.
    Synopsis,
    /// A note (`[[ … ]]`) standing on its own; not printed.
    Note,
}

impl Kind {
    /// Whether it's part of the printed script (sections, synopses and notes aren't).
    pub fn printed(self) -> bool {
        !matches!(self, Kind::Section(_) | Kind::Synopsis | Kind::Note)
    }
}

impl Element {
    pub fn new(kind: Kind, text: impl Into<String>, line: usize) -> Element {
        Element { kind, text: text.into(), line, dual: false, scene_number: None, revision: None }
    }
}

/// Reads a script written in Fountain (see `crate::fountain` for the whole syntax).
pub fn parse(text: &str) -> Script {
    crate::fountain::parse(text)
}

/// Writes a script as Fountain, with the marks that force an element only where it needs them.
pub fn to_fountain(script: &Script) -> String {
    crate::fountain::to_fountain(script)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_script_is_read_into_its_elements() {
        let text = "Title: Big Fish\nAuthor: John August\n\nINT. KITCHEN - DAY #1#\n\nMary pours tea.\nIt's cold.\n\nMARY (V.O.)\n(quietly)\nIt always is.\n\nCUT TO:\n\n.FLASHBACK\n\n> THE END <\n";
        let script = parse(text);
        assert_eq!(script.title, [("Title".to_string(), "Big Fish".to_string()), ("Author".to_string(), "John August".to_string())]);
        let kinds: Vec<Kind> = script.elements.iter().map(|e| e.kind).collect();
        assert_eq!(kinds, [Kind::SceneHeading, Kind::Action, Kind::Character, Kind::Parenthetical, Kind::Dialogue, Kind::Transition, Kind::SceneHeading, Kind::Centered]);
        assert_eq!(script.elements[0].text, "INT. KITCHEN - DAY");
        assert_eq!(script.elements[0].scene_number.as_deref(), Some("1"));
        assert_eq!(script.elements[1].text, "Mary pours tea.\nIt's cold.");
        assert_eq!(script.elements[2].text, "MARY (V.O.)");
        assert_eq!(script.elements[6].text, "FLASHBACK");
        assert_eq!(script.elements[3].line, 9);
    }
}
