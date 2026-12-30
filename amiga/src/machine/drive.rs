//! Floppy drives, and the heads and motors of them; what's on the disks is `floppy`'s.
//!
//! A high-density disk has twice the sectors to a track. Commodore's drive for them turns at half the speed when it has
//! one, so its bits come to Paula no faster, and tells the system so by its identity. Mary can take them twice as fast:
//! an AAA machine's drive turns such a disk at full speed for as long as she's set to.

use super::floppy::Disk;

/// A bit of a track passes in this many halves of a colour clock, two microseconds, and one of a high-density disk's at
/// full speed in half as many.
const BIT: u32 = 14;

/// The lines the drives share, as the CIAs see them.
pub struct Lines {
    /// CIA A's port A: ready, track 0, write protected and disk changed, all low when so, and every other pin high.
    pub status: u8,
    /// The index hole is passing.
    pub index: bool,
}

#[derive(Clone, Debug, Default)]
#[derive(limoniter_kept::Kept)]
pub struct Drives {
    pub all: [Option<Drive>; 4],
    /// Tracks are read as fast as they can be, rather than as they turn.
    pub fast: bool,
    /// CIA B's port B, as last seen.
    control: u8,
    halves: u32,
    /// Mary's FASTB, for bits twice as fast, and whether it's between two of an ordinary disk's.
    doubled: bool,
    between: bool,
    /// Something's being written.
    pub writing: bool,
}

#[derive(Clone, Debug, Default)]
#[derive(limoniter_kept::Kept)]
pub struct Drive {
    disk: Option<Disk>,
    /// It takes high-density disks too.
    pub high: bool,
    /// How many bits of its identity have been read, one at each selection, since its motor was turned off.
    told: u32,
    /// The track under the head, as words of MFM, and which it is.
    track: Vec<u16>,
    /// How many bits it has, which for a track kept as it was read needn't be whole words.
    bits: usize,
    loaded: Option<usize>,
    cylinder: usize,
    motor: bool,
    /// Low until the head is moved with a disk in.
    changed: bool,
    at: usize,
    /// The track's been written on since it came under the head.
    wrote: bool,
}

impl Drives {
    /// The first drive, and no others.
    pub fn with(first: Drive) -> Drives {
        Drives { all: [Some(first), None, None, None], ..Drives::default() }
    }

    fn selected(&self, n: usize) -> bool {
        self.control >> (3 + n) & 1 == 0
    }

    pub fn lines(&self) -> Lines {
        let mut lines = Lines { status: 0xFF, index: false };
        for (n, drive) in self.all.iter().enumerate() {
            let Some(drive) = drive.as_ref().filter(|_| self.selected(n)) else { continue };
            // Off, the ready line tells what the drive is: all low for an ordinary one, and high and low by turns with a
            // high-density disk in. The first drive, which is inside, needn't say it's there.
            let ready = drive.motor || if drive.dense() { drive.told % 2 == 0 } else { n > 0 };
            let low = [(!drive.changed || drive.disk.is_none(), 4), (drive.disk.as_ref().is_some_and(|disk| !disk.writable), 8), (drive.cylinder == 0, 16), (ready, 32)];
            for (_, bit) in low.into_iter().filter(|(is, _)| *is) {
                lines.status &= !bit;
            }
            lines.index |= drive.motor && drive.disk.is_some() && drive.at < 32;
        }
        lines
    }

    /// The drives' control lines, which act as they change.
    pub fn control(&mut self, pins: u8) {
        if pins == self.control {
            return;
        }
        let before = std::mem::replace(&mut self.control, pins);
        let fell = before & !pins;
        let stepped = !before & pins & 1 != 0;
        for (n, drive) in self.all.iter_mut().enumerate() {
            let Some(drive) = drive else { continue };
            // A drive takes the motor's line as it's selected, and keeps it.
            if fell >> (3 + n) & 1 != 0 {
                let on = pins & 0x80 == 0;
                drive.told = if on || drive.motor { 0 } else { drive.told.wrapping_add(1) };
                drive.motor = on;
            }
            if stepped && pins >> (3 + n) & 1 == 0 {
                let inward = pins & 2 == 0;
                drive.cylinder = if inward { (drive.cylinder + 1).min(82) } else { drive.cylinder.saturating_sub(1) };
                drive.changed = drive.disk.is_some();
            }
            drive.load(usize::from(pins & 4 == 0));
        }
    }

    /// A colour clock: a bit, when one has come under the head of a drive selected.
    pub fn clock(&mut self) -> Option<bool> {
        self.halves += 2;
        let bit = if self.doubled { BIT / 2 } else { BIT };
        if self.halves < bit {
            return None;
        }
        self.halves = (self.halves - bit).min(1);
        self.next_bit()
    }

    /// Every disk turned by a bit, and the one under the head of a drive selected.
    pub fn next_bit(&mut self) -> Option<bool> {
        let mut found = None;
        self.between = self.doubled && !self.between;
        for n in 0..4 {
            let selected = self.selected(n);
            let Some(drive) = self.all[n].as_mut().filter(|drive| drive.motor && !drive.track.is_empty()) else { continue };
            if self.writing && selected {
                continue;
            }
            // Between an ordinary disk's bits there's nothing, for whoever looks twice as often.
            if self.between && !drive.dense() {
                found = found.or(selected.then_some(false));
                continue;
            }
            let bit = drive.track[drive.at / 16] >> (15 - drive.at % 16) & 1 != 0;
            drive.at = (drive.at + 1) % drive.bits;
            if selected {
                found = Some(found.unwrap_or(false) | bit);
            }
        }
        found
    }
}

impl Drives {
    /// How fast the controller has been told to take bits: `doubled` is FASTB, which a disk's drive follows.
    pub fn set_doubled(&mut self, on: bool) {
        self.doubled = on;
    }

    /// The controller's side of a write: whether it's at it, a bit if it has one now, and its speed, which is ADKCON's
    /// FAST (FASTA) and Mary's FASTB above that. The drive selected takes it if its disk can be written to.
    pub fn write(&mut self, on: bool, bit: Option<bool>, speed: u8) {
        self.writing = on;
        for n in 0..4 {
            let selected = self.selected(n);
            let Some(drive) = self.all[n].as_mut() else { continue };
            if !on || !selected {
                drive.keep();
                continue;
            }
            let (Some(bit), true) = (bit, drive.motor && drive.disk.as_ref().is_some_and(|disk| disk.writable)) else { continue };
            // How many of the disk's bits it covers. A bit faster than the disk's is lost every other time.
            let covers = match (speed, drive.dense()) {
                (0, _) => 2,
                (1, _) | (2, true) => 1,
                (2, false) => {
                    self.between = !self.between;
                    usize::from(self.between)
                }
                _ => 0,
            };
            for n in 0..covers {
                drive.put(bit && n == 0);
            }
        }
    }

    /// A disk's image, if it's been written to since this last said so, and nothing's writing now.
    pub fn written(&mut self, n: usize) -> Option<&[u8]> {
        if self.writing { None } else { self.all[n].as_mut()?.disk.as_mut()?.written() }
    }
}

impl Drive {
    /// An empty one, for ordinary disks or for high-density ones too.
    pub fn new(high: bool) -> Drive {
        Drive { high, ..Drive::default() }
    }

    pub fn motor(&self) -> bool {
        self.motor
    }

    /// A disk put in, write-protected.
    pub fn insert(&mut self, image: &[u8]) -> Result<(), String> {
        let disk = Disk::new(image)?;
        if disk.dense() && !self.high {
            return Err("a high-density disk needs a high-density drive".into());
        }
        self.eject();
        self.disk = Some(disk);
        Ok(())
    }

    pub fn eject(&mut self) {
        self.disk = None;
        self.changed = false;
        self.loaded = None;
        self.wrote = false;
        self.track.clear();
    }

    pub fn disk(&mut self) -> Option<&mut Disk> {
        self.keep();
        self.disk.as_mut()
    }

    /// It has a high-density disk in.
    fn dense(&self) -> bool {
        self.disk.as_ref().is_some_and(Disk::dense)
    }

    /// A bit written where the head is, which the disk then moves on from.
    fn put(&mut self, bit: bool) {
        if self.track.is_empty() {
            return;
        }
        let mask = 1 << (15 - self.at % 16);
        let word = &mut self.track[self.at / 16];
        *word = if bit { *word | mask } else { *word & !mask };
        self.at = (self.at + 1) % self.bits;
        self.wrote = true;
    }

    /// What's been written on the track kept on the disk.
    fn keep(&mut self) {
        if std::mem::take(&mut self.wrote)
            && let (Some(disk), Some(track)) = (&mut self.disk, self.loaded)
        {
            disk.keep(track, &self.track);
        }
    }

    /// The track under a head put in reach, if it isn't.
    fn load(&mut self, side: usize) {
        let track = self.cylinder * 2 + side;
        if self.loaded == Some(track) {
            return;
        }
        self.keep();
        let Some(disk) = &self.disk else { return };
        self.loaded = Some(track);
        self.track = disk.track(track);
        self.bits = disk.bits(track).unwrap_or(self.track.len() * 16);
        self.at %= self.bits;
    }
}
