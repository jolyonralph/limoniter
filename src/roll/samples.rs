//! The samples a track can be played with: the sample library's, and the instruments of a module or a sound file.

use super::RollTab;
use crate::i18n::{tf, tr};
use crate::instrument_library::{Instrument as Sound, Library};
use crate::midi_doc::sampled::Sampled;
use crate::midi_doc::setup::Instrument;
use crate::tracker::doc::Module;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How often the library's folder is looked at while its menu is open.
const LOOK: Duration = Duration::from_secs(3);

#[derive(Clone, Debug, PartialEq)]
pub enum Pick {
    /// A file of the library.
    Library(PathBuf),
    /// An instrument of the module that's been opened, from 1.
    Module(usize),
}

#[derive(Default)]
pub struct Samples {
    /// Where the sample library is, if it has a place yet.
    pub root: Option<PathBuf>,
    /// Its folders by name, the library's own being the first with no name, and the sounds of each.
    pub library: Vec<(String, Vec<(PathBuf, String)>)>,
    looked: Option<Instant>,
    /// The module last opened here, with its name, and its instruments that have sounds.
    pub module: Option<(String, Arc<Module>, Vec<(usize, String)>)>,
}

impl Samples {
    /// Finds what's in the library, if it's some time since that was done. Only the names are read.
    pub fn look(&mut self) {
        if self.looked.is_some_and(|at| at.elapsed() < LOOK) {
            return;
        }
        self.looked = Some(Instant::now());
        self.library.clear();
        let Some(library) = self.root.clone().map(Library::new) else { return };
        for folder in library.all_folders() {
            let files = library.path(&folder).ok().and_then(|p| std::fs::read_dir(p).ok());
            let mut sounds: Vec<(PathBuf, String)> = files
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| PathBuf::from(e.file_name()))
                .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("wav")))
                .map(|p| (folder.join(&p), p.file_stem().unwrap_or_default().to_string_lossy().into_owned()))
                .collect();
            sounds.sort_by_key(|(_, name)| name.to_lowercase());
            if !sounds.is_empty() {
                self.library.push((folder.display().to_string(), sounds));
            }
        }
    }

    fn get(&self, pick: &Pick) -> Result<Sampled, String> {
        match pick {
            Pick::Library(file) => {
                let root = self.root.clone().ok_or_else(|| tr("The sample library has no place yet.").to_string())?;
                Sampled::of_library(&Library::new(root).load(file)?)
            }
            Pick::Module(n) => {
                let (name, module, _) = self.module.as_ref().ok_or_else(|| tr("No module has been opened.").to_string())?;
                Sampled::of_module(module, *n, &tf!("{} {}", name, n), false)
            }
        }
    }
}

/// A module's instruments that have sounds, by number from 1. One with no name has its number.
pub fn instruments(module: &Module) -> Vec<(usize, String)> {
    (1..=module.slot_count())
        .filter(|n| {
            let i = n - 1;
            if module.target.is_amiga() { module.slots.get(i).is_some_and(|s| !s.data.is_empty()) } else { module.instruments.get(i).is_some_and(|i| i.samples.iter().any(|s| !s.data.is_empty())) }
        })
        .map(|n| {
            let name = if module.target.is_amiga() { module.slots[n - 1].name_text() } else { module.instruments[n - 1].name_text() };
            let name = name.trim();
            (n, if name.is_empty() { tf!("Instrument {}", n) } else { name.to_string() })
        })
        .collect()
}

impl RollTab {
    /// Gives the chosen track samples, which the song then keeps whole.
    pub fn use_samples(&mut self, pick: &Pick) {
        match self.samples.get(pick) {
            Ok(sound) => self.set_instrument(self.track, Instrument::Sampled(Arc::new(sound))),
            Err(why) => self.said = Some((why, true)),
        }
    }

    /// A module's instruments are listed in the menu from now on, and the chosen track has the first. A sound file's
    /// is the track's straight away.
    pub fn open_samples(&mut self, path: &Path) {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let done = std::fs::read(path).map_err(|e| tf!("{} couldn't be read ({}).", path.display(), e)).and_then(|bytes| {
            if !crate::music_export::is_module(&bytes, &name) {
                let sound = Sampled::of_library(&Sound::import(&bytes, &name, Some(path))?)?;
                self.set_instrument(self.track, Instrument::Sampled(Arc::new(sound)));
                return Ok(());
            }
            let (module, _) = Module::open(&bytes, &name)?;
            let all = instruments(&module);
            let first = all.first().ok_or_else(|| tr("There are no sounds in that module.").to_string())?.0;
            self.samples.module = Some((name.clone(), Arc::new(module), all));
            self.use_samples(&Pick::Module(first));
            self.said = Some((tf!("{}'s first instrument plays this track now. Its others are in the instrument menu, under Samples.", name), false));
            Ok(())
        });
        if let Err(why) = done {
            self.said = Some((why, true));
        }
    }
}
