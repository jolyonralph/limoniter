//! The window's side of screenplays in Fountain (see `fountain`): which documents are scripts (so Tab and Enter lay
//! the script out as it's typed), and Tools, Screenplay.

use super::*;

/// Something Tools, Screenplay does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Shows the scenes in the Functions panel.
    Scenes,
    /// Shows the characters, with their lines and words, in the Functions panel.
    Characters,
    /// Copies the characters as rows with tabs between, for a spreadsheet.
    CopyCharacters,
    /// Locks the script: its scenes are numbered and its pages numbered, and they stay so.
    Lock,
    /// Unlocks it: the page numbers go, the scene numbers stay.
    Unlock,
    /// Asks for a revision (a colour and a date) to be issued, marking what changed since the last one.
    Revise,
}

/// The most lines of a script that are read to copy out its characters.
const MOST_LINES: usize = 200_000;

impl Limoniter {
    /// Tells each document whether it's a script, so that its keys lay the script out.
    pub(super) fn fountain_tick(&mut self) {
        for doc in &mut self.docs {
            let script = !doc.hex_mode && !doc.placeholder && doc.language_name() == crate::highlight::FOUNTAIN;
            if doc.text.screenplay != script {
                doc.text.screenplay = script;
                doc.text.cue_line = None;
            }
        }
        let options = self.script_options();
        self.panels.set_script_options(options);
    }

    /// Tools, Screenplay.
    pub(super) fn fountain_command(&mut self, action: Action, ctx: &egui::Context) {
        let doc = &mut self.docs[self.active];
        if doc.hex_mode || doc.text.line_count() > MOST_LINES {
            return;
        }
        if doc.language_name() != crate::highlight::FOUNTAIN {
            doc.text.notice = Some(crate::i18n::tr("This isn't a screenplay. Choose Fountain from Tools, Pictures and colour, Colour as, or start one from File, New as.").to_string());
            return;
        }
        match action {
            Action::Lock | Action::Unlock | Action::Revise => self.revision_command(action),
            Action::Scenes => self.panels.show_screenplay(false),
            Action::Characters => self.panels.show_screenplay(true),
            Action::CopyCharacters => {
                let text = doc.text.all_lines().iter().map(|l| l.to_string()).collect::<Vec<_>>().join("\n");
                let speakers = crate::fountain::speakers(&crate::screenplay::parse(&text));
                let count = speakers.len();
                doc.text.notice = Some(crate::i18n::tf!("Copied {count} characters, with their lines and words."));
                ctx.copy_text(crate::screenplay_panel::characters_text(&speakers));
            }
        }
    }

    /// For a picture of a script: the panel with its scenes cut down to one character's.
    pub(super) fn fountain_character_screenshot_step(&mut self) {
        self.fountain_tick();
        let text = self.docs[self.active].text.all_lines().iter().map(|l| l.to_string()).collect::<Vec<_>>().join("\n");
        let name = crate::fountain::speakers(&crate::screenplay::parse(&text)).first().map(|s| s.name.clone());
        if let Some(name) = name {
            self.panels.show_screenplay_character(&name);
        }
    }

    /// For a picture of a script: the panel with its scenes.
    pub(super) fn fountain_screenshot_step(&mut self, characters: bool) {
        self.fountain_tick();
        self.panels.show_screenplay(characters);
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::app_with;
    use super::*;

    /// An app whose one document is this script, read as Fountain.
    fn script_app(text: &str) -> (Limoniter, egui::Context) {
        let (mut app, ctx) = app_with("");
        app.docs[0].text.set_content(text.lines().map(str::to_string).collect());
        crate::highlight::load_now();
        let syntax = crate::highlight::engine().and_then(|e| e.names().iter().find(|(n, _)| *n == crate::highlight::FOUNTAIN).map(|(_, s)| *s)).expect("the grammar is there");
        app.docs[0].set_language(Language::Named(syntax));
        app.docs[0].update_syntax();
        app.fountain_tick();
        (app, ctx)
    }

    fn lines(app: &Limoniter) -> Vec<String> {
        (0..app.docs[0].text.line_count()).map(|i| app.docs[0].text.line(i).to_string()).collect()
    }

    fn end_of(app: &mut Limoniter) {
        let t = &mut app.docs[0].text;
        let last = t.line_count() - 1;
        let len = t.line(last).chars().count();
        t.move_caret(last, len, false);
    }

    #[test]
    fn a_fountain_file_is_a_script_and_new_as_starts_one() {
        let (mut app, _ctx) = app_with("");
        let at = app.new_kinds.iter().position(|k| k.name == "Screenplay (Fountain)").expect("New as has screenplays");
        app.new_of_kind(at);
        app.fountain_tick();
        let doc = &app.docs[app.active];
        assert!(doc.name().ends_with(".fountain"), "{}", doc.name());
        assert_eq!(doc.language_name(), crate::highlight::FOUNTAIN);
        assert!(doc.text.screenplay);
        let script = crate::screenplay::parse(&(0..doc.text.line_count()).map(|i| doc.text.line(i).to_string()).collect::<Vec<_>>().join("\n"));
        assert_eq!(script.title[0].0, "Title");
        let places = crate::fountain::navigator(&script);
        assert!(places.iter().any(|p| p.entry == crate::fountain::Entry::Scene));
        assert!(!crate::fountain::speakers(&script).is_empty(), "the example has someone speaking");
        assert_eq!(super::super::new_kinds::NewKind::usual().iter().find(|k| k.name == "Screenplay (Fountain)").map(super::super::new_kinds::NewKind::group), Some("Creative writing"));
        // Other files are not scripts.
        let (plain, _c) = app_with("INT. A - DAY");
        assert!(!plain.docs[0].text.screenplay);
    }

    #[test]
    fn enter_and_tab_lay_a_script_out_as_it_is_typed() {
        let (mut app, _ctx) = script_app("");
        // A scene heading is typed in capitals, then Enter makes action.
        app.docs[0].text.type_text("i");
        app.docs[0].text.type_text("n");
        app.docs[0].text.type_text("t");
        app.docs[0].text.type_text(".");
        for c in " kitchen - day".chars() {
            app.docs[0].text.type_text(&c.to_string());
        }
        assert_eq!(lines(&app)[0], "INT. KITCHEN - DAY");
        app.docs[0].text.new_line();
        assert_eq!(lines(&app), ["INT. KITCHEN - DAY", "", ""]);
        app.docs[0].text.type_text("Mary pours tea.");
        assert_eq!(lines(&app)[2], "Mary pours tea.", "action is left as typed");
        app.docs[0].text.new_line();
        // Tab on the empty line starts a name, typed in capitals.
        assert_eq!(lines(&app), ["INT. KITCHEN - DAY", "", "Mary pours tea.", "", ""]);
        app.docs[0].text.tab_key(false);
        for c in "mary".chars() {
            app.docs[0].text.type_text(&c.to_string());
        }
        assert_eq!(lines(&app)[4], "MARY");
        // Enter, then dialogue as typed; Tab in dialogue: a parenthetical.
        app.docs[0].text.new_line();
        assert_eq!(lines(&app).len(), 6, "dialogue goes straight under the name");
        app.docs[0].text.type_text("Hello there.");
        assert_eq!(lines(&app)[5], "Hello there.");
        app.docs[0].text.tab_key(false);
        assert_eq!(lines(&app)[6], "()");
        assert_eq!((app.docs[0].text.caret_line, app.docs[0].text.caret_col), (6, 1));
        app.docs[0].text.type_text("beat");
        assert_eq!(lines(&app)[6], "(beat)");
        // Enter after a parenthetical: dialogue goes on straight under it.
        end_of(&mut app);
        app.docs[0].text.new_line();
        app.docs[0].text.type_text("More.");
        assert_eq!(&lines(&app)[5..], ["Hello there.", "(beat)", "More."]);
        // Tab for another parenthetical; Tab again, with it still empty, makes a transition in capitals.
        app.docs[0].text.tab_key(false);
        assert_eq!(lines(&app)[8], "()");
        app.docs[0].text.tab_key(false);
        assert_eq!(&lines(&app)[8..], ["", "> "]);
        for c in "cut to:".chars() {
            app.docs[0].text.type_text(&c.to_string());
        }
        assert_eq!(lines(&app)[9], "> CUT TO:");
        // The whole thing reads back as the elements typed.
        let script = crate::screenplay::parse(&lines(&app).join("\n"));
        let kinds: Vec<crate::screenplay::Kind> = script.elements.iter().map(|e| e.kind).collect();
        use crate::screenplay::Kind as K;
        assert_eq!(kinds, [K::SceneHeading, K::Action, K::Character, K::Dialogue, K::Parenthetical, K::Dialogue, K::Transition]);
    }

    #[test]
    fn after_dialogue_enter_starts_action_and_again_a_name() {
        let (mut app, _ctx) = script_app("MARY\nHello.");
        end_of(&mut app);
        app.docs[0].text.new_line();
        assert_eq!(lines(&app), ["MARY", "Hello.", "", ""]);
        app.docs[0].text.new_line();
        assert_eq!(lines(&app).len(), 4, "the second Enter only makes room for a name");
        for c in "tom".chars() {
            app.docs[0].text.type_text(&c.to_string());
        }
        assert_eq!(lines(&app)[3], "TOM");
        // The caret moving off the line ends the capitals.
        app.docs[0].text.new_line();
        app.docs[0].text.type_text("hi");
        assert_eq!(lines(&app)[4], "hi");
    }

    #[test]
    fn the_keys_are_ordinary_in_other_files_in_the_middle_of_a_line_and_when_switched_off() {
        // Not a script.
        let (mut plain, _c) = app_with("");
        plain.docs[0].text.set_content(vec!["INT. A - DAY".into()]);
        end_of(&mut plain);
        plain.docs[0].text.new_line();
        assert_eq!(lines(&plain), ["INT. A - DAY", ""]);
        // In the middle of a line.
        let (mut app, _ctx) = script_app("INT. A - DAY");
        app.docs[0].text.move_caret(0, 3, false);
        app.docs[0].text.new_line();
        assert_eq!(lines(&app), ["INT", ". A - DAY"]);
        // Switched off in Settings.
        let (mut off, _c) = script_app("int. a - day");
        crate::text_buffer::set_edit_prefs(crate::text_buffer::EditPrefs { screenplay_keys: false, ..crate::text_buffer::EditPrefs::default() });
        end_of(&mut off);
        off.docs[0].text.type_text("x");
        off.docs[0].text.new_line();
        crate::text_buffer::set_edit_prefs(crate::text_buffer::EditPrefs::default());
        assert_eq!(lines(&off), ["int. a - dayx", ""]);
    }

    #[test]
    fn the_setting_is_kept_in_the_settings_file() {
        let mut prefs = crate::settings::Prefs::default();
        assert!(prefs.edit.screenplay_keys, "on to begin with");
        prefs.edit.screenplay_keys = false;
        assert!(!crate::settings::Prefs::from_settings(&prefs.to_settings()).edit.screenplay_keys);
    }

    #[test]
    fn tools_screenplay_opens_the_panel_and_copies_the_characters() {
        let (mut app, ctx) = script_app("INT. A - DAY\n\nMARY\nOne two three.\n\nTOM\nHi.\n\nMARY\nAgain.");
        app.fountain_command(Action::Characters, &ctx);
        assert!(app.panels.functions);
        app.fountain_command(Action::CopyCharacters, &ctx);
        let copied = ctx.output(|o| o.commands.iter().rev().find_map(|c| if let egui::OutputCommand::CopyText(t) = c { Some(t.clone()) } else { None }));
        assert_eq!(copied.as_deref(), Some("MARY\t2\t4\nTOM\t1\t1\n"));
        // In another kind of file it says so.
        let (mut other, ctx) = app_with("hello");
        other.fountain_command(Action::CopyCharacters, &ctx);
        assert!(other.docs[0].text.notice.as_deref().is_some_and(|n| n.contains("isn't a screenplay")));
    }
}
