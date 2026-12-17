//! The window's side of DJ sets: saving the playlist shown as a set, opening one as a playlist of its own, and the
//! question asked once when the set's by-hand settings differ from this computer's. The file's format, and the
//! reading of it, are in `autodj_set`.

use super::{Dialog, Limoniter};
use crate::autodj_set::{self as set, Difference};
use crate::autodj_store::Shelf;
use crate::limamp::ListRef;
use crate::theme_audio::lock;
use eframe::egui::{self, Context, Key, RichText};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

/// The question about settings made by hand that differ.
pub(super) struct SetAsk {
    /// The playlist the set was opened as.
    list: String,
    differ: Vec<Difference>,
}

/// Lays by-hand lines on tracks. A track not analysed yet has its data file made, which reads the whole track, so
/// that is done on a thread of its own (in a test, at once).
fn lay(shelf: Arc<Shelf>, jobs: Vec<(String, Vec<String>)>) {
    if jobs.is_empty() {
        return;
    }
    let work = move || jobs.iter().for_each(|(file, lines)| {
        let _ = shelf.lay_by_hand(file, lines);
    });
    if cfg!(test) {
        work();
    } else {
        let _ = std::thread::Builder::new().name("autodj-set".into()).spawn(work);
    }
}

fn track_name(file: &str) -> String {
    Path::new(file).file_stem().map_or_else(|| file.to_string(), |s| s.to_string_lossy().into_owned())
}

impl Limoniter {
    /// Asks where to save, then saves the playlist shown as a DJ set.
    pub(super) fn save_dj_set(&mut self) {
        self.limamp_ensure_list();
        if self.limamp_files().is_empty() {
            self.limamp.note = crate::i18n::tr("LimAmp's playlist is empty: there's no set to save.").to_string();
            return;
        }
        let name = self.limamp.prefs.list.name().to_string();
        if let Some(path) = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Save the DJ set")).set_file_name(format!("{name}.m3u8")).add_filter(crate::i18n::tr("Playlists"), &["m3u8"]).save_file() {
            self.save_dj_set_to(&path);
        }
    }

    /// Saves the playlist shown, with its Auto DJ choice and rules and each track's settings made by hand.
    pub(super) fn save_dj_set_to(&mut self, path: &Path) {
        let files = self.limamp_files();
        let list = self.limamp.prefs.list.clone();
        let shelf = lock(&self.theme_music.engine.mixer).shelf();
        let hands: HashMap<String, Vec<String>> = files.iter().map(|f| (f.clone(), shelf.hand_known(f))).filter(|(_, l)| !l.is_empty()).collect();
        let the_set = set::Set { entries: self.limamp.dj_entries(&files), choice: self.limamp.autodj.of(&list), ends: self.limamp.autodj.ends_of(&list).kept_in(&files), wishes: self.limamp.autodj.wishes_of(&list).kept_in(&files), hands };
        let text = set::write(&the_set, path.parent().unwrap_or(Path::new("")));
        self.limamp.note = match std::fs::write(path, text) {
            Ok(()) => {
                let (n, name) = (files.len(), path.display());
                crate::i18n::tf!("Saved the DJ set {name} ({n} tracks).")
            }
            Err(e) => crate::i18n::tf!("The DJ set couldn't be saved ({e})."),
        };
    }

    /// Asks which file, then opens it as a DJ set.
    pub(super) fn open_dj_set(&mut self) {
        if let Some(path) = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Open a DJ set")).add_filter(crate::i18n::tr("Playlists"), &["m3u8", "m3u"]).pick_file() {
            self.open_dj_set_from(&path);
        }
    }

    /// Opens a DJ set: its tracks become a playlist of LimAmp's own (named after the file, with a number if the name is
    /// taken), its Auto DJ choice and rules are restored, and what it holds of settings made by hand is laid on the
    /// tracks. A track the set says is somewhere it isn't is looked for by name in the set's folder and below; one not
    /// found stays in the list (as a missing file does in any playlist) and is said in the note. Where a track has
    /// something else set by hand already, one question is asked for the whole set.
    pub(super) fn open_dj_set_from(&mut self, path: &Path) {
        let text = match crate::limamp::read_text(path) {
            Ok(t) => t,
            Err(why) => {
                self.limamp.note = why;
                return;
            }
        };
        let base = path.parent().unwrap_or(Path::new(""));
        let mut read = set::parse(&text, base);
        read.tracks.retain(|t| crate::limamp::playable(Path::new(&t.file)));
        if read.tracks.is_empty() {
            self.limamp.note = crate::i18n::tr("That set has no music LimAmp can play.").to_string();
            return;
        }
        let (files, missing) = set::locate(&read.tracks.iter().map(|t| t.file.clone()).collect::<Vec<_>>(), base);
        let stem = path.file_stem().map_or_else(String::new, |s| s.to_string_lossy().into_owned());
        let taken = self.themes.audioscapes.names();
        let name = self.limamp.own.add(&stem, &taken);
        let list = ListRef::Own(name.clone());
        if let Some(own) = self.limamp.own.get_mut(&name) {
            own.clone_from(&files);
        }
        if let Some(choice) = read.choice {
            self.limamp.autodj.set(&list, choice);
        }
        self.limamp.autodj.set_ends(&list, read.ends(&files));
        self.limamp.autodj.set_wishes(&list, read.wishes(&files));
        self.limamp.prefs.list = list;
        self.limamp.sel.clear();
        self.limamp.scroll = 0;
        let shelf = lock(&self.theme_music.engine.mixer).shelf();
        let plan = set::plan(&read.hands(&files), &|f| shelf.hand_known(f));
        lay(shelf, plan.quiet);
        let n = files.len();
        self.limamp.note = crate::i18n::tf!("Opened the DJ set as the playlist {name} ({n} tracks).");
        if !missing.is_empty() {
            let m = missing.len();
            let first = track_name(&missing[0]);
            self.limamp.note = format!("{} {}", self.limamp.note, crate::i18n::tf!("{m} track(s) weren't found, {first} the first, and are left in the list: \"Remove missing files\" takes them out."));
        }
        if !plan.differ.is_empty() {
            self.dialog = Dialog::DjSetAsk(Box::new(SetAsk { list: name, differ: plan.differ }));
        }
        self.save_settings_if_changed();
    }

    /// The question about differing settings: use the set's, or keep this computer's. Escape keeps this computer's.
    pub(super) fn dj_set_dialog(&mut self, ctx: &Context) -> bool {
        let Dialog::DjSetAsk(state) = &self.dialog else { return false };
        let state: &SetAsk = state;
        let n = state.differ.len();
        let (mut use_set, mut keep) = (false, ctx.input(|i| i.key_pressed(Key::Escape)));
        crate::fit::Dialog::new(crate::i18n::tr("DJ set")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show_with_buttons(ctx, |ui, part| match part {
            crate::fit::Part::Body => {
                let list = &state.list;
                ui.label(crate::i18n::tf!("The set {list} has {n} settings made by hand that differ from this computer's."));
                ui.add_space(4.0);
                egui::ScrollArea::vertical().max_height(180.0).auto_shrink([true, true]).show(ui, |ui| {
                    for d in &state.differ {
                        let (track, set, mine) = (track_name(&d.file), &d.set, &d.mine);
                        ui.label(RichText::new(crate::i18n::tf!("{track}: the set has \"{set}\", this computer has \"{mine}\"")).small());
                    }
                });
            }
            crate::fit::Part::Buttons => {
                ui.horizontal(|ui| {
                    use_set |= ui.button(crate::i18n::tr("Use the set's")).on_hover_text(crate::i18n::tr("Every setting in the set is laid on its track, in place of this computer's")).clicked();
                    keep |= ui.button(crate::i18n::tr("Keep this computer's")).on_hover_text(crate::i18n::tr("The settings this computer has stay as they are; only the set's settings for tracks with none were laid")).clicked();
                });
            }
        });
        if use_set || keep {
            self.answer_dj_set(use_set);
        }
        true
    }

    /// The answer: the set's settings are laid in place of this computer's, or this computer's are kept.
    pub(super) fn answer_dj_set(&mut self, use_set: bool) {
        let Dialog::DjSetAsk(state) = &self.dialog else { return };
        if use_set {
            let mut jobs: Vec<(String, Vec<String>)> = Vec::new();
            for d in &state.differ {
                match jobs.iter_mut().find(|(f, _)| *f == d.file) {
                    Some((_, lines)) => lines.push(d.set.clone()),
                    None => jobs.push((d.file.clone(), vec![d.set.clone()])),
                }
            }
            lay(lock(&self.theme_music.engine.mixer).shelf(), jobs);
            self.limamp.note = crate::i18n::tr("The set's settings made by hand are in use.").to_string();
        } else {
            self.limamp.note = crate::i18n::tr("This computer's settings made by hand are kept.").to_string();
        }
        self.close_dialog();
    }

    /// For a picture: the question about differing settings, with a made-up set.
    pub(super) fn dj_set_screenshot_step(&mut self) {
        let one = |file: &str, set: &str, mine: &str| Difference { file: format!("/music/{file}.mp3"), set: set.to_string(), mine: mine.to_string() };
        let differ = vec![one("Midnight Drive", "transition crossfade 6.0", "transition overlap 3.0"), one("Neon Rain", "tempo 124.000", "tempo 62.000"), one("Slow Burn", "key 8A", "key 9A")];
        self.dialog = Dialog::DjSetAsk(Box::new(SetAsk { list: "Friday night".into(), differ }));
    }
}

#[cfg(test)]
#[path = "autodj_set_host_tests.rs"]
mod tests;
