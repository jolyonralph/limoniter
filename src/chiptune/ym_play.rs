//! YM files (YM2! to YM6!, as the Atari ST's players made them, usually packed in an LHA archive): the YM2149's
//! registers frame by frame, played through the chip at the file's clock and frame rate. YM5! and YM6! digidrums
//! and the timer effects of YM6! (SID voice, sinus SID, sync buzzer) are played as the format's document
//! describes them; YM2! (Mad Max's digidrums) and the YM-Tracker kinds are not.

use super::{Engine, Info, SongInfo, Setup, Write};
use crate::chips::ay::{Ay, Kind, Stereo};
use std::sync::Arc;

/// The ST's MFP timer clock, Hz, and its prescalers.
const MFP_CLOCK: f64 = 2_457_600.0;
const PREDIV: [u32; 8] = [0, 4, 10, 16, 50, 64, 100, 200];

pub struct YmFile {
    format: String,
    name: String,
    author: String,
    comment: String,
    clock: u32,
    rate: f64,
    loop_frame: usize,
    frames: Arc<Vec<[u8; 16]>>,
    drums: Arc<Vec<Vec<u8>>>,
    notes: Vec<String>,
}

/// The first file of an LHA archive, if the bytes are one.
fn unpack(bytes: &[u8]) -> Result<Option<Vec<u8>>, String> {
    if !(bytes.len() > 21 && &bytes[2..5] == b"-lh" && bytes[6] == b'-') {
        return Ok(None);
    }
    let volume = crate::media::open(Arc::new(bytes.to_vec()), "music.lha")?;
    let first = volume.list(None)?.into_iter().find(|e| !e.is_dir).ok_or(crate::i18n::tr("The LHA archive is empty."))?;
    volume.read(&first).map(Some)
}

fn text(bytes: &[u8], at: &mut usize) -> Result<String, String> {
    let rest = bytes.get(*at..).ok_or_else(short)?;
    let end = rest.iter().position(|&b| b == 0).ok_or_else(short)?;
    let s: String = rest[..end].iter().map(|&b| char::from(b)).collect();
    *at += end + 1;
    Ok(super::tidy(&s))
}

fn short() -> String {
    crate::i18n::tr("The YM file stops in the middle of its header.").to_string()
}

impl YmFile {
    pub fn read(bytes: &[u8]) -> Result<YmFile, String> {
        let unpacked = unpack(bytes)?;
        let bytes = unpacked.as_deref().unwrap_or(bytes);
        if bytes.len() < 4 {
            return Err(crate::i18n::tr("The YM file is too short.").into());
        }
        let format = String::from_utf8_lossy(&bytes[..4]).into_owned();
        let mut file = YmFile { format: format.clone(), name: String::new(), author: String::new(), comment: String::new(), clock: 2_000_000, rate: 50.0, loop_frame: 0, frames: Arc::new(Vec::new()), drums: Arc::new(Vec::new()), notes: Vec::new() };
        match format.as_str() {
            "YM2!" | "YM3!" | "YM3b" => {
                let tail = if format == "YM3b" { 4 } else { 0 };
                let body = bytes.len().saturating_sub(4 + tail) / 14 * 14;
                let n = body / 14;
                let data = &bytes[4..4 + body];
                file.frames = Arc::new((0..n).map(|f| std::array::from_fn(|r| if r < 14 { data[r * n + f] } else { 0 })).collect());
                if tail == 4 {
                    let at = bytes.len() - 4;
                    file.loop_frame = u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]) as usize;
                }
                if format == "YM2!" {
                    file.notes.push(crate::i18n::tr("YM2! digidrums (Mad Max's) are not played; its registers are.").to_string());
                }
            }
            "YM5!" | "YM6!" => file.read_ym5(bytes)?,
            "YM4!" | "YMT1" | "YMT2" | "MIX1" => return Err(crate::i18n::tf!("{format} files (YM-Tracker songs, remixed samples and the early YM4) are not played by Limoniter, only named.")),
            _ => return Err(crate::i18n::tr("This isn't a YM file: it doesn't start with YM2!, YM3!, YM3b, YM5! or YM6!.").into()),
        }
        if file.frames.is_empty() {
            return Err(crate::i18n::tr("The YM file has no register frames to play.").into());
        }
        file.loop_frame = file.loop_frame.min(file.frames.len() - 1);
        Ok(file)
    }

    fn read_ym5(&mut self, bytes: &[u8]) -> Result<(), String> {
        if bytes.len() < 34 || &bytes[4..12] != b"LeOnArD!" {
            return Err(crate::i18n::tr("The YM file's header is damaged: there's no LeOnArD! after its mark.").into());
        }
        let long = |at: usize| u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
        let word = |at: usize| usize::from(u16::from_be_bytes([bytes[at], bytes[at + 1]]));
        let frames = long(12) as usize;
        let attributes = long(16);
        let drums = word(20);
        self.clock = long(22).max(1);
        self.rate = f64::from(word(26) as u32).max(1.0);
        self.loop_frame = long(28) as usize;
        let mut at = 34 + word(32);
        let mut samples = Vec::new();
        for _ in 0..drums {
            let size = bytes.get(at..at + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize).ok_or_else(short)?;
            let data = bytes.get(at + 4..at + 4 + size).ok_or_else(short)?;
            // Each sample as a volume 0 to 15: 4-bit already, or 8-bit signed or unsigned.
            samples.push(data.iter().map(|&b| if attributes & 4 != 0 { b & 15 } else if attributes & 2 != 0 { (b ^ 0x80) >> 4 } else { b >> 4 }).collect());
            at += 4 + size;
        }
        self.drums = Arc::new(samples);
        self.name = text(bytes, &mut at)?;
        self.author = text(bytes, &mut at)?;
        self.comment = text(bytes, &mut at)?;
        let data = bytes.get(at..).unwrap_or_default();
        let n = frames.min(data.len() / 16);
        if n < frames {
            self.notes.push(crate::i18n::tf!("The file says it has {frames} frames but holds {n}."));
        }
        self.frames = Arc::new(if attributes & 1 != 0 {
            (0..n).map(|f| std::array::from_fn(|r| data[r * frames + f])).collect()
        } else {
            (0..n).map(|f| std::array::from_fn(|r| data[f * 16 + r])).collect()
        });
        Ok(())
    }

    pub fn info(&self) -> Info {
        let seconds = self.frames.len() as f64 / self.rate;
        let mut rows = vec![(crate::i18n::tr("Format").to_string(), self.format.clone()), (crate::i18n::tr("Chip").to_string(), format!("YM2149, {} Hz, {} frames a second", self.clock, self.rate))];
        if !self.comment.is_empty() {
            rows.push((crate::i18n::tr("Comment").to_string(), self.comment.clone()));
        }
        Info { format: crate::i18n::tr("YM file").to_string(), title: self.name.clone(), author: self.author.clone(), rows, songs: vec![SongInfo { name: self.name.clone(), seconds: Some(seconds) }], start: 0, notes: self.notes.clone(), is_sid: false }
    }

    pub fn setup(&self) -> Result<Setup, String> {
        let chip = Ay::new(Kind::Ym, self.clock, Stereo::Mono);
        let engine = YmEngine { frames: self.frames.clone(), drums: self.drums.clone(), rate: self.rate, loop_frame: self.loop_frame, at: 0, looping: false, effects: [Effect::default(), Effect::default()], playing: Default::default() };
        Ok(Setup { chips: vec![Box::new(chip)], pans: vec![(1.0, 1.0)], engine: Box::new(engine), limit: None, length: Some(self.frames.len() as f64 / self.rate) })
    }
}

#[derive(Clone, Copy, Default)]
struct Effect {
    /// Seconds from the start of the next frame to the timer's next tick.
    carry: f64,
    /// For SID voice: whether the volume is on at the moment.
    on: bool,
    step: usize,
}

/// A digidrum being played on a voice: which, how far.
#[derive(Clone, Copy, Default)]
struct Drum {
    which: usize,
    pos: usize,
    step: f64,
    carry: f64,
    live: bool,
}

struct YmEngine {
    frames: Arc<Vec<[u8; 16]>>,
    drums: Arc<Vec<Vec<u8>>>,
    rate: f64,
    loop_frame: usize,
    at: usize,
    looping: bool,
    effects: [Effect; 2],
    playing: [Drum; 3],
}

/// A sinus-SID's volume pattern over a timer's cycle of 8 ticks, 0 to 1.
const SINUS: [f64; 8] = [0.5, 0.85, 1.0, 0.85, 0.5, 0.15, 0.0, 0.15];

impl Engine for YmEngine {
    fn tick(&mut self, out: &mut Vec<Write>) -> Option<f64> {
        if self.at >= self.frames.len() {
            if !self.looping {
                return None;
            }
            self.at = self.loop_frame;
        }
        let regs = self.frames[self.at];
        self.at += 1;
        let frame = 1.0 / self.rate;
        let mut write = |at: f64, reg: u16, val: u8| out.push(Write { at, chip: 0, reg, val });
        // The effects this frame asks for: the register that says which voice and kind, which holds the timer's
        // predivisor and its count.
        let mut busy = [false; 3];
        let mut timed: Vec<(f64, u16, u8)> = Vec::new();
        for (slot, (code_reg, prediv_reg, count_reg)) in [(1usize, 6usize, 14usize), (3, 8, 15)].into_iter().enumerate() {
            let code = regs[code_reg] >> 4;
            let voice = usize::from((code & 3).wrapping_sub(1));
            let prediv = PREDIV[usize::from(regs[prediv_reg] >> 5)];
            let count = u32::from(regs[count_reg]);
            if code & 3 == 0 || voice > 2 || prediv == 0 || count == 0 {
                self.effects[slot] = Effect::default();
                continue;
            }
            let freq = MFP_CLOCK / f64::from(prediv * count);
            let tick = 1.0 / freq;
            let level = regs[8 + voice] & 15;
            match code >> 2 {
                // A digidrum: a sample played through the voice's volume at the timer's rate.
                1 => {
                    let which = usize::from(regs[8 + voice] & 31);
                    if which < self.drums.len() && !self.drums[which].is_empty() {
                        self.playing[voice] = Drum { which, pos: 0, step: tick, carry: 0.0, live: true };
                    }
                }
                // A SID voice: the volume pulsed on and off at the timer's rate.
                0 | 2 => {
                    busy[voice] = true;
                    let mut t = self.effects[slot].carry;
                    let mut on = self.effects[slot].on;
                    let mut step = self.effects[slot].step;
                    while t < frame {
                        let v = if code >> 2 == 0 {
                            on = !on;
                            if on { level } else { 0 }
                        } else {
                            step = (step + 1) % 8;
                            (f64::from(level) * SINUS[step]).round() as u8
                        };
                        timed.push((t, 8 + voice as u16, v));
                        t += tick;
                    }
                    self.effects[slot] = Effect { carry: t - frame, on, step };
                }
                // A sync buzzer: the envelope shape written again at the timer's rate, which restarts it.
                _ => {
                    let mut t = 0.0;
                    while t < frame {
                        timed.push((t, 13, regs[13]));
                        t += tick;
                    }
                }
            }
        }
        for (r, &value) in regs.iter().enumerate().take(14) {
            if r == 13 && value == 0xFF {
                continue;
            }
            if (8..11).contains(&r) && (busy[r - 8] || self.playing[r - 8].live) {
                continue;
            }
            write(0.0, r as u16, value);
        }
        // Digidrum samples: a volume write for each sample that falls in this frame.
        for voice in 0..3 {
            let drum = &mut self.playing[voice];
            if !drum.live {
                continue;
            }
            let sample = &self.drums[drum.which];
            let mut t = drum.carry;
            while t < frame {
                match sample.get(drum.pos) {
                    Some(&v) => timed.push((t, 8 + voice as u16, v)),
                    None => {
                        drum.live = false;
                        timed.push((t, 8 + voice as u16, 0));
                        break;
                    }
                }
                drum.pos += 1;
                t += drum.step;
            }
            drum.carry = (t - frame).max(0.0);
        }
        timed.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (t, reg, val) in timed {
            write(t, reg, val);
        }
        Some(frame)
    }

    fn restart(&mut self) {
        self.at = 0;
        self.effects = Default::default();
        self.playing = Default::default();
    }

    fn set_looping(&mut self, on: bool) {
        self.looping = on;
    }
}
