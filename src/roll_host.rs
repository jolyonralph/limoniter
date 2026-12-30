//! The piano roll as a tab: opening and saving songs, its keys, and what it asks the program for. What it looks like is
//! `roll::ui`, the song is `midi_doc`, and how it's heard is `roll::playing`.

use super::*;
use crate::i18n::{tf, tr};
use crate::midi_doc::{MidiSong, text};
use crate::roll::{Act, RollTab};

impl Limoniter {
    pub(super) fn roll_front(&self) -> bool {
        self.docs.get(self.active).is_some_and(|d| d.roll.is_some())
    }

    pub(super) fn roll_tab(&mut self) -> Option<&mut RollTab> {
        self.docs.get_mut(self.active).and_then(|d| d.roll.as_deref_mut())
    }

    /// File, New, Music, MIDI song.
    pub(super) fn new_roll(&mut self) {
        let taken = |name: &str| self.docs.iter().any(|d| d.roll.is_some() && d.untitled == name);
        let name = (1..).map(|n| if n == 1 { tr("New song").to_string() } else { tf!("New song {}", n) }).find(|n| !taken(n)).unwrap_or_default();
        self.open_roll(RollTab::new(MidiSong::new(), None, name));
    }

    pub(super) fn open_roll(&mut self, mut tab: RollTab) {
        if self.no_file() || self.docs.len() == 1 && self.docs[0].is_blank() {
            self.docs.clear();
        }
        if self.screenshot.is_some() {
            // Nothing's to be heard from a picture, or from a test.
            tab.silent_for_picture();
        }
        tab.samples.root = self.sample_folder();
        self.docs.push(Document::of_roll(tab));
        self.active = self.docs.len() - 1;
        self.pending_focus = true;
    }

    /// Where the sample library is, once it has a place.
    fn sample_folder(&self) -> Option<PathBuf> {
        self.library_ready().then(|| self.library().root)
    }

    /// The MIDI file in front, shown by its preview, opened to be worked on. As it's shown if it's been changed, and
    /// otherwise as its file. A module's notes are made into a song (`module_in_roll`).
    pub(super) fn edit_in_roll(&mut self) {
        if !self.front_is_midi() {
            self.module_in_roll();
            return;
        }
        let doc = &self.docs[self.active];
        let path = doc.path.clone().filter(|p| !doc.is_modified() && p.is_file());
        if let Some(at) = path.as_ref().and_then(|p| self.docs.iter().position(|d| d.roll.is_some() && d.path.as_ref() == Some(p))) {
            self.active = at;
            self.pending_focus = true;
            return;
        }
        let opened = match path {
            Some(path) => RollTab::open(&path),
            None => MidiSong::read(&self.front_bytes()).map(|song| RollTab::new(song, None, self.docs[self.active].name())),
        };
        match opened {
            Ok(tab) => {
                self.silence_music();
                self.open_roll(tab);
            }
            Err(why) => self.message("Piano roll", why),
        }
    }

    /// A .limsong opened as any other file is.
    pub(super) fn open_roll_file(&mut self, path: &Path) -> bool {
        match RollTab::open(path) {
            Ok(tab) => {
                self.open_roll(tab);
                self.note_recent_file(path);
                true
            }
            Err(why) => {
                self.message("Piano roll", why);
                false
            }
        }
    }

    /// The tab for a song whose file has been changed by something else.
    pub(super) fn reopened_roll(&self, path: &Path) -> Result<Document, String> {
        let mut tab = RollTab::open(path)?;
        if self.screenshot.is_some() {
            tab.silent_for_picture();
        }
        tab.samples.root = self.sample_folder();
        Ok(Document::of_roll(tab))
    }

    pub(super) fn roll_view(&mut self, ui: &mut Ui) {
        let index = self.active;
        // Settings has a page that wants the speakers and the keyboards too, and may teach them something.
        let away = matches!(self.dialog, Dialog::Settings(_)) || self.module_maker.is_some();
        let Some(tab) = self.docs[index].roll.as_deref_mut() else { return };
        tab.draw(ui, away);
        for act in std::mem::take(&mut tab.acts) {
            self.roll_act(index, act);
        }
    }

    /// At the start of each frame, for every piano roll: those not in front give up the speakers.
    pub(super) fn rolls_before_frame(&mut self, ctx: &egui::Context) {
        for index in 0..self.docs.len() {
            if let Some(tab) = self.docs[index].roll.as_deref_mut() {
                tab.before_frame();
                if !tab.look_at_saving() {
                    ctx.request_repaint_after(Duration::from_millis(100));
                }
                self.roll_saved(index);
            }
        }
    }

    /// Takes note of a song that's been saved on its own thread.
    fn roll_saved(&mut self, index: usize) -> bool {
        let doc = &mut self.docs[index];
        let Some(path) = doc.roll.as_deref_mut().and_then(RollTab::take_saved) else { return false };
        doc.disk_stamp = super::file_stamp(&path);
        doc.path = Some(path.clone());
        self.note_recent_file(&path);
        true
    }

    /// Waits for a song that's being saved, for when it's about to be closed. False if it couldn't be.
    pub(super) fn wait_for_roll(&mut self, index: usize) -> bool {
        let Some(tab) = self.docs[index].roll.as_deref_mut().filter(|t| t.is_saving()) else { return true };
        while !tab.look_at_saving() {
            std::thread::sleep(Duration::from_millis(50));
        }
        // It may only have been a SoundFont that was being written.
        self.roll_saved(index) || !self.docs[index].is_modified()
    }

    /// Its own keys, after the menus have had theirs and before the shortcuts that mean something in a text.
    pub(super) fn roll_keys(&mut self, ctx: &egui::Context) {
        let free = matches!(self.dialog, Dialog::None) && self.module_maker.is_none() && self.pending.is_none() && !ctx.text_edit_focused() && !egui::Popup::is_any_open(ctx);
        let Some(tab) = self.roll_tab() else { return };
        tab.keys(ctx, free);
    }

    /// The Edit menu's commands that the piano roll has its own of. False for any other.
    pub(super) fn roll_command(&mut self, command: Command, ctx: &egui::Context) -> bool {
        let Some(tab) = self.roll_tab() else { return false };
        let copied = match command {
            Command::Undo => return { tab.undo(); true },
            Command::Redo => return { tab.redo(); true },
            Command::SelectAll => return { tab.pick_all(); true },
            // The clipboard's read by the window, and comes as a paste in the next frame.
            Command::Paste => return { ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste); true },
            Command::Copy => tab.copy(),
            Command::Cut => tab.cut(),
            _ => return false,
        };
        if let Some(words) = copied {
            ctx.copy_text(words);
        }
        true
    }

    fn roll_act(&mut self, index: usize, act: Act) {
        match act {
            Act::Save => _ = self.roll_save(index),
            Act::SaveAsSong => _ = self.roll_save_to(index, true),
            Act::KeepFonts => {
                let Some(tab) = self.docs[index].roll.as_deref_mut() else { return };
                tab.keep_fonts();
                if let Some(path) = tab.save_to.take() {
                    self.roll_write(index, &path);
                }
            }
            Act::SaveAnyway => {
                if let Some(path) = self.docs[index].roll.as_deref_mut().and_then(|t| t.save_to.take()) {
                    self.roll_write(index, &path);
                }
            }
            Act::Settings => self.dialog = Dialog::Settings(settings::WindowState { find: tr("MIDI keyboards").to_string(), focus: true, ..settings::WindowState::default() }),
            Act::ChooseFont => {
                let picked = crate::sys_dialogs::file_dialog().set_title(tr("Choose a SoundFont")).add_filter(tr("SoundFonts"), &["sf2", "SF2"]).pick_file();
                if let (Some(path), Some(tab)) = (picked, self.docs[index].roll.as_deref_mut()) {
                    tab.use_font(path);
                }
            }
            Act::SaveFont(at) => {
                let kept = self.docs[index].roll.as_deref().and_then(|t| t.playing.fonts.inside.fonts().get(at).cloned());
                let Some(kept) = kept else { return };
                let picked = crate::sys_dialogs::file_dialog().set_title(tr("Save this SoundFont")).add_filter(tr("SoundFonts"), &["sf2"]).set_file_name(kept.name()).save_file();
                if let (Some(path), Some(tab)) = (picked, self.docs[index].roll.as_deref_mut()) {
                    tab.save_font(kept, &path);
                }
            }
            Act::MakeModule => self.make_module(index),
            Act::OpenSamples => {
                let picked = crate::sys_dialogs::file_dialog().set_title(tr("Choose a module or a sound")).add_filter(tr("Modules and sounds"), &["mod", "xm", "a8m", "s3m", "it", "med", "mmd0", "mmd1", "mmd2", "mmd3", "wav", "aiff", "aif", "flac", "ogg", "mp3", "iff", "8svx"]).pick_file();
                if let (Some(path), Some(tab)) = (picked, self.docs[index].roll.as_deref_mut()) {
                    tab.open_samples(&path);
                }
            }
            Act::OpenSound => {
                let picked = crate::sys_dialogs::file_dialog().set_title(tr("Choose a synthesizer sound")).set_directory(crate::synth::library::folder()).add_filter(tr("Limoniter synthesizer sound"), &[crate::synth::file::ENDING]).pick_file();
                if let (Some(path), Some(tab)) = (picked, self.docs[index].roll.as_deref_mut()) {
                    tab.use_sound_file(&path);
                }
            }
        }
    }

    // Saving.

    pub(super) fn roll_save(&mut self, index: usize) -> bool {
        match self.docs[index].path.clone() {
            Some(path) => self.roll_ask_or_write(index, &path),
            None => self.roll_save_as(index),
        }
    }

    /// Saves it, unless that would leave something out, when the person's asked first.
    pub(super) fn roll_ask_or_write(&mut self, index: usize, path: &Path) -> bool {
        let Some(tab) = self.docs[index].roll.as_deref_mut() else { return false };
        if let Some(words) = tab.would_lose(path) {
            tab.asks = Some(words);
            tab.save_to = Some(path.to_path_buf());
            // It may have been asked to close or save from another tab.
            self.active = index;
            return false;
        }
        self.roll_write(index, path)
    }

    pub(super) fn roll_save_as(&mut self, index: usize) -> bool {
        self.roll_save_to(index, false)
    }

    /// Asks where. `song` is for a .limsong and nothing else.
    fn roll_save_to(&mut self, index: usize, song: bool) -> bool {
        let Some(tab) = self.docs[index].roll.as_deref() else { return false };
        let title = tab.title();
        let was_midi = tab.path().is_some_and(|p| crate::midi_file::named_as_midi(&p.to_string_lossy()));
        let stem = Path::new(&title).file_stem().map_or_else(|| title.clone(), |s| s.to_string_lossy().into_owned());
        let as_midi = was_midi && !song;
        let mut dialog = crate::sys_dialogs::file_dialog().set_title(tr("Save the song"));
        if let Some(folder) = tab.path().and_then(Path::parent) {
            dialog = dialog.set_directory(folder);
        }
        let (midi, own) = ((tr("MIDI file"), ["mid", "midi"]), (tr("Limoniter song, with its instruments"), [text::ENDING]));
        let dialog = match (song, as_midi) {
            (true, _) => dialog.add_filter(own.0, &own.1),
            (_, true) => dialog.add_filter(midi.0, &midi.1).add_filter(own.0, &own.1),
            _ => dialog.add_filter(own.0, &own.1).add_filter(midi.0, &midi.1),
        };
        let ending = if as_midi { "mid" } else { text::ENDING };
        let Some(path) = dialog.set_file_name(format!("{stem}.{ending}")).save_file() else { return false };
        let known = path.extension().is_some_and(|e| e.eq_ignore_ascii_case(text::ENDING)) || crate::midi_file::named_as_midi(&path.to_string_lossy());
        let path = if known {
            path
        } else {
            let path = PathBuf::from(format!("{}.{ending}", path.display()));
            // The box asked about the name as it was typed, not about this one.
            if path.exists() {
                if let Some(tab) = self.docs[index].roll.as_deref_mut() {
                    tab.said = Some((tf!("{} is there already. Choose it in the box to save over it, or give another name.", path.display()), true));
                }
                return false;
            }
            path
        };
        self.roll_ask_or_write(index, &path)
    }

    pub(super) fn roll_write(&mut self, index: usize, path: &Path) -> bool {
        let doc = &mut self.docs[index];
        let Some(tab) = doc.roll.as_deref_mut() else { return false };
        let saved = tab.save(path);
        if saved.is_ok() && tab.is_saving() {
            // The rest is done when it has been: see `roll_saved`.
            return true;
        }
        let done = saved.is_ok();
        tab.said = Some(match saved {
            Ok(()) => (tf!("Saved {}.", path.display()), false),
            Err(why) => (why, true),
        });
        if done {
            doc.path = Some(path.to_path_buf());
            doc.disk_stamp = super::file_stamp(path);
            self.note_recent_file(path);
        }
        done
    }

    /// What a picture of the piano roll can be told, with semicolons between: "new", "track=2", "font=A.sf2", "keep=1", "keeping", "save=A.limsong", "all", "fm=3" for a
    /// sound for the chosen track, "made", "at=960" for the place, "playing", "loop=0-3840", "draw", "row=20", "snap=8",
    /// "asks", "said" and "trouble".
    pub(super) fn roll_screenshot_step(&mut self, value: &str) {
        if !self.roll_front() {
            if self.front_is_midi() { self.edit_in_roll() } else { self.new_roll() }
        }
        let Some(tab) = self.roll_tab() else { return };
        value.split(';').for_each(|step| tab.picture_step(step));
    }
}

impl Document {
    fn of_roll(tab: RollTab) -> Document {
        let mut doc = Document::new(tab.title());
        doc.text.read_only = true;
        doc.path = tab.path().map(Path::to_path_buf);
        doc.disk_stamp = doc.path.as_deref().and_then(super::file_stamp);
        doc.roll = Some(Box::new(tab));
        doc
    }
}

#[cfg(test)]
#[path = "roll_host_tests.rs"]
mod tests;
