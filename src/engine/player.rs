//! The engine itself: which notes are sounding, where the song has got to, and the sound they make. It's what the
//! speakers' thread runs, and what an export runs, so nothing here may wait, allocate or free (see `engine`).

use super::command::Command;
use super::effects::{Effects, Sends};
use super::handover::{Taken, Taker};
use super::instrument::{Control, Part};
use super::live::{Keyboards, LINES};
use super::mixer::{Master, Strip, smoothing};
use super::remote::{Going, MOST_DELAY, Place, Status};
use super::ring::{Receiver, Sender};
use super::song::{Event, Song, Tick, What};
use super::tape::{Tape, Taper};
use super::{FADE_SECONDS, MAX_BLOCK, MAX_PARTS, SLOTS, VOICES};
use std::sync::Arc;

/// The instruments, part by part.
pub struct Rack(pub Vec<Part>);

/// When a block was asked for and when its first sample will be heard, as the speakers say, in billionths of a second.
#[derive(Clone, Copy, Debug, Default)]
pub struct Moment {
    pub asked: u64,
    pub delay: u64,
    /// The same first sample by `live::now`, or 0 where nobody's told where the song is.
    pub heard: u64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum From {
    /// Played now, by the window (0) or a MIDI keyboard (its line's place and one more).
    Live(u8),
    /// The tick it began at, and the sample it's to be let go at.
    Song { tick: Tick, end: u64 },
}

#[derive(Clone, Copy, Debug)]
struct Voice {
    on: bool,
    part: u8,
    key: u8,
    from: From,
    /// Counts up with each note started, so the smallest is the oldest.
    order: u64,
    let_go: bool,
    /// The key's up, and only the pedal holds it.
    by_pedal: bool,
    /// None of it has been made yet; and it's to be let go once some has, for a key tapped within one block.
    fresh: bool,
    tapped: bool,
    /// Samples left of being faded out, if it is.
    fading: Option<u32>,
    /// Plays through the instruments being replaced.
    old_rack: bool,
}

const NO_VOICE: Voice = Voice { on: false, part: 0, key: 0, from: From::Live(0), order: 0, let_go: false, by_pedal: false, fresh: false, tapped: false, fading: None, old_rack: false };

/// The beats before the song begins, in samples.
#[derive(Clone, Copy, Debug)]
struct CountIn {
    part: u8,
    bar: u8,
    beat: u8,
    each: u64,
    left: u64,
    until_beat: u64,
}

/// What counts in: General MIDI's high and low wood blocks, the high one for the first of a bar.
pub const CLICKS: [(u8, u8); 2] = [(76, 127), (77, 100)];

pub struct Engine {
    rate: u32,
    commands: Receiver,
    keyboards: Keyboards,
    /// The parts each player has the pedal down on, and has bent, a bit for each.
    pedals: [u64; LINES + 1],
    bent: [u64; LINES + 1],
    answers: Sender,
    places: Sender,
    songs: Taker<Song>,
    racks: Taker<Rack>,
    status: Arc<Status>,

    song: Box<Song>,
    /// The song just replaced, until there's room to give it back.
    old_song: Option<Box<Song>>,
    rack: Box<Rack>,
    /// The instruments just replaced: their notes are still fading, or there's no room yet to give them back.
    old_rack: Option<Box<Rack>>,

    playing: bool,
    count_in: Option<CountIn>,
    /// Where the song should be next if nothing moves it, once that's been told in this block.
    told: Option<(Going, u64)>,
    tell: bool,
    /// The next sample of the song to be made, and the next event not yet done.
    at: u64,
    next: usize,
    /// In ticks, and the samples they fall on.
    looping: Option<(Tick, Tick)>,
    loop_at: Option<(u64, u64)>,

    voices: Vec<Voice>,
    started: u64,
    fade: u32,
    strips: [Strip; MAX_PARTS],
    master: Master,
    speed: f32,
    /// One note's sound, and one part's.
    note: (Vec<f32>, Vec<f32>),
    bus: (Vec<f32>, Vec<f32>),
    silence: Vec<f32>,
    /// The same for what goes to the reverb and the chorus: one note's, one part's, and all of it.
    note_sends: Sends,
    bus_sends: Sends,
    sends: Sends,
    effects: Effects,
    /// The parts whose echoes (`Instrument::echo`) haven't died away, those of the instruments being replaced, and the
    /// samples left of those being faded out.
    echoing: [bool; MAX_PARTS],
    old_echoing: [bool; MAX_PARTS],
    old_fade: u32,

    /// What keeps the last of the sound, if it's wanted.
    taper: Option<Taper>,

    moment: Moment,
    /// Samples made since the moment was told.
    since: u64,
}

/// What an engine is joined to: the other ends are in `remote::Remote`.
pub struct Ends {
    pub commands: Receiver,
    pub keyboards: Keyboards,
    pub answers: Sender,
    pub places: Sender,
    pub songs: Taker<Song>,
    pub racks: Taker<Rack>,
    pub status: Arc<Status>,
}

impl Engine {
    pub fn new(song: Song, rack: Rack, rate: u32, ends: Ends) -> Engine {
        let Ends { commands, keyboards, answers, places, songs, racks, status } = ends;
        let hertz = f64::from(rate);
        let buffer = || (vec![0.0; MAX_BLOCK], vec![0.0; MAX_BLOCK]);
        let mut engine = Engine {
            rate,
            commands,
            keyboards,
            pedals: [0; LINES + 1],
            bent: [0; LINES + 1],
            answers,
            places,
            songs,
            racks,
            status,
            song: Box::new(song),
            old_song: None,
            rack: Box::new(rack),
            old_rack: None,
            playing: false,
            count_in: None,
            told: None,
            tell: false,
            at: 0,
            next: 0,
            looping: None,
            loop_at: None,
            voices: vec![NO_VOICE; SLOTS],
            started: 0,
            fade: ((FADE_SECONDS * hertz) as u32).max(1),
            strips: [Strip::default(); MAX_PARTS],
            master: Master::new(hertz),
            speed: smoothing(hertz),
            note: buffer(),
            bus: buffer(),
            silence: vec![0.0; MAX_BLOCK],
            note_sends: Sends::new(),
            bus_sends: Sends::new(),
            sends: Sends::new(),
            effects: Effects::new(hertz),
            echoing: [false; MAX_PARTS],
            old_echoing: [false; MAX_PARTS],
            old_fade: 0,
            taper: None,
            moment: Moment::default(),
            since: 0,
        };
        engine.set_strips();
        engine
    }

    /// Keeps what's made from now on here too.
    pub fn keep(&mut self, tape: Arc<Tape>) {
        self.taper = Some(Taper::new(tape));
    }

    /// Told before each block from the speakers, so a key's delay can be worked out.
    pub fn at_moment(&mut self, moment: Moment) {
        self.moment = moment;
        self.since = 0;
        self.tell = moment.heard != 0;
    }

    /// Makes the next stretch of sound, of any length, into two buffers of one length.
    pub fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        let mut loudest = 0.0f32;
        for (left, right) in left.chunks_mut(MAX_BLOCK).zip(right.chunks_mut(MAX_BLOCK)) {
            self.end_taps();
            self.hear_the_window();
            self.hear_the_keyboards();
            let mut done = 0;
            while done < left.len() {
                self.count();
                if self.playing {
                    self.do_whats_due();
                }
                let most = left.len() - done;
                let until = match &self.count_in {
                    Some(c) => c.left.min(c.until_beat).max(1),
                    None if self.playing => self.until_something(),
                    None => most as u64,
                };
                let n = until.min(most as u64) as usize;
                self.tell_place(done as u64, n as u64);
                loudest = loudest.max(self.make(&mut left[done..done + n], &mut right[done..done + n]));
                if let Some(c) = &mut self.count_in {
                    c.left = c.left.saturating_sub(n as u64);
                    c.until_beat = c.until_beat.saturating_sub(n as u64);
                } else if self.playing {
                    self.at += n as u64;
                }
                done += n;
            }
            self.since += left.len() as u64;
        }
        self.status.made(left, right);
        self.status.tell(self.song.tempo.tick(self.at), self.playing(), self.sounding(), loudest);
    }

    /// The count-in is part of it.
    pub fn playing(&self) -> bool {
        self.playing || self.count_in.is_some()
    }

    /// Strikes the count-in's beats, and begins the song when they're over.
    fn count(&mut self) {
        let Some(mut c) = self.count_in else { return };
        if c.left == 0 {
            self.obey(Command::Play, 0);
            return;
        }
        if c.until_beat == 0 {
            let (key, velocity) = CLICKS[usize::from(c.beat != 0)];
            c.beat = (c.beat + 1) % c.bar.max(1);
            c.until_beat = c.each;
            self.count_in = Some(c);
            self.start(c.part, key, velocity, From::Song { tick: Tick::MAX, end: u64::MAX });
        }
    }

    /// Says where the song is, if it's the start of a block or it isn't where it would have been. If nobody's looking
    /// there may be no room, and nothing's missed.
    fn tell_place(&mut self, done: u64, n: u64) {
        if self.moment.heard == 0 {
            return;
        }
        let (going, at) = match &self.count_in {
            Some(c) => (Going::CountIn, c.left),
            None if self.playing => (Going::Playing, self.at),
            None => (Going::Stopped, 0),
        };
        let jumped = self.told != Some((going, at));
        if jumped || self.tell && going != Going::Stopped {
            let heard = self.moment.heard + (self.since + done) * 1_000_000_000 / u64::from(self.rate.max(1));
            self.places.push(Place { heard, at, tick: self.song.tempo.tick(self.at), going, jumped }.pack());
        }
        self.tell = false;
        self.told = Some((going, match going {
            Going::Stopped => 0,
            Going::CountIn => at.saturating_sub(n),
            Going::Playing => at + n,
        }));
    }

    /// The next sample of the song to be made.
    pub fn at(&self) -> u64 {
        self.at
    }

    /// Whether no note is left, not even one dying away, nor its echo in the reverb.
    pub fn silent(&self) -> bool {
        self.voices.iter().all(|v| !v.on) && !self.effects.sounding() && !self.echoing.contains(&true) && self.old_fade == 0
    }

    /// The notes sounding, leaving out those being faded out to make room.
    pub fn sounding(&self) -> usize {
        self.voices.iter().filter(|v| v.on && v.fading.is_none()).count()
    }

    #[cfg(test)]
    pub fn keys_for_test(&self) -> Vec<u8> {
        self.voices.iter().filter(|v| v.on && v.fading.is_none()).map(|v| v.key).collect()
    }

    // The window's orders.

    fn hear_the_window(&mut self) {
        // Counted before looking for a song or instruments: what's counted was sent after them, so "here's a song,
        // play it" can't play the one before.
        let orders = self.commands.waiting();
        let rack_done = self.take_rack();
        let song_done = self.take_song();
        if !(rack_done && song_done) {
            return;
        }
        for _ in 0..orders {
            if let Some(command) = self.commands.pop().and_then(Command::unpack) {
                self.obey(command, 0);
            }
        }
    }

    /// The MIDI keyboards' notes, which don't wait for songs or instruments on their way from the window.
    fn hear_the_keyboards(&mut self) {
        for line in 0..LINES {
            let (orders, given_up) = self.keyboards.waiting(line);
            let player = line as u8 + 1;
            for _ in 0..orders {
                if let Some(command) = self.keyboards.pop(line).and_then(Command::unpack) {
                    self.obey(command, player);
                }
            }
            if given_up {
                self.forget_player(player);
                self.keyboards.free(line);
            }
        }
    }

    /// A keyboard has gone: nothing it was holding goes on sounding, and what it bent goes straight.
    fn forget_player(&mut self, player: u8) {
        for i in 0..self.voices.len() {
            if self.voices[i].from == From::Live(player) {
                self.let_go(i);
            }
        }
        let bent = std::mem::take(&mut self.bent[usize::from(player)]);
        self.pedals[usize::from(player)] = 0;
        for (p, part) in self.rack.0.iter_mut().enumerate().take(MAX_PARTS) {
            if bent & (1 << p) != 0 {
                part.instrument.control(Control::Bend(0));
            }
        }
    }

    /// What a controller means to the notes being played live, besides what the instrument makes of it.
    fn live_control(&mut self, part: u8, control: Control, player: u8) {
        if usize::from(part) >= MAX_PARTS {
            return;
        }
        let bit = 1u64 << part;
        let pedals = self.pedals[usize::from(player)];
        match control {
            Control::Controller(64, value) if value >= 64 => self.pedals[usize::from(player)] = pedals | bit,
            // The pedal up, or every controller put back.
            Control::Controller(64 | 121, _) => {
                self.pedals[usize::from(player)] = pedals & !bit;
                for i in 0..self.voices.len() {
                    if (self.voices[i].part, self.voices[i].from, self.voices[i].by_pedal) == (part, From::Live(player), true) {
                        self.key_up(i, false);
                    }
                }
            }
            // All sound off.
            Control::Controller(120, _) => {
                for voice in self.voices.iter_mut().filter(|v| v.on && (v.part, v.from) == (part, From::Live(player))) {
                    voice.fading = voice.fading.or(Some(self.fade));
                }
            }
            // All notes off, which the modes after it mean too. The pedal still holds what it holds.
            Control::Controller(123..=127, _) => {
                for i in 0..self.voices.len() {
                    if (self.voices[i].part, self.voices[i].from) == (part, From::Live(player)) {
                        self.key_up(i, pedals & bit != 0);
                    }
                }
            }
            Control::Bend(by) if by != 0 => self.bent[usize::from(player)] |= bit,
            Control::Bend(_) => self.bent[usize::from(player)] &= !bit,
            _ => {}
        }
    }

    /// Lets go of the keys that were up again before the last block was made.
    fn end_taps(&mut self) {
        for i in 0..self.voices.len() {
            if self.voices[i].tapped {
                self.voices[i].tapped = false;
                self.let_go(i);
            }
        }
    }

    fn key_up(&mut self, i: usize, pedal: bool) {
        if pedal {
            self.voices[i].by_pedal = true;
        } else if self.voices[i].fresh {
            // Let go before any of it was made, it would never be heard.
            self.voices[i].tapped = true;
        } else {
            self.let_go(i);
        }
    }

    /// Takes new instruments if there are some; false if there are but they can't be had at this moment.
    fn take_rack(&mut self) -> bool {
        if let Some(old) = self.old_rack.take() {
            self.old_rack = if self.old_fade > 0 || self.voices.iter().any(|v| v.on && v.old_rack) { Some(old) } else { self.racks.try_give_back(old) };
        }
        if self.old_rack.is_some() {
            // Only held back if there's another waiting behind it.
            return !self.racks.any_waiting();
        }
        match self.racks.try_take() {
            Taken::Nothing => true,
            Taken::NotNow => false,
            Taken::New(rack) => {
                self.old_rack = Some(std::mem::replace(&mut self.rack, rack));
                for voice in self.voices.iter_mut().filter(|v| v.on) {
                    voice.old_rack = true;
                    voice.fading = voice.fading.or(Some(self.fade));
                }
                self.old_echoing = std::mem::replace(&mut self.echoing, [false; MAX_PARTS]);
                self.old_fade = if self.old_echoing.contains(&true) { self.fade } else { 0 };
                self.set_strips();
                self.catch_up_controls();
                true
            }
        }
    }

    fn set_strips(&mut self) {
        let silent = self.silent();
        for (strip, part) in self.strips.iter_mut().zip(&self.rack.0) {
            strip.set(part.level, part.pan, part.mute);
            if silent {
                strip.arrive();
            }
        }
    }

    /// The same for a song. It carries on from the same tick, and the notes sounding carry on if the new song has
    /// them too.
    fn take_song(&mut self) -> bool {
        if let Some(old) = self.old_song.take() {
            self.old_song = self.songs.try_give_back(old);
        }
        if self.old_song.is_some() {
            return !self.songs.any_waiting();
        }
        let song = match self.songs.try_take() {
            Taken::Nothing => return true,
            Taken::NotNow => return false,
            Taken::New(song) => song,
        };
        let old = std::mem::replace(&mut self.song, song);
        let (was, now) = (old.tempo.beat(), self.song.tempo.beat());
        let moved = |tick: Tick| if was == now { tick } else { (u64::from(tick) * u64::from(now) / u64::from(was)).min(u64::from(Tick::MAX)) as Tick };
        let begun = old.tempo.tick_begun(self.at);
        let into = self.at - old.tempo.sample(begun);
        let tick = moved(begun);
        // The same number of samples into the same tick, or as many as that tick has now.
        let room = self.song.tempo.sample(tick.saturating_add(1)).saturating_sub(self.song.tempo.sample(tick));
        let into = if was == now && old.tempo == self.song.tempo { into } else { into.min(room.saturating_sub(1)) };
        for i in 0..self.voices.len() {
            let voice = self.voices[i];
            if let (true, From::Song { tick, end }) = (voice.on && !voice.let_go && voice.fading.is_none(), voice.from) {
                let tick = moved(tick);
                match self.song.note_end(voice.part, voice.key, tick, end) {
                    Some(end) => self.voices[i].from = From::Song { tick, end },
                    None => self.let_go(i),
                }
            }
        }
        self.looping = self.looping.map(|(from, to)| (moved(from), moved(to)));
        self.place_loop();
        let at = self.song.tempo.sample(tick) + into;
        // Where the controllers so far are the same, they're left as they are, with whatever's been turned by hand.
        let next = self.song.events.partition_point(|e| e.at < at);
        if controls(&old.events[..self.next]).eq(controls(&self.song.events[..next])) {
            (self.at, self.next) = (at, next);
        } else {
            self.go_to(at);
        }
        self.old_song = Some(old);
        true
    }

    fn obey(&mut self, command: Command, player: u8) {
        match command {
            Command::Play => {
                self.count_in = None;
                self.go_to(self.at);
                self.playing = true;
            }
            Command::Stop => {
                self.count_in = None;
                self.playing = false;
                self.let_go_of_song();
            }
            Command::Seek(tick) => {
                self.let_go_of_song();
                self.go_to(self.song.tempo.sample(tick));
            }
            Command::Loop(from, to) => {
                self.looping = Some((from, to));
                self.place_loop();
            }
            Command::NoLoop => {
                self.looping = None;
                self.place_loop();
            }
            Command::NoteOn { part, key, velocity, stamp } => {
                // A key struck again takes over from the note its pedal was holding, as a string does.
                for i in 0..self.voices.len() {
                    let v = self.voices[i];
                    if v.by_pedal && (v.part, v.key, v.from) == (part, key, From::Live(player)) {
                        self.let_go(i);
                    }
                }
                self.start(part, key, velocity, From::Live(player));
                if stamp != 0 {
                    let into = self.since * 1_000_000_000 / u64::from(self.rate.max(1));
                    self.answers.push([stamp, self.moment.asked.saturating_sub(stamp), (self.moment.delay + into).min(MOST_DELAY) | u64::from(player) << 56]);
                }
            }
            Command::NoteOff { part, key } => {
                let pedal = usize::from(part) < MAX_PARTS && self.pedals[usize::from(player)] & (1 << part) != 0;
                for i in 0..self.voices.len() {
                    let v = self.voices[i];
                    if (v.part, v.key, v.from) == (part, key, From::Live(player)) {
                        self.key_up(i, pedal);
                    }
                }
            }
            Command::Control { part, control } => {
                self.live_control(part, control, player);
                if let Some(part) = self.rack.0.get_mut(usize::from(part)) {
                    part.instrument.control(control);
                }
            }
            Command::Level(part, level) => self.change_strip(part, |s| s.set_level(level)),
            Command::Pan(part, pan) => self.change_strip(part, |s| s.set_pan(pan)),
            Command::Mute(part, on) => self.change_strip(part, |s| s.set_mute(on)),
            Command::MasterLevel(level) => {
                self.master.set_level(level);
                if self.silent() {
                    self.master.arrive();
                }
            }
            Command::CountIn { part, bar, beat, whole, each, first } => {
                self.let_go_of_song();
                self.playing = false;
                self.go_to(self.at);
                self.count_in = Some(CountIn { part, bar, beat, each: u64::from(each.max(1)), left: whole, until_beat: u64::from(first) });
            }
            Command::Panic => {
                (self.playing, self.count_in) = (false, None);
                // Nor is a pedal that's stuck to hold what's played next: it holds again once it's pressed again.
                self.pedals.fill(0);
                for voice in self.voices.iter_mut().filter(|v| v.on) {
                    voice.fading = voice.fading.or(Some(self.fade));
                }
                self.rack.0.iter_mut().for_each(|part| part.instrument.hush());
                self.effects.hush();
                if let Some(taper) = &mut self.taper {
                    taper.hush();
                }
            }
        }
    }

    fn change_strip(&mut self, part: u8, change: impl FnOnce(&mut Strip)) {
        if let Some(strip) = self.strips.get_mut(usize::from(part)) {
            change(strip);
            // With nothing of the part sounding there's nothing to smooth, and the next note starts as it should.
            if !self.voices.iter().any(|v| v.on && v.part == part) && !self.echoing[usize::from(part)] {
                strip.arrive();
            }
        }
    }

    // The song.

    fn place_loop(&mut self) {
        let place = |tick| self.song.tempo.sample(tick);
        self.loop_at = self.looping.map(|(from, to)| (place(from), place(to))).filter(|(from, to)| from < to);
    }

    /// Carries on from a sample of the song, with the controllers as they'd be there.
    fn go_to(&mut self, at: u64) {
        self.at = at;
        self.next = self.song.events.partition_point(|e| e.at < at);
        self.catch_up_controls();
    }

    fn catch_up_controls(&mut self) {
        // A song with none leaves the controllers to whoever is playing live.
        if !self.song.has_controls {
            return;
        }
        for part in &mut self.rack.0 {
            part.instrument.reset_controls();
        }
        for event in &self.song.events[..self.next] {
            if let (What::Control(control), Some(part)) = (event.what, self.rack.0.get_mut(usize::from(event.part))) {
                part.instrument.control(control);
            }
        }
    }

    /// Everything that falls on the sample about to be made: the loop's turn, then notes ending, then what begins.
    fn do_whats_due(&mut self) {
        if let Some((from, to)) = self.loop_at
            && self.at == to
        {
            self.let_go_of_song();
            self.go_to(from);
        }
        for i in 0..self.voices.len() {
            if let From::Song { end, .. } = self.voices[i].from
                && end <= self.at
            {
                self.let_go(i);
            }
        }
        while let Some(event) = self.song.events.get(self.next).copied()
            && event.at <= self.at
        {
            self.next += 1;
            match event.what {
                What::Control(control) => {
                    if let Some(part) = self.rack.0.get_mut(usize::from(event.part)) {
                        part.instrument.control(control);
                    }
                }
                What::Note { key, velocity, end } => self.start(event.part, key, velocity, From::Song { tick: event.tick, end }),
            }
        }
        let going_round = self.loop_at.is_some_and(|(_, to)| self.at < to);
        if self.at >= self.song.end && self.next >= self.song.events.len() && !going_round {
            self.let_go_of_song();
            self.playing = false;
            // A song that leaves a pedal down would have its last notes sound for ever.
            if self.song.has_controls {
                for part in &mut self.rack.0 {
                    [64, 66].into_iter().for_each(|pedal| part.instrument.control(Control::Controller(pedal, 0)));
                }
            }
        }
    }

    /// How many samples can be made before the song has something to do again: at least one.
    fn until_something(&self) -> u64 {
        let mut until = u64::MAX;
        let mut sooner = |at: u64| {
            if at > self.at {
                until = until.min(at - self.at);
            }
        };
        if let Some(event) = self.song.events.get(self.next) {
            sooner(event.at);
        }
        if let Some((_, to)) = self.loop_at {
            sooner(to);
        }
        sooner(self.song.end);
        for voice in self.voices.iter().filter(|v| v.on && !v.let_go && v.fading.is_none()) {
            if let From::Song { end, .. } = voice.from {
                sooner(end);
            }
        }
        until
    }

    // The notes.

    fn instrument_of(&mut self, voice: Voice) -> Option<&mut Part> {
        let rack = if voice.old_rack { self.old_rack.as_mut()? } else { &mut self.rack };
        rack.0.get_mut(usize::from(voice.part))
    }

    fn let_go(&mut self, i: usize) {
        let voice = self.voices[i];
        if voice.on && !voice.let_go && voice.fading.is_none() {
            self.voices[i].let_go = true;
            if let Some(taper) = &self.taper {
                taper.note(voice.part, voice.key, false);
            }
            if let Some(part) = self.instrument_of(voice) {
                part.instrument.release(i);
            }
        }
    }

    fn let_go_of_song(&mut self) {
        for i in 0..self.voices.len() {
            if !matches!(self.voices[i].from, From::Live(_)) {
                self.let_go(i);
            }
        }
    }

    fn start(&mut self, part: u8, key: u8, velocity: u8, from: From) {
        if usize::from(part) >= self.rack.0.len().min(MAX_PARTS) {
            return;
        }
        // None free means 128 notes were taken away in the last 5 ms: among so many, one more not starting is
        // missed less than a click.
        let Some(i) = self.voices.iter().position(|v| !v.on) else { return };
        if self.sounding() >= VOICES
            && let Some(taken) = self.least_missed()
        {
            self.voices[taken].fading = Some(self.fade);
        }
        self.started += 1;
        self.voices[i] = Voice { on: true, part, key, from, order: self.started, let_go: false, by_pedal: false, fresh: true, tapped: false, fading: None, old_rack: false };
        self.rack.0[usize::from(part)].instrument.start(i, key, velocity);
        if let Some(taper) = &self.taper {
            taper.note(part, key, true);
        }
    }

    /// The quietest note that's been let go, or else the oldest.
    fn least_missed(&self) -> Option<usize> {
        let sounding = || self.voices.iter().enumerate().filter(|(_, v)| v.on && v.fading.is_none());
        let level = |i: usize, v: &Voice| self.rack.0.get(usize::from(v.part)).map_or(0.0, |p| p.instrument.level(i));
        let quietest = sounding().filter(|(_, v)| v.let_go).min_by(|(i, a), (j, b)| level(*i, a).total_cmp(&level(*j, b)).then(a.order.cmp(&b.order)));
        quietest.or_else(|| sounding().min_by_key(|(_, v)| v.order)).map(|(i, _)| i)
    }

    // The sound.

    /// Makes up to `MAX_BLOCK` samples with nothing starting or ending on the way, and says how loud they got.
    fn make(&mut self, left: &mut [f32], right: &mut [f32]) -> f32 {
        let n = left.len();
        left.fill(0.0);
        right.fill(0.0);
        self.sends.clear(n);
        if let Some(taper) = &mut self.taper {
            taper.begin(n);
        }
        let mut used = [false; MAX_PARTS];
        for voice in self.voices.iter().filter(|v| v.on) {
            used[usize::from(voice.part)] = true;
        }
        for (p, used) in used.iter_mut().enumerate() {
            *used |= self.echoing[p] || self.old_fade > 0 && self.old_echoing[p];
        }
        for (p, _) in used.iter().enumerate().filter(|(_, used)| **used) {
            self.bus.0[..n].fill(0.0);
            self.bus.1[..n].fill(0.0);
            self.bus_sends.clear(n);
            for i in 0..self.voices.len() {
                if self.voices[i].on && usize::from(self.voices[i].part) == p {
                    self.add_voice(i, n);
                }
            }
            self.add_echo(p, n);
            if let Some(taper) = &mut self.taper {
                taper.add(p, (&self.bus.0[..n], &self.bus.1[..n]), &self.bus_sends);
            }
            if self.bus_sends.used {
                self.strips[p].send(&self.bus_sends.reverb[..n], &mut self.sends.reverb, self.speed);
                self.strips[p].send(&self.bus_sends.chorus[..n], &mut self.sends.chorus, self.speed);
                self.sends.used = true;
            }
            self.strips[p].mix((&self.bus.0[..n], &self.bus.1[..n]), (&mut *left, &mut *right), self.speed);
        }
        self.old_fade = self.old_fade.saturating_sub(n as u32);
        if self.taper.is_some() {
            let sounding = self.voices.iter().any(|v| v.on) || self.echoing.contains(&true) || self.old_fade > 0;
            if let Some(taper) = &mut self.taper {
                taper.end(n, sounding);
            }
        }
        self.effects.run(&self.sends, left, right);
        self.master.finish(left, right, self.speed)
    }

    /// Adds a part's echoes to its buffer, and fades out those of the instrument it had before.
    fn add_echo(&mut self, p: usize, n: usize) {
        let (left, right) = (&mut self.note.0[..n], &mut self.note.1[..n]);
        if self.old_fade > 0
            && self.old_echoing[p]
            && let Some(part) = self.old_rack.as_mut().and_then(|rack| rack.0.get_mut(p))
        {
            left.fill(0.0);
            right.fill(0.0);
            part.instrument.echo((&self.silence[..n], &self.silence[..n]), left, right);
            for (from, to) in [(&*left, &mut self.bus.0), (&*right, &mut self.bus.1)] {
                for (i, (s, to)) in from.iter().zip(to).enumerate().take(self.old_fade as usize) {
                    *to += usable(*s) * (self.old_fade as usize - 1 - i) as f32 / self.fade as f32;
                }
            }
        }
        let Some(part) = self.rack.0.get_mut(p) else { return };
        left.fill(0.0);
        right.fill(0.0);
        self.echoing[p] = part.instrument.echo((&self.bus.0[..n], &self.bus.1[..n]), left, right);
        if self.echoing[p] {
            self.bus.0.iter_mut().zip(left).for_each(|(to, s)| *to += usable(*s));
            self.bus.1.iter_mut().zip(right).for_each(|(to, s)| *to += usable(*s));
        }
    }

    /// Adds one note's next `n` samples to the part's buffer.
    fn add_voice(&mut self, i: usize, n: usize) {
        let voice = self.voices[i];
        let n = voice.fading.map_or(n, |left| n.min(left as usize));
        let (mut left, mut right) = (std::mem::take(&mut self.note.0), std::mem::take(&mut self.note.1));
        let mut sends = std::mem::take(&mut self.note_sends);
        left[..n].fill(0.0);
        right[..n].fill(0.0);
        sends.clear(n);
        let mut on = self.instrument_of(voice).is_some_and(|part| part.instrument.render_with_sends(i, &mut left[..n], &mut right[..n], &mut sends));
        let whole = self.fade as f32;
        if sends.used {
            let gain = |i: usize| voice.fading.map_or(1.0, |left| (left as usize - 1 - i) as f32 / whole);
            for (from, to) in [(&sends.reverb, &mut self.bus_sends.reverb), (&sends.chorus, &mut self.bus_sends.chorus)] {
                for (i, (s, to)) in from[..n].iter().zip(to).enumerate() {
                    *to += usable(*s) * gain(i);
                }
            }
            self.bus_sends.used = true;
        }
        let mut fading = voice.fading;
        for ((l, r), (out_l, out_r)) in left[..n].iter().zip(&right[..n]).zip(self.bus.0.iter_mut().zip(self.bus.1.iter_mut())) {
            let gain = match &mut fading {
                Some(left) => {
                    *left -= 1;
                    *left as f32 / whole
                }
                None => 1.0,
            };
            *out_l += usable(*l) * gain;
            *out_r += usable(*r) * gain;
        }
        (self.note.0, self.note.1, self.note_sends) = (left, right, sends);
        if on && fading == Some(0) {
            on = false;
            if let Some(part) = self.instrument_of(voice) {
                part.instrument.stop(i);
            }
        }
        self.voices[i].fading = fading;
        self.voices[i].fresh = false;
        self.voices[i].on = on;
    }
}

fn controls(events: &[Event]) -> impl Iterator<Item = (u8, What)> {
    events.iter().filter(|e| matches!(e.what, What::Control(_))).map(|e| (e.part, e.what))
}

/// An instrument gone wrong mustn't spoil the rest: what isn't a number is silence, and nothing's absurdly loud.
fn usable(sample: f32) -> f32 {
    if sample.is_finite() { sample.clamp(-16.0, 16.0) } else { 0.0 }
}
