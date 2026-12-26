//! The Machines panel's own decisions, apart from drawing: what a file dropped on a machine does there. A program the
//! machine runs is run; a disk image its drives take goes in a drive (or starts the machine with it); any other file
//! goes onto a saved machine's hard disk. Several of these at once are offered as a choice, and when nothing fits the
//! reason is given while the file is still being dragged. The window's side is `machines_panel_host`.

use std::path::PathBuf;
use std::sync::Arc;

/// Files of this size and more aren't taken by the panel: they're for the large-file mode, which leaves new things off.
pub const LARGEST: u64 = 64 * 1024 * 1024;

/// Something being dragged over the panel: a file by its path (from the Explorer, a tab or the desktop), or a file out of
/// a disk image's list by its bytes; with the tab it is, when a tab is dragged, so its source is run as F9 runs it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Carried {
    pub name: String,
    pub path: Option<PathBuf>,
    pub bytes: Option<Arc<Vec<u8>>>,
    pub doc: Option<u64>,
}

impl Carried {
    pub fn file(path: PathBuf) -> Carried {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        Carried { name, path: Some(path), ..Carried::default() }
    }

    pub fn from_image(name: &str, bytes: Vec<u8>) -> Carried {
        Carried { name: name.to_string(), bytes: Some(Arc::new(bytes)), ..Carried::default() }
    }

    pub fn tab(doc: u64, name: &str, path: Option<PathBuf>) -> Carried {
        Carried { name: name.to_string(), path, doc: Some(doc), ..Carried::default() }
    }

    /// Who it is, to know when it's the same thing still being dragged.
    pub fn same(&self, other: &Carried) -> bool {
        self.name == other.name && self.path == other.path && self.doc == other.doc && self.bytes.as_ref().map(|b| b.len()) == other.bytes.as_ref().map(|b| b.len())
    }
}

fn open_id() -> eframe::egui::Id {
    eframe::egui::Id::unique("machines-panel-open")
}

/// Says, for the frame, whether the panel is open: only then can tabs and a disk image's files be dragged out.
pub fn set_open(ctx: &eframe::egui::Context, open: bool) {
    ctx.data_mut(|d| d.insert_temp(open_id(), open));
}

pub fn is_open(ctx: &eframe::egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(open_id())).unwrap_or(false)
}

/// Lets something already drawn (a tab, a file in a disk image's list) be dragged onto a machine while the panel is
/// open: a handle that senses only dragging is laid over it, so clicking it works as before. `make` gives what's
/// carried, asked only when a drag starts.
pub fn drag_source(ui: &eframe::egui::Ui, over: &eframe::egui::Response, make: impl FnOnce() -> Option<Carried>) {
    if !is_open(ui.ctx()) {
        return;
    }
    let handle = ui.interact(over.rect, over.id.with("machines-drag"), eframe::egui::Sense::drag());
    if handle.drag_started()
        && let Some(carried) = make()
    {
        eframe::egui::DragAndDrop::set_payload(ui.ctx(), carried);
    }
}

/// A machine's hard disk, as far as copying onto it goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HardDisk {
    /// It has none (a fresh system, or a machine with no hard disk).
    None,
    /// It has one, and nothing has it open.
    Free,
    /// It has one, but the machine is running with it.
    Busy,
}

/// One of a running machine's drives that the panel can change.
#[derive(Clone, Debug, PartialEq)]
pub struct Drive {
    pub label: String,
    /// The disk in it, if any.
    pub holds: Option<String>,
}

/// A machine in the panel, as a file over it sees it.
#[derive(Clone, Debug)]
pub struct Spot {
    pub machine: String,
    /// Whether the machine runs the file as a program; if not, why not.
    pub runs: Result<(), String>,
    /// The file is a disk image of a kind the machine takes in its drives.
    pub disk: bool,
    pub running: bool,
    /// The drives that can be changed while it runs; empty when it isn't running or can't have its disks changed.
    pub drives: Vec<Drive>,
    pub hard_disk: HardDisk,
    /// The folder copies go into on its hard disk ("" for the top).
    pub folder: String,
}

/// What a dropped file can do on a machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    /// Run it there, as Run on does.
    Run,
    /// Start the machine (again, if it's running) with the disk in its drive.
    StartWith,
    /// Put the disk in this drive of the running machine.
    Drive(usize),
    /// Copy the file onto the machine's hard disk.
    Copy,
}

/// What a file of `size` bytes, that's a file at all (`is_file`; a folder isn't), can do on a machine: one choice
/// is done at once, several are offered, and none is the reason why.
pub fn decide(spot: &Spot, is_file: bool, size: u64) -> Result<Vec<Choice>, String> {
    if !is_file {
        return Err(crate::i18n::tr("Folders can't be dropped on a machine: drop the files in them.").into());
    }
    if size >= LARGEST {
        return Err(crate::i18n::tr("Files of 64 MB and more are left to the large-file mode, so they can't be dropped on a machine.").into());
    }
    let mut choices = Vec::new();
    if spot.disk && spot.runs.is_ok() {
        if spot.running && !spot.drives.is_empty() {
            let empty: Vec<usize> = (0..spot.drives.len()).filter(|d| spot.drives[*d].holds.is_none()).collect();
            // The empty drive, or a choice of the empty ones; with none empty, a choice of which disk it replaces.
            match empty.as_slice() {
                [one] => choices.push(Choice::Drive(*one)),
                [] => choices.extend((0..spot.drives.len()).map(Choice::Drive)),
                several => choices.extend(several.iter().copied().map(Choice::Drive)),
            }
        } else {
            choices.push(Choice::StartWith);
        }
    } else if spot.runs.is_ok() {
        choices.push(Choice::Run);
    }
    match spot.hard_disk {
        HardDisk::Free => choices.push(Choice::Copy),
        HardDisk::Busy if choices.is_empty() => return Err(crate::i18n::tf!("{} is running with its hard disk open: stop it first, then drop the file to copy it on.", spot.machine)),
        _ => {}
    }
    if choices.is_empty() {
        return Err(match &spot.runs {
            Err(why) if !why.is_empty() => why.clone(),
            _ => crate::i18n::tf!("{} doesn't take this kind of file.", spot.machine),
        });
    }
    Ok(choices)
}

/// What a choice will do, said plainly.
pub fn words(choice: Choice, spot: &Spot, file: &str) -> String {
    match choice {
        Choice::Run if spot.running => crate::i18n::tf!("Run {file} on {}, in place of what it's running", spot.machine),
        Choice::Run => crate::i18n::tf!("Run {file} on {}", spot.machine),
        Choice::StartWith if spot.running => crate::i18n::tf!("Start {} again with {file} in its drive", spot.machine),
        Choice::StartWith => crate::i18n::tf!("Start {} with {file} in its drive", spot.machine),
        Choice::Drive(d) => match spot.drives.get(d) {
            Some(Drive { label, holds: Some(old) }) => crate::i18n::tf!("Put {file} in {label}, in place of {old}"),
            Some(Drive { label, holds: None }) => crate::i18n::tf!("Put {file} in {label}"),
            None => crate::i18n::tf!("Put {file} in a drive"),
        },
        Choice::Copy if spot.folder.trim().is_empty() => crate::i18n::tf!("Copy {file} onto its hard disk"),
        Choice::Copy => crate::i18n::tf!("Copy {file} onto its hard disk, into {}", spot.folder.trim()),
    }
}

/// The words shown on a machine while a file is held over it: what dropping it will do, that there'll be a choice,
/// or why it can't go there.
pub fn hover_words(decided: &Result<Vec<Choice>, String>, spot: &Spot, file: &str) -> String {
    match decided {
        Ok(choices) if choices.len() == 1 => words(choices[0], spot, file),
        Ok(choices) => crate::i18n::tf!("Drop to choose: {}", choices.iter().map(|c| short(*c, spot)).collect::<Vec<_>>().join(", ")),
        Err(why) => why.clone(),
    }
}

/// A choice in a word or two, for the list of them.
fn short(choice: Choice, spot: &Spot) -> String {
    match choice {
        Choice::Run => crate::i18n::tr("run it").into(),
        Choice::StartWith => crate::i18n::tr("start with it").into(),
        Choice::Drive(d) => spot.drives.get(d).map_or_else(|| crate::i18n::tr("a drive").to_string(), |d| d.label.clone()),
        Choice::Copy => crate::i18n::tr("copy onto the hard disk").into(),
    }
}

/// How long a machine has been running, in words.
pub fn running_for(seconds: u64) -> String {
    match seconds {
        0..60 => crate::i18n::tr("just started").into(),
        60..3600 => crate::i18n::tf!("running {} min", seconds / 60),
        _ => crate::i18n::tf!("running {} h {} min", seconds / 3600, seconds % 3600 / 60),
    }
}

/// A file's name made safe to copy onto a hard disk: no folder separators or characters the disks refuse.
pub fn disk_name(name: &str) -> String {
    let cleaned: String = name.chars().map(|c| if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() { '_' } else { c }).collect();
    let cleaned = cleaned.trim().trim_matches('.').to_string();
    if cleaned.is_empty() { "FILE".into() } else { cleaned }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spot() -> Spot {
        Spot { machine: "Built-in PC".into(), runs: Ok(()), disk: false, running: false, drives: Vec::new(), hard_disk: HardDisk::None, folder: "DOWNLOADS".into() }
    }

    #[test]
    fn a_program_the_machine_runs_is_run() {
        let s = spot();
        assert_eq!(decide(&s, true, 4000), Ok(vec![Choice::Run]));
        assert_eq!(hover_words(&decide(&s, true, 4000), &s, "GAME.COM"), "Run GAME.COM on Built-in PC");
        let running = Spot { running: true, ..spot() };
        assert!(hover_words(&decide(&running, true, 4000), &running, "GAME.COM").contains("in place of what it's running"));
    }

    #[test]
    fn a_disk_starts_a_stopped_machine_and_goes_in_a_running_ones_drive() {
        let stopped = Spot { disk: true, ..spot() };
        assert_eq!(decide(&stopped, true, 368_640), Ok(vec![Choice::StartWith]));
        assert_eq!(words(Choice::StartWith, &stopped, "DOS.IMG"), "Start Built-in PC with DOS.IMG in its drive");
        // Running, with one drive empty: that one, at once.
        let drives = vec![Drive { label: "A:".into(), holds: Some("DOS.IMG".into()) }, Drive { label: "B:".into(), holds: None }];
        let one = Spot { disk: true, running: true, drives: drives.clone(), ..spot() };
        assert_eq!(decide(&one, true, 368_640), Ok(vec![Choice::Drive(1)]));
        assert_eq!(hover_words(&decide(&one, true, 368_640), &one, "GAME.IMG"), "Put GAME.IMG in B:");
        // Two empty: which is asked.
        let empty = vec![Drive { label: "DF0:".into(), holds: None }, Drive { label: "DF1:".into(), holds: None }];
        let two = Spot { disk: true, running: true, drives: empty, machine: "Amiga".into(), ..spot() };
        assert_eq!(decide(&two, true, 901_120), Ok(vec![Choice::Drive(0), Choice::Drive(1)]));
        assert_eq!(hover_words(&decide(&two, true, 901_120), &two, "x.adf"), "Drop to choose: DF0:, DF1:");
        // None empty: which disk it replaces is asked, and said.
        let full = vec![Drive { label: "A:".into(), holds: Some("ONE.IMG".into()) }, Drive { label: "B:".into(), holds: Some("TWO.IMG".into()) }];
        let full = Spot { disk: true, running: true, drives: full, ..spot() };
        assert_eq!(decide(&full, true, 368_640), Ok(vec![Choice::Drive(0), Choice::Drive(1)]));
        assert_eq!(words(Choice::Drive(1), &full, "NEW.IMG"), "Put NEW.IMG in B:, in place of TWO.IMG");
        // Running without drives the panel can change: it starts again with the disk.
        let plain = Spot { disk: true, running: true, ..spot() };
        assert_eq!(decide(&plain, true, 368_640), Ok(vec![Choice::StartWith]));
    }

    #[test]
    fn an_ordinary_file_goes_onto_a_saved_machines_hard_disk_unless_its_running() {
        let free = Spot { runs: Err("The built-in PC runs floppy images and .COM programs.".into()), hard_disk: HardDisk::Free, machine: "Work PC".into(), ..spot() };
        assert_eq!(decide(&free, true, 100), Ok(vec![Choice::Copy]));
        assert_eq!(hover_words(&decide(&free, true, 100), &free, "notes.txt"), "Copy notes.txt onto its hard disk, into DOWNLOADS");
        let top = Spot { folder: String::new(), ..free.clone() };
        assert_eq!(words(Choice::Copy, &top, "notes.txt"), "Copy notes.txt onto its hard disk");
        let busy = Spot { hard_disk: HardDisk::Busy, running: true, ..free.clone() };
        let refused = decide(&busy, true, 100).unwrap_err();
        assert!(refused.contains("Work PC") && refused.contains("stop it first"), "{refused}");
        // A program on a saved machine: run it, or copy it on.
        let both = Spot { runs: Ok(()), ..free };
        assert_eq!(decide(&both, true, 100), Ok(vec![Choice::Run, Choice::Copy]));
        assert_eq!(hover_words(&decide(&both, true, 100), &both, "GAME.COM"), "Drop to choose: run it, copy onto the hard disk");
        // A program on a running saved machine is still run; the copy isn't offered.
        let running = Spot { running: true, hard_disk: HardDisk::Busy, ..both };
        assert_eq!(decide(&running, true, 100), Ok(vec![Choice::Run]));
    }

    #[test]
    fn nothing_that_fits_says_why() {
        let refused = Spot { runs: Err("The built-in PC doesn't run Amiga programs.".into()), ..spot() };
        assert_eq!(decide(&refused, true, 100), Err("The built-in PC doesn't run Amiga programs.".into()));
        let silent = Spot { runs: Err(String::new()), ..spot() };
        assert_eq!(decide(&silent, true, 100), Err("Built-in PC doesn't take this kind of file.".into()));
        assert!(decide(&spot(), false, 0).unwrap_err().contains("Folders"));
        assert!(decide(&spot(), true, LARGEST).unwrap_err().contains("64 MB"));
    }

    #[test]
    fn names_and_times_are_made_plain() {
        assert_eq!(disk_name("a/b:c?.txt"), "a_b_c_.txt");
        assert_eq!(disk_name("..."), "FILE");
        assert_eq!(running_for(5), "just started");
        assert_eq!(running_for(125), "running 2 min");
        assert_eq!(running_for(3725), "running 1 h 2 min");
        let a = Carried::file(PathBuf::from("/x/GAME.COM"));
        assert_eq!(a.name, "GAME.COM");
        assert!(a.same(&Carried::file(PathBuf::from("/x/GAME.COM"))) && !a.same(&Carried::from_image("GAME.COM", vec![1])));
    }
}
