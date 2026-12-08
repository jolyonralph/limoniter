//! SID tunes (PSID versions 1 to 4 and RSID): the tune's code is run on the 6502 in `c64.rs`, its init called with
//! the song number and its play routine called every frame (50 Hz PAL, 60 Hz NTSC, or at the CIA timer's rate when
//! the header says so). RSID tunes, and PSID tunes with no play address, run continuously with the CIA and
//! raster interrupts, as on a C64.

use super::c64::{C64, NTSC_CLOCK, PAL_CLOCK};
use super::{DEFAULT_LENGTH, Engine, FADE, Info, Options, SongInfo, Setup, Write, songlengths};
use crate::chips::sid::{Model, Sid};
use crate::sid::{Speed, Tune};
use std::sync::Arc;

pub struct SidFile {
    pub tune: Arc<Tune>,
    /// The md5s the Songlengths database may know it by.
    md5s: Vec<String>,
}

fn hex(digest: [u8; 16]) -> String {
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

impl SidFile {
    pub fn read(bytes: &[u8]) -> Result<SidFile, String> {
        let tune = crate::sid::read(bytes)?;
        let mut md5s = vec![hex(crate::dev_hash::md5(bytes))];
        // The newer form of the database hashes the tune's data and the numbers that play it.
        for with_load in [true, false] {
            let mut m = Vec::new();
            let from = if with_load { tune.skip() - usize::from(tune.load_in_data) * 2 } else { tune.skip() };
            m.extend_from_slice(bytes.get(from..).unwrap_or_default());
            m.extend_from_slice(&tune.init.to_le_bytes());
            m.extend_from_slice(&tune.play.to_le_bytes());
            m.extend_from_slice(&tune.songs.to_le_bytes());
            for song in 1..=tune.songs.min(256) {
                m.push(u8::from(tune.speed_of(song) == Speed::Cia));
            }
            if tune.clock() == "NTSC" {
                m.push(2);
            }
            md5s.push(hex(crate::dev_hash::md5(&m)));
        }
        Ok(SidFile { tune: Arc::new(tune), md5s })
    }

    fn songs(&self) -> usize {
        usize::from(self.tune.songs.clamp(1, 256))
    }

    pub fn info(&self) -> Info {
        let t = &self.tune;
        let mut rows = vec![(crate::i18n::tr("Released").to_string(), super::tidy(&t.released))];
        rows.push((crate::i18n::tr("Machine").to_string(), format!("{}, {}", t.clock(), t.model(0))));
        if t.sid_count() > 1 {
            rows.push((crate::i18n::tr("SID chips").to_string(), t.sid_count().to_string()));
        }
        let mut notes = Vec::new();
        if t.is_mus() {
            notes.push(crate::i18n::tr("It's a Sidplayer (MUS) tune, which needs that player's code merged with it: Limoniter can't play it.").to_string());
        }
        if t.is_basic() {
            notes.push(crate::i18n::tr("It's a BASIC program, which needs the C64's BASIC ROM: Limoniter doesn't have it, so can't play it.").to_string());
        }
        if t.is_playsid_specific() {
            notes.push(crate::i18n::tr("It uses PlaySID's sample playing, which Limoniter doesn't have: those parts are silent.").to_string());
        }
        let songs = (0..self.songs()).map(|i| SongInfo { name: crate::i18n::tf!("Song {}", i + 1), seconds: songlengths::lookup(&self.md5s, i) }).collect();
        Info { format: crate::i18n::tr("SID tune").to_string(), title: super::tidy(&t.name), author: super::tidy(&t.author), rows, songs, start: usize::from(t.start() - 1), notes, is_sid: true }
    }

    pub fn setup(&self, song: usize, options: Options) -> Result<Setup, String> {
        let t = &self.tune;
        if t.is_mus() {
            return Err(crate::i18n::tr("It's a Sidplayer (MUS) tune, which needs that player's code merged with it: Limoniter can't play it.").into());
        }
        if t.is_basic() {
            return Err(crate::i18n::tr("It's a BASIC program, which needs the C64's BASIC ROM: Limoniter doesn't have it, so can't play it.").into());
        }
        let song = song.min(self.songs() - 1);
        let ntsc = options.ntsc.unwrap_or(t.clock() == "NTSC");
        let clock = if ntsc { NTSC_CLOCK } else { PAL_CLOCK };
        let mut addresses = vec![0xD400];
        addresses.extend(t.second_sid);
        addresses.extend(t.third_sid);
        let chips: Vec<Box<dyn crate::chips::SoundChip>> = (0..addresses.len())
            .map(|i| {
                let eight = options.sid_8580.unwrap_or_else(|| t.model(i).starts_with("8580"));
                Box::new(Sid::new(clock, if eight { Model::Mos8580 } else { Model::Mos6581 })) as Box<dyn crate::chips::SoundChip>
            })
            .collect();
        let pans = match addresses.len() {
            1 => vec![(1.0, 1.0)],
            2 => vec![(1.0, 0.3), (0.3, 1.0)],
            _ => vec![(1.0, 0.25), (0.7, 0.7), (0.25, 1.0)],
        };
        let engine = SidEngine::new(self.tune.clone(), song as u16 + 1, ntsc, addresses)?;
        let length = songlengths::lookup(&self.md5s, song);
        Ok(Setup { chips, pans, engine: Box::new(engine), limit: Some((length.unwrap_or(DEFAULT_LENGTH), FADE)), length: Some(length.unwrap_or(DEFAULT_LENGTH)) })
    }
}

enum Mode {
    /// The play routine called every `period` cycles.
    Called { play: u16, period: u64 },
    /// The tune's own interrupts run it.
    Continuous,
}

struct SidEngine {
    tune: Arc<Tune>,
    song: u16,
    ntsc: bool,
    addresses: Vec<u16>,
    c: C64,
    mode: Mode,
}

/// The processor port a PSID tune is run with, by where its code is.
fn bank_for(tune: &Tune) -> u8 {
    let top = tune.init_address().max(tune.play);
    if top >= 0xD000 {
        0x34
    } else if tune.end() >= 0xE000 {
        0x35
    } else if top >= 0xA000 {
        0x36
    } else {
        0x37
    }
}

fn boot(tune: &Tune, song: u16, ntsc: bool, addresses: &[u16]) -> Result<(C64, Mode), String> {
    let mut c = C64::new(ntsc, addresses.to_vec());
    c.load(tune.load, &tune.data);
    let rsid = tune.is_rsid();
    let continuous = rsid || tune.play == 0;
    c.m.port_set(if rsid { 0x37 } else { bank_for(tune) });
    c.cpu.i = !rsid && !continuous;
    let init = tune.init_address();
    let most = if rsid { 4_000_000 } else { 30_000_000 };
    let returned = c.call(init, (song - 1) as u8, most, continuous);
    if !returned && !rsid {
        return Err(crate::i18n::tr("The tune's init routine never came back, so it can't be played.").into());
    }
    let mode = if continuous {
        Mode::Continuous
    } else {
        let default = if ntsc { 17_045 } else { 16_421 };
        let period = match tune.speed_of(song) {
            Speed::Vbi => u64::from(c.frame_cycles),
            Speed::Cia => {
                let latch = u64::from(c.cia1_timer());
                if latch < 200 { default } else { latch + 1 }
            }
        };
        Mode::Called { play: tune.play, period }
    };
    // What init wrote stays: the first stretch plays it.
    Ok((c, mode))
}

impl SidEngine {
    fn new(tune: Arc<Tune>, song: u16, ntsc: bool, addresses: Vec<u16>) -> Result<SidEngine, String> {
        let (c, mode) = boot(&tune, song, ntsc, &addresses)?;
        Ok(SidEngine { tune, song, ntsc, addresses, c, mode })
    }
}

impl Engine for SidEngine {
    fn tick(&mut self, out: &mut Vec<Write>) -> Option<f64> {
        let start = self.c.m.cycle;
        let clock = f64::from(self.c.clock);
        let length = match self.mode {
            Mode::Called { play, period } => {
                self.c.call(play, 0, period * 4, false);
                let used = (self.c.m.cycle - start).max(period);
                self.c.m.cycle = start + used;
                used
            }
            Mode::Continuous => {
                let frame = u64::from(self.c.frame_cycles);
                self.c.run(start + frame, true, false);
                self.c.m.cycle - start
            }
        };
        for (cycle, chip, reg, val) in self.c.m.writes.drain(..) {
            out.push(Write { at: cycle.saturating_sub(start) as f64 / clock, chip, reg, val });
        }
        Some(length as f64 / clock)
    }

    fn restart(&mut self) {
        if let Ok((c, mode)) = boot(&self.tune, self.song, self.ntsc, &self.addresses) {
            self.c = c;
            self.mode = mode;
        }
    }
}
