//! Saved machines: a machine of one kind (a PC, an Amiga) with the settings it was made with and its own disks, kept
//! in a folder of its own, `machines/NAME` beside Limoniter's settings, so it can be copied or backed up whole.
//!
//! The folder holds `machine.txt`, a small text description (readable and editable by hand), and the disk images it
//! names: floppies and up to two hard disks. Nothing here knows about a particular emulator: the window's side
//! (`machine_host`) and the way a core is given the disks (`machine_launch`) use it, and so will the PC of Limoniter's
//! own (src/pc/), which reads its settings with [`Saved::setting`] and opens its disks through [`Saved::disk_paths`]
//! and `hard_disk::FileDisk`.
//!
//! The description:
//!
//! ```text
//! limoniter-machine 1
//! kind: pc
//! description: My XT, with DOS 3.3 on C:
//! last-used: 1766400000
//! copied-to: My XT copy
//! setting.model: IBM PC XT
//! floppy: dos33-disk1.img
//! disk: hd0.img
//! ```
//!
//! A lock file, `lock`, says a window has the machine running: a second window is refused until the first has let go
//! (or has been gone for [`STALE_SECONDS`], as after a crash).

#![allow(dead_code, reason = "the PC of Limoniter's own will use these disks, settings and locks")]

use std::path::{Path, PathBuf};

/// The first line of a description.
pub const MAGIC: &str = "limoniter-machine 1";
/// The description's file name.
pub const DESCRIPTION: &str = "machine.txt";
/// The most hard disks a machine has.
pub const MOST_DISKS: usize = 2;
/// A lock nobody has touched for this long is a crashed window's, and is taken over.
pub const STALE_SECONDS: u64 = 20;

/// The kinds of machine that can be saved, as the description names them.
pub const KINDS: [(&str, &str); 3] = [("pc", "PC (DOS)"), ("amiga", "Amiga"), ("mac", "Macintosh")];

/// A kind as it's named here, for what a description says.
pub fn known_kind(kind: &str) -> &'static str {
    KINDS.iter().map(|(k, _)| *k).find(|k| *k == kind).unwrap_or("amiga")
}

/// What a kind of machine is called.
pub fn kind_name(kind: &str) -> String {
    KINDS.iter().find(|(k, _)| *k == kind).map_or_else(|| kind.to_string(), |(_, name)| crate::i18n::tr(name).to_string())
}

/// The saved-machine kind of a machine Limoniter runs, if that kind can be saved.
pub fn kind_of(machine: crate::running::Machine) -> Option<&'static str> {
    match machine {
        crate::running::Machine::Pc => Some("pc"),
        crate::running::Machine::Amiga => Some("amiga"),
        crate::running::Machine::Mac => Some("mac"),
        _ => None,
    }
}

/// A saved machine: what its description says, and where it is.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Saved {
    pub name: String,
    pub kind: String,
    pub description: String,
    /// Seconds since 1970 when it was last run, 0 for never.
    pub last_used: u64,
    /// The machine made by the last Copy of this one, which Put back restores from.
    pub copied_to: Option<String>,
    /// Its settings (model, processor and speed, memory, graphics, sound, ROMs), in the order they were made.
    pub settings: Vec<(String, String)>,
    /// Floppy images in its folder, by file name.
    pub floppies: Vec<String>,
    /// Hard disk images in its folder, by file name: at most [`MOST_DISKS`].
    pub disks: Vec<String>,
    /// Its folder.
    pub folder: PathBuf,
}

impl Saved {
    /// A setting, if it has one.
    pub fn setting(&self, key: &str) -> Option<&str> {
        self.settings.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }

    pub fn set_setting(&mut self, key: &str, value: &str) {
        match self.settings.iter_mut().find(|(k, _)| k == key) {
            Some((_, v)) => *v = value.to_string(),
            None => self.settings.push((key.to_string(), value.to_string())),
        }
    }

    /// The paths of its hard disks, in order (C: first), whether or not the files are there yet.
    pub fn disk_paths(&self) -> Vec<PathBuf> {
        self.disks.iter().map(|d| self.folder.join(d)).collect()
    }

    #[allow(dead_code, reason = "for the PC of Limoniter's own to open a machine's floppies")]
    pub fn floppy_paths(&self) -> Vec<PathBuf> {
        self.floppies.iter().map(|d| self.folder.join(d)).collect()
    }

    /// The description as text.
    pub fn to_text(&self) -> String {
        let mut text = format!("{MAGIC}\nkind: {}\n", self.kind);
        let line = |text: &mut String, key: &str, value: &str| {
            // A line break in a value would end it early, so it's folded into a space.
            text.push_str(&format!("{key}: {}\n", value.replace(['\n', '\r'], " ")));
        };
        if !self.description.is_empty() {
            line(&mut text, "description", &self.description);
        }
        text.push_str(&format!("last-used: {}\n", self.last_used));
        if let Some(copy) = &self.copied_to {
            line(&mut text, "copied-to", copy);
        }
        for (key, value) in &self.settings {
            line(&mut text, &format!("setting.{key}"), value);
        }
        for floppy in &self.floppies {
            line(&mut text, "floppy", floppy);
        }
        for disk in &self.disks {
            line(&mut text, "disk", disk);
        }
        text
    }

    /// Reads a description. The name and folder come from where it was found.
    pub fn from_text(text: &str, name: &str, folder: &Path) -> Result<Saved, String> {
        let mut lines = text.lines();
        if lines.next().map(str::trim) != Some(MAGIC) {
            return Err(crate::i18n::tf!("{name} isn't a machine Limoniter saved: its description doesn't start with \"{MAGIC}\"."));
        }
        let mut saved = Saved { name: name.to_string(), folder: folder.to_path_buf(), ..Saved::default() };
        for line in lines {
            let Some((key, value)) = line.split_once(": ").or_else(|| line.split_once(':')) else { continue };
            let value = value.trim().to_string();
            match key.trim() {
                "kind" => saved.kind = value,
                "description" => saved.description = value,
                "last-used" => saved.last_used = value.parse().unwrap_or(0),
                "copied-to" => saved.copied_to = Some(value).filter(|v| !v.is_empty()),
                "floppy" if safe_file_name(&value) => saved.floppies.push(value),
                "disk" if safe_file_name(&value) && saved.disks.len() < MOST_DISKS => saved.disks.push(value),
                key => {
                    if let Some(setting) = key.strip_prefix("setting.") {
                        saved.settings.push((setting.to_string(), value));
                    }
                }
            }
        }
        if saved.kind.is_empty() {
            return Err(crate::i18n::tf!("{name}'s description doesn't say what kind of machine it is."));
        }
        Ok(saved)
    }

    /// Writes the description in its folder.
    pub fn save(&self) -> Result<(), String> {
        std::fs::create_dir_all(&self.folder).map_err(|e| crate::i18n::tf!("{} couldn't be made: {e}", self.folder.display()))?;
        let path = self.folder.join(DESCRIPTION);
        // Written beside it and renamed, so a crash never leaves half a description.
        let part = self.folder.join(format!("{DESCRIPTION}.part"));
        std::fs::write(&part, self.to_text()).and_then(|()| std::fs::rename(&part, &path)).map_err(|e| crate::i18n::tf!("{} couldn't be written: {e}", path.display()))
    }
}

/// A file name that stays in the machine's folder.
fn safe_file_name(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\\', ':', '\0'])
}

/// A machine's name as a folder name: no separators, nothing a file system refuses, and not empty.
pub fn valid_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(crate::i18n::tr("A machine needs a name.").into());
    }
    if name.chars().count() > 60 {
        return Err(crate::i18n::tr("A machine's name can have at most 60 letters.").into());
    }
    if name.starts_with('.') || name.ends_with('.') || name.chars().any(|c| c.is_control() || "/\\:*?\"<>|".contains(c)) {
        return Err(crate::i18n::tr("A machine's name can't have any of / \\ : * ? \" < > | in it, or start or end with a dot.").into());
    }
    let upper = name.to_ascii_uppercase();
    let stem = upper.split('.').next().unwrap_or("");
    if ["CON", "PRN", "AUX", "NUL"].contains(&stem) || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.as_bytes()[3].is_ascii_digit()) {
        return Err(crate::i18n::tr("Windows keeps that name for itself: choose another.").into());
    }
    Ok(name.to_string())
}

/// The seconds since 1970 now.
pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// The folder holding every saved machine, which is where they are listed from.
pub struct Store {
    root: PathBuf,
}

impl Saved {
    /// The store it's in.
    fn store(&self) -> Option<Store> {
        self.folder.parent().map(|root| Store::at(root.to_path_buf()))
    }

    /// It as its description now says, which another part of the window may have changed.
    pub fn now(&self) -> Saved {
        self.store().and_then(|store| store.get(&self.name).ok()).unwrap_or_else(|| self.clone())
    }

    /// Marks it as used now.
    pub fn touch(&self) {
        if let Some(store) = self.store() {
            store.touch(&self.name);
        }
    }
}

impl Store {
    /// The machines beside Limoniter's settings.
    pub fn standard() -> Option<Store> {
        crate::settings::data_folder().map(|d| Store { root: d.join("machines") })
    }

    pub fn at(root: PathBuf) -> Store {
        Store { root }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn folder(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    /// Whether a name is taken, however it's cased (Windows and macOS don't tell them apart).
    pub fn taken(&self, name: &str) -> bool {
        self.list().iter().any(|m| m.name.eq_ignore_ascii_case(name)) || self.folder(name).exists()
    }

    /// Every machine, the one last used first, then by name.
    pub fn list(&self) -> Vec<Saved> {
        let mut all: Vec<Saved> = std::fs::read_dir(&self.root)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().is_dir())
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                let text = std::fs::read_to_string(e.path().join(DESCRIPTION)).ok()?;
                Saved::from_text(&text, &name, &e.path()).ok()
            })
            .collect();
        all.sort_by(|a, b| b.last_used.cmp(&a.last_used).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
        all
    }

    /// The machines of a kind, the one last used first.
    pub fn of_kind(&self, kind: &str) -> Vec<Saved> {
        self.list().into_iter().filter(|m| m.kind == kind).collect()
    }

    pub fn get(&self, name: &str) -> Result<Saved, String> {
        let folder = self.folder(name);
        let text = std::fs::read_to_string(folder.join(DESCRIPTION)).map_err(|_| crate::i18n::tf!("There's no machine called {name}."))?;
        Saved::from_text(&text, name, &folder)
    }

    /// Makes a new machine with no disks yet.
    pub fn create(&self, name: &str, kind: &str, settings: Vec<(String, String)>) -> Result<Saved, String> {
        let name = valid_name(name)?;
        if !KINDS.iter().any(|(k, _)| *k == kind) {
            return Err(crate::i18n::tf!("Limoniter can't save a {kind} machine."));
        }
        if self.taken(&name) {
            return Err(crate::i18n::tf!("There's a machine called {name} already."));
        }
        let saved = Saved { folder: self.folder(&name), name, kind: kind.to_string(), settings, ..Saved::default() };
        saved.save()?;
        Ok(saved)
    }

    /// Marks a machine as used now.
    pub fn touch(&self, name: &str) {
        if let Ok(mut saved) = self.get(name) {
            saved.last_used = now();
            let _ = saved.save();
        }
    }

    /// Copies a machine whole, disks and all, as `new_name`. The original remembers it as its last copy.
    pub fn copy(&self, name: &str, new_name: &str) -> Result<Saved, String> {
        let new_name = valid_name(new_name)?;
        if self.taken(&new_name) {
            return Err(crate::i18n::tf!("There's a machine called {new_name} already."));
        }
        let mut original = self.get(name)?;
        if lock_is_held(&original.folder) {
            return Err(crate::i18n::tf!("{name} is running in a window: switch it off before copying it."));
        }
        let target = self.folder(&new_name);
        copy_folder(&original.folder, &target)?;
        let copy = Saved { name: new_name.clone(), folder: target, copied_to: None, last_used: 0, ..original.clone() };
        copy.save()?;
        original.copied_to = Some(new_name);
        original.save()?;
        Ok(copy)
    }

    /// Puts a machine back as it was when it was last copied: its settings and disks are replaced by the copy's.
    pub fn put_back(&self, name: &str) -> Result<Saved, String> {
        let original = self.get(name)?;
        let copy_name = original.copied_to.clone().ok_or_else(|| crate::i18n::tf!("{name} hasn't been copied, so there's nothing to put it back to."))?;
        let copy = self.get(&copy_name).map_err(|_| crate::i18n::tf!("{name}'s last copy, {copy_name}, has been deleted, so there's nothing to put it back to."))?;
        if lock_is_held(&original.folder) {
            return Err(crate::i18n::tf!("{name} is running in a window: switch it off before putting it back."));
        }
        // The copy is made beside the machine first and swapped in, so a failure halfway leaves the machine as it was.
        let fresh = self.root.join(format!(".putting-back-{}", std::process::id()));
        let old = self.root.join(format!(".replaced-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&fresh);
        let _ = std::fs::remove_dir_all(&old);
        copy_folder(&copy.folder, &fresh)?;
        std::fs::rename(&original.folder, &old).map_err(|e| crate::i18n::tf!("{name} couldn't be put back: {e}"))?;
        if let Err(e) = std::fs::rename(&fresh, &original.folder) {
            let _ = std::fs::rename(&old, &original.folder);
            return Err(crate::i18n::tf!("{name} couldn't be put back: {e}"));
        }
        let _ = std::fs::remove_dir_all(&old);
        let mut back = Saved { name: name.to_string(), folder: original.folder.clone(), copied_to: Some(copy_name), last_used: original.last_used, ..copy };
        back.folder = original.folder;
        back.save()?;
        Ok(back)
    }

    /// Deletes a machine and its disks. The caller asks first.
    pub fn delete(&self, name: &str) -> Result<(), String> {
        let saved = self.get(name)?;
        if lock_is_held(&saved.folder) {
            return Err(crate::i18n::tf!("{name} is running in a window: switch it off before deleting it."));
        }
        std::fs::remove_dir_all(&saved.folder).map_err(|e| crate::i18n::tf!("{name} couldn't be deleted: {e}"))?;
        // Machines that were copied from it forget it, so Put back doesn't look for it.
        for other in self.list() {
            if other.copied_to.as_deref() == Some(name) {
                let mut other = other;
                other.copied_to = None;
                let _ = other.save();
            }
        }
        Ok(())
    }

    pub fn rename(&self, name: &str, new_name: &str) -> Result<Saved, String> {
        let new_name = valid_name(new_name)?;
        let saved = self.get(name)?;
        if !new_name.eq_ignore_ascii_case(name) && self.taken(&new_name) {
            return Err(crate::i18n::tf!("There's a machine called {new_name} already."));
        }
        if lock_is_held(&saved.folder) {
            return Err(crate::i18n::tf!("{name} is running in a window: switch it off before renaming it."));
        }
        let target = self.folder(&new_name);
        // A change of case alone goes by way of another name, as some file systems see it as the same folder.
        if new_name.eq_ignore_ascii_case(name) {
            let aside = self.root.join(format!(".renaming-{}", std::process::id()));
            std::fs::rename(&saved.folder, &aside).and_then(|()| std::fs::rename(&aside, &target)).map_err(|e| crate::i18n::tf!("{name} couldn't be renamed: {e}"))?;
        } else {
            std::fs::rename(&saved.folder, &target).map_err(|e| crate::i18n::tf!("{name} couldn't be renamed: {e}"))?;
        }
        for other in self.list() {
            if other.copied_to.as_deref() == Some(name) {
                let mut other = other;
                other.copied_to = Some(new_name.clone());
                let _ = other.save();
            }
        }
        let mut renamed = self.get(&new_name)?;
        renamed.name = new_name;
        Ok(renamed)
    }

    /// Where the "Always use this" choices are kept.
    fn always_file(&self) -> PathBuf {
        self.root.join("always.txt")
    }

    /// What a project (named by its folder) was told to always use for a kind of machine: a machine's name, or
    /// `Some(None)` for always a fresh system.
    pub fn always(&self, project: &Path, kind: &str) -> Option<Option<String>> {
        let text = std::fs::read_to_string(self.always_file()).ok()?;
        text.lines().filter_map(|l| {
            let mut parts = l.splitn(3, '\t');
            let (p, k, choice) = (parts.next()?, parts.next()?, parts.next()?);
            (Path::new(p) == project && k == kind).then(|| Some(choice.to_string()).filter(|c| !c.is_empty()))
        }).next_back()
    }

    /// Remembers (or, with `None`, forgets) a project's "Always use this" for a kind: `Some(None)` is a fresh system.
    pub fn set_always(&self, project: &Path, kind: &str, choice: Option<Option<&str>>) -> Result<(), String> {
        let existing = std::fs::read_to_string(self.always_file()).unwrap_or_default();
        let mut lines: Vec<String> = existing.lines().filter(|l| {
            let mut parts = l.splitn(3, '\t');
            !(parts.next().is_some_and(|p| Path::new(p) == project) && parts.next() == Some(kind))
        }).map(str::to_string).collect();
        if let Some(choice) = choice {
            lines.push(format!("{}\t{kind}\t{}", project.display(), choice.unwrap_or("")));
        }
        std::fs::create_dir_all(&self.root).map_err(|e| crate::i18n::tf!("{} couldn't be made: {e}", self.root.display()))?;
        let text = if lines.is_empty() { String::new() } else { lines.join("\n") + "\n" };
        std::fs::write(self.always_file(), text).map_err(|e| crate::i18n::tf!("{} couldn't be written: {e}", self.always_file().display()))
    }
}

/// Copies a folder and what's in it, never the lock.
fn copy_folder(from: &Path, to: &Path) -> Result<(), String> {
    let failed = |e: std::io::Error| crate::i18n::tf!("{} couldn't be copied: {e}", from.display());
    std::fs::create_dir_all(to).map_err(failed)?;
    for entry in std::fs::read_dir(from).map_err(failed)?.flatten() {
        let (source, target) = (entry.path(), to.join(entry.file_name()));
        if entry.file_name() == LOCK {
            continue;
        }
        if source.is_dir() {
            copy_folder(&source, &target)?;
        } else {
            std::fs::copy(&source, &target).map_err(failed)?;
        }
    }
    Ok(())
}

/// The lock file's name.
pub const LOCK: &str = "lock";

/// Whether a window has this machine's folder locked now.
pub fn lock_is_held(folder: &Path) -> bool {
    lock_age(&folder.join(LOCK)).is_some_and(|age| age < STALE_SECONDS)
}

fn lock_age(path: &Path) -> Option<u64> {
    let modified = std::fs::metadata(path).ok()?.modified().ok()?;
    Some(std::time::SystemTime::now().duration_since(modified).map_or(0, |d| d.as_secs()))
}

/// A machine's lock, held while a window runs it and let go when this is dropped. The window calls [`Lock::keep`]
/// now and then, so a lock left by a crash stops counting after [`STALE_SECONDS`].
pub struct Lock {
    path: PathBuf,
    token: String,
    last_kept: std::time::Instant,
}

impl Lock {
    pub fn acquire(machine: &Saved) -> Result<Lock, String> {
        static COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let path = machine.folder.join(LOCK);
        let token = format!("{} {}", std::process::id(), COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        for _ in 0..2 {
            match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(mut file) => {
                    use std::io::Write;
                    file.write_all(token.as_bytes()).map_err(|e| crate::i18n::tf!("{} couldn't be written: {e}", path.display()))?;
                    return Ok(Lock { path, token, last_kept: std::time::Instant::now() });
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    if lock_age(&path).is_some_and(|age| age < STALE_SECONDS) {
                        return Err(crate::i18n::tf!("{} is running in another window already: switch it off there first.", machine.name));
                    }
                    // Nobody has kept it for a while: its window must have crashed.
                    let _ = std::fs::remove_file(&path);
                }
                Err(e) => return Err(crate::i18n::tf!("{} couldn't be locked: {e}", machine.name)),
            }
        }
        Err(crate::i18n::tf!("{} is running in another window already: switch it off there first.", machine.name))
    }

    /// Says the window is still there (every few seconds is often enough).
    pub fn keep(&mut self) {
        if self.last_kept.elapsed().as_secs() >= STALE_SECONDS / 4 {
            self.last_kept = std::time::Instant::now();
            let _ = std::fs::write(&self.path, &self.token);
        }
    }

    #[cfg(test)]
    fn age_it(&self, seconds: u64) {
        let file = std::fs::OpenOptions::new().write(true).open(&self.path).unwrap();
        file.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(seconds)).unwrap();
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        // Only the window's own lock is removed: if it was taken over as stale, the new owner's stays.
        if std::fs::read_to_string(&self.path).is_ok_and(|t| t == self.token) {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("limoniter-store-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn a_machines_description_round_trips() {
        let saved = Saved {
            name: "My XT".into(),
            kind: "pc".into(),
            description: "DOS 3.3 on C:".into(),
            last_used: 1766400000,
            copied_to: Some("My XT copy".into()),
            settings: vec![("model".into(), "IBM PC XT".into()), ("memory".into(), "640K".into())],
            floppies: vec!["dos.img".into()],
            disks: vec!["hd0.img".into(), "hd1.img".into()],
            folder: PathBuf::from("/x/My XT"),
        };
        let back = Saved::from_text(&saved.to_text(), "My XT", Path::new("/x/My XT")).unwrap();
        assert_eq!(back, saved);
        assert_eq!(back.setting("memory"), Some("640K"));
        assert!(Saved::from_text("kind: pc\n", "x", Path::new("/x")).is_err(), "no magic line");
        // A description can't name a file outside the folder, and has at most two hard disks.
        let sneaky = Saved::from_text("limoniter-machine 1\nkind: pc\ndisk: ../../etc/passwd\ndisk: a.img\ndisk: b.img\ndisk: c.img\n", "x", Path::new("/x")).unwrap();
        assert_eq!(sneaky.disks, ["a.img", "b.img"]);
    }

    #[test]
    fn names_are_checked() {
        assert!(valid_name("  My XT ").is_ok_and(|n| n == "My XT"));
        for bad in ["", "a/b", "..", ".hidden", "x.", "CON", "com1", "what?", "a\\b"] {
            assert!(valid_name(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn new_open_copy_put_back_rename_and_delete() {
        let dir = scratch("ops");
        let store = Store::at(dir.join("machines"));
        let made = store.create("XT", "pc", vec![("model".into(), "XT".into())]).unwrap();
        assert!(store.create("xt", "pc", vec![]).is_err(), "names differ by case only");
        assert!(store.create("Odd", "c64", vec![]).is_err(), "a kind that can't be saved");
        std::fs::write(made.folder.join("hd0.img"), b"disk as first saved").unwrap();
        let mut made = store.get("XT").unwrap();
        made.disks.push("hd0.img".into());
        made.save().unwrap();

        // Copy: a whole new machine with its disk; the original remembers it.
        let copy = store.copy("XT", "XT backup").unwrap();
        assert_eq!(std::fs::read(copy.folder.join("hd0.img")).unwrap(), b"disk as first saved");
        assert_eq!(store.get("XT").unwrap().copied_to.as_deref(), Some("XT backup"));
        assert!(store.copy("XT", "XT backup").is_err());

        // The machine changes; Put back returns it to how it was copied.
        std::fs::write(made.folder.join("hd0.img"), b"damaged").unwrap();
        let mut changed = store.get("XT").unwrap();
        changed.set_setting("model", "AT");
        changed.save().unwrap();
        let back = store.put_back("XT").unwrap();
        assert_eq!(std::fs::read(back.folder.join("hd0.img")).unwrap(), b"disk as first saved");
        assert_eq!(back.setting("model"), Some("XT"));
        assert_eq!(back.copied_to.as_deref(), Some("XT backup"), "it can be put back again");
        assert!(store.put_back("XT backup").is_err(), "the copy has no copy of its own");

        // Rename keeps the link to the copy in both directions.
        let renamed = store.rename("XT backup", "XT safe").unwrap();
        assert_eq!(renamed.name, "XT safe");
        assert_eq!(store.get("XT").unwrap().copied_to.as_deref(), Some("XT safe"));
        assert!(store.rename("XT", "XT safe").is_err());
        store.rename("XT safe", "xt SAFE").unwrap();

        // Delete: gone, and the original forgets its copy.
        store.delete("xt SAFE").unwrap();
        assert!(store.get("xt SAFE").is_err());
        assert_eq!(store.get("XT").unwrap().copied_to, None);
        assert!(store.put_back("XT").is_err());
        assert_eq!(store.list().len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn machines_are_listed_last_used_first_by_kind() {
        let dir = scratch("order");
        let store = Store::at(dir.join("machines"));
        for (name, kind) in [("Old", "pc"), ("Newer", "pc"), ("Amiga one", "amiga"), ("Never", "pc")] {
            store.create(name, kind, vec![]).unwrap();
        }
        for (name, at) in [("Old", 100), ("Newer", 500), ("Amiga one", 900)] {
            let mut m = store.get(name).unwrap();
            m.last_used = at;
            m.save().unwrap();
        }
        let names = |kind: &str| store.of_kind(kind).into_iter().map(|m| m.name).collect::<Vec<_>>();
        assert_eq!(names("pc"), ["Newer", "Old", "Never"]);
        assert_eq!(names("amiga"), ["Amiga one"]);
        store.touch("Never");
        assert_eq!(names("pc")[0], "Never");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn always_use_this_is_kept_for_a_project_and_a_kind() {
        let dir = scratch("always");
        let store = Store::at(dir.join("machines"));
        let (a, b) = (Path::new("/work/a"), Path::new("/work/b"));
        assert_eq!(store.always(a, "pc"), None);
        store.set_always(a, "pc", Some(Some("My XT"))).unwrap();
        store.set_always(b, "pc", Some(None)).unwrap();
        store.set_always(a, "amiga", Some(Some("A1200"))).unwrap();
        assert_eq!(store.always(a, "pc"), Some(Some("My XT".to_string())));
        assert_eq!(store.always(b, "pc"), Some(None), "always a fresh system");
        assert_eq!(store.always(a, "amiga"), Some(Some("A1200".to_string())));
        store.set_always(a, "pc", Some(Some("Other"))).unwrap();
        assert_eq!(store.always(a, "pc"), Some(Some("Other".to_string())));
        store.set_always(a, "pc", None).unwrap();
        assert_eq!(store.always(a, "pc"), None);
        assert_eq!(store.always(b, "pc"), Some(None));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn two_windows_cant_start_one_machine() {
        let dir = scratch("lock");
        let store = Store::at(dir.join("machines"));
        let machine = store.create("XT", "pc", vec![]).unwrap();
        let first = Lock::acquire(&machine).unwrap();
        assert!(lock_is_held(&machine.folder));
        let refused = Lock::acquire(&machine).err().unwrap();
        assert!(refused.contains("another window"), "{refused}");
        // A machine that's running can't be copied, renamed, put back or deleted either.
        assert!(store.delete("XT").is_err());
        assert!(store.rename("XT", "Y").is_err());
        assert!(store.copy("XT", "Y").is_err());
        drop(first);
        assert!(!lock_is_held(&machine.folder));
        // A lock a crashed window left is taken over once it's gone stale; its owner's drop then leaves the new one.
        let crashed = Lock::acquire(&machine).unwrap();
        crashed.age_it(STALE_SECONDS + 5);
        assert!(!lock_is_held(&machine.folder));
        let second = Lock::acquire(&machine).unwrap();
        drop(crashed);
        assert!(lock_is_held(&machine.folder), "the new owner's lock stays");
        drop(second);
        assert!(!lock_is_held(&machine.folder));
        // A copy doesn't carry the lock.
        let held = Lock::acquire(&machine).unwrap();
        drop(held);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
