//! AI completion at the window's level: for each file, whether it may be used here at all, the switches in the Code
//! menu, and the mark in the status bar. What happens in a view is `ghost_view`; where the text goes is `ghost`.

use super::*;
use crate::ghost::{self, Config};
use crate::ghost_view::{self, Mark, Scope};

/// The switches in Code, Assistant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum GhostSwitch {
    /// AI completion as a whole.
    On,
    /// For files in this file's language.
    Language,
    /// For files in this file's project.
    Project,
}

impl Limoniter {
    /// Why AI completion can't be used in this file, or the scope to use if it can.
    pub(super) fn ghost_verdict(&self, index: usize, config: &Config) -> Result<Scope, String> {
        let doc = &self.docs[index];
        let words = |s: &str| crate::i18n::tr(s).to_string();
        if doc.text.is_disk_backed() {
            return Err(words("AI completion is off for files of 64 MB and more."));
        }
        if doc.hex_mode || doc.text.read_only || doc.table.is_some() || doc.placeholder {
            return Err(words("AI completion is off here: the file is read-only or not text."));
        }
        let name = doc.name();
        if ghost::looks_secret(&name) {
            return Err(words("AI completion is never used on files that look like they hold secrets."));
        }
        let language = doc.language_name();
        if config.off_languages.contains(&language) {
            return Err(crate::i18n::tf!("AI completion is off for {language} files."));
        }
        if let Some(root) = doc.path.as_deref().and_then(ghost::project_of)
            && config.off_projects.iter().any(|p| std::path::Path::new(p) == root)
        {
            return Err(words("AI completion is off for this project."));
        }
        if self.vim_on() && self.vim.mode() != crate::vim::Mode::Insert {
            return Err(words("AI completion waits for Vim's insert mode."));
        }
        let tabs = self.docs.iter().enumerate().filter(|(i, _)| *i != index).map(|(_, d)| d.name()).take(10).collect();
        Ok(Scope { name, language: if language == "No highlighting" { String::new() } else { language }, path: doc.path.clone(), tabs })
    }

    /// Before a file's view is drawn: says whether AI completion may be used in it.
    pub(super) fn ghost_prepare(&mut self, index: usize) {
        let config = ghost::config();
        let verdict = if config.enabled { self.ghost_verdict(index, &config) } else { Err(String::new()) };
        if index == self.active {
            match (&verdict, config.enabled) {
                (_, false) => ghost_view::set_mark(Mark::Off),
                (Err(why), true) => ghost_view::set_mark(Mark::Skipped(why.clone())),
                (Ok(_), true) if matches!(ghost_view::mark(), Mark::Off | Mark::Skipped(_)) => ghost_view::set_mark(Mark::Ready),
                _ => {}
            }
        }
        self.docs[index].text_state.ghost.scope = verdict.ok();
    }

    /// The small mark in the status bar: off, waiting, ready or wrong. Nothing shows while it's off.
    pub(super) fn ghost_status(&self, ui: &mut Ui) {
        let config = ghost::config();
        if !config.enabled {
            return;
        }
        let (text, colour, hover) = match ghost_view::mark() {
            Mark::Off => return,
            Mark::Waiting => ("AI \u{2026}", theme::accent(), crate::i18n::tr("Waiting for AI completion").to_string()),
            Mark::Ready => ("AI", theme::text_faint(), crate::i18n::tf!("AI completion is ready. {}", config.destination())),
            Mark::Error(why) => ("AI \u{26A0}", theme::rainbow_mistake(), why),
            Mark::Skipped(why) => ("AI \u{2013}", theme::text_faint(), why),
        };
        let mut hover = hover;
        if config.source != ghost::Source::Local {
            hover.push('\n');
            hover.push_str(&ghost::usage_words(&config));
        }
        ui.label(egui::RichText::new(text).color(colour)).on_hover_text(hover);
    }

    pub(super) fn ghost_switch_on(&self, switch: GhostSwitch) -> bool {
        let config = ghost::config();
        match switch {
            GhostSwitch::On => config.enabled,
            GhostSwitch::Language => !config.off_languages.contains(&self.docs[self.active].language_name()),
            GhostSwitch::Project => self.docs[self.active].path.as_deref().and_then(ghost::project_of).is_none_or(|root| !config.off_projects.iter().any(|p| std::path::Path::new(p) == root)),
        }
    }

    pub(super) fn ghost_toggle(&mut self, switch: GhostSwitch) {
        let language = self.docs[self.active].language_name();
        let project = self.docs[self.active].path.as_deref().and_then(ghost::project_of).map(|p| p.to_string_lossy().into_owned());
        let mut open_settings = false;
        ghost::update(|config| match switch {
            GhostSwitch::On => {
                config.enabled = !config.enabled;
                // Switched on with nothing chosen yet: the page that says where the code goes.
                open_settings = config.enabled && config.ready().is_err();
            }
            GhostSwitch::Language => {
                if config.off_languages.contains(&language) {
                    config.off_languages.retain(|l| *l != language);
                } else {
                    config.off_languages.push(language);
                }
            }
            GhostSwitch::Project => {
                if let Some(project) = project {
                    if config.off_projects.contains(&project) {
                        config.off_projects.retain(|p| *p != project);
                    } else {
                        config.off_projects.push(project);
                    }
                }
            }
        });
        if open_settings {
            self.dialog = Dialog::Settings(settings::WindowState { section: settings::section_with("AI completion"), ..settings::WindowState::default() });
        }
    }
}
