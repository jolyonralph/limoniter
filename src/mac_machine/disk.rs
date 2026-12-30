//! The Mac's floppies and the drives they go in. A disk comes from an image, as bare sectors or in DiskCopy 4.2's
//! wrapping (which keeps each sector's tags), and goes into the drive as the tracks that would be on it. What's written
//! to the tracks is put back in the image when it's asked for.
//!
//! The drives are Sony's, as Apple's drawings of their connectors and the Guide to the Macintosh Family Hardware have
//! them: four lines choose one of the drive's sixteen signals, or one of the things it can be told.

use super::mfm::{K720, K1440, MfmTrack};
use super::gcr::{CYLINDERS, RPM, TAG, Track, first_sector, sectors_on};

pub const K400: usize = 409_600;
pub const K800: usize = 819_200;
/// The length of DiskCopy 4.2's header.
const HEADER: usize = 84;

/// A floppy, whether it's in a drive or not.
pub struct Floppy {
    pub sides: usize,
    data: Vec<u8>,
    tags: Vec<u8>,
    /// DiskCopy's header, if the image came with one.
    header: Option<Vec<u8>>,
    tracks: Vec<Option<Track>>,
    /// The tracks of one that's a PC's kind.
    mfm_tracks: Vec<Option<MfmTrack>>,
    /// The little tab in its corner is open: it can't be written to.
    pub locked: bool,
    /// Written to since it was last saved.
    pub changed: bool,
    /// Counts what's written, so that a window can tell that something was.
    pub writes: u64,
}

/// The sum DiskCopy keeps of its data: each word added, and the whole turned right by one.
fn disk_copy_sum(bytes: &[u8]) -> u32 {
    bytes.chunks(2).fold(0u32, |sum, pair| sum.wrapping_add(u32::from(pair[0]) << 8 | u32::from(*pair.get(1).unwrap_or(&0))).rotate_right(1))
}

/// The sizes of the data and tags in a DiskCopy 4.2 image, if this is one.
fn disk_copy(bytes: &[u8]) -> Option<(usize, usize)> {
    if bytes.len() <= HEADER || bytes[0] > 63 || bytes[82..84] != [1, 0] {
        return None;
    }
    let long = |at: usize| u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]) as usize;
    let (data, tags) = (long(64), long(68));
    (HEADER.checked_add(data)?.checked_add(tags)? <= bytes.len()).then_some((data, tags))
}

/// The sectors of a floppy or hard disk image, without DiskCopy's wrapping.
pub fn bare(bytes: &[u8]) -> &[u8] {
    disk_copy(bytes).map_or(bytes, |(data, _)| &bytes[HEADER..HEADER + data])
}

impl Floppy {
    /// From an image's bytes; None if it isn't a 400K, 800K, 720K or 1.4 MB floppy's.
    pub fn new(bytes: &[u8]) -> Option<Floppy> {
        let (data, tags, header) = match disk_copy(bytes) {
            Some((data, tags)) => (&bytes[HEADER..HEADER + data], &bytes[HEADER + data..HEADER + data + tags], Some(bytes[..HEADER].to_vec())),
            None => (bytes, &[][..], None),
        };
        let sides = match data.len() {
            K400 => 1,
            K800 | K720 | K1440 => 2,
            _ => return None,
        };
        let mut tags = tags.to_vec();
        tags.resize(data.len() / 512 * TAG, 0);
        Some(Floppy { sides, data: data.to_vec(), tags, header, tracks: vec![None; CYLINDERS * 2], mfm_tracks: vec![None; CYLINDERS * 2], locked: false, changed: false, writes: 0 })
    }

    /// A formatted floppy with nothing on it, not even a volume: the Mac offers to make it one.
    pub fn blank(sides: usize) -> Floppy {
        let data = vec![0; if sides == 1 { K400 } else { K800 }];
        Floppy { sides, tags: vec![0; data.len() / 512 * TAG], data, header: None, tracks: vec![None; CYLINDERS * 2], mfm_tracks: vec![None; CYLINDERS * 2], locked: false, changed: false, writes: 0 }
    }

    /// The same for a high density disk, of 1.4 MB.
    pub fn blank_high() -> Floppy {
        let mut blank = Floppy::blank(2);
        blank.data = vec![0; K1440];
        blank.tags = vec![0; K1440 / 512 * TAG];
        blank
    }

    /// Whether it's a PC's kind of floppy, and if it is, whether it's a high density one.
    pub fn mfm(&self) -> Option<bool> {
        match self.data.len() {
            K1440 => Some(true),
            K720 => Some(false),
            _ => None,
        }
    }

    /// A high density disk, which has a hole in its corner to say so.
    pub fn high(&self) -> bool {
        self.mfm() == Some(true)
    }

    fn mfm_track(&mut self, cylinder: usize, side: usize) -> &mut MfmTrack {
        let high = self.high();
        let bytes = if high { 18 } else { 9 } * 512;
        let data = &self.data[(cylinder * 2 + side) * bytes..][..bytes];
        self.mfm_tracks[cylinder * 2 + side].get_or_insert_with(|| MfmTrack::format(cylinder, side, data, high))
    }

    /// The track under a head, made from its sectors the first time. A single-sided disk has nothing on its other side.
    fn track(&mut self, cylinder: usize, side: usize) -> &mut Track {
        let (data, tags, sides) = (&self.data, &self.tags, self.sides);
        self.tracks[cylinder * 2 + side].get_or_insert_with(|| {
            let first = first_sector(cylinder, side, sides);
            let count = if side < sides { sectors_on(cylinder) } else { 0 };
            let sectors: Vec<(&[u8], &[u8])> =
                (first..first + count).map(|n| (&tags[n * TAG..(n + 1) * TAG], &data[n * 512..(n + 1) * 512])).collect();
            let mut track = Track::format(cylinder, side, sides, &sectors);
            if count == 0 {
                for at in 0..track.cells {
                    track.set_cell(at, false);
                }
            }
            track
        })
    }

    /// Takes what's been written to the tracks back into the sectors. A disk the Mac has formatted with two sides where it had
    /// one becomes an 800K one, and the other way round.
    fn gather(&mut self) {
        if self.mfm().is_some() {
            let count = if self.high() { 18 } else { 9 };
            for (n, track) in self.mfm_tracks.iter_mut().enumerate() {
                let Some(track) = track.as_mut().filter(|t| t.written) else { continue };
                track.written = false;
                for (sector, bytes) in track.sectors().into_iter().filter(|(sector, _)| *sector < count) {
                    self.data[(n * count + sector) * 512..][..512].copy_from_slice(&bytes);
                }
            }
            return;
        }
        if !self.tracks.iter().flatten().any(|t| t.written) {
            return;
        }
        // A disk's first track says how many sides it was formatted with, which is how many the image should have.
        let sides = self.tracks[0].as_ref().filter(|t| t.written).and_then(|t| t.sides()).unwrap_or(self.sides);
        if sides != self.sides {
            for at in 0..CYLINDERS * 2 {
                self.track(at / 2, at % 2).written = true;
            }
            self.sides = sides;
            self.data = vec![0; if sides == 1 { K400 } else { K800 }];
            self.tags = vec![0; self.data.len() / 512 * TAG];
            self.header = None;
        }
        for cylinder in 0..CYLINDERS {
            for side in 0..self.sides {
                let Some(track) = self.tracks[cylinder * 2 + side].as_mut().filter(|t| t.written) else { continue };
                track.written = false;
                let first = first_sector(cylinder, side, self.sides);
                for (n, bytes) in track.sectors(cylinder, side) {
                    if n < sectors_on(cylinder) {
                        let at = first + n;
                        self.tags[at * TAG..(at + 1) * TAG].copy_from_slice(&bytes[..TAG]);
                        self.data[at * 512..(at + 1) * 512].copy_from_slice(&bytes[TAG..]);
                    }
                }
            }
        }
    }

    /// The image as it is now, in DiskCopy's wrapping if it came in it.
    pub fn image(&mut self) -> Vec<u8> {
        self.gather();
        let Some(header) = &self.header else { return self.data.clone() };
        let mut out = header.clone();
        out[68..72].copy_from_slice(&(self.tags.len() as u32).to_be_bytes());
        out[72..76].copy_from_slice(&disk_copy_sum(&self.data).to_be_bytes());
        // The first sector's tags aren't in the sum, as DiskCopy has always had it.
        out[76..80].copy_from_slice(&disk_copy_sum(&self.tags[TAG..]).to_be_bytes());
        out.extend(&self.data);
        out.extend(&self.tags);
        out
    }

    /// The image's sectors alone.
    pub fn sectors(&mut self) -> &[u8] {
        self.gather();
        &self.data
    }
}

/// Which way the drive's motor is told its speed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// 400K: one head, and the Mac sets the speed with pulses it sends as it draws the screen.
    Single,
    /// 800K: two heads, and the drive sets its own.
    Double,
    /// The SuperDrive, which has 1.4 MB disks and a PC's 720K ones too.
    Super,
}

/// A clock's worth of the fixed point the disk's turning is kept in.
pub const ONE: u64 = 1 << 16;
/// How long the drive takes to be up to speed, to step a track (a SuperDrive has a sixth of that, the Mac looking after 1 ms), and
/// to be steady after one.
const SPIN_UP: u64 = super::CLOCK * 2 / 5;
const STEP: u64 = super::CLOCK * 3 / 1000;
const SETTLE: u64 = super::CLOCK * 15 / 1000;

pub struct Drive {
    pub kind: Kind,
    /// Plugged in at all.
    pub there: bool,
    pub disk: Option<Floppy>,
    pub cylinder: usize,
    outwards: bool,
    pub motor: bool,
    ready_at: u64,
    stepped_at: u64,
    changed: bool,
    /// A SuperDrive that's been told to turn at a PC disk's one speed.
    mfm: bool,
    /// The disk the Mac has put out, for the window to take.
    pub out: Option<Floppy>,
    /// The cell under the head, and when it came there, in `ONE`ths of a clock.
    pub cell: usize,
    pub cell_at: u64,
    /// A 400K drive's speed as it's told to turn.
    told_rpm: f64,
    /// Turns made and when they were last counted, for the tachometer.
    turns: f64,
    turned_at: u64,
    /// The disk last moved by at, for the window's light.
    pub used_at: u64,
}

impl Drive {
    pub fn new(kind: Kind, there: bool) -> Drive {
        Drive {
            kind,
            there,
            disk: None,
            cylinder: 0,
            outwards: false,
            motor: false,
            ready_at: 0,
            stepped_at: 0,
            changed: false,
            mfm: false,
            out: None,
            cell: 0,
            cell_at: 0,
            told_rpm: RPM[0],
            turns: 0.0,
            turned_at: 0,
            used_at: 0,
        }
    }

    pub fn insert(&mut self, disk: Floppy) {
        self.disk = Some(disk);
        self.changed = true;
    }

    fn rpm(&self) -> f64 {
        match self.kind {
            Kind::Single => self.told_rpm,
            Kind::Super if self.mfm => 300.0,
            Kind::Double | Kind::Super => RPM[(self.cylinder / 16).min(4)],
        }
    }

    /// How long a cell of the track takes to go by.
    pub fn cell_time(&self) -> u64 {
        match self.kind {
            Kind::Double | Kind::Super => 16 * ONE,
            Kind::Single => (16.0 * ONE as f64 * RPM[(self.cylinder / 16).min(4)] / self.told_rpm) as u64,
        }
    }

    fn turn(&mut self, now: u64) {
        if self.motor {
            self.turns = (self.turns + now.saturating_sub(self.turned_at) as f64 * self.rpm() / (60.0 * super::CLOCK as f64)).fract();
        }
        self.turned_at = now;
    }

    /// How much of the time the Mac's pulses are on, which a 400K drive takes its speed from: 305 turns a minute at 9.4%, 780
    /// at 91%. The Mac finds out for itself what each gives.
    pub fn pulses(&mut self, share: f64, now: u64) {
        if self.kind == Kind::Single {
            self.turn(now);
            self.told_rpm = (305.0 + (share - 0.094) * (780.0 - 305.0) / (0.91 - 0.094)).clamp(250.0, 820.0);
        }
    }

    /// High, but for a short while as each turn of a PC's kind of disk begins, five times a second.
    fn index(&self, now: u64) -> bool {
        !(self.disk.is_some() && self.motor && now % (super::CLOCK / 5) >= super::CLOCK / 5 - super::CLOCK / 500)
    }

    /// One of the drive's signals, as its one line back has it: CA2, CA1, CA0 and SEL choose it.
    pub fn sense(&mut self, which: u8, now: u64) -> bool {
        self.turn(now);
        match which {
            // Which way it steps, whether it's stepping (low while it is), and its motor (low when it's on).
            0x0 => self.outwards,
            0x2 => now >= self.stepped_at + if self.kind == Kind::Super { STEP / 6 } else { STEP },
            0x4 => !self.motor,
            // The disk's been changed since the Mac last asked.
            0x6 => self.changed,
            // The heads' own signals, which come through the controller; here there's a pulse now and then.
            // With a PC's kind of disk it's the start of each turn, which is what formatting one waits for.
            0x8 | 0x9 if self.mfm => self.index(now),
            0x8 | 0x9 => self.disk.is_some() && self.motor,
            0xA => self.kind == Kind::Super,
            0xC => self.kind != Kind::Single,
            // Low when there's a drive.
            0xE => !self.there,
            // Low with a disk in, low when it's locked, low with the head at track 0.
            0x1 => self.disk.is_none(),
            0x3 => !self.disk.as_ref().is_some_and(|d| d.locked),
            0x5 => self.cylinder != 0,
            // One pulse a turn from a disk of a PC's kind, sixty from others.
            0x7 if self.mfm => self.index(now),
            0x7 => (self.turns * 120.0) as u64 & 1 != 0,
            0xB => !self.mfm,
            // Low with a high density disk in.
            0xF => !(self.kind == Kind::Super && self.disk.as_ref().is_some_and(Floppy::high)),
            // Low when it's up to speed and the head is steady.
            0xD => !(self.motor && self.disk.is_some() && now >= self.ready_at),
            _ => true,
        }
    }

    /// Something the drive is told, as the strobe goes up: CA1, CA0 and SEL say what, and CA2 which way.
    pub fn tell(&mut self, what: u8, on: bool, now: u64) {
        match what {
            0 => self.outwards = on,
            2 if !on => {
                self.cylinder = if self.outwards { self.cylinder.saturating_sub(1) } else { (self.cylinder + 1).min(CYLINDERS - 1) };
                self.stepped_at = now;
                self.ready_at = self.ready_at.max(now + SETTLE);
            }
            4 => {
                self.turn(now);
                if !on && !self.motor {
                    self.ready_at = now + SPIN_UP;
                    self.cell_at = now * ONE;
                }
                self.motor = !on;
            }
            6 if on => {
                if let Some(disk) = self.disk.take() {
                    self.out = Some(disk);
                }
            }
            1 if on => self.changed = false,
            3 if self.kind == Kind::Super => {
                self.turn(now);
                self.mfm = !on;
            }
            _ => {}
        }
    }

    /// The track under a head. None with no disk, or no such head.
    pub fn track(&mut self, side: usize) -> Option<&mut Track> {
        let side = if self.kind == Kind::Single { 0 } else { side };
        let cylinder = self.cylinder;
        self.disk.as_mut().filter(|d| d.mfm().is_none()).map(|d| d.track(cylinder, side))
    }

    /// The same of a PC's kind of disk.
    pub fn mfm_track(&mut self, side: usize) -> Option<&mut MfmTrack> {
        let cylinder = self.cylinder;
        self.disk.as_mut().filter(|d| d.mfm().is_some()).map(|d| d.mfm_track(cylinder, side))
    }

    /// Notes that the track under the head has been written to.
    pub fn wrote(&mut self) {
        if let Some(disk) = &mut self.disk {
            disk.changed = true;
            disk.writes += 1;
        }
    }
}
