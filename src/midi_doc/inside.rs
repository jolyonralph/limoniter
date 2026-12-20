//! SoundFonts kept inside a song's own file, so that it plays as it should where nobody has them. A .limsong with any
//! is a zip: the first file in it is the song, as the same text as ever, and each SoundFont has a folder of its own
//! (`soundfont::packed`). Both are opened by the same ending, and told apart by how they begin.
//!
//! What a folder holds is told by the files in it, so there's room beside `fonts` for other kinds of sounds.

use super::setup::Keep;
use super::{MidiSong, text, write_over};
use crate::i18n::{tf, tr};
use crate::soundfont::SoundFont;
use crate::soundfont::packed::{self, About, Fail, Print, Sounds, Source, Watch, Whole};
use crate::soundfont::player::{Bank, ready};
use crate::zip_pack::{Reader, STORED, Writer};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime};

/// The song's own text, first in the file.
const SONG: &str = "song.txt";
const FONTS: &str = "fonts/";

/// Whether a file begins as one of these does, and not as text.
pub fn looks_like(head: &[u8]) -> bool {
    head.starts_with(b"PK\x03\x04")
}

/// A SoundFont that was in the song's file when it was opened. It's unpacked into memory on a thread of its own.
pub struct Kept {
    pub about: About,
    folder: String,
    loaded: OnceLock<Result<Arc<Whole>, String>>,
    /// The samples of it that are damaged, which are silent.
    damaged: OnceLock<Vec<String>>,
    /// Once the song's closed, there's no need to go on.
    watch: Watch,
}

impl Kept {
    /// The file it was, without its folders.
    pub fn name(&self) -> String {
        file_name(&self.about.path)
    }

    pub fn loaded(&self) -> Option<&Result<Arc<Whole>, String>> {
        self.loaded.get()
    }

    /// What's wrong with it, once it's known.
    pub fn trouble(&self) -> Option<String> {
        if let Err(why) = self.loaded()? {
            return Some(format!("{}: {why}", self.name()));
        }
        let bad = self.damaged.get().filter(|bad| !bad.is_empty())?;
        let some = bad[..bad.len().min(6)].join(", ");
        Some(if bad.len() > 6 { tf!("{}: these samples are damaged, and silent: {}, and {} more.", self.name(), some, bad.len() - 6) } else { tf!("{}: these samples are damaged, and silent: {}.", self.name(), some) })
    }

    /// Waits for it, which is for a thread that has nothing else to do.
    pub fn wait(&self, watch: &Watch) -> Result<Arc<Whole>, Fail> {
        loop {
            if let Some(loaded) = self.loaded() {
                return loaded.clone().map_err(Fail::Wrong);
            }
            if watch.stopped() {
                return Err(Fail::Stopped);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

pub fn file_name(path: &Path) -> String {
    // It may be another kind of computer's path.
    path.to_string_lossy().rsplit(['/', '\\']).next().unwrap_or_default().to_string()
}

/// The SoundFonts that came in a song, all let go of together.
#[derive(Clone, Default)]
pub struct Inside {
    fonts: Arc<Fonts>,
}

#[derive(Default)]
struct Fonts(Vec<Arc<Kept>>);

impl Drop for Fonts {
    fn drop(&mut self) {
        self.0.iter().for_each(|kept| kept.watch.stop());
    }
}

impl Inside {
    pub fn fonts(&self) -> &[Arc<Kept>] {
        &self.fonts.0
    }

    pub fn find(&self, path: &Path) -> Option<&Arc<Kept>> {
        self.fonts().iter().find(|kept| kept.about.path == path)
    }
}

/// What a SoundFont in a file was made from, so that it needn't be packed again if it's wanted just the same.
#[derive(Clone, Debug, PartialEq)]
enum Origin {
    File(PathBuf, u64, Option<SystemTime>),
    /// One that came in the song, by its folder there.
    Kept(String),
}

#[derive(Clone, Debug, PartialEq)]
struct Key {
    origin: Origin,
    /// None is the whole of it.
    sounds: Option<Sounds>,
}

/// A file with SoundFonts in it, as it was left.
#[derive(Clone)]
pub struct Filed {
    path: PathBuf,
    stamp: Option<(u64, SystemTime)>,
    fonts: Vec<(Key, String, About)>,
}

impl Filed {
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Whether the SoundFont the song calls this is in it, and if so whether that's the whole of it.
    pub fn holds(&self, path: &Path) -> Option<bool> {
        self.fonts.iter().find(|(.., about)| about.path == path).map(|(.., about)| about.sounds.is_none())
    }
}

fn stamp(path: &Path) -> Option<(u64, SystemTime)> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.len(), meta.modified().ok()?))
}

/// A song opened, with whatever was in its file.
pub struct Opened {
    pub song: MidiSong,
    pub inside: Inside,
    pub filed: Option<Arc<Filed>>,
}

/// Opens a song's own file of either kind. Its SoundFonts are still being read when this comes back.
pub fn open(path: &Path) -> Result<Opened, String> {
    let wrong = |e: std::io::Error| tf!("{} couldn't be read ({}).", path.display(), e);
    let file = std::fs::File::open(path).map_err(wrong)?;
    let mut head = [0u8; 4];
    let is_zip = std::io::Read::read_exact(&mut &file, &mut head).is_ok() && looks_like(&head);
    if !is_zip {
        return Ok(Opened { song: MidiSong::open_text(path)?, inside: Inside::default(), filed: None });
    }
    let zip = Reader::open(file).map_err(wrong)?;
    let mut damage = Vec::new();
    let whole = zip.read(SONG, text::MOST);
    if whole.is_none() {
        damage.push(tr("The song itself is damaged.").to_string());
    }
    // It's not packed, so if it's damaged there may still be most of it.
    let bytes = whole.or_else(|| zip.packed(SONG).filter(|(_, method, body)| *method == STORED && body.len() as u64 <= text::MOST).map(|p| p.2));
    let bytes = bytes.ok_or_else(|| tf!("{}: there's no song in it that can be read.", path.display()))?;
    let mut song = MidiSong::read_text(&String::from_utf8_lossy(&bytes)).map_err(|why| format!("{}: {why}", path.display()))?;

    let mut folders: Vec<String> = zip.names().filter_map(|n| n.strip_prefix(FONTS)?.split_once('/')).map(|(folder, _)| folder.to_string()).collect::<BTreeSet<_>>().into_iter().collect();
    folders.sort_by_key(|f| (f.parse::<u32>().unwrap_or(u32::MAX), f.clone()));
    let mut fonts = Vec::new();
    for folder in folders.iter().map(|f| format!("{FONTS}{f}")) {
        match packed::about(&zip, &folder) {
            Some(about) => fonts.push(Arc::new(Kept { about, folder, loaded: OnceLock::new(), damaged: OnceLock::new(), watch: Watch::default() })),
            // Only a file that's cut short has one that was never finished, or one that's been given up.
            None => damage.push(tf!("What it has in {} can't be read.", folder)),
        }
    }
    if zip.pieced {
        damage.push(tr("The end of the file is missing.").to_string());
    }
    song.harmed(path, damage);
    let filed = Filed { path: path.to_path_buf(), stamp: stamp(path), fonts: fonts.iter().map(|k| (Key { origin: Origin::Kept(k.folder.clone()), sounds: k.about.sounds.clone() }, k.folder.clone(), k.about.clone())).collect() };
    let inside = Inside { fonts: Arc::new(Fonts(fonts.clone())) };
    std::thread::spawn(move || {
        for kept in fonts {
            // Nothing in a damaged file should leave the song waiting for ever.
            let unpacked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| packed::unpack(&zip, &kept.folder, &kept.about, &kept.watch)));
            let loaded = match unpacked {
                Ok(Ok((whole, bad))) => {
                    _ = kept.damaged.set(bad);
                    Ok(Arc::new(whole))
                }
                Ok(Err(Fail::Wrong(why))) => Err(why),
                Ok(Err(Fail::Stopped)) => Err(String::new()),
                Err(_) => Err(tr("What the song has of it is damaged.").to_string()),
            };
            _ = kept.loaded.set(loaded);
        }
    });
    Ok(Opened { song, inside, filed: Some(Arc::new(filed)) })
}

/// A SoundFont the song plays, and where it's to be had.
#[derive(Clone)]
pub struct Want {
    /// What the song calls it by.
    pub path: PathBuf,
    /// The sounds of it the song asks for.
    pub sounds: Sounds,
    /// Its file, if that's here.
    pub file: Option<PathBuf>,
    pub kept: Option<Arc<Kept>>,
    /// It, if it's been read already.
    pub bank: Option<Arc<Bank>>,
}

/// One that's ready to be packed, or one that needn't be.
struct Chosen {
    source: Source,
    about: About,
}

impl Want {
    /// Waits until it's known whether the one in the song's file can be read.
    fn settle(&self, watch: &Watch) -> Result<(), Fail> {
        match self.kept.as_ref().map(|k| k.wait(watch)) {
            Some(Err(Fail::Stopped)) => Err(Fail::Stopped),
            _ if watch.stopped() => Err(Fail::Stopped),
            _ => Ok(()),
        }
    }

    /// Whether it's to come from the song's own file: the one that came in it, unless that's only a part and more's
    /// wanted than it has.
    fn its_kept(&self, keep: Keep) -> Option<&Arc<Kept>> {
        let kept = self.kept.as_ref().filter(|k| !matches!(k.loaded(), Some(Err(_))))?;
        let enough = match &kept.about.sounds {
            None => true,
            Some(has) => keep == Keep::Used && self.sounds.is_subset(has),
        };
        (enough || self.file.is_none()).then_some(kept)
    }

    fn key(&self, keep: Keep) -> Option<Key> {
        let sounds = (keep == Keep::Used).then(|| self.sounds.clone());
        match self.its_kept(keep) {
            // What there is of it is all there is.
            Some(kept) if keep == Keep::Whole => Some(Key { origin: Origin::Kept(kept.folder.clone()), sounds: kept.about.sounds.clone() }),
            Some(kept) => Some(Key { origin: Origin::Kept(kept.folder.clone()), sounds }),
            None => {
                let file = self.file.as_ref()?;
                let (len, at) = stamp(file)?;
                Some(Key { origin: Origin::File(file.clone(), len, Some(at)), sounds })
            }
        }
    }

    fn choose(&self, keep: Keep, watch: &Watch) -> Result<Option<Chosen>, Fail> {
        let named = |why: String| Fail::Wrong(format!("{}: {why}", file_name(&self.path)));
        let about = |print: Print, sounds: Option<Sounds>| About::new(&self.path, print, sounds);
        if let Some(kept) = self.its_kept(keep) {
            let whole = kept.wait(watch)?;
            let as_it_is = keep == Keep::Whole || kept.about.sounds.as_ref() == Some(&self.sounds);
            if !as_it_is
                && let Ok(part) = crate::soundfont::part::cut(&Source::Whole(whole.clone()), &ready(whole.font.clone()), &self.sounds)
            {
                return Ok(Some(Chosen { source: Source::Whole(Arc::new(part)), about: about(kept.about.print, Some(self.sounds.clone())) }));
            }
            return Ok(Some(Chosen { source: Source::Whole(whole), about: about(kept.about.print, kept.about.sounds.clone()) }));
        }
        let Some(file) = &self.file else { return Ok(None) };
        let source = Source::open(file).map_err(named)?;
        let print = Print::of(file).unwrap_or_default();
        if keep == Keep::Used {
            let bank = match &self.bank {
                Some(bank) => bank.clone(),
                None => ready(crate::midi_song::load_font(file).map_err(named)?),
            };
            // One that can't have a part taken out is kept whole.
            if let Ok(part) = crate::soundfont::part::cut(&source, &bank, &self.sounds) {
                return Ok(Some(Chosen { source: Source::Whole(Arc::new(part)), about: about(print, Some(self.sounds.clone())) }));
            }
        }
        Ok(Some(Chosen { source, about: about(print, None) }))
    }
}

/// A song to be written with its SoundFonts in it.
pub struct Job {
    /// See `MidiSong::text_with_fonts`.
    pub text: String,
    pub keep: Keep,
    pub wants: Vec<Want>,
    /// Where the person asked for it, and the file that is (a link is followed).
    pub path: PathBuf,
    pub target: PathBuf,
    pub inside: Inside,
    /// What's been packed before.
    pub filed: Option<Arc<Filed>>,
}

/// What came of it: the file, and those SoundFonts that aren't here to be kept.
pub struct Written {
    pub filed: Filed,
    pub missing: Vec<String>,
}

impl Job {
    /// Writes it beside the file, which is only replaced once that's done.
    pub fn run(&self, watch: &Watch) -> Result<Written, Fail> {
        let mut missing = Vec::new();
        let mut fonts: Vec<(Key, String, About)> = Vec::new();
        write_over(&self.target, &self.path, |file| {
            let before = self.filed.as_ref().filter(|f| stamp(&f.path) == f.stamp);
            let old = before.and_then(|f| Reader::open(std::fs::File::open(&f.path).ok()?).ok());
            // All that has to be packed is known before any is, for telling how far it's come.
            let mut jobs = Vec::new();
            for want in &self.wants {
                want.settle(watch)?;
                let Some(key) = want.key(self.keep) else {
                    missing.push(file_name(&want.path));
                    continue;
                };
                let packed = before.and_then(|f| f.fonts.iter().find(|(k, ..)| *k == key)).filter(|_| old.is_some());
                let chosen = if packed.is_none() { want.choose(self.keep, watch)? } else { None };
                if let Some(chosen) = &chosen {
                    watch.expect(chosen.source.places().count() as u64 * 2);
                }
                jobs.push((want, key, packed, chosen));
            }
            let mut zip = Writer::new(std::io::BufWriter::with_capacity(1 << 20, file));
            zip.add_packed(SONG, STORED, crate::dev_hash::crc32(self.text.as_bytes()), self.text.len() as u64, self.text.as_bytes())?;
            let mut number = 0;
            let mut folder = || {
                number += 1;
                format!("{FONTS}{number}")
            };
            for (want, key, packed, mut chosen) in jobs {
                if let (Some((_, from, about)), Some(old)) = (packed, &old) {
                    let (to, mut about) = (folder(), about.clone());
                    about.path.clone_from(&want.path);
                    if packed::copy(old, from, &about, &to, &mut zip, watch)? {
                        fonts.push((key, to, about));
                        continue;
                    }
                    // It's been damaged since. What was copied of it belongs to no one now, and does no harm.
                    chosen = want.choose(self.keep, watch)?;
                }
                let Some(Chosen { source, about }) = chosen else { continue };
                let to = folder();
                let about = packed::pack(&source, about, &to, &mut zip, watch)?;
                fonts.push((key, to, about));
            }
            std::io::Write::flush(&mut zip.finish()?)?;
            // What's being replaced can't still be being read, on Windows.
            for kept in self.inside.fonts() {
                _ = kept.wait(watch);
            }
            if watch.stopped() { Err(Fail::Stopped) } else { Ok(()) }
        })?;
        Ok(Written { filed: Filed { path: self.path.clone(), stamp: stamp(&self.path), fonts }, missing })
    }
}

/// How big a song would be with its SoundFonts in it, and whether that's certain. Those that aren't here aren't
/// counted. `soon` is for a near enough answer.
pub fn size(wants: &[Want], keep: Keep, soon: bool, watch: &Watch) -> Result<(u64, bool), Fail> {
    let (mut all, mut certain) = (0, true);
    for want in wants {
        want.settle(watch)?;
        if let Some(chosen) = want.choose(keep, watch)? {
            let (size, sure) = packed::size(&chosen.source, soon, watch)?;
            (all, certain) = (all + size, certain && sure);
        }
    }
    Ok((all, certain))
}

/// Writes a SoundFont that came in a song as a file of its own.
pub fn write_font(kept: &Kept, path: &Path, watch: &Watch) -> Result<(), Fail> {
    let whole = kept.wait(watch)?;
    write_over(path, path, |file| {
        let mut out = std::io::BufWriter::with_capacity(1 << 20, file);
        whole.write(&mut out)?;
        std::io::Write::flush(&mut out)?;
        if watch.stopped() { Err(Fail::Stopped) } else { Ok(()) }
    })
}

impl Want {
    /// What it says of itself.
    pub fn words(&self) -> Option<crate::soundfont::Words> {
        if let Some(Ok(whole)) = self.kept.as_ref().and_then(|k| k.loaded()) {
            return Some(Source::Whole(whole.clone()).words());
        }
        Some(Source::open(self.file.as_ref()?).ok()?.words())
    }
}

/// For `studio`: a SoundFont that came in the song, as the player has it.
pub fn bank(kept: &Kept) -> Result<Arc<Bank>, String> {
    match kept.wait(&kept.watch) {
        Ok(whole) => Ok(ready(Arc::<SoundFont>::clone(&whole.font))),
        Err(Fail::Wrong(why)) => Err(why),
        Err(Fail::Stopped) => Err(String::new()),
    }
}

#[cfg(test)]
#[path = "inside_tests.rs"]
mod tests;
