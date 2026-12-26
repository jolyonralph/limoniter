//! The synthesizer as a tab: opening and saving its sounds, DX7 files, its keys, and what it asks the program for.
//! What it looks like is `synth::ui`, the sound is `synth`, and how it's heard is `synth::playing`.

use super::*;
use crate::i18n::{tf, tr};
use crate::synth::{Act, Page, Section, SynthTab, file, library, syx};

impl Limoniter {
    pub(super) fn synth_front(&self) -> bool {
        self.docs.get(self.active).is_some_and(|d| d.synth.is_some())
    }

    pub(super) fn synth_tab(&mut self) -> Option<&mut SynthTab> {
        self.docs.get_mut(self.active).and_then(|d| d.synth.as_deref_mut())
    }

    /// The menus' Synthesizer: the one that's open already, or a new one.
    pub(super) fn show_synth(&mut self) {
        match self.docs.iter().position(|d| d.synth.is_some()) {
            Some(index) => {
                self.active = index;
                self.pending_focus = true;
            }
            None => self.open_synth(SynthTab::default()),
        }
    }

    /// Opens a sound in a tab of its own.
    pub(super) fn open_synth(&mut self, mut tab: SynthTab) {
        if self.no_file() || self.docs.len() == 1 && self.docs[0].is_blank() {
            self.docs.clear();
        }
        if self.screenshot.is_some() {
            // Nothing's to be heard from a picture, or from a test.
            tab.silent_for_picture();
        }
        let mut doc = Document::new(tab.title());
        doc.text.read_only = true;
        doc.synth = Some(Box::new(tab));
        self.docs.push(doc);
        self.active = self.docs.len() - 1;
        self.synth_names(self.active);
        self.pending_focus = true;
    }

    /// The tab's file and title are its sound's, which changes when another's chosen from its list.
    fn synth_names(&mut self, index: usize) {
        let doc = &mut self.docs[index];
        let Some(tab) = doc.synth.as_deref() else { return };
        if doc.path.as_deref() != tab.path() {
            doc.path = tab.path().map(Path::to_path_buf);
            doc.disk_stamp = doc.path.as_deref().and_then(super::file_stamp);
        }
        if doc.path.is_none() {
            doc.untitled = tab.title();
        }
    }

    /// A sound's own file, opened as any other file is.
    pub(super) fn open_synth_file(&mut self, path: &Path) -> bool {
        match file::load(path) {
            Ok(read) => {
                let said = file::missing(&read).map(|words| (words, true));
                let mut tab = SynthTab::opened(read, path.to_path_buf());
                tab.said = said;
                self.open_synth(tab);
                self.note_recent_file(path);
                true
            }
            Err(why) => {
                self.message("Synthesizer", why);
                false
            }
        }
    }

    /// The tab for a sound whose file has been changed by something else.
    pub(super) fn reopened_synth(&self, path: &Path) -> Result<Document, String> {
        let mut tab = SynthTab::opened(file::load(path)?, path.to_path_buf());
        if self.screenshot.is_some() {
            tab.silent_for_picture();
        }
        let mut doc = Document::new(tab.title());
        doc.text.read_only = true;
        doc.path = Some(path.to_path_buf());
        doc.disk_stamp = super::file_stamp(path);
        doc.synth = Some(Box::new(tab));
        Ok(doc)
    }

    /// A DX7's file opened as any other is: its sounds are listed, with the first of them in the tab. False for other
    /// synthesizers' files, which have the same ending and open as bytes.
    pub(super) fn open_syx_file(&mut self, path: &Path) -> bool {
        let Ok(bank) = syx::load(path) else { return false };
        let mut tab = SynthTab::default();
        tab.set_bank(bank);
        let said = tab.said.take();
        tab.choose_voice(0);
        tab.said = said;
        tab.begin_here();
        self.open_synth(tab);
        self.note_recent_file(path);
        true
    }

    pub(super) fn synth_view(&mut self, ui: &mut Ui) {
        let index = self.active;
        // Settings has a page that wants the speakers and the keyboards too, and may teach them something.
        let away = matches!(self.dialog, Dialog::Settings(_));
        let Some(tab) = self.docs[index].synth.as_deref_mut() else { return };
        tab.draw(ui, away);
        for act in std::mem::take(&mut tab.acts) {
            self.synth_act(index, act);
        }
        self.synth_names(index);
    }

    /// At the start of each frame, for every synthesizer: those not in front give up the speakers.
    pub(super) fn synths_before_frame(&mut self) {
        for tab in self.docs.iter_mut().filter_map(|d| d.synth.as_deref_mut()) {
            tab.before_frame();
        }
    }

    /// The computer's keys play the piano, after the menus and the shortcuts have had theirs.
    pub(super) fn synth_keys(&mut self, ctx: &egui::Context) {
        let free = matches!(self.dialog, Dialog::None) && self.pending.is_none() && !ctx.text_edit_focused() && !egui::Popup::is_any_open(ctx);
        let Some(tab) = self.synth_tab() else { return };
        if free {
            let redo = ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) || i.consume_key(Modifiers::COMMAND, Key::Y));
            if redo {
                tab.redo();
            } else if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Z)) {
                tab.undo();
            }
        }
        tab.computer_keys(ctx, free);
    }

    fn synth_act(&mut self, index: usize, act: Act) {
        match act {
            Act::Save => {
                self.synth_save(index);
            }
            Act::MakeSamples => self.make_samples(index),
            Act::Recorded => self.take_recorded(index),
            Act::Settings => self.dialog = Dialog::Settings(settings::WindowState { find: tr("MIDI keyboards").to_string(), focus: true, ..settings::WindowState::default() }),
            Act::OpenSyx => {
                let picked = crate::sys_dialogs::file_dialog().set_title(tr("Open a DX7's sounds")).add_filter(tr("DX7 sounds"), &["syx", "SYX"]).pick_file();
                if let (Some(path), Some(tab)) = (picked, self.docs[index].synth.as_deref_mut()) {
                    match syx::load(&path) {
                        Ok(bank) => tab.set_bank(bank),
                        Err(why) => tab.said = Some((why, true)),
                    }
                }
            }
            Act::ShowFolder => {
                let folder = library::folder();
                let shown = std::fs::create_dir_all(&folder).map_err(|e| e.to_string()).and_then(|()| crate::platform::open_folder(&folder));
                self.synth_say(index, shown.err().map(|why| (tf!("Couldn't show {}: {}", folder.display(), why), true)));
            }
            Act::ChooseFolder => {
                if let Some(folder) = crate::sys_dialogs::folder_dialog().set_title(tr("Where to keep your sounds")).pick_folder() {
                    let said = match library::choose_folder(&folder) {
                        Ok(()) => (tf!("Your sounds are kept in {} now. Those saved before are where they were.", folder.display()), false),
                        Err(e) => (tf!("Couldn't keep that choice: {}", e), true),
                    };
                    self.synth_say(index, Some(said));
                }
            }
            Act::KeepBank => self.synth_keep_bank(index),
        }
    }

    fn synth_say(&mut self, index: usize, said: Option<(String, bool)>) {
        if let Some(tab) = self.docs[index].synth.as_deref_mut() {
            tab.library.look_again();
            if said.is_some() {
                tab.said = said;
            }
        }
    }

    /// Every voice of the DX7 file as a sound of the person's own, in a new folder: nothing's written over.
    pub(super) fn synth_keep_bank(&mut self, index: usize) {
        let Some(bank) = self.docs[index].synth.as_deref().and_then(|t| t.bank.as_ref()) else { return };
        let stem = Path::new(&bank.name).file_stem().map_or_else(|| "DX7".to_string(), |s| s.to_string_lossy().into_owned());
        let (parent, stem) = (library::folder(), library::file_name(&stem).trim_end_matches(".limfm").to_string());
        let mut folder = parent.join(&stem);
        let mut n = 2;
        while folder.exists() {
            folder = parent.join(format!("{stem} {n}"));
            n += 1;
        }
        let write = || -> Result<(), String> {
            std::fs::create_dir_all(&folder).map_err(|e| tf!("Couldn't save {}: {}", folder.display(), e))?;
            for (i, voice) in bank.voices.iter().enumerate() {
                let (patch, _) = voice.patch();
                file::save(&folder.join(format!("{:02} {}", i + 1, library::file_name(&voice.name()))), &file::write(&patch, &voice.name(), &[]))?;
            }
            Ok(())
        };
        let said = match write() {
            Ok(()) => (tf!("Kept in {}.", folder.display()), false),
            Err(why) => (why, true),
        };
        self.synth_say(index, Some(said));
    }

    // Saving.

    pub(super) fn synth_save(&mut self, index: usize) -> bool {
        match self.docs[index].synth.as_deref().and_then(|t| t.path()).map(Path::to_path_buf) {
            Some(path) => self.synth_write(index, &path),
            None => self.synth_save_as(index),
        }
    }

    pub(super) fn synth_save_as(&mut self, index: usize) -> bool {
        let Some(tab) = self.docs[index].synth.as_deref() else { return false };
        let folder = tab.path().and_then(Path::parent).map_or_else(library::folder, Path::to_path_buf);
        // The box can only begin in a folder that's there.
        let _ = std::fs::create_dir_all(&folder);
        let picked = crate::sys_dialogs::file_dialog().set_title(tr("Save the sound")).set_directory(&folder).set_file_name(library::file_name(tab.name())).add_filter(tr("Limoniter synthesizer sound"), &[file::ENDING]).save_file();
        let Some(path) = picked else { return false };
        let path = if path.extension().is_none() { path.with_extension(file::ENDING) } else { path };
        self.synth_write(index, &path)
    }

    pub(super) fn synth_write(&mut self, index: usize, path: &Path) -> bool {
        let Some(tab) = self.docs[index].synth.as_deref_mut() else { return false };
        let written = file::save(path, &file::write(tab.patch(), tab.name(), tab.rest()));
        let done = written.is_ok();
        match written {
            Ok(()) => {
                tab.mark_saved(path);
                tab.library.look_again();
                tab.said = Some((tf!("Saved {}.", path.display()), false));
                // A sound that was waiting for this one to be saved takes its place.
                tab.go_on();
            }
            Err(why) => tab.said = Some((why, true)),
        }
        self.docs[index].disk_stamp = super::file_stamp(path);
        self.synth_names(index);
        done
    }

    /// What a picture of the synthesizer can be told, with semicolons between: "simple", "full", "synth=1" for
    /// the analogue one, a part of the Full page ("filter", "loudness", "pitch", "waves", "routes", "whole"), "op=3", "sound=4", "dx7=5" for an arrangement, "playing"
    /// for a chord held on a keyboard that isn't there, "learning", "surprise", "trouble" and "asks".
    pub(super) fn synth_screenshot_step(&mut self, value: &str) {
        if !self.synth_front() {
            self.open_synth(SynthTab::default());
        }
        let Some(tab) = self.synth_tab() else { return };
        for step in value.split(';') {
            let (what, number) = step.split_once('=').map_or((step, 0), |(what, n)| (what, n.parse::<usize>().unwrap_or(0)));
            match what {
                "simple" => tab.page = Page::Simple,
                "full" => tab.page = Page::Full,
                "op" => (tab.chosen, tab.section) = (number.clamp(1, 6) - 1, Section::Operator),
                "synth" => tab.change_synth(crate::fm::patch::Synth::of(number as f32)),
                "loudness" => tab.section = Section::Loudness,
                "filter" => tab.section = Section::Filter,
                "pitch" => tab.section = Section::Pitch,
                "waves" => tab.section = Section::Waves,
                "routes" => tab.section = Section::Routes,
                "whole" => tab.section = Section::Whole,
                "sound" => tab.choose_ours(number),
                "voice" => tab.choose_voice(number),
                "dx7" => tab.arrange(number.max(1) - 1),
                "arrangements" => tab.arrangements_for_picture(),
                "surprise" => tab.surprise(7),
                "trouble" => tab.playing.trouble = Some(tr("There are no speakers or headphones to play through.").to_string()),
                "asks" => tab.ask_for_picture(),
                "playing" | "learning" => tab.play_for_picture(what == "learning"),
                _ => {}
            }
        }
    }
}

#[cfg(test)]
#[path = "synth_host_tests.rs"]
mod tests;
