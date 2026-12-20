//! Chip songs heard and saved: a player that streams the replayer into a chip core (what the speakers play, what a
//! note heard as it's entered plays, what WAV saves) and the VGM 1.71 register log.
//!
//! VGM (the Video Game Music format) logs register writes with waits in 44100 Hz samples. It covers the AY8910
//! (with its chip type: AY8912 or YM2149), up to two of them, and the SN76489 with its feedback pattern and shift
//! width (the Master System's and Game Gear's 16-bit register with taps 0 and 3, the BBC Micro's 15-bit one with
//! taps 0 and 1). It has no chip for the Atari 2600's TIA, so those songs can't be saved as VGM; the Next's third
//! AY doesn't fit either (VGM holds two), so it is left out and the loss is said.

use super::replay::Replayer;
use super::{ChipSong, Family, Machine};
use crate::tracker::play::Heard;
use crate::chips::SoundChip;
use crate::i18n::tr;
use std::collections::VecDeque;

/// What the chips' sum is brought down by, so the loudest chord (three full voices on a mono chip) stays inside -1..1.
pub const OUTPUT_GAIN: f32 = 0.7;

/// How many samples of the last sound the scope keeps.
pub const SCOPE_LEN: usize = 512;

/// A song streamed through its chip, a frame of register writes at a time.
pub struct ChipPlayer {
    pub replayer: Replayer,
    chip: Box<dyn SoundChip>,
    rate: u32,
    carry: f64,
    left: usize,
    /// Goes round at its end.
    pub looping: bool,
    pub ended: bool,
    /// Seconds played.
    pub time: f64,
    /// The last stretch of sound as one wave (mono), for the screen's scope.
    pub scope: Vec<f32>,
    /// When each of the last rows began, in seconds played, which it was, and how long it lasts.
    begun: VecDeque<(f64, (usize, usize), f64)>,
}

/// How many rows back it can be told when they began.
const ROWS_KEPT: usize = 64;

impl ChipPlayer {
    pub fn new(song: &ChipSong, rate: u32) -> ChipPlayer {
        ChipPlayer { replayer: Replayer::new(song), chip: song.machine.make_chip(), rate, carry: 0.0, left: 0, looping: true, ended: false, time: 0.0, scope: vec![0.0; SCOPE_LEN], begun: VecDeque::with_capacity(ROWS_KEPT) }
    }

    pub fn place(&self) -> (usize, usize) {
        self.replayer.place()
    }

    /// The row that was playing at a time, if that isn't too long ago.
    pub fn place_at(&self, seconds: f64) -> Option<Heard> {
        self.begun.iter().rev().find(|b| b.0 <= seconds + 1e-9).map(|&(at, (position, row), length)| Heard { position, row, since: seconds - at, length })
    }

    /// Plays another version of the song from where this one is.
    pub fn set_song(&mut self, song: &ChipSong) {
        self.replayer.set_song(song);
    }

    /// Fills `out` (stereo, interleaved) with the next sound.
    pub fn render(&mut self, out: &mut [f32]) {
        out.fill(0.0);
        let frames = out.len() / 2;
        let mut at = 0;
        while at < frames {
            if self.ended {
                break;
            }
            if self.left == 0 {
                let row_starts = self.replayer.at_row_start();
                if row_starts {
                    if self.begun.len() == ROWS_KEPT {
                        self.begun.pop_front();
                    }
                    self.begun.push_back((self.time + at as f64 / f64::from(self.rate), self.replayer.place(), 0.0));
                }
                for (reg, val) in self.replayer.frame() {
                    self.chip.write(reg, val);
                }
                // The row itself may have changed the speed.
                if row_starts && let Some(row) = self.begun.back_mut() {
                    row.2 = f64::from(self.replayer.speed()) / f64::from(self.replayer.hz());
                }
                if self.replayer.looped && !self.looping {
                    self.ended = true;
                }
                self.carry += f64::from(self.rate) / f64::from(self.replayer.hz());
                self.left = self.carry.floor() as usize;
                self.carry -= self.left as f64;
            }
            let n = self.left.min(frames - at);
            self.chip.render(&mut out[at * 2..(at + n) * 2], self.rate);
            out[at * 2..(at + n) * 2].iter_mut().for_each(|v| *v *= OUTPUT_GAIN);
            self.left -= n;
            at += n;
        }
        self.time += frames as f64 / f64::from(self.rate);
        let mono: Vec<f32> = out.as_chunks::<2>().0.iter().map(|f| (f[0] + f[1]) * 0.5).collect();
        let keep = mono.len().min(SCOPE_LEN);
        self.scope.drain(..keep);
        self.scope.extend_from_slice(&mono[mono.len() - keep..]);
    }
}

/// The whole song once through (to its restart), at `rate`, as interleaved stereo, with a short tail; at most
/// `max_seconds` of it.
pub fn render_song(song: &ChipSong, rate: u32, max_seconds: f64) -> Vec<f32> {
    let mut player = ChipPlayer::new(song, rate);
    player.looping = false;
    let mut out = Vec::new();
    let mut block = vec![0.0f32; 2048];
    let limit = (max_seconds * f64::from(rate)) as usize * 2;
    while !player.ended && out.len() < limit {
        player.render(&mut block);
        out.extend_from_slice(&block);
    }
    // A tail for the last notes to die away.
    let mut tail = vec![0.0f32; rate as usize / 2 * 2];
    player.chip.render(&mut tail, rate);
    tail.iter_mut().for_each(|v| *v *= OUTPUT_GAIN);
    out.extend_from_slice(&tail);
    out.truncate(limit.max(tail.len()));
    out
}

/// The song as a WAV file, 16-bit stereo.
pub fn wav(song: &ChipSong, rate: u32) -> Vec<u8> {
    crate::music_export::wav(&render_song(song, rate, 600.0), rate)
}

/// A short song that plays one note on a track: what a note heard as it's entered is.
pub fn audition(song: &ChipSong, track: usize, note: u8, instrument: u8) -> ChipSong {
    let mut s = song.clone();
    let tracks = s.tracks();
    let rows = 12;
    let mut pattern = super::Pattern::new(rows, tracks);
    pattern.cells[track.min(tracks - 1)] = super::Cell { note, instrument, ..Default::default() };
    pattern.cells[(rows - 4) * tracks + track.min(tracks - 1)] = super::Cell { note: super::NOTE_OFF, ..Default::default() };
    s.patterns = vec![pattern];
    s.order = vec![0];
    s.restart = 0;
    s
}

fn put_u32(v: &mut [u8], at: usize, n: u32) {
    v[at..at + 4].copy_from_slice(&n.to_le_bytes());
}

/// The song as a VGM 1.71 file, and what it couldn't hold.
pub fn vgm(song: &ChipSong) -> Result<(Vec<u8>, Vec<String>), String> {
    let machine = song.machine;
    if machine.family() == Family::Tia {
        return Err(tr("VGM has no chip for the Atari 2600's TIA, so this song can't be saved as VGM. Save it as a Limoniter chip song or a WAV.").to_string());
    }
    let mut notes = Vec::new();
    if machine == Machine::Next {
        notes.push(tr("VGM holds two AY chips: the Next's third AY (tracks 7 to 9) is left out.").to_string());
    }
    let mut data = Vec::new();
    if machine == Machine::GameGear {
        data.extend_from_slice(&[0x4F, 0xFF]);
    }
    let mut r = Replayer::new(song);
    let hz = u32::from(song.hz.max(1));
    let (mut frames, mut loop_frame, mut loop_at) = (0u32, None, 0usize);
    let samples_of = |frames: u32| (u64::from(frames) * 44100 / u64::from(hz)) as u32;
    // Samples to wait: each frame is its own length so the total comes out exact.
    let mut waited = 0u32;
    while !r.looped && frames < hz * 60 * 20 {
        if loop_frame.is_none() && r.place() == (song.restart.min(song.order.len() - 1), 0) && r.at_row_start() {
            loop_frame = Some(frames);
            loop_at = data.len();
            r.refresh();
        }
        let writes = r.frame();
        for (reg, val) in writes {
            match machine.family() {
                Family::Ay => match reg >> 8 {
                    0 => data.extend_from_slice(&[0xA0, (reg & 15) as u8, val]),
                    1 => data.extend_from_slice(&[0xA0, 0x80 | (reg & 15) as u8, val]),
                    _ => {}
                },
                _ => data.extend_from_slice(&[if reg == 1 { 0x4F } else { 0x50 }, val]),
            }
        }
        frames += 1;
        let target = samples_of(frames);
        let wait = target - waited;
        waited = target;
        match wait {
            882 => data.push(0x63),
            735 => data.push(0x62),
            n => data.extend_from_slice(&[0x61, n as u8, (n >> 8) as u8]),
        }
    }
    data.push(0x66);
    let total = samples_of(frames);
    let mut head = vec![0u8; 0x100];
    head[..4].copy_from_slice(b"Vgm ");
    put_u32(&mut head, 0x08, 0x171);
    let clock = machine.clock();
    match machine.family() {
        Family::Sn => {
            put_u32(&mut head, 0x0C, clock);
            let (feedback, width) = if machine == Machine::Bbc { (0x0003u16, 15u8) } else { (0x0009, 16) };
            head[0x28..0x2A].copy_from_slice(&feedback.to_le_bytes());
            head[0x2A] = width;
        }
        _ => {
            let two = if machine == Machine::Next { 0x4000_0000 } else { 0 };
            put_u32(&mut head, 0x74, clock | two);
            head[0x78] = match machine {
                Machine::AtariSt => 0x10,
                Machine::Msx => 0,
                _ => 1,
            };
        }
    }
    put_u32(&mut head, 0x18, total);
    if let Some(f) = loop_frame {
        // The offset counts from its own field's address, 0x1C, and the data starts at 0x100.
        put_u32(&mut head, 0x1C, (0x100 + loop_at - 0x1C) as u32);
        put_u32(&mut head, 0x20, total - samples_of(f));
    }
    put_u32(&mut head, 0x24, hz);
    put_u32(&mut head, 0x34, 0x100 - 0x34);
    // The title and the system in a GD3 tag after the data.
    let mut tag = Vec::new();
    let strings = [song.title.as_str(), "", "", "", machine.chip_name(), "", "", "", "", "Limoniter", ""];
    for s in strings {
        for u in s.encode_utf16().chain(std::iter::once(0)) {
            tag.extend_from_slice(&u.to_le_bytes());
        }
    }
    let mut out = head;
    out.extend_from_slice(&data);
    let gd3_at = out.len();
    out.extend_from_slice(b"Gd3 ");
    out.extend_from_slice(&0x100u32.to_le_bytes());
    out.extend_from_slice(&(tag.len() as u32).to_le_bytes());
    out.extend_from_slice(&tag);
    put_u32(&mut out, 0x14, (gd3_at - 0x14) as u32);
    let eof = (out.len() - 4) as u32;
    put_u32(&mut out, 0x04, eof);
    Ok((out, notes))
}

/// Writes of the whole song once through, frame by frame (for tests).
#[cfg(test)]
pub fn frames_of(song: &ChipSong, max_frames: usize) -> Vec<Vec<(u16, u8)>> {
    let mut r = Replayer::new(song);
    let mut out = Vec::new();
    while !r.looped && out.len() < max_frames {
        out.push(r.frame());
    }
    out
}
