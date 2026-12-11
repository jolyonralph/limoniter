//! The window's side of profiles (`crate::profiles`): which of the menus, ribbon tabs and groups, New as groups and
//! start page sections show now, the box that chooses a profile and customises it (also the first run's welcome),
//! and the side file the choice is kept in. Hiding only decides what is drawn: the command box and the keys still
//! reach every command.

use super::menus::Entry;
use super::*;
use crate::profiles::{self, ITEMS, Part, Profile, State};

/// The box that picks a profile: Settings, Appearance, Profile; and, on a first run, the welcome.
pub(super) struct ProfileBox {
    /// The first run's welcome, rather than the box from Settings.
    pub welcome: bool,
    pub state: State,
    /// The ticks for each menu, group and section are open.
    pub customise: bool,
}

/// Where the choice is kept: beside the settings, in a file of its own that an older Limoniter leaves alone.
pub(super) const FILE_NAME: &str = "profile.txt";

/// Whether this is a first run: no settings file yet, and no profile kept beside it.
pub(super) fn is_first_run(settings_file: Option<&Path>) -> bool {
    settings_file.is_some_and(|path| !path.exists() && !path.with_file_name(FILE_NAME).exists())
}

/// Whether two lists are the one menu: the same words in the same order (a const may be copied where it's used).
fn same_entries(a: &[Entry], b: &[Entry]) -> bool {
    let word = |entry: &Entry| match entry {
        Entry::Item(label, _) | Entry::Keyed(label, _, _) | Entry::Check(label, _) | Entry::Sub(label, _) | Entry::Live(label, _) => *label,
        Entry::Line => "\u{0}",
    };
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| word(x) == word(y))
}

impl Limoniter {
    /// The profile in force: the open project's, if it names one, else the person's own.
    pub(super) fn profile_now(&self) -> Profile {
        self.project_profile().unwrap_or(self.profile.profile)
    }

    /// The profile the open project names, if it does.
    pub(super) fn project_profile(&self) -> Option<Profile> {
        self.project.as_ref().and_then(|project| project.prefs.profile.as_deref()).and_then(Profile::from_id).filter(|profile| *profile != Profile::Custom)
    }

    /// Whether the profile in force shows this menu, ribbon tab or group, New as group or start page section.
    pub(super) fn profile_shows(&self, part: Part, name: &str) -> bool {
        match self.project_profile() {
            Some(profile) => profiles::profile_shows(profile, part, name),
            None => self.profile.shows(part, name),
        }
    }

    /// Whether the profile hides the menu, the sub-menu, or the sub-menu inside that, that a command is in.
    pub(super) fn hidden_by_profile(&self, under: (&str, &str, &str)) -> bool {
        if under.0.is_empty() {
            return false;
        }
        let sub = format!("{}/{}", under.0, under.1);
        !self.profile_shows(Part::Menu, under.0)
            || (!under.1.is_empty() && !self.profile_shows(Part::SubMenu, &sub))
            || (!under.2.is_empty() && !self.profile_shows(Part::SubMenu, &format!("{sub}/{}", under.2)))
    }

    /// A menu's entries without the sub-menus the profile hides, and the lines left with nothing between them.
    /// `menu` is where they are, in English: "Tools", or "Tools/Writing" for a sub-menu's.
    pub(super) fn profile_entries(&self, menu: &str, entries: &[Entry]) -> Vec<Entry> {
        let kept: Vec<Entry> = entries.iter().copied().filter(|entry| !matches!(entry, Entry::Sub(label, _) if !self.profile_shows(Part::SubMenu, &format!("{menu}/{label}")))).collect();
        profiles::tidy(kept, |entry| matches!(entry, Entry::Line))
    }

    /// What a ribbon drop-down lists: a menu's own entries (the big "More" buttons) as the profile filters that
    /// menu, anything else as it is.
    pub(super) fn ribbon_drop_entries(&self, entries: &'static [Entry]) -> Vec<Entry> {
        match menus::MENUS.iter().find(|(_, own)| same_entries(own, entries)) {
            Some((title, own)) if self.profile_shows(Part::Menu, title) => self.profile_entries(title, own),
            Some(_) => Vec::new(),
            None => entries.to_vec(),
        }
    }

    /// Which menu a ribbon drop-down is, in English, when it's a whole menu (so the sub-menus inside it that the
    /// profile hides are left out too); empty for a list of its own.
    pub(super) fn ribbon_drop_menu(&self, entries: &'static [Entry]) -> &'static str {
        menus::MENUS.iter().find(|(_, own)| same_entries(own, entries)).map_or("", |(title, _)| title)
    }

    pub(super) fn open_profile_box(&mut self, welcome: bool) {
        self.dialog = Dialog::Profile(Box::new(ProfileBox { welcome, state: self.profile.clone(), customise: false }));
    }

    /// Keeps the choice in its file when it has changed. A test or a screenshot has nowhere to keep it.
    pub(super) fn save_profile_if_changed(&mut self) {
        let Some(file) = &self.profile_file else { return };
        let text = self.profile.to_text();
        if text == self.profile_saved {
            return;
        }
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(file, &text);
        self.profile_saved = text;
    }

    /// The box. Returns whether it was drawn.
    pub(super) fn profile_dialog(&mut self, ctx: &Context) -> bool {
        let Dialog::Profile(state) = &mut self.dialog else {
            return false;
        };
        let escape = ctx.input(|i| i.key_pressed(Key::Escape));
        let (mut accept, mut cancel, mut coming) = (false, escape && !state.welcome, false);
        accept |= escape && state.welcome;
        let title = if state.welcome { crate::i18n::tr("Welcome to Limoniter") } else { crate::i18n::tr("Profile") };
        crate::fit::Dialog::new(title).collapsible(false).resizable(true).default_size([620.0, 520.0]).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            if state.welcome {
                ui.label(RichText::new(crate::i18n::tr("Limoniter can show just what you work with. Choose a profile; nothing is taken away, and Settings, Appearance, Profile changes it any time.")).color(theme::text_dim()));
            } else {
                ui.label(RichText::new(crate::i18n::tr("A profile chooses which menus, ribbon tabs and groups, New as lists and start page sections are shown. Every command is still found by the command box and its keys.")).color(theme::text_dim()));
            }
            ui.add_space(8.0);
            let room = (ui.available_height() - 80.0).max(160.0);
            egui::ScrollArea::vertical().id_salt("profile-box").max_height(room).auto_shrink([false, false]).show(ui, |ui| {
                for profile in Profile::EVERY {
                    if profile == Profile::Custom && state.state.profile != Profile::Custom && !state.customise {
                        continue;
                    }
                    let chosen = state.state.profile == profile;
                    let response = ui.add(egui::Button::selectable(chosen, RichText::new(crate::i18n::tr(profile.name())).strong().size(15.0)).min_size(egui::vec2(ui.available_width(), 0.0)));
                    ui.label(RichText::new(crate::i18n::tr(profile.about())).color(theme::text_dim()).size(12.5));
                    ui.label(RichText::new(crate::i18n::tr(profile.shows())).color(theme::text_faint()).size(11.5));
                    ui.add_space(6.0);
                    if response.clicked() && !chosen {
                        state.state.choose(profile);
                    }
                    crate::access::chosen(&response, egui::Role::RadioButton, chosen, crate::i18n::tr(profile.name()));
                }
                if state.customise {
                    ui.add_space(6.0);
                    for part in Part::EVERY {
                        ui.label(RichText::new(crate::i18n::tr(part.heading())).strong());
                        for each in ITEMS.iter().filter(|i| i.part == part && i.who & 8 == 0) {
                            let mut shown = state.state.shows(each.part, each.name);
                            let label = each.name.split('/').map(crate::i18n::tr).collect::<Vec<_>>().join(": ");
                            if ui.checkbox(&mut shown, label).changed() {
                                state.state.set_shown(each.part, each.name, shown);
                            }
                        }
                        ui.add_space(6.0);
                    }
                }
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button(if state.customise { crate::i18n::tr("Hide the ticks") } else { crate::i18n::tr("Customise\u{2026}") }).on_hover_text(crate::i18n::tr("A tick for each menu, ribbon tab and group, New as list and start page section. Changing one makes the profile Custom, starting from the one chosen.")).clicked() {
                    state.customise = !state.customise;
                }
                accept |= ui.button(crate::i18n::tr(if state.welcome { "Start with this profile" } else { "OK" })).clicked();
                if !state.welcome {
                    cancel |= ui.button(crate::i18n::tr("Cancel")).clicked();
                } else {
                    coming = ui.button(crate::i18n::tr("Coming from another editor? Bring your settings across\u{2026}")).clicked();
                }
            });
        });
        if accept || coming {
            self.profile = std::mem::take(&mut state.state);
            self.close_dialog();
            if coming {
                self.open_coming_from();
            }
        } else if cancel {
            self.close_dialog();
        }
        true
    }
}

#[cfg(test)]
#[path = "profile_host_tests.rs"]
mod tests;
