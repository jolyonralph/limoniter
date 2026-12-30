//! The built-in Amiga (the `limoniter-amiga` library) as Limoniter runs it: which models there are and the Kickstarts
//! they take, a floppy made to start a program, and the machine on a thread of its own, kept to its own speed. The
//! panel asks things of it and takes its picture and sound (see `amiga_machine_host`).

use crate::i18n::{tf, tr};
use limoniter_amiga::accelerator::CardRom;
pub use limoniter_amiga::accelerator::{Accelerator, Chip, Speed};
use limoniter_amiga::board::{HEIGHT, WIDTH};
use limoniter_amiga::chip::Set;
use limoniter_amiga::denise::ZD;
use limoniter_amiga::aa::machine::Kind;
use limoniter_amiga::{aa, aaa, machine};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    A500,
    A500Plus,
    A600,
    /// With the AA chips.
    A1200,
    /// ECS's chips with a 68030 and 68882, and its hard disk on SCSI.
    A3000,
    /// AA with a 68EC030, or with a 68040, and its hard disk on IDE.
    A4000,
    A4000For40,
    /// Commodore's prototype of an A3000 with those, a hard disk on SCSI and a signal processor.
    A3000Plus,
    /// The one Commodore never made.
    Aaa,
    /// And the large one there might have been.
    A5000,
}

impl Model {
    pub const ALL: [Model; 10] = [Model::A500, Model::A500Plus, Model::A600, Model::A3000, Model::A1200, Model::A4000, Model::A4000For40, Model::A3000Plus, Model::Aaa, Model::A5000];

    pub fn name(self) -> &'static str {
        match self {
            Model::A500 => "Amiga 500 (OCS)",
            Model::A500Plus => "Amiga 500 Plus (ECS)",
            Model::A600 => "Amiga 600 (ECS)",
            Model::A1200 => "Amiga 1200 (AA, 68EC020)",
            Model::A3000 => "Amiga 3000 (ECS, 68030)",
            Model::A4000 => "Amiga 4000/030 (AA, 68EC030)",
            Model::A4000For40 => "Amiga 4000/040 (AA, 68040)",
            Model::A3000Plus => "Amiga 3000+ (AA, 68030, DSP3210)",
            Model::Aaa => "Amiga 1600 (AAA, 68EC030)",
            Model::A5000 => "AAA Amiga 5000 (68040, DSP3210)",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Model::A500 => "a500",
            Model::A500Plus => "a500plus",
            Model::A600 => "a600",
            Model::A1200 => "a1200",
            Model::A3000 => "a3000",
            Model::A4000 => "a4000",
            Model::A4000For40 => "a4000-040",
            Model::A3000Plus => "a3000plus",
            Model::Aaa => "aaa",
            Model::A5000 => "a5000",
        }
    }

    pub fn from_id(id: &str) -> Option<Model> {
        Model::ALL.into_iter().find(|m| m.id() == id)
    }

    /// The Kickstarts it takes, best first, by the names Set up the Amiga gives them.
    fn kickstarts(self) -> &'static [&'static str] {
        match self {
            Model::A500 => &["kick34005.A500", "kick33180.A500"],
            Model::A500Plus => &["kick37175.A500", "kick40063.A600"],
            Model::A600 => &["kick40063.A600", "kick37350.A600", "kick37175.A500"],
            Model::A1200 => &["kick40068.A1200", "kick39106.A1200", "kick40063.A600"],
            // Only these know its hard disk's chips.
            Model::A3000 | Model::A3000Plus => &["kick40068.A3000", "kick46143.A3000"],
            Model::A4000 | Model::A4000For40 => &["kick40068.A4000", "kick39106.A4000", "kick46143.A4000"],
            // None was written for it, but its chips do what the older ones did; and 3.1 can have our extension.
            Model::Aaa | Model::A5000 => &["kick40063.A600", "kick40068.A1200", "kick37175.A500", "kick37350.A600", "kick34005.A500"],
        }
    }

    /// Whether it has a place for a hard disk.
    pub fn has_hard_disk(self) -> bool {
        !matches!(self, Model::A500 | Model::A500Plus | Model::A600)
    }

    /// Whether it has the AAA chips.
    pub fn is_aaa(self) -> bool {
        matches!(self, Model::Aaa | Model::A5000)
    }

    /// The memory it came with.
    pub fn stock(self) -> Memory {
        let (chip, slow, fast) = match self {
            Model::A500 => (512, 512, 0),
            Model::A500Plus | Model::A600 => (1024, 0, 0),
            Model::A1200 => (2048, 0, 0),
            Model::A3000 => (1024, 0, 1),
            Model::A4000 => (2048, 0, 2),
            Model::A4000For40 => (2048, 0, 4),
            Model::A3000Plus => (2048, 0, 8),
            Model::Aaa => (4096, 0, 4),
            Model::A5000 => (4096, 0, 8),
        };
        Memory { chip, slow, fast }
    }

    /// What it can have: the sizes of chip and slow RAM, in kilobytes, and of fast RAM, in megabytes.
    pub fn sizes(self) -> [&'static [usize]; 3] {
        match self {
            Model::A500 => [&[512, 1024], &[0, 512, 1024, 1536], &[0, 1, 2, 4, 8]],
            Model::A500Plus | Model::A600 => [&[1024, 2048], &[0], &[0, 1, 2, 4, 8]],
            Model::A1200 => [&[2048], &[0], &[0, 1, 2, 4, 8]],
            Model::A3000 => [&[1024, 2048], &[0], &[1, 2, 4, 8]],
            Model::A4000 | Model::A4000For40 | Model::A3000Plus => [&[2048], &[0], &[1, 2, 4, 8]],
            Model::Aaa | Model::A5000 => [&[4096], &[0], &[4, 8, 16]],
        }
    }

    /// What to make one from. Only an AAA one takes an extension ROM, or none.
    pub fn setup(self, rom: Vec<u8>, extension: Vec<u8>, ntsc: bool, memory: Memory) -> Setup {
        let Memory { chip, slow, fast } = memory;
        let newer = |kind, accelerator| Setup::Aa(aa::machine::Setup { ntsc, rom: rom.clone(), chip: chip / 1024, fast, accelerator, kind }, None);
        let chips = match self {
            Model::A500 => Set::Ocs,
            Model::A500Plus | Model::A600 => Set::Ecs,
            Model::A1200 => return newer(Kind::A1200, None),
            Model::A3000 => return newer(Kind::A3000, None),
            Model::A3000Plus => return newer(Kind::A3000Plus, None),
            Model::A4000 => return newer(Kind::A4000, None),
            Model::A4000For40 => return newer(Kind::A4000, Some(Accelerator::m68040(25))),
            Model::Aaa => return Setup::Aaa(aaa::machine::Setup { ntsc, rom, extension, fast, accelerator: None, dsp: false }, None),
            Model::A5000 => return Setup::Aaa(aaa::machine::Setup { ntsc, rom, extension, fast, accelerator: Some(Accelerator::m68040(33)), dsp: true }, None),
        };
        Setup::Old(machine::Setup { chips, ntsc, chip, slow, fast, rom, accelerator: None })
    }
}

/// A machine's memory: chip and slow RAM in kilobytes, and fast RAM in megabytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Memory {
    pub chip: usize,
    pub slow: usize,
    pub fast: usize,
}

impl Memory {
    /// The nearest a model can have, no larger if it can be helped.
    fn within(self, model: Model) -> Memory {
        let nearest = |wanted: usize, sizes: &[usize]| sizes.iter().copied().rfind(|size| *size <= wanted).unwrap_or(sizes[0]);
        let [chip, slow, fast] = model.sizes();
        Memory { chip: nearest(self.chip, chip), slow: nearest(self.slow, slow), fast: nearest(self.fast, fast) }
    }
}

/// How much, in words.
fn size_name(kilobytes: usize) -> String {
    if kilobytes.is_multiple_of(1024) { format!("{} MB", kilobytes / 1024) } else if kilobytes > 1024 { format!("{} MB", kilobytes as f32 / 1024.0) } else { format!("{kilobytes} KB") }
}

/// Lists of the sizes a model can have, for each kind of memory that there's a choice of.
pub fn memory_boxes(ui: &mut eframe::egui::Ui, salt: &str, model: Model, memory: &mut Memory) {
    let [chip, slow, fast] = model.sizes();
    let none = |size: usize, words: String, none: &str| if size == 0 { tr(none).to_string() } else { words };
    let mut one = |id: &str, sizes: &[usize], value: &mut usize, words: &dyn Fn(usize) -> String, about: &str| {
        if sizes.len() > 1 {
            eframe::egui::ComboBox::from_id_salt((salt, id)).selected_text(words(*value)).show_ui(ui, |ui| {
                for size in sizes {
                    ui.selectable_value(value, *size, words(*size));
                }
            }).response.on_hover_text(tr(about));
        }
    };
    one("chip", chip, &mut memory.chip, &|size| { let size = size_name(size); tf!("{size} of chip RAM") }, "The memory the chips share with the processor: pictures, sounds and what the blitter draws must be in it. Changing it starts the Amiga again.");
    one("slow", slow, &mut memory.slow, &|size| none(size, { let size = size_name(size); tf!("{size} of slow RAM") }, "No slow RAM"), "What a board in the A500's trapdoor gives it. The chips can't use it, and it's no faster for the processor than chip RAM. Some games want it. Changing it starts the Amiga again.");
    one("fast", fast, &mut memory.fast, &|size| none(size, { let size = size_name(size * 1024); tf!("{size} of fast RAM") }, "No fast RAM"), "Memory that the processor needn't share with the chips, so programs in it go faster. A few old games start only without it. Changing it starts the Amiga again.");
}

/// The ROM a 68060's card has, with what Kickstart doesn't know of it: where Kickstart looks for one, or, if its own
/// extension's there, where that does.
fn card_rom(card: Option<Accelerator>, beside_extension: bool) -> Result<Option<CardRom>, String> {
    if !card.is_some_and(|card| matches!(card.chip, Chip::M68060 | Chip::M68Lc060)) {
        return Ok(None);
    }
    let at = if beside_extension { 0xE0_0000 } else { 0xF0_0000 };
    Ok(Some(CardRom::new(at, &crate::kickstart33::card_060(at)?)))
}

/// What a machine's made from, for each kind.
pub enum Setup {
    Old(machine::Setup),
    /// And its hard disk's file, as with the next.
    Aa(aa::machine::Setup, Option<PathBuf>),
    Aaa(aaa::machine::Setup, Option<PathBuf>),
}

impl Setup {
    /// A number for all that's in its ROMs, its accelerator's too.
    pub fn roms(&self) -> u32 {
        let (rom, extension, card) = match self {
            Setup::Old(setup) => (&setup.rom, &[][..], setup.accelerator),
            Setup::Aa(setup, _) => (&setup.rom, &[][..], setup.accelerator),
            Setup::Aaa(setup, _) => (&setup.rom, &setup.extension[..], setup.accelerator),
        };
        let card = card_rom(card, !extension.is_empty()).ok().flatten().map(|rom| rom.bytes()).unwrap_or_default();
        crate::dev_hash::crc32(&[rom, extension, &card].concat())
    }

    /// With an accelerator, or none, which leaves it the processor it came with.
    pub fn with_accelerator(mut self, card: Option<Accelerator>) -> Setup {
        match &mut self {
            Setup::Old(setup) => setup.accelerator = card,
            Setup::Aa(setup, _) => setup.accelerator = card.or(setup.accelerator),
            Setup::Aaa(setup, _) => setup.accelerator = card.or(setup.accelerator),
        }
        self
    }

    /// With a hard disk, if it's a machine that can have one and there's a file's name.
    pub fn with_hard_disk(mut self, file: &str) -> Setup {
        if let Setup::Aa(_, disk) | Setup::Aaa(_, disk) = &mut self
            && !file.is_empty()
        {
            *disk = Some(file.into());
        }
        self
    }
}

/// A hard disk kept in a file, which is written to as the Amiga writes.
struct DiskFile {
    file: std::fs::File,
    /// Where the partition is in it, which may be the whole of it.
    start: u64,
    length: u64,
    /// Kept while an Amiga has it.
    claim: Option<crate::disk_take::Claim>,
}

/// Whether an image can be an Amiga's hard disk here; if not, why not.
pub fn takes_hard_disk(path: &Path) -> Result<(), String> {
    DiskFile::look(path).map(|_| ())
}

impl DiskFile {
    fn open(path: &Path) -> Result<DiskFile, String> {
        let mut disk = DiskFile::look(path)?;
        disk.claim = Some(crate::disk_take::Claim::on(path)?);
        Ok(disk)
    }

    fn look(path: &Path) -> Result<DiskFile, String> {
        use std::io::Read;
        let failed = |e: std::io::Error| tf!("{} couldn't be read: {e}", path.display());
        // One that can't be written to can still be read.
        let mut file = std::fs::OpenOptions::new().read(true).write(true).open(path).or_else(|_| std::fs::File::open(path)).map_err(failed)?;
        let length = file.metadata().map_err(failed)?.len();
        let mut head = vec![0; length.min(16 * 512) as usize];
        file.read_exact(&mut head).map_err(failed)?;
        let crate::hd_copy::Place::Amiga { start, length } = crate::hd_copy::place_of(&head, length, "disk.hdf")? else {
            return Err(tf!("{} isn't an Amiga's hard disk.", path.display()));
        };
        let mut disk = DiskFile { file, start, length, claim: None };
        let mut first = [0; 4];
        if !aaa::harddisk::Blocks::read(&mut disk, 0, &mut first) || !first.starts_with(b"DOS") {
            return Err(tf!("{} isn't formatted for AmigaDOS: this Amiga takes a hard disk image (HDF) whose first partition is, and uses that one.", path.display()));
        }
        Ok(disk)
    }

    /// The whole of it, as a drive has it, whose first blocks say where its partitions are.
    fn open_whole(path: &Path) -> Result<Box<dyn aaa::harddisk::Blocks>, String> {
        let mut disk = DiskFile::open(path)?;
        if disk.start > 0 {
            let end = disk.file.metadata().map_or(disk.start + disk.length, |file| file.len());
            (disk.start, disk.length) = (0, end);
            return Ok(Box::new(disk));
        }
        // One partition by itself is given a first cylinder that says so, of the 32 blocks such an image's have.
        let mut kind = [0; 4];
        aaa::harddisk::Blocks::read(&mut disk, 0, &mut kind);
        let cylinders = disk.length / Partition::BEFORE + 1;
        let head = crate::hard_disk::rigid_disk(cylinders as u32, 1, 32, "DH0", u32::from_be_bytes(kind)).concat();
        Ok(Box::new(Partition { head, disk }))
    }
}

/// A partition's image with what a drive has before its first.
struct Partition {
    head: Vec<u8>,
    disk: DiskFile,
}

impl Partition {
    const BEFORE: u64 = 32 * 512;
}

impl aaa::harddisk::Blocks for Partition {
    fn length(&self) -> u64 {
        Self::BEFORE + self.disk.length / Self::BEFORE * Self::BEFORE
    }

    fn read(&mut self, at: u64, to: &mut [u8]) -> bool {
        if at >= Self::BEFORE {
            return self.disk.read(at - Self::BEFORE, to);
        }
        to.fill(0);
        if let Some(from) = self.head.get(at as usize..) {
            let length = from.len().min(to.len());
            to[..length].copy_from_slice(&from[..length]);
        }
        true
    }

    /// What's before the partition isn't in the file, so it can't be changed.
    fn write(&mut self, at: u64, from: &[u8]) -> bool {
        at >= Self::BEFORE && self.disk.write(at - Self::BEFORE, from)
    }
}

impl aaa::harddisk::Blocks for DiskFile {
    fn length(&self) -> u64 {
        self.length
    }

    fn read(&mut self, at: u64, to: &mut [u8]) -> bool {
        use std::io::{Read, Seek, SeekFrom};
        self.file.seek(SeekFrom::Start(self.start + at)).and_then(|_| self.file.read_exact(to)).is_ok()
    }

    fn write(&mut self, at: u64, from: &[u8]) -> bool {
        use std::io::{Seek, SeekFrom, Write};
        self.file.seek(SeekFrom::Start(self.start + at)).and_then(|_| self.file.write_all(from)).is_ok()
    }
}

/// The machine, of any kind.
enum Whole {
    Old(Box<machine::Machine>),
    Aa(Box<aa::machine::Machine>),
    Aaa(Box<aaa::machine::Machine>),
}

/// The same thing done to any kind: they're worked alike.
macro_rules! either {
    ($whole:expr, $machine:ident => $what:expr) => {
        match $whole {
            Whole::Old($machine) => $what,
            Whole::Aa($machine) => $what,
            Whole::Aaa($machine) => $what,
        }
    };
}

/// An accelerator as settings name it: its megahertz or "unlimited", after its processor if that's not a 68030, or
/// nothing for none.
pub fn accelerator_id(card: Option<Accelerator>) -> String {
    let Some(card) = card else { return String::new() };
    let speed = match card.speed {
        Speed::At(megahertz) => megahertz.to_string(),
        Speed::Unlimited => "unlimited".into(),
    };
    match card.chip {
        Chip::M68030 => speed,
        Chip::M68040 => format!("68040-{speed}"),
        Chip::M68060 => format!("68060-{speed}"),
        Chip::M68Lc060 => format!("68lc060-{speed}"),
    }
}

pub fn accelerator_from(id: &str) -> Option<Accelerator> {
    Accelerator::ALL.into_iter().find(|card| accelerator_id(Some(*card)) == id)
}

/// And as it's called.
pub fn accelerator_name(card: Option<Accelerator>) -> String {
    let Some(card) = card else { return tr("No accelerator").into() };
    match (card.chip, card.speed) {
        (Chip::M68030, Speed::At(megahertz)) => tf!("68030 at {megahertz} MHz"),
        (Chip::M68030, Speed::Unlimited) => tr("68030, unlimited").into(),
        (Chip::M68040, Speed::At(megahertz)) => tf!("68040 at {megahertz} MHz"),
        (Chip::M68040, Speed::Unlimited) => tr("68040, unlimited").into(),
        (Chip::M68060, Speed::At(megahertz)) => tf!("68060 at {megahertz} MHz"),
        (Chip::M68060, Speed::Unlimited) => tr("68060, unlimited").into(),
        (Chip::M68Lc060, Speed::At(megahertz)) => tf!("68LC060 at {megahertz} MHz"),
        (Chip::M68Lc060, Speed::Unlimited) => tr("68LC060, unlimited").into(),
    }
}

/// A list of them to choose from.
pub fn accelerator_box(ui: &mut eframe::egui::Ui, salt: &str, card: &mut Option<Accelerator>) -> bool {
    let before = *card;
    eframe::egui::ComboBox::from_id_salt(salt).selected_text(accelerator_name(*card)).show_ui(ui, |ui| {
        for one in std::iter::once(None).chain(Accelerator::ALL.map(Some)) {
            ui.selectable_value(card, one, accelerator_name(one));
        }
    }).response.on_hover_text(tr("A faster processor in place of the Amiga's own, with fast memory of its own. The chips, picture and sound keep to their speed. Unlimited goes as fast as this computer can run it. A 68030 has an MMU here and no FPU. A 68040 has both, and as on a real one Workbench needs a 68040.library in its Libs drawer, which Workbench 3.1's Install disk has. A 68060 has its own 68060.library in a ROM on the card, so there's nothing to install (Kickstart 2.04 or later). A 68LC060 has no FPU. A few old games and demos need the Amiga's own processor."));
    *card != before
}

/// What the person has set, kept in a file beside the settings.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Chosen {
    /// None until one's chosen: then it's the first that has a Kickstart.
    pub model: Option<Model>,
    pub ntsc: bool,
    /// The arrow keys and Ctrl are a joystick.
    pub stick: bool,
    /// Floppies are read as fast as they can be, rather than at a real drive's speed.
    pub fast_disks: bool,
    /// The CD-ROM drive reads as fast as it can, rather than at double speed.
    pub fast_cd: bool,
    /// The AAA machine has its 3.1 as it was, with no 3.3 beside it.
    pub plain_kickstart: bool,
    /// The Workbench disk that's in the ROM beside 3.3, or nothing for the one kept or found, or none at all.
    pub workbench: String,
    pub no_workbench: bool,
    /// The A500 has LimStart 1.3, the system of our own that's being tested, instead of a Kickstart.
    pub limstart: bool,
    /// The memory of the models that have been given other than they came with.
    pub memory: Vec<(Model, Memory)>,
    pub accelerator: Option<Accelerator>,
    /// The A1200's and AAA machine's hard disk, an image file, or nothing.
    pub hard_disk: String,
    /// A genlock's video stops at its end, and isn't heard.
    pub video_once: bool,
    pub video_hushed: bool,
    /// The floppy drives there are, and whether each takes high-density disks. The first is always there.
    pub drives: [Option<bool>; 4],
    /// This computer's drive that the AAA machine's CD0: is, or nothing.
    pub cd_drive: String,
}

impl Chosen {
    pub fn from_text(text: &str) -> Chosen {
        let mut chosen = Chosen::default();
        for (key, value) in text.lines().filter_map(|line| line.split_once('=')) {
            match key {
                "model" => chosen.model = Model::from_id(value.trim()),
                "ntsc" => chosen.ntsc = value.trim() == "yes",
                "fast-disks" => chosen.fast_disks = value.trim() == "yes",
                "fast-cd" => chosen.fast_cd = value.trim() == "yes",
                "plain-kickstart" => chosen.plain_kickstart = value.trim() == "yes",
                "workbench" => chosen.workbench = value.trim().into(),
                "limstart" => chosen.limstart = value.trim() == "yes",
                "no-workbench" => chosen.no_workbench = value.trim() == "yes",
                // Before 0.27, one size of fast RAM for them all.
                "fast-ram" => {
                    if let Some(fast) = value.trim().parse().ok().filter(|fast| *fast > 0) {
                        for model in [Model::A500, Model::A500Plus, Model::A600, Model::A1200] {
                            chosen.set_memory(model, Memory { fast, ..model.stock() });
                        }
                    }
                }
                "accelerator" => chosen.accelerator = accelerator_from(value.trim()),
                "hard-disk" => chosen.hard_disk = value.trim().into(),
                "drives" => {
                    for (drive, word) in chosen.drives.iter_mut().zip(value.split_whitespace()) {
                        *drive = match word {
                            "dd" => Some(false),
                            "hd" => Some(true),
                            _ => None,
                        };
                    }
                }
                "cd-drive" => chosen.cd_drive = value.trim().into(),
                "video-once" => chosen.video_once = value.trim() == "yes",
                "video-hushed" => chosen.video_hushed = value.trim() == "yes",
                "stick" => chosen.stick = value.trim() == "yes",
                _ => {
                    if let Some(model) = key.strip_prefix("memory-").and_then(Model::from_id)
                        && let [chip, slow, fast] = value.split_whitespace().filter_map(|n| n.parse().ok()).collect::<Vec<usize>>()[..]
                    {
                        chosen.set_memory(model, Memory { chip, slow, fast });
                    }
                }
            }
        }
        chosen
    }

    /// A model's memory: what's been chosen for it, or what it came with.
    pub fn memory(&self, model: Model) -> Memory {
        self.memory.iter().find(|(m, _)| *m == model).map_or(model.stock(), |(_, memory)| *memory)
    }

    pub fn set_memory(&mut self, model: Model, memory: Memory) {
        self.memory.retain(|(m, _)| *m != model);
        let memory = memory.within(model);
        if memory != model.stock() {
            self.memory.push((model, memory));
        }
    }

    pub fn to_text(&self) -> String {
        let yes = |on: bool| if on { "yes" } else { "no" };
        let mut text = format!(
            "model={}\nntsc={}\nstick={}\nfast-disks={}\nfast-cd={}\nplain-kickstart={}\nworkbench={}\nno-workbench={}\nlimstart={}\naccelerator={}\nhard-disk={}\nvideo-once={}\nvideo-hushed={}\ndrives={}\ncd-drive={}\n",
            self.model.map_or("", Model::id),
            yes(self.ntsc),
            yes(self.stick),
            yes(self.fast_disks),
            yes(self.fast_cd),
            yes(self.plain_kickstart),
            self.workbench,
            yes(self.no_workbench),
            yes(self.limstart),
            accelerator_id(self.accelerator),
            self.hard_disk,
            yes(self.video_once),
            yes(self.video_hushed),
            self.drives.map(|drive| drive.map_or("none", |high| if high { "hd" } else { "dd" })).join(" "),
            self.cd_drive
        );
        for (model, Memory { chip, slow, fast }) in &self.memory {
            text += &format!("memory-{}={chip} {slow} {fast}\n", model.id());
        }
        text
    }
}

static CHOSEN: Mutex<Option<Chosen>> = Mutex::new(None);

fn side_file() -> Option<PathBuf> {
    if cfg!(test) { None } else { crate::settings::data_folder().map(|dir| dir.join("built-in-amiga.txt")) }
}

pub fn chosen() -> Chosen {
    let mut kept = CHOSEN.lock().unwrap_or_else(PoisonError::into_inner);
    kept.get_or_insert_with(|| side_file().and_then(|file| std::fs::read_to_string(file).ok()).map(|text| Chosen::from_text(&text)).unwrap_or_default()).clone()
}

pub fn choose(chosen: Chosen) {
    if let Some(file) = side_file() {
        let _ = std::fs::write(file, chosen.to_text());
    }
    *CHOSEN.lock().unwrap_or_else(PoisonError::into_inner) = Some(chosen);
}

/// A model's system: its name for people, the Kickstart, and what goes beside that.
pub struct System {
    pub name: String,
    pub rom: Vec<u8>,
    pub extension: Vec<u8>,
    /// The Workbench disk that's in it, by its file's name.
    pub workbench: Option<String>,
    /// Why the one that was to be isn't.
    pub trouble: Option<String>,
}

/// LimStart 1.3, our own system in place of Commodore's 1.3, written apart from this (its source is its own project) and
/// here to be tested.
const LIMSTART_13: &[u8] = include_bytes!("../data/limstart/limstart-1.3.rom");

/// The best Kickstart in a folder for a model, or LimStart if that's chosen. The AAA one's 3.1 is made 3.3 unless it's to be plain.
pub fn kickstart(model: Model, folder: &Path, chosen: &Chosen) -> Option<System> {
    if model == Model::A500 && chosen.limstart {
        return Some(System { name: tr("LimStart 1.3 (test)").into(), rom: LIMSTART_13.to_vec(), extension: Vec::new(), workbench: None, trouble: None });
    }
    model.kickstarts().iter().find_map(|file| {
        let rom = crate::amiga_setup::read_rom(&folder.join(file), &[]).ok()?;
        if rom.known.file != *file {
            return None;
        }
        let newer = model.is_aaa() && !chosen.plain_kickstart && crate::kickstart33::BESIDE.contains(file);
        let mut extension = if newer { crate::kickstart33::rom().unwrap_or_default().to_vec() } else { Vec::new() };
        let (mut workbench, mut trouble) = (None, None);
        let disk = if extension.is_empty() || chosen.no_workbench {
            None
        } else if chosen.workbench.is_empty() {
            crate::kickstart33::workbench(folder, &if cfg!(test) { Vec::new() } else { crate::amiga_run::usual_places() })
        } else {
            Some(PathBuf::from(&chosen.workbench))
        };
        if let Some(path) = disk {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            match std::fs::read(&path).map_err(|e| tf!("{} couldn't be read: {e}", path.display())).and_then(|disk| crate::kickstart33::rom_with_disk(&name, &disk)) {
                Ok(whole) => (extension, workbench) = (whole, Some(name.into_owned())),
                Err(why) => trouble = Some(why),
            }
        }
        let name = if extension.is_empty() { rom.known.name.to_string() } else { tf!("Kickstart 3.3, on {}", rom.known.name) };
        let rom = if extension.is_empty() { rom.bytes } else { crate::kickstart33::over(rom.bytes) };
        Some(System { name, rom, extension, workbench, trouble })
    })
}

/// The model to start: the one chosen, or the first with a Kickstart.
pub fn model_to_start(folder: &Path) -> Model {
    chosen().model.unwrap_or_else(|| Model::ALL.into_iter().find(|m| kickstart(*m, folder, &Chosen::default()).is_some()).unwrap_or(Model::A500))
}

/// A floppy that starts a program: the program, and the script AmigaDOS runs as it starts.
pub fn floppy_with(name: &str, program: &[u8]) -> Result<Vec<u8>, String> {
    use crate::media::write::{Addition, Blank, writer};
    let mut disk = Blank::AmigaDd.make("Limoniter");
    let boot = crate::amiga_bootblock_id::standard_boot_block(disk[3], 880, false);
    disk[..boot.len()].copy_from_slice(&boot);
    let full = |why: String| tf!("The program couldn't be put on a floppy for the Amiga: {why}");
    let mut volume = writer("program.adf", disk)?;
    let file = |name: &str, bytes: &[u8]| Addition { name: name.into(), bytes: bytes.to_vec(), ..Default::default() };
    volume.add(None, &file(name, program)).map_err(full)?;
    volume.make_folder(None, "s").map_err(full)?;
    let there = crate::media::open(Arc::new(volume.bytes().to_vec()), "program.adf")?.list(None)?;
    let folder = there.iter().find(|entry| entry.name == "s").ok_or_else(|| full(String::new()))?;
    volume.add(Some(folder), &file("startup-sequence", format!("{name}\n").as_bytes())).map_err(full)?;
    Ok(volume.bytes().to_vec())
}

/// The part of the beam's picture that's shown: what a monitor would show, borders and all, with the usual screen in
/// the middle. The right border's end is in the row below, where the beam's count begins again before it has flown back.
const LEFT: usize = 0x73 * 4;
const TOP: usize = 26;
const SHOWN_WIDTH: usize = 348 * 2;
/// How wide the picture is for its height, on a monitor of the time.
const ASPECT: f32 = 1.26;

/// What the panel takes from it.
#[derive(Default)]
pub struct Shown {
    /// The picture, each line twice (or both frames of an interlaced one) if there are few, as red, green, blue and
    /// alpha: with a genlock, its video shows through where that's nothing.
    pub picture: Vec<u8>,
    pub width: usize,
    pub height: usize,
    /// How wide it's to be shown for its height.
    pub aspect: f32,
    pub frames: u64,
    /// The power light, which programs dim, and the drive's motor.
    pub power: bool,
    pub drive: bool,
    /// Made since it was last taken, at the speaker's rate.
    pub sound: Vec<[f32; 2]>,
    /// How fast it's going, as a part of a real one's speed, and its processor's megahertz.
    pub speed: f32,
    pub megahertz: f32,
    /// What a person ought to know of a disk that's been written on.
    pub trouble: Option<String>,
}

/// What's asked of it.
pub enum Ask {
    Key(u8, bool),
    Mouse(i32, i32),
    /// The first and second buttons of a port.
    Buttons(usize, bool, bool),
    /// Up, down, left and right.
    Stick([bool; 4]),
    /// A floppy, and its file if it can be written to.
    Insert(usize, Vec<u8>, Option<PathBuf>),
    /// What's been written on the floppies put in their files; then it says so.
    Settle(Sender<()>),
    /// Its whole state, once what's been written on its floppies is in their files; and back to one, with the files of
    /// the floppies in it that can still be written to.
    Keep(Sender<Vec<u8>>),
    Back(Vec<u8>, [Option<PathBuf>; 4], Sender<Result<(), Wrong>>),
    Eject(usize),
    /// A drive connected, for high-density disks too or not, or changed to be, or taken away.
    Drive(usize, Option<bool>),
    /// A disc in the AAA machine's CD-ROM drive, or none.
    Cd(Option<aaa::cdrom::Disc>),
    /// Floppies as fast as they can be, or at a real drive's speed.
    FastDisks(bool),
    /// The CD-ROM drive as fast as it can be, or at double speed.
    FastCd(bool),
    /// A genlock fitted, or taken off.
    Genlock(bool),
    /// Its sound goes straight to the speaker, and not to what's `Shown`.
    Speaker(crate::speaker::Feed),
    Reset,
    Pause(bool),
    /// A debugger put on it, and what's asked of that.
    Attach(Box<crate::amiga_own_debug::Debugger>),
    Debug(crate::remote_debug::Ask),
    /// So many frames at once, as fast as it can; then it says so. For screenshots and tests.
    Run(usize, Sender<()>),
}

pub use limoniter_amiga::state::Wrong;

/// The machine and what's made of its picture and sound.
struct Works {
    machine: Whole,
    /// The files of the floppies that can be written to.
    files: [Option<PathBuf>; 4],
    shown: Arc<Mutex<Shown>>,
    /// The speaker's rate, and how far the sample being made has got, in parts of a colour clock's `rate`.
    rate: u32,
    made: u64,
    sum: [i64; 2],
    count: u32,
    ntsc: bool,
    /// What's between its chips and its sockets, for those that have it.
    filter: Option<limoniter_amiga::filter::Filter>,
    speaker: Option<crate::speaker::Feed>,
    hushed: Arc<AtomicBool>,
    debugger: Option<Box<crate::amiga_own_debug::Debugger>>,
}

/// Colour clocks a second.
fn clocks(ntsc: bool) -> u32 {
    if ntsc { 3_579_545 } else { 3_546_895 }
}

/// The picture of one of the older machines.
fn show_old(machine: &machine::Machine, ntsc: bool, shown: &mut Shown) {
    let board = &machine.hardware.board;
    let lines = if ntsc { 262 } else { HEIGHT - 1 } - TOP;
    (shown.width, shown.height, shown.aspect) = (SHOWN_WIDTH, lines * 2, ASPECT);
    shown.picture.resize(SHOWN_WIDTH * lines * 2 * 4, 255);
    // The frame just drawn, whose lines are the upper of each pair if it was the long one. The next has begun.
    let interlaced = board.agnus.interlaced().map(|next_is_long| !next_is_long);
    for line in 0..lines {
        let from = &board.picture[(line + TOP) * WIDTH + LEFT..][..SHOWN_WIDTH * 2];
        let rows = match interlaced {
            None => line * 2..line * 2 + 2,
            Some(true) => line * 2..line * 2 + 1,
            Some(false) => line * 2 + 1..line * 2 + 2,
        };
        for row in rows {
            let to = &mut shown.picture[row * SHOWN_WIDTH * 4..][..SHOWN_WIDTH * 4];
            for (pixel, pair) in to.as_chunks_mut::<4>().0.iter_mut().zip(from.as_chunks::<2>().0) {
                // Two super-high resolution pixels to one here.
                let gun = |at: u32| ((pair[0] >> at & 15) + (pair[1] >> at & 15)) * 17 / 2;
                let seen = 2 - (pair[0] & ZD) / ZD - (pair[1] & ZD) / ZD;
                *pixel = [gun(8) as u8, gun(4) as u8, gun(0) as u8, (seen * 127 + seen / 2) as u8];
            }
        }
    }
}

/// The A1200's picture: as an older machine's, unless a program has set the beam going some other way.
fn show_aa(machine: &aa::machine::Machine, ntsc: bool, shown: &mut Shown) {
    const WIDTH: usize = aa::board::WIDTH;
    let board = &machine.hardware.board;
    let (left, top, across, lines) = match board.alice.programmed() {
        Some(_) => {
            let [left, right, top, bottom] = board.alice.shown().map(usize::from);
            (left, top, right.saturating_sub(left).clamp(64, WIDTH - left), bottom.saturating_sub(top).clamp(64, aa::board::HEIGHT - top))
        }
        None => (LEFT, TOP, SHOWN_WIDTH * 2, if ntsc { 262 } else { HEIGHT - 1 } - TOP),
    };
    let interlaced = board.alice.interlaced().map(|next_is_long| !next_is_long);
    // Few lines are drawn twice, and so are both frames' of an interlaced picture.
    let twice = lines < 400 || interlaced.is_some();
    // Half as many pixels as there could be are enough for a television, but not in half a line's time.
    let each = if across > 1000 { 2 } else { 1 };
    let width = across / each;
    (shown.width, shown.height) = (width, lines * if twice { 2 } else { 1 });
    shown.aspect = if board.alice.programmed().is_some() { 4.0 / 3.0 } else { ASPECT };
    shown.picture.resize(shown.width * shown.height * 4, 255);
    for line in 0..lines {
        let from = &board.picture[(line + top) * WIDTH + left..][..width * each];
        let rows = match interlaced {
            _ if !twice => line..line + 1,
            None => line * 2..line * 2 + 2,
            Some(true) => line * 2..line * 2 + 1,
            Some(false) => line * 2 + 1..line * 2 + 2,
        };
        for row in rows {
            let to = &mut shown.picture[row * width * 4..][..width * 4];
            for (pixel, some) in to.as_chunks_mut::<4>().0.iter_mut().zip(from.chunks_exact(each)) {
                let [a, b] = [some[0], some[each - 1]];
                // The average, a byte at a time with nothing carried between them.
                let [_, red, green, blue] = ((a & b) + ((a ^ b) >> 1 & 0x7F_7F7F)).to_be_bytes();
                let seen = 2 - (a & aa::lisa::ZD) / aa::lisa::ZD - (b & aa::lisa::ZD) / aa::lisa::ZD;
                *pixel = [red, green, blue, (seen * 127 + seen / 2) as u8];
            }
        }
    }
}

/// The picture of the AAA machine, whose size and place are the program's to choose.
fn show_aaa(machine: &aaa::machine::Machine, shown: &mut Shown) {
    let board = &machine.hardware.board;
    let place = board.frame;
    if place.width == 0 || place.height == 0 {
        return;
    }
    // A television's few lines are drawn twice, as the older machines' are.
    let twice = if place.height < 400 { 2 } else { 1 };
    (shown.width, shown.height) = (place.width, place.height * twice);
    let square = place.width as f32 / place.height as f32;
    // Pixels that are nearly square on a monitor's 4 by 3 are square.
    shown.aspect = if place.lines < 320 { ASPECT } else if (1.2..1.5).contains(&square) { square } else { 4.0 / 3.0 };
    shown.picture.resize(shown.width * shown.height * 4, 255);
    for (row, to) in shown.picture.chunks_exact_mut(place.width * 4).enumerate() {
        let from = &board.picture[(place.top + row / twice) * aaa::monica::WIDTH + place.left..][..place.width];
        for (pixel, colour) in to.as_chunks_mut::<4>().0.iter_mut().zip(from) {
            let [_, red, green, blue] = colour.to_be_bytes();
            *pixel = [red, green, blue, if colour & aaa::monica::ZD == 0 { 255 } else { 0 }];
        }
    }
}

/// Let go of, as when it's stopped or Limoniter's closed, it saves what's been written first.
impl Drop for Amiga {
    fn drop(&mut self) {
        self.settle();
    }
}

impl Works {
    /// What's been written on a floppy, put in its file. `now` even if the machine's in the middle of it.
    fn save(&mut self, n: usize, now: bool) {
        let Some(path) = &self.files[n] else { return };
        let trouble = either!(&mut self.machine, machine => {
            let drives = &mut machine.hardware.drives;
            if now {
                drives.all[n].as_mut().and_then(|drive| drive.disk());
                drives.writing = false;
            }
            let failed = drives.written(n).and_then(|image| crate::own_disks::write(path, image).err()).map(|e| tf!("What the Amiga wrote couldn't be saved to {}: {e}", path.display()));
            let strange = if now { drives.all[n].as_mut().and_then(|drive| drive.disk()).map_or(0, |disk| disk.strange()) } else { 0 };
            failed.or_else(|| (strange > 0).then(|| tf!("{strange} of the tracks on {} were written in another machine's layout, or not whole. Its file can't hold those, and they weren't kept.", path.display())))
        });
        if trouble.is_some() {
            self.shown.lock().unwrap_or_else(PoisonError::into_inner).trouble = trouble;
        }
    }

    /// All of them, before a floppy's taken out or the machine goes.
    fn save_all(&mut self) {
        (0..4).for_each(|n| self.save(n, true));
    }

    /// A frame, and how long a real one would have taken over it.
    fn frame(&mut self) -> Duration {
        let began = Instant::now();
        let sound = either!(&mut self.machine, machine => {
            machine.hardware.sound = Some(Vec::with_capacity(72_000));
            match self.debugger.as_mut().filter(|debugger| debugger.looking()) {
                Some(debugger) => debugger.frame(machine.as_mut()),
                None => machine.frame(),
            }
            machine.hardware.sound.take().unwrap_or_default()
        });
        let mut samples = Vec::with_capacity(2_000);
        let clocks = u64::from(clocks(self.ntsc));
        // There's a pair of them a colour clock.
        let taken = Duration::from_secs_f64(sound.len() as f64 / clocks as f64);
        // Each of the speaker's samples is the average of what the Amiga made in its time.
        for [left, right] in sound {
            self.sum[0] += i64::from(left);
            self.sum[1] += i64::from(right);
            self.count += 1;
            self.made += u64::from(self.rate);
            if self.made >= clocks {
                self.made -= clocks;
                samples.push(self.sum.map(|sum| sum as f32 / self.count as f32 / 16_384.0 * 0.8));
                (self.sum, self.count) = ([0; 2], 0);
            }
        }
        let bright = either!(&self.machine, machine => machine.hardware.power_light());
        if let Some(filter) = &mut self.filter {
            samples.iter_mut().for_each(|sample| *sample = filter.pass(*sample, bright));
        }
        let quiet = self.hushed.load(Relaxed);
        if let Some(speaker) = self.speaker.as_ref().filter(|_| !quiet) {
            speaker.push(samples.drain(..));
        }
        let mut shown = self.shown.lock().unwrap_or_else(PoisonError::into_inner);
        if self.speaker.is_none() {
            shown.sound.append(&mut samples);
        }
        // Nobody's taking it: a second is plenty to keep.
        let over = shown.sound.len().saturating_sub(self.rate as usize);
        shown.sound.drain(..over);
        self.show(&mut shown);
        drop(shown);
        // An unlimited processor goes by how long this took.
        if !self.stopped() {
            either!(&mut self.machine, machine => machine.tune(began.elapsed().as_secs_f64(), taken.as_secs_f64()));
        }
        taken
    }

    /// The last frame's picture, and its lights.
    fn show(&self, shown: &mut Shown) {
        match &self.machine {
            Whole::Old(machine) => show_old(machine, self.ntsc, shown),
            Whole::Aa(machine) => show_aa(machine, self.ntsc, shown),
            Whole::Aaa(machine) => show_aaa(machine, shown),
        }
        (shown.power, shown.drive) = either!(&self.machine, machine => (machine.hardware.power_light(), machine.hardware.drives.all.iter().flatten().any(|drive| drive.motor())));
        shown.megahertz = either!(&self.machine, machine => machine.megahertz());
        shown.frames += 1;
    }

    /// Whether its debugger has it stopped.
    fn stopped(&self) -> bool {
        self.debugger.as_ref().is_some_and(|debugger| debugger.stopped)
    }

    /// Does what's asked; whether it's now to be paused, if that was asked.
    fn answer(&mut self, ask: Ask) -> Option<bool> {
        match ask {
            Ask::Speaker(feed) => self.speaker = Some(feed),
            Ask::Pause(on) => {
                (0..4).for_each(|n| self.save(n, false));
                return Some(on);
            }
            Ask::Settle(done) => {
                self.save_all();
                let _ = done.send(());
            }
            Ask::Keep(done) => {
                self.save_all();
                let _ = done.send(either!(&self.machine, machine => limoniter_amiga::state::keep(machine.as_ref())));
            }
            Ask::Back(state, files, done) => {
                self.save_all();
                let went = either!(&mut self.machine, machine => {
                    let went = limoniter_amiga::state::back(machine.as_mut(), &state);
                    if went.is_ok() {
                        // One that's parted from its file can't be written to, as what was would be lost.
                        for (drive, file) in machine.hardware.drives.all.iter_mut().zip(&files) {
                            if let Some(disk) = drive.as_mut().and_then(|drive| drive.disk()) {
                                disk.writable = file.is_some();
                            }
                        }
                    }
                    went
                });
                if went.is_ok() {
                    self.files = files;
                    if let Some(debugger) = &mut self.debugger {
                        debugger.forget();
                    }
                    let shown = self.shown.clone();
                    self.show(&mut shown.lock().unwrap_or_else(PoisonError::into_inner));
                }
                let _ = done.send(went);
            }
            Ask::Insert(drive, image, file) => {
                self.save(drive, true);
                let writable = file.is_some();
                self.files[drive] = file;
                either!(&mut self.machine, machine => {
                    // Its size was looked at before it was asked for.
                    let _ = machine.insert(drive, &image);
                    if let Some(disk) = machine.hardware.drives.all[drive].as_mut().and_then(|drive| drive.disk()) {
                        disk.writable = writable;
                    }
                });
            }
            Ask::Eject(drive) => {
                self.save(drive, true);
                self.files[drive] = None;
                either!(&mut self.machine, machine => machine.eject(drive));
            }
            Ask::Attach(debugger) => self.debugger = Some(debugger),
            Ask::Debug(ask) => {
                if let Some(debugger) = &mut self.debugger
                    && !either!(&mut self.machine, machine => debugger.answer(machine.as_mut(), ask))
                {
                    self.debugger = None;
                }
            }
            Ask::Cd(disc) => {
                if let Whole::Aaa(machine) = &mut self.machine {
                    machine.hardware.cd.change(disc);
                }
            }
            Ask::FastCd(on) => {
                if let Whole::Aaa(machine) = &mut self.machine {
                    machine.hardware.cd.fast = on;
                }
            }
            Ask::Run(frames, done) => {
                for _ in 0..frames {
                    if self.stopped() {
                        break;
                    }
                    self.frame();
                }
                let _ = done.send(());
            }
            ask => either!(&mut self.machine, machine => match ask {
                Ask::Key(code, down) => machine.key(code, down),
                // The counters hold eight bits, and more than half of that looks like going back.
                Ask::Mouse(across, down) => machine.mouse(across.clamp(-120, 120) as i8, down.clamp(-120, 120) as i8),
                Ask::Buttons(port, first, second) => {
                    machine.hardware.fire[port] = first;
                    machine.second_button(port, second);
                }
                Ask::Stick(ways) => machine.joystick(ways),
                Ask::Drive(n, kind) => {
                    let drive = &mut machine.hardware.drives.all[n];
                    match (kind, drive.as_mut()) {
                        (Some(high), Some(drive)) => drive.high = high,
                        (kind, _) => *drive = kind.map(machine::drive::Drive::new),
                    }
                }
                Ask::FastDisks(on) => machine.hardware.drives.fast = on,
                Ask::Genlock(on) => machine.set_genlock(on),
                Ask::Reset => {
                    machine.reset();
                    if let Some(debugger) = &mut self.debugger {
                        debugger.forget();
                    }
                }
                Ask::Pause(_) | Ask::Run(..) | Ask::Speaker(_) | Ask::Cd(_) | Ask::FastCd(_) | Ask::Settle(_) | Ask::Keep(_) | Ask::Back(..) | Ask::Insert(..) | Ask::Eject(_) | Ask::Attach(_) | Ask::Debug(_) => {}
            }),
        }
        None
    }

    fn run(mut self, asks: &Receiver<Ask>, hold: bool) {
        let mut paused = hold;
        let mut due = Instant::now();
        // How much of its own time has gone by, and since when.
        let (mut counted, mut since) = (Duration::ZERO, Instant::now());
        loop {
            // Asleep while it's paused, until something's asked.
            let ask = if paused || self.stopped() { asks.recv().map_err(|_| TryRecvError::Disconnected) } else { asks.try_recv() };
            match ask {
                Ok(ask) => {
                    if let Some(on) = self.answer(ask) {
                        (paused, due, counted, since) = (on, Instant::now(), Duration::ZERO, Instant::now());
                    }
                    continue;
                }
                Err(TryRecvError::Disconnected) => return self.save_all(),
                Err(TryRecvError::Empty) => {}
            }
            let frame = self.frame();
            counted += frame;
            if since.elapsed() > Duration::from_secs(1) {
                (0..4).for_each(|n| self.save(n, false));
                let speed = counted.as_secs_f32() / since.elapsed().as_secs_f32();
                self.shown.lock().unwrap_or_else(PoisonError::into_inner).speed = speed;
                (counted, since) = (Duration::ZERO, Instant::now());
            }
            due += frame;
            let now = Instant::now();
            if due > now {
                std::thread::sleep(due - now);
            } else if now - due > Duration::from_millis(100) {
                // Too far behind to catch up, so it goes on from here.
                due = now;
            }
        }
    }
}

/// An Amiga that's switched on. It stops when this goes.
pub struct Amiga {
    asks: Sender<Ask>,
    pub shown: Arc<Mutex<Shown>>,
    pub paused: bool,
    hushed: Arc<AtomicBool>,
}

/// Whether it's the size of a high-density floppy, which takes a drive for them.
pub fn high_density(bytes: &[u8]) -> bool {
    bytes.len() >= 1_474_560 && !bytes.starts_with(b"UAE-1ADF")
}

/// Whether a floppy's image is one its drives take; if not, why not.
pub fn takes_floppy(bytes: &[u8]) -> Result<(), String> {
    match bytes.len() {
        901_120 | 737_280 | 1_474_560 => Ok(()),
        length if length % 11_264 == 0 && (901_120..=934_912).contains(&length) => Ok(()),
        length if high_density(bytes) && length % 22_528 == 0 && length <= 1_869_824 => Ok(()),
        _ if bytes.starts_with(b"UAE-1ADF") => machine::floppy::Disk::new(bytes).map(|_| ()),
        length => Err(tf!("An Amiga floppy's image is 901,120 bytes long, or 1,802,240 for a high-density one, and a PC's is 737,280 or 1,474,560. This is {length}.")),
    }
}

impl Amiga {
    /// Switches one on with a floppy in its first drive, or none. `hold` keeps it from running by itself.
    pub fn start(setup: &Setup, floppy: Option<&[u8]>, rate: u32, hold: bool) -> Result<Amiga, String> {
        let failed = |why: String| tf!("The Amiga couldn't start: {why}");
        let (mut machine, ntsc) = match setup {
            Setup::Old(setup) => {
                let mut machine = Box::new(machine::Machine::new(setup).map_err(failed)?);
                if let (Some(card), Some(rom)) = (&mut machine.card, card_rom(setup.accelerator, false)?) {
                    card.fit(rom);
                }
                (Whole::Old(machine), setup.ntsc)
            }
            Setup::Aa(setup, disk) => {
                let mut machine = Box::new(aa::machine::Machine::new(setup).map_err(failed)?);
                machine.hardware.card_rom = card_rom(setup.accelerator, false)?.unwrap_or_default();
                if let Some(disk) = disk.as_deref().map(DiskFile::open_whole).transpose()? {
                    if setup.kind.has_scsi() {
                        machine.hardware.scsi.drives[6] = Some(aa::scsi::Drive::new(disk));
                    } else {
                        machine.hardware.gayle.drive = Some(aa::gayle::Drive::new(disk));
                    }
                }
                (Whole::Aa(machine), setup.ntsc)
            }
            Setup::Aaa(setup, disk) => {
                let mut machine = Box::new(aaa::machine::Machine::new(setup).map_err(failed)?);
                machine.hardware.card_rom = card_rom(setup.accelerator, !setup.extension.is_empty())?.unwrap_or_default();
                machine.hardware.disk = disk.as_deref().map(DiskFile::open).transpose()?.map(|disk| aaa::harddisk::HardDisk::new(Box::new(disk)));
                (Whole::Aaa(machine), setup.ntsc)
            }
        };
        if let Some(floppy) = floppy {
            takes_floppy(floppy)?;
        }
        either!(&mut machine, machine => {
            machine.hardware.drives.all[0] = Some(machine::drive::Drive::new(matches!(setup, Setup::Aaa(..)) || floppy.is_some_and(high_density)));
            // Local time, with summer time as it is here now.
            machine.set_clock(Some(limoniter_amiga::rtc::Clock::new(|| chrono::Local::now().naive_local().and_utc().timestamp())));
            floppy.map_or(Ok(()), |floppy| machine.insert(0, floppy))?;
        });
        let shown = Arc::new(Mutex::new(Shown { power: true, speed: 1.0, aspect: ASPECT, ..Shown::default() }));
        let hushed = Arc::<AtomicBool>::default();
        // The AAA machine's sound has its own way out, which was to have no such filter.
        let filter = (!matches!(setup, Setup::Aaa(..))).then(|| limoniter_amiga::filter::Filter::new(rate, matches!(setup, Setup::Old(_))));
        let works = Works { machine, filter, files: Default::default(), shown: shown.clone(), rate, made: 0, sum: [0; 2], count: 0, ntsc, speaker: None, hushed: hushed.clone(), debugger: None };
        let (asks, asked) = channel();
        std::thread::Builder::new().name("built-in Amiga".into()).spawn(move || works.run(&asked, hold)).map_err(|e| tf!("The Amiga couldn't start: {e}"))?;
        Ok(Amiga { asks, shown, paused: hold, hushed })
    }

    /// Puts a debugger on it, for a program and its executable, or for whatever it's running.
    pub fn debug(&self, program: crate::amiga_debug::Program, executable: &[u8], wake: impl Fn() + Send + 'static) -> crate::remote_debug::RemoteDebug {
        let asks = self.asks.clone();
        let (debugger, remote) = crate::amiga_own_debug::Debugger::new(program, executable, move |ask| drop(asks.send(Ask::Debug(ask))), wake);
        self.ask(Ask::Attach(Box::new(debugger)));
        remote
    }

    pub fn ask(&self, ask: Ask) {
        let _ = self.asks.send(ask);
    }

    /// A watch on one of this computer's drives, that puts its discs in this Amiga's as they come and go.
    pub fn watch_cd(&self, drive: &str) -> Result<crate::cd_drive::Watch, String> {
        let asks = self.asks.clone();
        crate::cd_drive::Watch::start(drive, move |disc| {
            let _ = asks.send(Ask::Cd(disc));
        })
    }

    pub fn pause(&mut self, on: bool) {
        self.paused = on;
        self.ask(Ask::Pause(on));
    }

    /// Runs so many frames, and waits until they're done.
    pub fn run(&self, frames: usize) {
        let (done, finished) = channel();
        self.ask(Ask::Run(frames, done));
        let _ = finished.recv();
    }

    /// Waits, though not for long, till what's been written on the floppies is in their files.
    pub fn settle(&self) {
        let (done, finished) = channel();
        self.ask(Ask::Settle(done));
        let _ = finished.recv_timeout(Duration::from_secs(3));
    }

    /// Its whole state, but for its ROMs and its hard disk's and CD's files.
    pub fn keep(&self) -> Option<Vec<u8>> {
        let (done, kept) = channel();
        self.ask(Ask::Keep(done));
        kept.recv_timeout(Duration::from_secs(20)).ok()
    }

    /// Back to a state that was kept, with the files of the floppies in it that are to be written to.
    pub fn back(&self, state: Vec<u8>, files: [Option<PathBuf>; 4]) -> Result<(), Wrong> {
        let (done, went) = channel();
        self.ask(Ask::Back(state, files, done));
        went.recv_timeout(Duration::from_secs(20)).unwrap_or(Err(Wrong::Broken))
    }

    pub fn hush(&self, on: bool) {
        self.hushed.store(on, Relaxed);
    }

    pub fn hushed(&self) -> bool {
        self.hushed.load(Relaxed)
    }
}

/// The Amiga's key for one of the PC's, by where it is on the keyboard.
pub fn key_code(key: eframe::egui::Key) -> Option<u8> {
    use eframe::egui::Key::*;
    const ROWS: [(u8, &[eframe::egui::Key]); 5] = [
        (0x00, &[Backtick, Num1, Num2, Num3, Num4, Num5, Num6, Num7, Num8, Num9, Num0, Minus, Equals, Backslash]),
        (0x10, &[Q, W, E, R, T, Y, U, I, O, P, OpenBracket, CloseBracket]),
        (0x20, &[A, S, D, F, G, H, J, K, L, Semicolon, Quote]),
        (0x31, &[Z, X, C, V, B, N, M, Comma, Period, Slash]),
        (0x50, &[F1, F2, F3, F4, F5, F6, F7, F8, F9, F10]),
    ];
    let one = match key {
        Space => 0x40,
        Backspace => 0x41,
        Tab => 0x42,
        Enter => 0x44,
        Escape => 0x45,
        Delete => 0x46,
        ArrowUp => 0x4C,
        ArrowDown => 0x4D,
        ArrowRight => 0x4E,
        ArrowLeft => 0x4F,
        // The Amiga's own keys that a PC hasn't got.
        Insert | F11 => 0x5F,
        PageUp => 0x66,
        PageDown => 0x67,
        _ => return ROWS.iter().find_map(|(first, keys)| keys.iter().position(|k| *k == key).map(|at| first + at as u8)),
    };
    Some(one)
}

pub const SHIFT: u8 = 0x60;
pub const CTRL: u8 = 0x63;
pub const ALT: u8 = 0x64;

#[cfg(test)]
#[path = "amiga_machine_tests.rs"]
mod tests;
