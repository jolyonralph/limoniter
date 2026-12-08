//! The Audioscapes page of the Themes box: every Audioscape down the left with how many tracks it has and which themes
//! use it, and the chosen one's music on the right; making, copying, naming, deleting and giving it to themes. The
//! same inline question for a name is used by the theme's own Audioscape section.

use super::theme_host::{ThemeBox, Themes};
use super::theme_music_host::{MusicEditor, music_list};
use crate::theme;
use crate::theme_music::{Audioscapes, Music};
use eframe::egui::{self, RichText, Ui};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AskKind {
    New,
    Copy,
    Rename,
}

/// A name being asked for: what for, the Audioscape it's about (for a copy or a rename), and what's been typed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct NameAsk {
    pub kind: AskKind,
    pub of: String,
    pub text: String,
}

impl NameAsk {
    /// A question for a new Audioscape's name, with a free one suggested.
    pub fn new_one(all: &Audioscapes) -> NameAsk {
        NameAsk { kind: AskKind::New, of: String::new(), text: all.suggested_name() }
    }

    /// A question for a copy's name, with "NAME copy" suggested.
    pub fn copy_of(all: &Audioscapes, of: &str) -> NameAsk {
        NameAsk { kind: AskKind::Copy, of: of.to_string(), text: all.free_name(&crate::i18n::tf!("{name} copy", name = of)) }
    }

    pub fn rename(of: &str) -> NameAsk {
        NameAsk { kind: AskKind::Rename, of: of.to_string(), text: of.to_string() }
    }

    /// Why the name typed can't be used, if it can't be.
    pub fn problem(&self, all: &Audioscapes) -> Option<String> {
        let typed = self.text.trim();
        if typed.is_empty() {
            return Some(crate::i18n::tr("An Audioscape needs a name.").to_string());
        }
        let taken = all.get(typed).is_some() && !(self.kind == AskKind::Rename && typed == self.of);
        taken.then(|| crate::i18n::tf!("There's already an Audioscape called {name}.", name = typed))
    }

    /// Does what was asked: makes, copies or renames. The resulting name, or why not. A new Audioscape or a copy is linked
    /// to `link_theme` when there is one.
    pub fn apply(&self, all: &mut Audioscapes, link_theme: Option<&str>) -> Result<String, String> {
        if let Some(why) = self.problem(all) {
            return Err(why);
        }
        let typed = self.text.trim();
        match self.kind {
            AskKind::New => {
                let name = all.add(typed, Music::default());
                if let Some(theme) = link_theme {
                    all.link(theme, &name);
                }
                Ok(name)
            }
            AskKind::Copy => {
                let music = all.get(&self.of).cloned().ok_or_else(|| crate::i18n::tr("That Audioscape has gone.").to_string())?;
                let name = all.add(typed, music);
                if let Some(theme) = link_theme {
                    all.link(theme, &name);
                }
                Ok(name)
            }
            AskKind::Rename => {
                if all.rename(&self.of, typed) {
                    Ok(typed.to_string())
                } else {
                    Err(crate::i18n::tr("That Audioscape has gone.").to_string())
                }
            }
        }
    }
}

/// The words for a deletion: what's lost, if themes use the Audioscape.
pub(super) fn delete_words(all: &Audioscapes, name: &str) -> String {
    let themes = all.themes_using(name);
    if themes.is_empty() {
        crate::i18n::tf!("Delete the Audioscape {name}? The music files stay where they are.")
    } else {
        let themes = themes.join(", ");
        crate::i18n::tf!("Delete the Audioscape {name}? These themes will have no Audioscape: {themes}. The music files stay where they are.")
    }
}

/// Gives a theme to an Audioscape (taking it from any other) or takes it away.
pub(super) fn set_link(all: &mut Audioscapes, theme: &str, name: &str, on: bool) {
    if on {
        all.link(theme, name);
    } else if all.linked(theme) == Some(name) {
        all.unlink(theme);
    }
}

/// "3 tracks", "1 track", "no tracks".
fn tracks_words(count: usize) -> String {
    match count {
        0 => crate::i18n::tr("no tracks").to_string(),
        1 => crate::i18n::tr("1 track").to_string(),
        n => crate::i18n::tf!("{n} tracks"),
    }
}

/// The inline question for a name: a field with OK and Cancel. The name made, once OK is pressed and it's good.
pub(super) fn ask_row(ui: &mut Ui, all: &mut Audioscapes, ask: &mut Option<NameAsk>, link_theme: Option<&str>) -> Option<String> {
    let current = ask.as_mut()?;
    let mut done = None;
    let mut cancel = ui.input(|i| i.key_pressed(egui::Key::Escape));
    egui::Frame::new().fill(theme::selected()).inner_margin(egui::Margin::symmetric(6, 4)).corner_radius(4.0).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(match current.kind {
                AskKind::New => crate::i18n::tr("Name for the new Audioscape:"),
                AskKind::Copy => crate::i18n::tr("Name for the copy:"),
                AskKind::Rename => crate::i18n::tr("New name:"),
            });
            let field = ui.add(egui::TextEdit::singleline(&mut current.text).desired_width(200.0));
            if !field.has_focus() && !field.lost_focus() {
                field.request_focus();
            }
            let problem = current.problem(all);
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (ui.add_enabled(problem.is_none(), egui::Button::new(crate::i18n::tr("OK"))).clicked() || enter) && problem.is_none() {
                done = Some(current.apply(all, link_theme));
            }
            if ui.button(crate::i18n::tr("Cancel")).clicked() {
                cancel = true;
            }
            if let Some(why) = problem {
                ui.label(RichText::new(why).color(theme::rainbow_mistake()).small());
            }
        });
    });
    if cancel {
        *ask = None;
        return None;
    }
    match done {
        Some(Ok(name)) => {
            *ask = None;
            Some(name)
        }
        _ => None,
    }
}

/// What the page keeps while the Themes box is open.
#[derive(Default)]
pub(super) struct AudioscapePage {
    /// The list of your Spotify playlists is open, to make an Audioscape of one.
    pub spotify_pick: bool,
    pub chosen: String,
    pub ask: Option<NameAsk>,
    pub deleting: Option<String>,
    /// The page has been drawn since the tab was opened, so its Audioscape has been chosen.
    pub shown: bool,
}

/// Draws the page. True if anything changed.
pub(super) fn audioscapes_page(ui: &mut Ui, themes: &mut Themes, state: &mut ThemeBox) -> bool {
    let mut changed = false;
    let ThemeBox { audioscape: page, music, document, .. } = state;
    let groups = themes.groups(crate::theme_folders::Kind::Document);
    let all = &mut themes.audioscapes;
    // Opened afresh, the page starts at the Audioscape of the document theme looked at, or else the first.
    if !page.shown {
        page.shown = true;
        if let Some(linked) = all.linked(document) {
            page.chosen = linked.to_string();
        }
    }
    let this_theme = all.linked(document).map(str::to_string);
    let ctx = ui.ctx().clone();
    let scapes: super::spotify_host::Scapes = ctx.data(|d| d.get_temp(egui::Id::unique(super::spotify_host::SCAPES_KEY))).unwrap_or_default();
    let playlists: Vec<(String, String)> = ctx.data(|d| d.get_temp(egui::Id::unique(super::spotify_host::PLAYLISTS_KEY))).unwrap_or_default();
    let chosen_before = page.chosen.clone();
    if all.get(&page.chosen).is_none() {
        page.chosen = all.names().into_iter().next().unwrap_or_default();
    }
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(230.0);
            let names = all.names();
            egui::ScrollArea::vertical().id_salt("audioscape-list").max_height(360.0).auto_shrink([true, true]).show(ui, |ui| {
            if names.is_empty() {
                ui.label(RichText::new(crate::i18n::tr("No Audioscapes yet.")).color(theme::text_dim()));
            }
            for name in &names {
                let count = all.get(name).map_or(0, |m| m.files.len());
                let spotify = scapes.iter().find(|(a, ..)| a == name);
                let users = all.themes_using(name);
                let by = if users.is_empty() { crate::i18n::tr("Used by no theme").to_string() } else { crate::i18n::tf!("Used by {}", users.join(", ")) };
                let picked = page.chosen == *name;
                let label = if this_theme.as_deref() == Some(name.as_str()) { crate::i18n::tf!("{name} (this theme)") } else { name.clone() };
                let row = ui.selectable_label(picked, RichText::new(label).strong());
                let what = match spotify {
                    Some((_, _, playlist)) => crate::i18n::tf!("Spotify: {playlist}"),
                    None => tracks_words(count),
                };
                ui.label(RichText::new(format!("{what} \u{B7} {by}")).color(theme::text_faint()).small());
                if row.clicked() && !picked {
                    page.chosen.clone_from(name);
                    page.ask = None;
                    page.deleting = None;
                }
                ui.add_space(2.0);
            }
            });
            ui.add_space(4.0);
            if ui.button(crate::i18n::tr("New\u{2026}")).on_hover_text(crate::i18n::tr("Makes an empty Audioscape, asking its name")).clicked() {
                page.ask = Some(NameAsk::new_one(all));
            }
            if ui.button(crate::i18n::tr("Add a Spotify playlist\u{2026}")).on_hover_text(crate::i18n::tr("Makes an Audioscape of one of your Spotify playlists. When a theme with it is chosen and Audioscapes are on, it plays, shuffled, on your Spotify app. The sound comes from Spotify, not Limoniter")).clicked() {
                page.spotify_pick = !page.spotify_pick;
            }
            if page.spotify_pick
                && let Some(made) = spotify_pick(ui, all, &playlists)
            {
                ctx.data_mut(|d| {
                    let key = egui::Id::unique(super::spotify_host::NEW_KEY);
                    let mut list: super::spotify_host::Scapes = d.get_temp(key).unwrap_or_default();
                    list.push(made.clone());
                    d.insert_temp(key, list);
                });
                page.chosen = made.0;
                page.spotify_pick = false;
                changed = true;
            }
        });
        ui.separator();
        ui.vertical(|ui| {
            let top = ui.cursor().top();
            let chosen = page.chosen.clone();
            if chosen.is_empty() {
                ui.label(crate::i18n::tr("Make an Audioscape with New\u{2026}, or get Limoniter's ambient tracks, and give it to themes here."));
                if ui.button(crate::i18n::tr("Get Limoniter's ambient tracks\u{2026}")).clicked() {
                    music.want_ambient = true;
                    music.target.clear();
                }
            } else {
                let spotify = scapes.iter().find(|(a, ..)| *a == chosen);
                chosen_side(ui, all, page, music, &chosen, &groups, spotify, &mut changed);
            }
            if page.ask.as_ref().is_some_and(|a| a.kind == AskKind::New)
                && let Some(name) = ask_row(ui, all, &mut page.ask, None)
            {
                page.chosen = name;
                changed = true;
            }
            music.rect = Some(egui::Rect::from_min_max(egui::pos2(ui.min_rect().left(), top), egui::pos2(ui.min_rect().right().max(ui.min_rect().left() + 300.0), ui.cursor().top())));
        });
    });
    // A rename keeps the Audioscape's playlist: the one chosen is now another name, and the old one has gone.
    if !chosen_before.is_empty() && page.chosen != chosen_before && !page.chosen.is_empty() && all.get(&chosen_before).is_none() && all.get(&page.chosen).is_some() {
        ctx.data_mut(|d| {
            let key = egui::Id::unique(super::spotify_host::RENAMED_KEY);
            let mut list: Vec<(String, String)> = d.get_temp(key).unwrap_or_default();
            list.push((chosen_before.clone(), page.chosen.clone()));
            d.insert_temp(key, list);
        });
    }
    changed
}

/// The playlists to make an Audioscape of, one a button. The Audioscape made, with the playlist's address and name.
fn spotify_pick(ui: &mut Ui, all: &mut Audioscapes, playlists: &[(String, String)]) -> Option<(String, String, String)> {
    let mut made = None;
    egui::Frame::new().fill(theme::selected()).inner_margin(egui::Margin::symmetric(6, 4)).corner_radius(4.0).show(ui, |ui| {
        ui.set_max_width(220.0);
        if playlists.is_empty() {
            ui.add(egui::Label::new(RichText::new(crate::i18n::tr("Sign in to Spotify first (Settings, Sound, Spotify) to choose from your playlists.")).color(theme::text_dim())).wrap());
            return;
        }
        ui.label(crate::i18n::tr("Choose a playlist:"));
        egui::ScrollArea::vertical().id_salt("audioscape-spotify-pick").max_height(180.0).show(ui, |ui| {
            for (uri, name) in playlists {
                if ui.selectable_label(false, name).clicked() {
                    let audioscape = all.add(&all.free_name(name), Music::default());
                    made = Some((audioscape, uri.clone(), name.clone()));
                }
            }
        });
    });
    made
}

#[allow(clippy::too_many_arguments)]
fn chosen_side(ui: &mut Ui, all: &mut Audioscapes, page: &mut AudioscapePage, music: &mut MusicEditor, chosen: &str, groups: &crate::theme_folders::Groups, spotify: Option<&(String, String, String)>, changed: &mut bool) {
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(chosen).heading());
        if ui.button(crate::i18n::tr("Copy")).on_hover_text(crate::i18n::tr("Makes a copy with the same music and settings, given to no theme")).clicked() {
            page.ask = Some(NameAsk::copy_of(all, chosen));
        }
        if ui.button(crate::i18n::tr("Rename\u{2026}")).on_hover_text(crate::i18n::tr("The themes that use it follow the new name")).clicked() {
            page.ask = Some(NameAsk::rename(chosen));
        }
        if ui.button(crate::i18n::tr("Delete\u{2026}")).clicked() {
            page.deleting = Some(chosen.to_string());
        }
    });
    if page.ask.as_ref().is_some_and(|a| a.kind != AskKind::New)
        && let Some(name) = ask_row(ui, all, &mut page.ask, None)
    {
        page.chosen = name;
        *changed = true;
    }
    if page.deleting.as_deref() == Some(chosen) {
        let mut answer = None;
        egui::Frame::new().fill(theme::selected()).inner_margin(egui::Margin::symmetric(6, 4)).corner_radius(4.0).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(delete_words(all, chosen));
                if ui.button(crate::i18n::tr("Delete it")).clicked() {
                    answer = Some(true);
                }
                if ui.button(crate::i18n::tr("Keep it")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    answer = Some(false);
                }
            });
        });
        match answer {
            Some(true) => {
                all.delete(chosen);
                page.deleting = None;
                page.chosen.clear();
                *changed = true;
                return;
            }
            Some(false) => page.deleting = None,
            None => {}
        }
    }
    ui.add_space(4.0);
    ui.label(RichText::new(crate::i18n::tr("Give it to these document themes:")).strong());
    // In the theme folders, Default first, as the other theme lists are; a long list scrolls.
    egui::ScrollArea::vertical().id_salt("audioscape-give-to").max_height(170.0).auto_shrink([false, true]).show(ui, |ui| {
        crate::theme_folders::grouped_list(ui, groups, |ui, theme| {
            let mut on = all.linked(theme) == Some(chosen);
            let elsewhere = all.linked(theme).filter(|l| *l != chosen).map(str::to_string);
            let response = ui.checkbox(&mut on, theme);
            let response = match &elsewhere {
                Some(other) => response.on_hover_text(crate::i18n::tf!("It has {other} now; ticking this gives it this one instead.")),
                None => response,
            };
            if response.changed() {
                set_link(all, theme, chosen, on);
                *changed = true;
            }
        });
    });
    ui.add_space(4.0);
    music.current = chosen.to_string();
    if let Some((_, uri, name)) = spotify {
        ui.label(RichText::new(crate::i18n::tf!("This Audioscape is the Spotify playlist {name}.")).strong());
        ui.add(egui::Label::new(RichText::new(crate::i18n::tr("It plays, shuffled, on your Spotify app when a theme with it is chosen and Audioscapes are on. It pauses when Limoniter plays a sound of its own, and when Audioscapes are turned off. The sound comes from Spotify.")).color(theme::text_dim())).wrap());
        if let Some(link) = crate::spotify_api::web_link(uri)
            && ui.button(crate::i18n::tr("Open in Spotify")).clicked()
        {
            let _ = crate::platform::open_web_page(&link);
        }
        return;
    }
    if let Some(m) = all.get_mut(chosen) {
        *changed |= music_list(ui, m, music);
    }
}

#[cfg(test)]
#[path = "audioscape_page_host_tests.rs"]
mod tests;
