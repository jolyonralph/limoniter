//! A machine's floppy drives, as its panel shows them: a button that opens a box with a row for each drive. One that
//! isn't there can be added, and one that is has its kind, its disk by name, and buttons to change it. The machine's
//! panel does what's asked; this keeps what's in them.

use crate::i18n::{tf, tr};
use crate::theme;
use eframe::egui::{self, Button, RichText, Ui};
use std::path::PathBuf;
use std::sync::Arc;

/// A disk: its image, and the file it's from, if it's from one.
#[derive(Clone, Debug, PartialEq)]
pub struct Floppy {
    pub name: String,
    pub path: Option<PathBuf>,
    pub bytes: Arc<Vec<u8>>,
    /// It was made here, so it can be written to.
    pub ours: bool,
}

impl Floppy {
    /// One that's no file's.
    pub fn loose(name: impl Into<String>, bytes: Arc<Vec<u8>>) -> Floppy {
        Floppy { name: name.into(), path: None, bytes, ours: false }
    }

    pub fn read(path: PathBuf) -> Result<Floppy, String> {
        let bytes = std::fs::read(&path).map_err(|e| tf!("{} couldn't be read: {e}", path.display()))?;
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let ours = crate::own_disks::is_ours(&path);
        Ok(Floppy { name, path: Some(path), bytes: Arc::new(bytes), ours })
    }

    /// The same disk, with what its file has now if it can still be read.
    pub fn again(&self) -> Floppy {
        self.path.clone().and_then(|path| Floppy::read(path).ok()).unwrap_or_else(|| self.clone())
    }
}

/// A drive that's there.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Drive {
    /// Which of the machine's kinds of drive it is.
    pub kind: usize,
    pub disk: Option<Floppy>,
    /// What was last taken out of it.
    pub last: Option<Floppy>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Drives {
    pub all: Vec<Option<Drive>>,
    /// One's been added since the machine last started, which it may not know of yet.
    pub added: bool,
}

impl Drives {
    /// The disks by name in the drives that are there, for the Machines panel, with each one's number.
    pub fn there(&self) -> Vec<(usize, Option<String>)> {
        self.all.iter().enumerate().filter_map(|(n, drive)| drive.as_ref().map(|drive| (n, drive.disk.as_ref().map(|disk| disk.name.clone())))).collect()
    }

    /// The kinds of those that are there.
    pub fn kinds(&self) -> Vec<Option<usize>> {
        self.all.iter().map(|drive| drive.as_ref().map(|drive| drive.kind)).collect()
    }

    pub fn put(&mut self, n: usize, disk: Floppy) {
        if let Some(Some(drive)) = self.all.get_mut(n) {
            drive.last = None;
            drive.disk = Some(disk);
        }
    }

    pub fn take_out(&mut self, n: usize) {
        if let Some(Some(drive)) = self.all.get_mut(n)
            && let Some(disk) = drive.disk.take()
        {
            drive.last = Some(disk);
        }
    }
}

/// What the box asks for, of one drive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Add,
    Disconnect,
    /// A disk's to be chosen for it.
    Insert,
    /// The disk that's in it, or was last, taken out and put back.
    Reinsert,
    Eject,
    /// A new disk made and put in, of one of the machine's kinds of those.
    New(usize),
    Kind(usize),
    /// The machine reset, so that it finds a drive that's been added.
    Reset,
    /// Of the CD-ROM drive: a disc's to be chosen for it.
    CdInsert,
    CdReinsert,
    CdEject,
    /// One of this computer's own drives, by where it is in the list, joined to it or let go.
    CdHost(usize),
}

/// A CD-ROM drive, as its row has it.
pub struct CdRow {
    pub name: &'static str,
    /// What's in it, by name, and the whole of where that is.
    pub holds: Option<(String, String)>,
    /// What Reinsert would put in.
    pub again: Option<String>,
    /// This computer's drives, and which are joined to it.
    pub hosts: Vec<(String, bool)>,
}

/// The box is open by itself, for a picture of it.
pub static OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The button and its box. `names` are the drives' and `kinds` what each may be; the first drive can't be taken away.
/// `blanks` are the new disks that can be made, and whether each is a high-density one: a machine with some writes to them.
pub fn button(ui: &mut Ui, names: &[&str], kinds: &[&str], drives: &Drives, blanks: &[(&str, bool)], cd: Option<&CdRow>) -> Option<(usize, Act)> {
    let mut asked = None;
    let holds: Vec<String> = drives.there().into_iter().map(|(n, disk)| format!("{}: {}", names[n], disk.unwrap_or_else(|| tr("empty").into()))).collect();
    let response = ui.add(Button::new(RichText::new(tr("DISKS")).strong().size(12.0))).on_hover_text(tf!("The disks and the drives they're in\n{}", holds.join("\n")));
    crate::fit::popup_panel(&response, OPEN.load(std::sync::atomic::Ordering::Relaxed), |ui| {
        egui::Grid::new("floppy-drives").num_columns(4).spacing([10.0, 8.0]).show(ui, |ui| {
            for (n, name) in names.iter().enumerate() {
                ui.label(RichText::new(format!("{name}:")).strong());
                let small = |text: &str| Button::new(RichText::new(text).size(12.0));
                let Some(Some(drive)) = drives.all.get(n) else {
                    if crate::access::called(ui.add(small(tr("Add device"))), &tf!("Add {name}:")).on_hover_text(tf!("Connects a drive as {name}:")).clicked() {
                        asked = Some((n, Act::Add));
                    }
                    ui.end_row();
                    continue;
                };
                let mut ask = |act| asked = Some((n, act));
                match &drive.disk {
                    Some(disk) => {
                        if ui.add_sized([230.0, 20.0], small(&disk.name).truncate()).on_hover_text(tf!("{}\nClick to choose another disk", disk.path.as_ref().map_or_else(|| disk.name.clone(), |path| path.display().to_string()))).clicked() {
                            ask(Act::Insert);
                        }
                    }
                    None => {
                        ui.add_sized([230.0, 20.0], egui::Label::new(RichText::new(tr("empty")).size(12.0).color(theme::text_faint())));
                    }
                }
                ui.horizontal(|ui| {
                    let button = |ui: &mut Ui, words: &str| crate::access::called(ui.add(small(words)), &format!("{words} {name}:"));
                    if drive.disk.is_none() && button(ui, tr("Insert\u{2026}")).clicked() {
                        ask(Act::Insert);
                    }
                    if let Some(disk) = drive.disk.as_ref().or(drive.last.as_ref())
                        && button(ui, tr("Reinsert")).on_hover_text(tf!("Puts {} in again, as its file is now", disk.name)).clicked()
                    {
                        ask(Act::Reinsert);
                    }
                    if drive.disk.is_some() && button(ui, tr("Eject")).clicked() {
                        ask(Act::Eject);
                    }
                    if drive.disk.is_none() && !blanks.is_empty() {
                        crate::fit::menu_button(ui, RichText::new(tr("New")).size(12.0), |ui| {
                            for (which, (words, _)) in blanks.iter().enumerate().filter(|(_, (_, high))| !high || drive.kind == 1) {
                                if ui.button(*words).clicked() {
                                    ask(Act::New(which));
                                    ui.close();
                                }
                            }
                        }).response.on_hover_text(tr("Makes a new formatted disk, as a file, and puts it in. The machine can write to disks made here."));
                    }
                    if n > 0 && button(ui, tr("Disconnect")).on_hover_text(tr("Takes the drive itself away")).clicked() {
                        ask(Act::Disconnect);
                    }
                });
                ui.horizontal(|ui| {
                    if let Some(disk) = drive.disk.as_ref().filter(|_| !blanks.is_empty()) {
                        let (words, why) = if disk.ours {
                            (tr("Can be written to"), tr("This disk was made here: what the machine writes goes to its file"))
                        } else {
                            (tr("Write-protected"), tr("Only disks made here can be written to. New makes one, or File, New disk or tape image."))
                        };
                        ui.label(RichText::new(words).size(12.0).color(theme::text_dim())).on_hover_text(why);
                    }
                    for (kind, words) in kinds.iter().enumerate() {
                        let chosen = kind == drive.kind;
                        if crate::access::called(ui.selectable_label(chosen, RichText::new(*words).size(12.0)), &format!("{name}: {words}")).clicked() && !chosen {
                            ask(Act::Kind(kind));
                        }
                    }
                });
                ui.end_row();
            }
            if let Some(cd) = cd
                && let Some(act) = cd_row(ui, cd)
            {
                asked = Some((0, act));
            }
        });
    });
    // Until then a disk in it would go unnoticed, so this is said where it can't be missed.
    if drives.added {
        ui.label(RichText::new(tr("A drive was added: the machine won't see it, or a disk in it, until it's reset.")).size(12.0).color(theme::rainbow_mistake()));
        if ui.small_button(tr("Reset it now")).on_hover_text(tr("The machine starts again with the disks that are in it, and looks for its drives as it does")).clicked() {
            asked = Some((0, Act::Reset));
        }
    }
    asked
}

fn cd_row(ui: &mut Ui, cd: &CdRow) -> Option<Act> {
    let mut asked = None;
    let name = cd.name;
    let small = |text: &str| Button::new(RichText::new(text).size(12.0));
    let joined = cd.hosts.iter().any(|(_, joined)| *joined);
    ui.label(RichText::new(format!("{name}:")).strong());
    match &cd.holds {
        Some((disc, whole)) => {
            if ui.add_sized([230.0, 20.0], small(disc).truncate()).on_hover_text(tf!("{}\nClick to choose another disc", whole)).clicked() {
                asked = Some(Act::CdInsert);
            }
        }
        None => {
            ui.add_sized([230.0, 20.0], egui::Label::new(RichText::new(tr("empty")).size(12.0).color(theme::text_faint())));
        }
    }
    ui.horizontal(|ui| {
        let button = |ui: &mut Ui, words: &str| crate::access::called(ui.add(small(words)), &format!("{words} {name}:"));
        if cd.holds.is_none() && button(ui, tr("Insert\u{2026}")).on_hover_text(tr("A CD-ROM's image: an ISO, or a BIN with its CUE sheet, or a ZIP with either in it")).clicked() {
            asked = Some(Act::CdInsert);
        }
        if let Some(disc) = &cd.again
            && button(ui, tr("Reinsert")).on_hover_text(tf!("Puts {} in again, as its file is now", disc)).clicked()
        {
            asked = Some(Act::CdReinsert);
        }
        if cd.holds.is_some() && !joined && button(ui, tr("Eject")).clicked() {
            asked = Some(Act::CdEject);
        }
    });
    ui.horizontal(|ui| {
        for (n, (host, joined)) in cd.hosts.iter().enumerate() {
            let words = tf!("Use {host}");
            if crate::access::called(ui.selectable_label(*joined, RichText::new(words.as_str()).size(12.0)), &format!("{name}: {words}")).on_hover_text(tr("This computer's own drive, with whatever disc is in it. Discs can be changed at any time. Click again to let it go.")).clicked() {
                asked = Some(Act::CdHost(n));
            }
        }
    });
    ui.end_row();
    asked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_disk_goes_in_comes_out_and_goes_back_as_its_file_is_now() {
        let path = std::env::temp_dir().join(format!("limoniter-floppy-again-{}.adf", std::process::id()));
        std::fs::write(&path, b"one").unwrap();
        let mut drives = Drives { all: vec![Some(Drive::default()), None, Some(Drive { kind: 1, ..Drive::default() })], added: false };
        drives.put(0, Floppy::read(path.clone()).unwrap());
        drives.put(1, Floppy::read(path.clone()).unwrap());
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(drives.there(), [(0, Some(name)), (2, None)], "nothing goes in a drive that isn't there");
        assert_eq!(drives.kinds(), [Some(0), None, Some(1)]);
        drives.take_out(0);
        std::fs::write(&path, b"two").unwrap();
        let last = drives.all[0].as_ref().and_then(|drive| drive.last.clone()).unwrap();
        assert_eq!(**last.again().bytes, *b"two");
        std::fs::remove_file(&path).unwrap();
        assert_eq!(**last.again().bytes, *b"one", "with its file gone, it's still a disk");
    }
}
