//! Keeping SoundFonts in the song's own file: what's chosen about it, what each choice would come to, and saving, which
//! may take a while and so is done on a thread of its own. The file is `midi_doc::inside`'s.

use super::RollTab;
use crate::i18n::{tf, tr};
use crate::midi_doc::inside::{self, Filed, Kept, Want, Written};
use crate::midi_doc::setup::Keep;
use crate::midi_play::studio;
use crate::soundfont::Words;
use crate::soundfont::packed::{Fail, Watch};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, mpsc};

/// What some work came to.
enum Came {
    /// The song's saved, as this text, with this for its own programs.
    Song(Written, String, Option<PathBuf>),
    Font,
}

/// A song or a SoundFont being written.
struct Saving {
    watch: Arc<Watch>,
    path: PathBuf,
    words: String,
    done: mpsc::Receiver<Result<Came, Fail>>,
}

/// What's known so far of how big the song would be.
#[derive(Clone, Default)]
pub struct Sizes {
    /// For `Keep::ALL`: how many bytes and whether that's certain, or why it can't be told.
    pub of: [Option<Result<(u64, bool), String>>; 3],
    pub fonts: Vec<About>,
}

/// One of the song's SoundFonts, for the window that asks.
#[derive(Clone)]
pub struct About {
    pub path: PathBuf,
    pub sounds: usize,
    /// It's in the song's file, and whether that's the whole of it.
    pub kept: Option<bool>,
    /// It came in the song, so it can be saved as a file, whatever's been saved since.
    pub came: bool,
    pub here: bool,
    pub words: Words,
}

struct Sizing {
    /// The song and its SoundFonts as they were.
    version: (u64, u64),
    watch: Arc<Watch>,
    sizes: Arc<Mutex<Sizes>>,
}

impl Drop for Sizing {
    fn drop(&mut self) {
        self.watch.stop();
    }
}

#[derive(Default)]
pub struct Keeping {
    saving: Option<Saving>,
    sizing: Option<Sizing>,
    /// The file as it was opened or last saved, if it had SoundFonts in it.
    pub filed: Option<Arc<Filed>>,
    /// The window that asks what's to be kept.
    pub open: bool,
    /// A song that's been saved since it was last asked, and where.
    saved: Option<PathBuf>,
    /// What's wrong with what came in the song's file has been told.
    told: usize,
}

impl Keeping {
    /// It's been saved as plain text, so there's no SoundFont in its file now.
    pub(super) fn saved_without(&mut self) {
        (self.filed, self.sizing) = (None, None);
    }
}

impl Drop for Keeping {
    fn drop(&mut self) {
        if let Some(saving) = &self.saving {
            saving.watch.stop();
        }
    }
}

impl RollTab {
    fn folder(&self) -> Option<PathBuf> {
        self.path.as_deref().and_then(Path::parent).map(Path::to_path_buf)
    }

    /// The SoundFonts the song plays, and where they are.
    pub(super) fn wants(&self) -> Vec<Want> {
        let fonts = &self.playing.fonts;
        let folder = self.folder();
        let wants = studio::asked(&self.song, &self.shown.layout, fonts.for_programs().as_deref());
        let want = |(path, sounds): (PathBuf, _)| {
            let file = Some(fonts.file(&path, folder.as_deref())).filter(|f| f.is_file());
            Want { sounds, file, kept: fonts.inside.find(&path).cloned(), bank: fonts.ready(&path), path }
        };
        wants.into_iter().map(want).collect()
    }

    /// The names of the song's SoundFonts. There's no window to ask about if there are none.
    pub fn plays_fonts(&self) -> bool {
        let by_programs = || self.shown.layout.seats.iter().any(|s| s.instrument == crate::midi_doc::setup::Instrument::Song) && self.playing.fonts.for_programs().is_some();
        self.song.tracks.iter().any(|t| matches!(t.setup.instrument, crate::midi_doc::setup::Instrument::Font(_))) || by_programs()
    }

    pub fn keep(&self) -> Keep {
        self.song.keep
    }

    pub fn set_keep(&mut self, keep: Keep) {
        self.song.set_keep(keep);
    }

    // Saving.

    /// Whether saving it here has SoundFonts to put in, and so is done on a thread.
    pub(super) fn saves_with_fonts(&self, path: &Path) -> bool {
        super::is_song_file(path) && self.song.keep != Keep::No && !self.wants().is_empty()
    }

    /// The SoundFonts that'd be gone if the song were saved without any, as they're only in its file.
    fn only_here(&self) -> Vec<Want> {
        self.wants().into_iter().filter(|w| w.kept.is_some() && w.file.is_none()).collect()
    }

    pub(super) fn would_lose_fonts(&self) -> Option<String> {
        if self.song.keep != Keep::No {
            return None;
        }
        let names: Vec<String> = self.only_here().iter().map(|w| inside::file_name(&w.path)).collect();
        (!names.is_empty()).then(|| tf!("These SoundFonts aren't on this computer, only in the song: {}. The song's set not to keep them, so saving it would leave them out.", names.join(", ")))
    }

    /// Keeps as much of each as there is.
    pub fn keep_fonts(&mut self) {
        let whole = self.only_here().iter().any(|w| w.kept.as_ref().is_some_and(|k| k.about.sounds.is_none()));
        self.set_keep(if whole { Keep::Whole } else { Keep::Used });
    }

    pub(super) fn save_with_fonts(&mut self, path: &Path) -> Result<(), String> {
        if self.is_saving() {
            return Err(tr("It's still being saved.").to_string());
        }
        let wants = self.wants();
        // Only if it's for something in the song.
        let midi_font = self.playing.fonts.for_programs().filter(|p| wants.iter().any(|w| w.path == *p));
        let job = self.song.save_with_fonts(path, wants, midi_font.as_deref(), &self.playing.fonts.inside, self.keeping.filed.clone())?;
        self.start(path, tr("Saving the song with its SoundFonts").to_string(), move |watch| {
            let written = job.run(watch)?;
            Ok(Came::Song(written, job.text, midi_font))
        });
        Ok(())
    }

    /// Writes a SoundFont that came in the song as a file again.
    pub fn save_font(&mut self, kept: Arc<Kept>, path: &Path) {
        if self.is_saving() {
            return;
        }
        let to = path.to_path_buf();
        self.start(path, tf!("Saving {}", inside::file_name(path)), move |watch| inside::write_font(&kept, &to, watch).map(|()| Came::Font));
    }

    fn start(&mut self, path: &Path, words: String, work: impl FnOnce(&Watch) -> Result<Came, Fail> + Send + 'static) {
        let watch = Arc::new(Watch::default());
        let (send, done) = mpsc::channel();
        let theirs = watch.clone();
        std::thread::spawn(move || _ = send.send(work(&theirs)));
        self.keeping.saving = Some(Saving { watch, path: path.to_path_buf(), words, done });
    }

    pub fn is_saving(&self) -> bool {
        self.keeping.saving.is_some()
    }

    /// What's being saved, and how far it's come.
    pub(super) fn saving_words(&self) -> Option<(String, f32)> {
        self.keeping.saving.as_ref().map(|s| (s.words.clone(), s.watch.progress()))
    }

    pub fn stop_saving(&mut self) {
        if let Some(saving) = &self.keeping.saving {
            saving.watch.stop();
        }
    }

    /// Sees whether it's been saved. True if it has, or there was nothing to see.
    pub fn look_at_saving(&mut self) -> bool {
        self.look_at_kept();
        let Some(saving) = &self.keeping.saving else { return true };
        let came = match saving.done.try_recv() {
            Ok(came) => came,
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(mpsc::TryRecvError::Disconnected) => Err(Fail::Wrong(tf!("{} couldn't be saved.", saving.path.display()))),
        };
        let path = saving.path.clone();
        self.keeping.saving = None;
        match came {
            Ok(Came::Song(written, text, midi_font)) => {
                self.song.saved_with_fonts(&text, midi_font.as_deref());
                (self.keeping.filed, self.keeping.sizing) = (Some(Arc::new(written.filed)), None);
                self.path = Some(path.clone());
                self.said = Some(if written.missing.is_empty() {
                    (tf!("Saved {}.", path.display()), false)
                } else {
                    (tf!("Saved {}. These SoundFonts aren't on this computer, so they aren't in it: {}.", path.display(), written.missing.join(", ")), true)
                });
                self.keeping.saved = Some(path);
            }
            Ok(Came::Font) => self.said = Some((tf!("Saved {}.", path.display()), false)),
            Err(Fail::Stopped) => self.said = Some((tr("Nothing was saved, and the file's as it was.").to_string(), true)),
            Err(Fail::Wrong(why)) => self.said = Some((why, true)),
        }
        true
    }

    /// Where the song's just been saved, once.
    pub fn take_saved(&mut self) -> Option<PathBuf> {
        self.keeping.saved.take()
    }

    /// Tells of anything wrong with the SoundFonts that came in the file, as each is read.
    fn look_at_kept(&mut self) {
        let wrong: Vec<String> = self.playing.fonts.inside.fonts().iter().filter_map(|k| k.trouble()).collect();
        if wrong.len() > self.keeping.told {
            self.keeping.told = wrong.len();
            if let Some(path) = self.keeping.filed.as_ref().map(|f| f.path().to_path_buf()) {
                // What there was of it is still there to be saved somewhere else.
                self.song.harmed(&path, wrong.clone());
            }
            self.said = Some((wrong.join(" "), true));
        }
    }

    // How big it'd be.

    /// What's known of it. It's begun again if the song's changed.
    pub(super) fn sizes(&mut self) -> Sizes {
        let version = (self.version, self.playing.fonts.arrived);
        if self.keeping.sizing.as_ref().is_none_or(|s| s.version != version) {
            let (wants, text, filed) = (self.wants(), self.song.text().len() as u64, self.keeping.filed.clone());
            let (watch, sizes) = (Arc::new(Watch::default()), Arc::new(Mutex::new(Sizes::default())));
            let (theirs, put) = (watch.clone(), sizes.clone());
            std::thread::spawn(move || {
                let tell = |f: &dyn Fn(&mut Sizes)| f(&mut put.lock().unwrap_or_else(PoisonError::into_inner));
                let about = |w: &Want| About { path: w.path.clone(), sounds: w.sounds.len(), kept: filed.as_ref().and_then(|f| f.holds(&w.path)), came: w.kept.is_some(), here: w.file.is_some(), words: w.words().unwrap_or_default() };
                let fonts: Vec<About> = wants.iter().map(about).collect();
                tell(&|s| (s.fonts, s.of[0]) = (fonts.clone(), Some(Ok((text, true)))));
                // A near enough answer for each, and then for any that isn't certain, the real one.
                for (i, keep, soon) in [(1, Keep::Used, true), (2, Keep::Whole, true), (1, Keep::Used, false), (2, Keep::Whole, false)] {
                    if !soon && !matches!(put.lock().unwrap_or_else(PoisonError::into_inner).of[i], Some(Ok((_, false)))) {
                        continue;
                    }
                    let size = match inside::size(&wants, keep, soon, &theirs) {
                        Ok((size, sure)) => Ok((size + text, sure)),
                        Err(Fail::Wrong(why)) => Err(why),
                        Err(Fail::Stopped) => return,
                    };
                    tell(&|s| s.of[i] = Some(size.clone()));
                }
            });
            self.keeping.sizing = Some(Sizing { version, watch, sizes });
        }
        self.keeping.sizing.as_ref().map(|s| s.sizes.lock().unwrap_or_else(PoisonError::into_inner).clone()).unwrap_or_default()
    }

    /// The window's shut, so nobody's waiting to be told.
    pub(super) fn forget_sizes(&mut self) {
        self.keeping.sizing = None;
    }

    /// For a picture of the window, once it has something to say.
    pub(super) fn picture_of_keeping(&mut self) {
        self.keeping.open = true;
        for _ in 0..200 {
            self.playing.fonts.look();
            self.look_at_font();
            self.look_again();
            if self.font_coming.is_none() && self.sizes().of.iter().all(|s| matches!(s, Some(Ok(_)))) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
}
