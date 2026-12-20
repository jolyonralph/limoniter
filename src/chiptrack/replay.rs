//! The replayer: a song turned into register writes, once a frame. No window and no sound here; `export` feeds the
//! writes to a chip core, and `chip_host` plays that through the speakers. See `mod.rs` for the data model.
//!
//! The writes are in the language of the `SoundChip` trait: for the AY, `(unit << 8 | register, value)` (unit 0 to 2
//! on the Next); for the SN76489 register 0 with the byte written to the port; for the TIA the registers 0 to 5
//! (AUDC0, AUDC1, AUDF0, AUDF1, AUDV0, AUDV1). Only what changed since the last frame is written, but the first
//! frame writes everything it uses (and so does the frame after `refresh`).

use super::{ChipSong, Family, Machine, NOTE_OFF, TableKind};
use std::collections::HashMap;

/// A register write as the chip takes it.
pub type Write = (u16, u8);

/// Fine units to a semitone.
pub const FINE: i32 = 16;

/// How far a slide (1xx, 2xx) goes: a thousand semitones, past anything the chip can sound; the Z80 player holds
/// pitches in 16 bits and stops there too.
pub const MAX_SLIDE: i32 = 16384;

/// How far an envelope's period in notes is kept from the track's note (the Z80 player holds it in 16 bits).
pub const MAX_ENVELOPE_NOTES: i16 = 400;

/// The frequency of a pitch in fine units (note 1, C-0, is MIDI note 12).
pub fn hz(pitch: i32) -> f64 {
    440.0 * 2f64.powf((f64::from(pitch) / f64::from(FINE) + 11.0 - 69.0) / 12.0)
}

/// What each TIA waveform's divider is, as a pure tone's would be (the polynomial waves are approximate).
pub fn tia_wave_divisor(audc: u8) -> f64 {
    match audc & 15 {
        0 | 11 => 1.0,
        1 => 15.0,
        2 => 465.0,
        3 => 155.0,
        4 | 5 => 2.0,
        6 | 10 | 7 | 9 => 31.0,
        8 => 511.0,
        12 | 13 => 6.0,
        14 => 93.0,
        _ => 186.0,
    }
}

/// The chip's divider for a pitch: the AY's 12-bit tone period, the SN76489's 10-bit one, the TIA's AUDF (0 to 31).
pub fn divider(machine: Machine, wave: u8, pitch: i32) -> u16 {
    let f = hz(pitch);
    match machine.family() {
        Family::Ay => (f64::from(machine.clock()) / (16.0 * f)).round().clamp(1.0, 4095.0) as u16,
        Family::Sn => (f64::from(machine.clock()) / (32.0 * f)).round().clamp(1.0, 1023.0) as u16,
        Family::Tia => (machine.tia_audio_clock() / (tia_wave_divisor(wave) * f)).round().clamp(1.0, 32.0) as u16 - 1,
    }
}

#[derive(Clone, Debug, Default)]
struct Chan {
    on: bool,
    note: u8,
    instr: u8,
    pos: [usize; 6],
    base: i32,
    slide: i32,
    target: Option<i32>,
    porta_rate: u8,
    vib_speed: u8,
    vib_depth: u8,
    vib_pos: u32,
    vol: u8,
    // This row's effect.
    effect: u8,
    param: u8,
    delay: Option<(u32, super::Cell)>,
    cut: Option<u32>,
    noise_fx: Option<u8>,
    trigger: bool,
    vib: i32,
    last_amp: u8,
    last_pitch: i32,
}

/// What a track sounds like this frame.
#[derive(Clone, Copy, Debug, Default)]
struct Voice {
    on: bool,
    amp: u8,
    pitch: i32,
    mix: u8,
    noise: u8,
    wave: u8,
    env: Option<super::Envelope>,
    trigger: bool,
}

/// More than any of the machines' chips have between them, so that no room is asked for as it plays.
const REGISTERS: usize = 64;
/// The most tracks a machine has: the Next's three chips of three.
const MOST_TRACKS: usize = 9;

pub struct Replayer {
    pub song: ChipSong,
    pub position: usize,
    pub row: usize,
    tick: u32,
    speed: u8,
    /// Set once the song has gone round to its restart (or jumped back).
    pub looped: bool,
    chans: Vec<Chan>,
    shadow: HashMap<u16, u16>,
    pub muted: Vec<bool>,
    jump: Option<usize>,
    break_row: Option<usize>,
    pub frames: u64,
}

impl Replayer {
    pub fn new(song: &ChipSong) -> Replayer {
        let tracks = song.tracks();
        Replayer { song: song.clone(), position: 0, row: 0, tick: 0, speed: song.speed.max(1), looped: false, chans: vec![Chan { vol: 15, ..Chan::default() }; tracks], shadow: HashMap::with_capacity(REGISTERS), muted: vec![false; tracks], jump: None, break_row: None, frames: 0 }
    }

    /// A channel's state in words, for the tests that compare a Z80 player with this.
    #[cfg(test)]
    pub fn debug_channel(&self, t: usize) -> String {
        let c = &self.chans[t];
        format!("last pitch {} on {} vol {} instr {} pos {:?} base {} slide {} target {:?} porta {} vib {}/{}/{} effect {:X}{:02X} nfx {:?} cut {:?} delay {:?}", c.last_pitch, c.on, c.vol, c.instr, &c.pos[..5], c.base, c.slide, c.target, c.porta_rate, c.vib_speed, c.vib_depth, c.vib_pos, c.effect, c.param, c.noise_fx, c.cut, c.delay.map(|d| d.0))
    }

    /// Starts again at a position and row (a place that isn't there is the start).
    pub fn seek(&mut self, position: usize, row: usize) {
        let (p, r) = if position < self.song.order.len() && row < self.rows_at(position) { (position, row) } else { (0, 0) };
        let tracks = self.song.tracks();
        self.position = p;
        self.row = r;
        self.tick = 0;
        self.speed = self.song.speed.max(1);
        self.looped = false;
        self.chans = vec![Chan { vol: 15, ..Chan::default() }; tracks];
        self.shadow.clear();
        self.jump = None;
        self.break_row = None;
        self.frames = 0;
    }

    /// The next frame writes every register it uses again.
    pub fn refresh(&mut self) {
        self.shadow.clear();
    }

    /// Plays another version of the song from where this one is.
    pub fn set_song(&mut self, song: &ChipSong) {
        self.song = song.clone();
        self.muted.resize(song.tracks(), false);
        if self.position >= song.order.len() || self.row >= self.rows_at(self.position) {
            self.seek(0, 0);
        }
    }

    fn rows_at(&self, position: usize) -> usize {
        self.song.patterns.get(self.song.pattern_at(position)).map_or(1, |p| p.rows)
    }

    /// Whether the next frame starts a row.
    pub fn at_row_start(&self) -> bool {
        self.tick == 0
    }

    /// The position and row the last frame played.
    pub fn place(&self) -> (usize, usize) {
        (self.position, self.row)
    }

    /// Each track's level now, 0 to 1.
    pub fn levels(&self) -> Vec<f32> {
        self.chans.iter().map(|c| f32::from(c.last_amp) / 15.0).collect()
    }

    /// Frames a row.
    pub fn speed(&self) -> u8 {
        self.speed.max(1)
    }

    /// Frames a second.
    pub fn hz(&self) -> u32 {
        u32::from(self.song.hz.max(1))
    }

    /// One frame: the register writes it makes.
    pub fn frame(&mut self) -> Vec<Write> {
        if self.tick == 0 {
            self.start_row();
        }
        let tick = self.tick;
        self.run_effects(tick);
        let mut writes = Vec::new();
        self.registers(&mut writes);
        self.next_tick();
        if self.tick == 0 {
            self.next_row();
        }
        writes
    }

    fn next_tick(&mut self) {
        for c in &mut self.chans {
            c.trigger = false;
        }
        self.frames += 1;
        self.tick += 1;
        if self.tick >= u32::from(self.speed) {
            self.tick = 0;
        }
    }

    // ---------- Played live ----------

    /// A frame of what's been played by `live_note`, with nothing read from the song's patterns. It asks for no memory
    /// if there's room in `writes` for them.
    pub fn live_frame(&mut self, writes: &mut Vec<Write>) {
        self.registers(writes);
        self.next_tick();
    }

    /// Starts a note on a track, as a cell of the song would.
    pub fn live_note(&mut self, track: usize, cell: super::Cell) {
        if track < self.chans.len() {
            self.apply(track, cell);
        }
    }

    pub fn live_off(&mut self, track: usize) {
        if let Some(ch) = self.chans.get_mut(track) {
            ch.on = false;
        }
    }

    /// How loud a track was in the last frame, 0 to 15.
    pub fn live_level(&self, track: usize) -> u8 {
        self.chans.get(track).map_or(0, |c| if c.on { c.last_amp } else { 0 })
    }

    // ---------- Rows and effects ----------

    fn start_row(&mut self) {
        let pattern = self.song.pattern_at(self.position);
        for t in 0..self.chans.len() {
            let cell = self.song.cell(pattern, self.row, t);
            let ch = &mut self.chans[t];
            ch.effect = cell.effect;
            ch.param = cell.param;
            ch.delay = None;
            ch.cut = None;
            ch.vib = 0;
            if cell.effect == 0xE && cell.param >> 4 == 0xD && cell.param & 15 > 0 {
                let mut later = cell;
                later.effect = 0;
                later.param = 0;
                ch.delay = Some((u32::from(cell.param & 15), later));
                continue;
            }
            self.apply(t, cell);
        }
    }

    fn apply(&mut self, t: usize, cell: super::Cell) {
        let ch = &mut self.chans[t];
        if cell.instrument > 0 {
            ch.instr = cell.instrument;
        }
        if cell.volume > 0 {
            ch.vol = (cell.volume - 1).min(15);
        }
        let (x, y) = (cell.param >> 4, cell.param & 15);
        match cell.note {
            0 => {}
            NOTE_OFF => ch.on = false,
            n if cell.effect == 3 && ch.on => ch.target = Some(i32::from(n) * FINE),
            n => {
                ch.on = true;
                ch.note = n;
                ch.base = i32::from(n) * FINE;
                ch.slide = 0;
                ch.target = None;
                ch.pos = [0; 6];
                ch.vib_pos = 0;
                ch.noise_fx = None;
                ch.trigger = true;
            }
        }
        match cell.effect {
            3 if cell.param > 0 => ch.porta_rate = cell.param,
            4 => {
                if x > 0 {
                    ch.vib_speed = x;
                }
                if y > 0 {
                    ch.vib_depth = y;
                }
            }
            9 => ch.noise_fx = Some(cell.param & 31),
            0xC => ch.vol = cell.param.min(15),
            0xE if x == 0xC && y == 0 => ch.on = false,
            0xF if cell.param > 0 => self.speed = cell.param,
            0xB => self.jump = Some(usize::from(cell.param)),
            0xD => self.break_row = Some(usize::from(cell.param)),
            _ => {}
        }
        if cell.effect == 0xE && x == 0xC && y > 0 {
            ch.cut = Some(u32::from(y));
        }
    }

    /// What happens each tick of a row.
    fn run_effects(&mut self, tick: u32) {
        for t in 0..self.chans.len() {
            if let Some((at, cell)) = self.chans[t].delay
                && at == tick
            {
                self.chans[t].delay = None;
                self.apply(t, cell);
            }
            let ch = &mut self.chans[t];
            if ch.cut == Some(tick) {
                ch.on = false;
            }
            let (x, y) = (ch.param >> 4, ch.param & 15);
            if tick > 0 {
                match ch.effect {
                    1 => ch.slide = (ch.slide + i32::from(ch.param)).min(MAX_SLIDE),
                    2 => ch.slide = (ch.slide - i32::from(ch.param)).max(-MAX_SLIDE),
                    3 => {
                        if let Some(target) = ch.target {
                            let now = ch.base + ch.slide;
                            let step = i32::from(ch.porta_rate);
                            let new = if now < target { (now + step).min(target) } else { (now - step).max(target) };
                            ch.slide = new - ch.base;
                            if new == target {
                                ch.base = target;
                                ch.slide = 0;
                                ch.target = None;
                            }
                        }
                    }
                    4 => ch.vib_pos = ch.vib_pos.wrapping_add(u32::from(ch.vib_speed)),
                    0xA => ch.vol = (i16::from(ch.vol) + i16::from(x) - i16::from(y)).clamp(0, 15) as u8,
                    _ => {}
                }
            }
            ch.vib = if ch.effect == 4 { ((f64::from(ch.vib_pos) * std::f64::consts::TAU / 64.0).sin() * f64::from(ch.vib_depth)).round() as i32 } else { 0 };
        }
    }

    fn next_row(&mut self) {
        let rows = self.rows_at(self.position);
        let (mut position, mut row) = (self.position, self.row + 1);
        let jump = self.jump.take();
        let brk = self.break_row.take();
        if let Some(j) = jump {
            if j <= position {
                self.looped = true;
            }
            position = j;
            row = brk.unwrap_or(0);
        } else if let Some(b) = brk {
            position += 1;
            row = b;
        } else if row >= rows {
            position += 1;
            row = 0;
        }
        if position >= self.song.order.len() {
            self.looped = true;
            position = self.song.restart.min(self.song.order.len() - 1);
            row = if jump.is_some() || brk.is_some() { row } else { 0 };
        }
        if row >= self.rows_at(position) {
            row = 0;
        }
        (self.position, self.row) = (position, row);
    }

    // ---------- Registers ----------

    /// How track `t` sounds this frame, and the instrument's tables one step on.
    fn voice(&mut self, t: usize) -> Voice {
        let family = self.song.machine.family();
        let muted = self.muted.get(t).copied().unwrap_or(false);
        let tick = self.tick;
        let instr = self.song.instrument(self.chans[t].instr);
        let ch = &mut self.chans[t];
        if !ch.on {
            ch.last_amp = 0;
            return Voice { trigger: ch.trigger, ..Voice::default() };
        }
        let get = |kind: TableKind, pos: [usize; 6]| -> i16 {
            let d = kind.default_value(family);
            instr.map_or(d, |i| i.table(kind).at(pos[kind.index()], d))
        };
        let pos = ch.pos;
        let inst_vol = i32::from(get(TableKind::Volume, pos));
        let amp = ((inst_vol * i32::from(ch.vol) * 2 + 15) / 30).clamp(0, 15) as u8;
        let arp_fx = match (ch.effect, ch.param) {
            (0, p) if p != 0 => [0, p >> 4, p & 15][(tick % 3) as usize],
            _ => 0,
        };
        let pitch = ch.base + ch.slide + ch.vib + (i32::from(get(TableKind::Arpeggio, pos)) + i32::from(arp_fx)) * FINE + i32::from(get(TableKind::Pitch, pos));
        let mix = if muted { 0 } else { get(TableKind::Mix, pos) as u8 };
        let noise = ch.noise_fx.unwrap_or(get(TableKind::Noise, pos) as u8);
        let wave = ch.noise_fx.map_or(get(TableKind::Wave, pos) as u8, |n| n & 15);
        let env = instr.filter(|i| i.envelope.on).map(|i| i.envelope);
        // The tables move on a step.
        if let Some(i) = instr {
            for kind in TableKind::ALL {
                ch.pos[kind.index()] = i.table(kind).next(ch.pos[kind.index()]);
            }
        }
        let amp = if muted { 0 } else { amp };
        ch.last_amp = amp;
        ch.last_pitch = pitch;
        Voice { on: true, amp, pitch, mix, noise, wave, env, trigger: ch.trigger }
    }

    fn registers(&mut self, out: &mut Vec<Write>) {
        let mut voices = [Voice::default(); MOST_TRACKS];
        let tracks = self.chans.len().min(MOST_TRACKS);
        for (t, voice) in voices.iter_mut().enumerate().take(tracks) {
            *voice = self.voice(t);
        }
        let voices = &voices[..tracks];
        let machine = self.song.machine;
        let mut sh = std::mem::take(&mut self.shadow);
        {
            let mut put = |key: u16, val: u16, force: bool, out: &mut Vec<Write>, make: &dyn Fn(u16, &mut Vec<Write>)| {
                if force || sh.get(&key) != Some(&val) {
                    sh.insert(key, val);
                    make(val, out);
                }
            };
            match machine.family() {
                Family::Ay => {
                    for unit in 0..machine.tracks() / 3 {
                        let base = (unit as u16) << 8;
                        let vs = &voices[unit * 3..unit * 3 + 3];
                        let reg = |r: u16| base | r;
                        let one = |r: u16| move |v: u16, out: &mut Vec<Write>| out.push((r, v as u8));
                        let mut mixer = 0u8;
                        for (k, v) in vs.iter().enumerate() {
                            let tone = v.on && v.mix & 1 != 0 && v.amp > 0;
                            let noise = v.on && v.mix & 2 != 0 && v.amp > 0;
                            if !tone {
                                mixer |= 1 << k;
                            }
                            if !noise {
                                mixer |= 8 << k;
                            }
                            if v.on {
                                let p = divider(machine, 0, v.pitch);
                                put(reg(k as u16 * 2), p & 255, false, out, &one(reg(k as u16 * 2)));
                                put(reg(k as u16 * 2 + 1), p >> 8, false, out, &one(reg(k as u16 * 2 + 1)));
                            }
                        }
                        if let Some(v) = vs.iter().find(|v| v.on && v.mix & 2 != 0 && v.amp > 0) {
                            put(reg(6), u16::from(v.noise & 31), false, out, &one(reg(6)));
                        }
                        put(reg(7), u16::from(mixer), false, out, &one(reg(7)));
                        let env = vs.iter().find(|v| v.on && v.env.is_some() && v.amp > 0);
                        for (k, v) in vs.iter().enumerate() {
                            let amp = if !v.on || v.amp == 0 {
                                0
                            } else if v.env.is_some() {
                                0x10
                            } else {
                                v.amp
                            };
                            put(reg(8 + k as u16), u16::from(amp), false, out, &one(reg(8 + k as u16)));
                        }
                        if let Some(v) = env
                            && let Some(e) = v.env
                        {
                            let period = if e.raw { e.value.max(1) as u16 } else { (divider(machine, 0, v.pitch + i32::from(e.value.clamp(-MAX_ENVELOPE_NOTES, MAX_ENVELOPE_NOTES)) * FINE) >> 4).max(1) };
                            put(reg(11), period & 255, false, out, &one(reg(11)));
                            put(reg(12), period >> 8, false, out, &one(reg(12)));
                            put(reg(13), u16::from(e.shape & 15), v.trigger, out, &one(reg(13)));
                        }
                    }
                }
                Family::Sn => {
                    for (t, v) in voices.iter().enumerate() {
                        let ch = (t as u8) << 5;
                        let att = if v.on && v.amp > 0 { 15 - v.amp } else { 15 };
                        if t < 3 {
                            if v.on {
                                let p = divider(machine, 0, v.pitch);
                                put(t as u16 * 2, p, false, out, &move |p, out| out.extend([(0, 0x80 | ch | (p & 15) as u8), (0, (p >> 4) as u8 & 0x3F)]));
                            }
                        } else if v.on {
                            let mode = (v.wave & 7) as u16;
                            put(7, mode, v.trigger, out, &|m, out| out.push((0, 0xE0 | m as u8)));
                        }
                        put(t as u16 * 2 + 1, u16::from(att), false, out, &move |a, out| out.push((0, 0x90 | ch | a as u8)));
                    }
                }
                Family::Tia => {
                    for (t, v) in voices.iter().enumerate() {
                        let t16 = t as u16;
                        if v.on {
                            let wave = v.wave & 15;
                            put(t16, u16::from(wave), false, out, &move |w, out| out.push((t16, w as u8)));
                            let f = divider(machine, wave, v.pitch);
                            put(2 + t16, f, false, out, &move |f, out| out.push((2 + t16, f as u8)));
                        }
                        let amp = if v.on { v.amp } else { 0 };
                        put(4 + t16, u16::from(amp), false, out, &move |a, out| out.push((4 + t16, a as u8)));
                    }
                }
            }
        }
        self.shadow = sh;
    }
}
