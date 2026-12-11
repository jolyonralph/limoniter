//! Where the menus' commands went when the menus were tidied in 0.22: each command's place in 0.21, in English, and
//! its place now. The toolbar's buttons and the person's own keys are kept by these places, so settings written by
//! an older Limoniter are read through this table, and nobody's buttons or keys are lost.
//!
//! No egui here: `app/menus.rs` (`place_now`) asks it only for a place the menus no longer have.

/// A sub-menu's places joined, as the menus write them: "File › Open recent".
const SEP: &str = " \u{203A} ";

/// Whole sub-menus that moved, with everything in them: the place in 0.21, and the place now.
const MOVED_MENUS: &[(&str, &str)] = &[
    ("File \u{203A} Run on", "Retro \u{203A} Run on"),
    ("File \u{203A} Send to device", "Retro \u{203A} Send to device"),
    ("View \u{203A} Preview", "View \u{203A} Show as \u{203A} Preview"),
    ("View \u{203A} Hex", "View \u{203A} Show as \u{203A} Hex"),
    ("Format \u{203A} Save the document as", "File \u{203A} Export \u{203A} Document as"),
    ("Code \u{203A} Python and R", "Code \u{203A} Languages \u{203A} Python and R"),
    ("Code \u{203A} Notebook", "Code \u{203A} Languages \u{203A} Notebook"),
    ("Code \u{203A} Database", "Code \u{203A} Languages \u{203A} Database"),
    ("Code \u{203A} PHP", "Code \u{203A} Languages \u{203A} PHP"),
    ("Tools \u{203A} LimAmp", "Tools \u{203A} Music and sound \u{203A} LimAmp"),
    ("Tools \u{203A} Spotify", "Tools \u{203A} Music and sound \u{203A} Spotify"),
    ("Tools \u{203A} Music", "Tools \u{203A} Music and sound"),
    ("Tools \u{203A} Developer", "Code \u{203A} Developer tools"),
    ("Tools \u{203A} Web", "Code \u{203A} Developer tools \u{203A} Web"),
    ("Tools \u{203A} Spelling", "Tools \u{203A} Writing \u{203A} Spelling"),
    ("Tools \u{203A} Words", "Tools \u{203A} Writing \u{203A} Words"),
    ("Tools \u{203A} Song lyrics", "Tools \u{203A} Writing \u{203A} Song lyrics"),
    ("Tools \u{203A} Screenplay", "Tools \u{203A} Writing \u{203A} Screenplay"),
    ("Tools \u{203A} Macros", "Tools \u{203A} Automate \u{203A} Macros"),
    ("Tools \u{203A} Scripts", "Tools \u{203A} Automate \u{203A} Scripts"),
    ("Tools \u{203A} Add-ons", "Tools \u{203A} Automate \u{203A} Add-ons"),
];

/// Single commands that moved, or were renamed as they moved: the place in 0.21, and the place now. These are
/// looked at before the sub-menus above, so one command can leave a sub-menu that otherwise moved whole.
const MOVED: &[(&str, &str)] = &[
    // File: opening from elsewhere went into sub-menus, running into Retro, and Go to file into Search.
    ("File \u{203A} Go to file\u{2026}", "Search \u{203A} Go to file\u{2026}"),
    ("File \u{203A} Reopen closed tab", "File \u{203A} Open recent \u{203A} Reopen closed tab"),
    ("File \u{203A} Open from audio: a sound file or a microphone\u{2026}", "File \u{203A} Open retro \u{203A} From a sound file or a microphone (a tape)\u{2026}"),
    ("File \u{203A} Open a file from the web (http/https)\u{2026}", "File \u{203A} Open remote \u{203A} A file from the web (http/https)\u{2026}"),
    ("File \u{203A} Open mindat link\u{2026}", "File \u{203A} Open a link \u{203A} A mindat.org link\u{2026}"),
    ("File \u{203A} Open a module from Modland\u{2026}", "File \u{203A} Open retro \u{203A} A module from Modland\u{2026}"),
    ("File \u{203A} Open a remote file (SFTP or FTP)\u{2026}", "File \u{203A} Open remote \u{203A} A file on a server (SFTP or FTP)\u{2026}"),
    ("File \u{203A} Open from a floppy disk (Greaseweazle)\u{2026}", "File \u{203A} Open retro \u{203A} From a floppy disk (Greaseweazle)\u{2026}"),
    ("File \u{203A} Open a remote folder as a project (SFTP or FTP)\u{2026}", "File \u{203A} Open remote \u{203A} A folder on a server as a project\u{2026}"),
    ("File \u{203A} Open a terminal on a server (SSH)\u{2026}", "File \u{203A} Open remote \u{203A} A terminal on a server (SSH)\u{2026}"),
    ("File \u{203A} Open a project from a web address (a ZIP or Git)\u{2026}", "File \u{203A} Open remote \u{203A} A project from a web address (ZIP or Git)\u{2026}"),
    ("File \u{203A} Save to a server (SFTP or FTP)\u{2026}", "File \u{203A} Save elsewhere \u{203A} To a server (SFTP or FTP)\u{2026}"),
    ("File \u{203A} Write to a floppy disk (Greaseweazle)\u{2026}", "File \u{203A} Save elsewhere \u{203A} To a floppy disk (Greaseweazle)\u{2026}"),
    ("File \u{203A} Run on machine", "Retro \u{203A} Run on machine"),
    ("File \u{203A} Run on \u{203A} Assemblers\u{2026}", "Retro \u{203A} Set up \u{203A} Assemblers\u{2026}"),
    ("File \u{203A} Run on \u{203A} Compilers\u{2026}", "Retro \u{203A} Set up \u{203A} Compilers\u{2026}"),
    ("File \u{203A} Run on \u{203A} Amiga NDK (code hints)\u{2026}", "Retro \u{203A} Set up \u{203A} Amiga NDK (code hints)\u{2026}"),
    ("File \u{203A} Run on \u{203A} Amiga crunchers and music\u{2026}", "Retro \u{203A} Set up \u{203A} Amiga crunchers and music\u{2026}"),
    ("File \u{203A} Run on \u{203A} Devices and emulators\u{2026}", "Retro \u{203A} Set up \u{203A} Devices and emulators\u{2026}"),
    ("File \u{203A} Run on \u{203A} Set up the Amiga\u{2026}", "Retro \u{203A} Set up \u{203A} Set up the Amiga\u{2026}"),
    ("File \u{203A} Run on \u{203A} Install NextSync on the Next's SD card\u{2026}", "Retro \u{203A} Set up \u{203A} Install NextSync on the Next's SD card\u{2026}"),
    ("File \u{203A} Reopen with another encoding\u{2026}", "File \u{203A} This file \u{203A} Reopen with another encoding\u{2026}"),
    ("File \u{203A} Recover unsaved edits\u{2026}", "File \u{203A} This file \u{203A} Recover unsaved edits\u{2026}"),
    // View's Colour tag went into Search's Colour tags (which had Next, Previous and Go to already).
    ("View \u{203A} Colour tag \u{203A} New tag\u{2026}", "Search \u{203A} Colour tags \u{203A} New tag\u{2026}"),
    ("View \u{203A} Colour tag \u{203A} Edit tags\u{2026}", "Search \u{203A} Colour tags \u{203A} Edit tags\u{2026}"),
    ("View \u{203A} Colour tag \u{203A} Remove the tag", "Search \u{203A} Colour tags \u{203A} Remove the tag"),
    // Edit: Snippets joined Insert, and Read-only went to File, This file.
    ("Edit \u{203A} Snippets \u{203A} Choose or make one\u{2026}", "Edit \u{203A} Insert \u{203A} A snippet\u{2026}"),
    ("Edit \u{203A} Read-only", "File \u{203A} This file \u{203A} Read-only"),
    // View: what was loose at its top went into Show as, Panels, Tabs, Bars and Writing, or to another menu.
    ("View \u{203A} LimAmp music player", "Tools \u{203A} Music and sound \u{203A} LimAmp \u{203A} Show or hide LimAmp"),
    ("View \u{203A} Table view (CSV, TSV)", "View \u{203A} Show as \u{203A} Table view (CSV, TSV)"),
    ("View \u{203A} Open in the data viewer", "View \u{203A} Show as \u{203A} Data viewer"),
    ("View \u{203A} Notebook as text", "View \u{203A} Show as \u{203A} Notebook as text"),
    ("View \u{203A} Output", "View \u{203A} Panels \u{203A} Output"),
    ("View \u{203A} Terminal", "View \u{203A} Panels \u{203A} Terminal"),
    ("View \u{203A} Limoniter command in WSL\u{2026}", "Code \u{203A} Run \u{203A} Limoniter command in WSL\u{2026}"),
    ("View \u{203A} File tabs", "View \u{203A} Tabs \u{203A} File tabs"),
    ("View \u{203A} Tabs on one row that scrolls", "View \u{203A} Tabs \u{203A} Tabs on one row that scrolls"),
    ("View \u{203A} Tabs down the side", "View \u{203A} Tabs \u{203A} Tabs down the side"),
    ("View \u{203A} Side tabs on the right", "View \u{203A} Tabs \u{203A} Side tabs on the right"),
    ("View \u{203A} Toolbar", "View \u{203A} Bars \u{203A} Toolbar"),
    ("View \u{203A} Toolbar buttons\u{2026}", "View \u{203A} Bars \u{203A} Toolbar buttons\u{2026}"),
    ("View \u{203A} Ribbon", "View \u{203A} Bars \u{203A} Ribbon"),
    ("View \u{203A} Fold the ribbon to its tabs", "View \u{203A} Bars \u{203A} Fold the ribbon to its tabs"),
    ("View \u{203A} Status bar", "View \u{203A} Bars \u{203A} Status bar"),
    ("View \u{203A} What's playing in the status bar", "View \u{203A} Bars \u{203A} What's playing in the status bar"),
    ("View \u{203A} Keyboard shortcuts\u{2026}", "Tools \u{203A} Settings \u{203A} Keyboard shortcuts\u{2026}"),
    ("View \u{203A} Distraction-free writing", "View \u{203A} Writing \u{203A} Distraction-free writing"),
    ("View \u{203A} Corkboard", "View \u{203A} Writing \u{203A} Corkboard"),
    ("View \u{203A} Outline of scenes", "View \u{203A} Writing \u{203A} Outline of scenes"),
    // Format: saving as something else went to File, Export.
    ("Format \u{203A} Open the BASIC listing as text", "File \u{203A} Export \u{203A} Open the BASIC listing as text"),
    ("Format \u{203A} Save the picture as PNG\u{2026}", "File \u{203A} Export \u{203A} Picture as PNG\u{2026}"),
    ("Format \u{203A} Save the preview as PDF\u{2026}", "File \u{203A} Export \u{203A} Preview as PDF\u{2026}"),
    ("Format \u{203A} Save the script as PDF\u{2026}", "File \u{203A} Export \u{203A} Script as PDF\u{2026}"),
    ("Format \u{203A} Save the script as Final Draft\u{2026}", "File \u{203A} Export \u{203A} Script as Final Draft\u{2026}"),
    ("Format \u{203A} Tidy SVG\u{2026}", "Format \u{203A} Convert \u{203A} Tidy SVG\u{2026}"),
    ("Format \u{203A} Markdown: table of contents", "Format \u{203A} Markdown \u{203A} Table of contents"),
    ("Format \u{203A} Markdown: line up the table", "Format \u{203A} Markdown \u{203A} Line up the table"),
    // Code: the languages and the developer's tools each in a sub-menu.
    ("Code \u{203A} Query the rows\u{2026}", "Code \u{203A} Developer tools \u{203A} Query the rows\u{2026}"),
    ("Code \u{203A} Regular expression tester", "Code \u{203A} Developer tools \u{203A} Regular expression tester"),
    ("Code \u{203A} Check JSON, YAML or TOML against a schema", "Code \u{203A} Developer tools \u{203A} Check JSON, YAML or TOML against a schema"),
    // Tools: everything in a group of its own.
    ("Tools \u{203A} New AI agent session\u{2026}", "Tools \u{203A} AI agents \u{203A} New AI agent session\u{2026}"),
    ("Tools \u{203A} Usage of AI tools\u{2026}", "Tools \u{203A} AI agents \u{203A} Usage of AI tools\u{2026}"),
    ("Tools \u{203A} Team \u{203A} Join a team\u{2026}", "File \u{203A} Open a link \u{203A} Join a team with an invite\u{2026}"),
    ("Tools \u{203A} Compare with\u{2026}", "Tools \u{203A} Compare \u{203A} Compare with\u{2026}"),
    ("Tools \u{203A} Compare files\u{2026}", "Tools \u{203A} Compare \u{203A} Compare files\u{2026}"),
    ("Tools \u{203A} Compare folders\u{2026}", "Tools \u{203A} Compare \u{203A} Compare folders\u{2026}"),
    ("Tools \u{203A} Saved comparisons\u{2026}", "Tools \u{203A} Compare \u{203A} Saved comparisons\u{2026}"),
    ("Tools \u{203A} Apply a patch\u{2026}", "Tools \u{203A} Compare \u{203A} Apply a patch\u{2026}"),
    ("Tools \u{203A} Limonite Paint\u{2026}", "Tools \u{203A} Pictures and colour \u{203A} Limonite Paint\u{2026}"),
    ("Tools \u{203A} Colour picker\u{2026}", "Tools \u{203A} Pictures and colour \u{203A} Colour picker\u{2026}"),
    ("Tools \u{203A} Colour as\u{2026}", "Tools \u{203A} Pictures and colour \u{203A} Colour as\u{2026}"),
    ("Tools \u{203A} Shared palette\u{2026}", "Tools \u{203A} Pictures and colour \u{203A} Shared palette\u{2026}"),
    ("Tools \u{203A} Resize and convert pictures\u{2026}", "Tools \u{203A} Pictures and colour \u{203A} Resize and convert pictures\u{2026}"),
    ("Tools \u{203A} QR code maker\u{2026}", "Tools \u{203A} Pictures and colour \u{203A} QR code maker\u{2026}"),
    ("Tools \u{203A} Count words", "Tools \u{203A} Writing \u{203A} Count words"),
    ("Tools \u{203A} Time spent\u{2026}", "Tools \u{203A} Writing \u{203A} Time spent\u{2026}"),
    ("Tools \u{203A} VS Code extensions\u{2026}", "Tools \u{203A} Automate \u{203A} VS Code extensions\u{2026}"),
    ("Tools \u{203A} Fingerprint (SHA-256)", "Code \u{203A} Developer tools \u{203A} Fingerprint (SHA-256)"),
    ("Tools \u{203A} Convert a number", "Code \u{203A} Developer tools \u{203A} Convert a number"),
    ("Tools \u{203A} Add a .gitignore\u{2026}", "Code \u{203A} Project \u{203A} Add a .gitignore\u{2026}"),
    ("Tools \u{203A} Add a licence\u{2026}", "Code \u{203A} Project \u{203A} Add a licence\u{2026}"),
    ("Tools \u{203A} Copy the file's path", "File \u{203A} This file \u{203A} Copy the file's path"),
    ("Tools \u{203A} Settings\u{2026}", "Tools \u{203A} Settings \u{203A} Settings\u{2026}"),
    ("Tools \u{203A} Save settings to a file\u{2026}", "Tools \u{203A} Settings \u{203A} Save settings to a file\u{2026}"),
    ("Tools \u{203A} Restore settings from a file\u{2026}", "Tools \u{203A} Settings \u{203A} Restore settings from a file\u{2026}"),
    // Help: the two How To Code guides in a sub-menu, and the OpticOS check with Retro's setting up.
    ("Help \u{203A} How To Code: writing Amiga demos", "Help \u{203A} How To Code \u{203A} Writing Amiga demos"),
    ("Help \u{203A} How To Code: the ZX Spectrum", "Help \u{203A} How To Code \u{203A} The ZX Spectrum"),
    ("Help \u{203A} Check for a newer OpticOS ROM", "Retro \u{203A} Set up \u{203A} Check for a newer OpticOS ROM"),
];

/// The place a command has now, for its place in 0.21, if it moved; None for a place that didn't move (or never was).
pub fn moved(path: &str) -> Option<String> {
    let path = path.trim();
    if let Some((_, new)) = MOVED.iter().find(|(old, _)| *old == path) {
        return Some((*new).to_string());
    }
    // The longest sub-menu that holds it, so "Tools › Music" never catches "Tools › Music and sound".
    MOVED_MENUS
        .iter()
        .filter_map(|(old, new)| {
            let rest = path.strip_prefix(old)?;
            (rest.is_empty() || rest.starts_with(SEP)).then(|| (old.len(), format!("{new}{rest}")))
        })
        .max_by_key(|(length, _)| *length)
        .map(|(_, new)| new)
}

/// The place a command had in 0.21, for its place now, if it moved: what the command box also finds it by, so the
/// words people knew still work.
pub fn was(path: &str) -> Option<String> {
    if let Some((old, _)) = MOVED.iter().find(|(_, new)| *new == path) {
        return Some((*old).to_string());
    }
    // The longest sub-menu it's in now that came from elsewhere: Tools › Music and sound › LimAmp came from
    // Tools › LimAmp, not Tools › Music.
    let (old, new) = MOVED_MENUS.iter().filter(|(_, new)| path.strip_prefix(new).is_some_and(|rest| rest.is_empty() || rest.starts_with(SEP))).max_by_key(|(_, new)| new.len())?;
    let old = format!("{old}{}", &path[new.len()..]);
    // A command that left its sub-menu by itself (File › Run on › Assemblers… went to Set up) wasn't there.
    (!MOVED.iter().any(|(gone, _)| *gone == old)).then_some(old)
}

/// Every move, old place then new, for the notes and the tests.
#[cfg(test)]
pub fn every_move() -> impl Iterator<Item = &'static (&'static str, &'static str)> {
    MOVED_MENUS.iter().chain(MOVED)
}
