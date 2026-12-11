//! Coming from…: other editors' command ids as Limoniter names commands (its place in the menus, in English), and
//! their keystrokes as Limoniter writes keys. A command with no counterpart isn't in a table.

/// "ctrl+shift+d" or "ctrl+k ctrl+c" as "Ctrl+Shift+D" or "Ctrl+K Ctrl+C". None for a key that can't be read.
pub fn vscode_chord(key: &str) -> Option<String> {
    let mut chords = Vec::new();
    for chord in key.split_whitespace() {
        let mut parts = Vec::new();
        for part in chord.split('+') {
            // "ctrl++" is Ctrl and the plus key.
            parts.push(part);
        }
        let mut shown = Vec::new();
        let mut i = 0;
        while i < parts.len() {
            let part = parts[i];
            if part.is_empty() {
                // The plus key itself.
                shown.push("+".to_string());
                i += 2;
                continue;
            }
            shown.push(vscode_key(part)?);
            i += 1;
        }
        chords.push(shown.join("+"));
    }
    (!chords.is_empty()).then(|| chords.join(" "))
}

fn vscode_key(part: &str) -> Option<String> {
    let lower = part.to_lowercase();
    Some(match lower.as_str() {
        "ctrl" | "control" => "Ctrl".into(),
        "shift" => "Shift".into(),
        "alt" | "option" => "Alt".into(),
        "cmd" | "meta" | "win" | "super" => "Meta".into(),
        "up" | "uparrow" => "Up".into(),
        "down" | "downarrow" => "Down".into(),
        "left" | "leftarrow" => "Left".into(),
        "right" | "rightarrow" => "Right".into(),
        "pageup" => "PageUp".into(),
        "pagedown" => "PageDown".into(),
        "home" => "Home".into(),
        "end" => "End".into(),
        "enter" | "return" => "Enter".into(),
        "escape" | "esc" => "Escape".into(),
        "tab" => "Tab".into(),
        "space" => "Space".into(),
        "backspace" => "Backspace".into(),
        "delete" => "Delete".into(),
        "insert" => "Insert".into(),
        k if k.len() > 1 && k.starts_with('f') && k[1..].chars().all(|c| c.is_ascii_digit()) => k.to_uppercase(),
        k if k.chars().count() == 1 => k.to_uppercase(),
        k if k.starts_with("numpad") => return None,
        _ => return None,
    })
}

/// A JetBrains keystroke, "ctrl alt shift X" or "control BACK_SPACE", as Limoniter writes it.
pub fn jetbrains_chord(stroke: &str) -> Option<String> {
    let mut mods = Vec::new();
    let mut key = None;
    for word in stroke.split_whitespace() {
        match word.to_lowercase().as_str() {
            "ctrl" | "control" => mods.push("Ctrl"),
            "alt" => mods.push("Alt"),
            "shift" => mods.push("Shift"),
            "meta" | "cmd" => mods.push("Meta"),
            "typed" | "released" | "pressed" => {}
            _ => key = Some(jetbrains_key(word)?),
        }
    }
    let key = key?;
    mods.sort_by_key(|m| ["Ctrl", "Alt", "Shift", "Meta"].iter().position(|x| x == m));
    mods.dedup();
    let mut out: Vec<String> = mods.into_iter().map(String::from).collect();
    out.push(key);
    Some(out.join("+"))
}

fn jetbrains_key(word: &str) -> Option<String> {
    Some(match word.to_uppercase().as_str() {
        "BACK_SPACE" => "Backspace".into(),
        "PAGE_UP" => "PageUp".into(),
        "PAGE_DOWN" => "PageDown".into(),
        "ENTER" => "Enter".into(),
        "ESCAPE" => "Escape".into(),
        "TAB" => "Tab".into(),
        "SPACE" => "Space".into(),
        "DELETE" => "Delete".into(),
        "INSERT" => "Insert".into(),
        "HOME" => "Home".into(),
        "END" => "End".into(),
        "UP" => "Up".into(),
        "DOWN" => "Down".into(),
        "LEFT" => "Left".into(),
        "RIGHT" => "Right".into(),
        "OPEN_BRACKET" => "[".into(),
        "CLOSE_BRACKET" => "]".into(),
        "SLASH" => "/".into(),
        "BACK_SLASH" => "\\".into(),
        "MINUS" => "-".into(),
        "EQUALS" => "=".into(),
        "COMMA" => ",".into(),
        "PERIOD" => ".".into(),
        "SEMICOLON" => ";".into(),
        "QUOTE" => "'".into(),
        "BACK_QUOTE" => "`".into(),
        k if k.len() > 1 && k.starts_with('F') && k[1..].chars().all(|c| c.is_ascii_digit()) => k.into(),
        k if k.chars().count() == 1 => k.into(),
        _ => return None,
    })
}

/// VS Code's commands that Limoniter has, as Limoniter names them.
pub const VSCODE: &[(&str, &str)] = &[
    ("editor.action.copyLinesDownAction", "Edit › Lines › Duplicate"),
    ("editor.action.copyLinesUpAction", "Edit › Lines › Duplicate upwards"),
    ("editor.action.moveLinesUpAction", "Edit › Lines › Move up"),
    ("editor.action.moveLinesDownAction", "Edit › Lines › Move down"),
    ("editor.action.joinLines", "Edit › Lines › Join"),
    ("editor.action.indentLines", "Edit › Lines › Indent"),
    ("editor.action.outdentLines", "Edit › Lines › Outdent"),
    ("editor.action.trimTrailingWhitespace", "Edit › Lines › Trim trailing spaces"),
    ("editor.action.sortLinesAscending", "Edit › Lines › Sort A to Z"),
    ("editor.action.sortLinesDescending", "Edit › Lines › Sort Z to A"),
    ("editor.action.transformToUppercase", "Edit › Change case › UPPER CASE"),
    ("editor.action.transformToLowercase", "Edit › Change case › lower case"),
    ("editor.action.transformToTitlecase", "Edit › Change case › Title Case"),
    ("editor.action.addSelectionToNextFindMatch", "Edit › Select › Next copy of the selection"),
    ("editor.action.selectHighlights", "Edit › Select › Every copy of the selection"),
    ("editor.action.moveSelectionToNextFindMatch", "Edit › Select › Skip this copy, take the next"),
    ("editor.action.insertCursorAbove", "Edit › Select › Cursor on the line above"),
    ("editor.action.insertCursorBelow", "Edit › Select › Cursor on the line below"),
    ("undo", "Edit › Undo"),
    ("redo", "Edit › Redo"),
    ("editor.action.clipboardCutAction", "Edit › Cut"),
    ("editor.action.clipboardCopyAction", "Edit › Copy"),
    ("editor.action.clipboardPasteAction", "Edit › Paste"),
    ("editor.action.selectAll", "Edit › Select all"),
    ("editor.emmet.action.wrapWithAbbreviation", "Edit › Surround with › An Emmet abbreviation\u{2026}"),
    ("actions.find", "Search › Find\u{2026}"),
    ("editor.action.startFindReplace", "Search › Replace\u{2026}"),
    ("editor.action.nextMatchFindAction", "Search › Find next"),
    ("editor.action.previousMatchFindAction", "Search › Find previous"),
    ("workbench.action.findInFiles", "Search › Search panel (in the folder's files)"),
    ("workbench.action.replaceInFiles", "Search › Replace in the folder's files\u{2026}"),
    ("workbench.action.gotoLine", "Search › Go to line\u{2026}"),
    ("workbench.action.gotoSymbol", "Search › Go to symbol in this file\u{2026}"),
    ("workbench.action.showAllSymbols", "Search › Go to symbol in the folder\u{2026}"),
    ("editor.action.revealDefinition", "Search › Go to definition"),
    ("editor.action.peekDefinition", "Search › Peek definition"),
    ("editor.action.goToReferences", "Search › Find all uses"),
    ("references-view.findReferences", "Search › Find all uses"),
    ("editor.action.quickFix", "Search › Quick fix\u{2026}"),
    ("editor.action.rename", "Search › Rename\u{2026}"),
    ("workbench.action.navigateBack", "Search › Back"),
    ("workbench.action.navigateForward", "Search › Forward"),
    ("editor.action.jumpToBracket", "Search › Go to the matching bracket"),
    ("bookmarks.toggle", "Search › Bookmarks › Set or clear"),
    ("bookmarks.jumpToNext", "Search › Bookmarks › Next"),
    ("bookmarks.jumpToPrevious", "Search › Bookmarks › Previous"),
    ("workbench.action.files.newUntitledFile", "File › New"),
    ("workbench.action.files.openFile", "File › Open\u{2026}"),
    ("workbench.action.quickOpen", "Search › Go to file\u{2026}"),
    ("workbench.action.files.save", "File › Save"),
    ("workbench.action.files.saveAs", "File › Save as\u{2026}"),
    ("workbench.action.files.saveAll", "File › Save all"),
    ("workbench.action.reopenClosedEditor", "File › Open recent › Reopen closed tab"),
    ("workbench.action.closeActiveEditor", "File › Close"),
    ("workbench.action.quit", "File › Quit"),
    ("workbench.action.showCommands", "Help › Find a command\u{2026}"),
    ("editor.action.formatDocument", "Format › Format document"),
    ("editor.action.commentLine", "Format › Comment out"),
    ("editor.action.addCommentLine", "Format › Comment out"),
    ("editor.action.removeCommentLine", "Format › Uncomment"),
    ("editor.foldAll", "View › Folding › Fold everything"),
    ("editor.unfoldAll", "View › Folding › Unfold everything"),
    ("editor.action.toggleWordWrap", "View › Word wrap"),
    ("editor.action.fontZoomIn", "View › Larger text"),
    ("editor.action.fontZoomOut", "View › Smaller text"),
    ("workbench.action.terminal.toggleTerminal", "View › Panels › Terminal"),
    ("workbench.action.splitEditor", "View › Split › Side by side"),
    ("workbench.action.toggleZenMode", "View › Writing › Distraction-free writing"),
    ("workbench.view.scm", "Code › Git › Source control"),
    ("workbench.action.tasks.build", "Code › Tasks › Build"),
    ("workbench.action.tasks.test", "Code › Tasks › Test"),
    ("workbench.action.debug.start", "Code › Run › Debug (Python, PHP, C, C++, Rust)"),
];

pub fn vscode_command(id: &str) -> Option<&'static str> {
    VSCODE.iter().find(|(known, _)| *known == id).map(|(_, name)| *name)
}

/// JetBrains' actions that Limoniter has.
/// JetBrains' actions that Limoniter has.
pub const JETBRAINS: &[(&str, &str)] = &[
    ("EditorDuplicate", "Edit › Lines › Duplicate"),
    ("EditorDuplicateLines", "Edit › Lines › Duplicate"),
    ("MoveLineUp", "Edit › Lines › Move up"),
    ("MoveStatementUp", "Edit › Lines › Move up"),
    ("MoveLineDown", "Edit › Lines › Move down"),
    ("MoveStatementDown", "Edit › Lines › Move down"),
    ("EditorJoinLines", "Edit › Lines › Join"),
    ("EditorIndentSelection", "Edit › Lines › Indent"),
    ("EditorUnindentSelection", "Edit › Lines › Outdent"),
    ("EditorToggleCase", "Edit › Change case › UPPER CASE"),
    ("SelectNextOccurrence", "Edit › Select › Next copy of the selection"),
    ("SelectAllOccurrences", "Edit › Select › Every copy of the selection"),
    ("UnselectPreviousOccurrence", "Edit › Select › Skip this copy, take the next"),
    ("$Undo", "Edit › Undo"),
    ("$Redo", "Edit › Redo"),
    ("$Cut", "Edit › Cut"),
    ("$Copy", "Edit › Copy"),
    ("$Paste", "Edit › Paste"),
    ("$SelectAll", "Edit › Select all"),
    ("Find", "Search › Find\u{2026}"),
    ("Replace", "Search › Replace\u{2026}"),
    ("FindNext", "Search › Find next"),
    ("FindPrevious", "Search › Find previous"),
    ("FindInPath", "Search › Search panel (in the folder's files)"),
    ("ReplaceInPath", "Search › Replace in the folder's files\u{2026}"),
    ("GotoLine", "Search › Go to line\u{2026}"),
    ("FileStructurePopup", "Search › Go to symbol in this file\u{2026}"),
    ("GotoSymbol", "Search › Go to symbol in the folder\u{2026}"),
    ("GotoClass", "Search › Go to symbol in the folder\u{2026}"),
    ("GotoDeclaration", "Search › Go to definition"),
    ("QuickImplementations", "Search › Peek definition"),
    ("QuickDefinition", "Search › Peek definition"),
    ("FindUsages", "Search › Find all uses"),
    ("ShowUsages", "Search › Find all uses"),
    ("ShowIntentionActions", "Search › Quick fix\u{2026}"),
    ("RenameElement", "Search › Rename\u{2026}"),
    ("Back", "Search › Back"),
    ("Forward", "Search › Forward"),
    ("EditorMatchBrace", "Search › Go to the matching bracket"),
    ("ToggleBookmark", "Search › Bookmarks › Set or clear"),
    ("GotoNextBookmark", "Search › Bookmarks › Next"),
    ("GotoPreviousBookmark", "Search › Bookmarks › Previous"),
    ("NewFile", "File › New"),
    ("NewElement", "File › New"),
    ("OpenFile", "File › Open\u{2026}"),
    ("GotoFile", "Search › Go to file\u{2026}"),
    ("SaveAll", "File › Save all"),
    ("SaveDocument", "File › Save"),
    ("CloseContent", "File › Close"),
    ("CloseEditor", "File › Close"),
    ("Exit", "File › Quit"),
    ("GotoAction", "Help › Find a command\u{2026}"),
    ("ReformatCode", "Format › Format document"),
    ("CommentByLineComment", "Format › Comment out"),
    ("CollapseAllRegions", "View › Folding › Fold everything"),
    ("CollapseAll", "View › Folding › Fold everything"),
    ("ExpandAllRegions", "View › Folding › Unfold everything"),
    ("ExpandAll", "View › Folding › Unfold everything"),
    ("EditorToggleUseSoftWraps", "View › Word wrap"),
    ("ActivateTerminalToolWindow", "View › Panels › Terminal"),
    ("ActivateCommitToolWindow", "Code › Git › Source control"),
    ("ActivateVersionControlToolWindow", "Code › Git › Source control"),
    ("Debug", "Code › Run › Debug (Python, PHP, C, C++, Rust)"),
];

pub fn jetbrains_command(id: &str) -> Option<&'static str> {
    JETBRAINS.iter().find(|(known, _)| *known == id).map(|(_, name)| *name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vs_code_keys_are_written_as_limoniter_writes_them() {
        assert_eq!(vscode_chord("ctrl+shift+d").as_deref(), Some("Ctrl+Shift+D"));
        assert_eq!(vscode_chord("ctrl+k ctrl+c").as_deref(), Some("Ctrl+K Ctrl+C"));
        assert_eq!(vscode_chord("alt+pageup").as_deref(), Some("Alt+PageUp"));
        assert_eq!(vscode_chord("f12").as_deref(), Some("F12"));
        assert_eq!(vscode_chord("cmd+/").as_deref(), Some("Meta+/"));
        assert_eq!(vscode_chord("ctrl++").as_deref(), Some("Ctrl++"));
        assert_eq!(vscode_chord("ctrl+numpad_add"), None);
    }

    #[test]
    fn jetbrains_keys_are_written_as_limoniter_writes_them() {
        assert_eq!(jetbrains_chord("control shift alt T").as_deref(), Some("Ctrl+Alt+Shift+T"));
        assert_eq!(jetbrains_chord("ctrl BACK_SPACE").as_deref(), Some("Ctrl+Backspace"));
        assert_eq!(jetbrains_chord("ctrl OPEN_BRACKET").as_deref(), Some("Ctrl+["));
        assert_eq!(jetbrains_chord("ctrl"), None);
    }
}
