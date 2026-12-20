//! The tab's end of the sound engine and the MIDI keyboards: had while the tab is the one in front, as the
//! synthesizer's are, so that a key sounds as soon as it's pressed. The song's own playing is music, and gives way to
//! other music; what's played by hand goes along with whatever's heard.

use super::RollTab;
use crate::engine::drums::Drums;
use crate::engine::instrument::Part;
use crate::engine::remote::Remote;
use crate::engine::speakers::Speakers;
use crate::i18n::tr;
use crate::midi_in::{Hold, Inputs, Message, Plan, Playing as Joined};
use crate::midi_learn::{Book, Learner};
use crate::midi_play::studio::{self, Fonts, Seat};
use crate::synth::Held;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// How long a note that's touched on the screen is heard.
const TRIAL_LASTS: Duration = Duration::from_millis(300);
/// The engine should have begun by now, or have come to the end of what little there was.
const BEGUN_BY: Duration = Duration::from_millis(500);

/// The engine, through the speakers or in a test.
enum Way {
    Speakers(Speakers),
    #[cfg(test)]
    Test(Remote),
}

/// What decides the instruments, and so when they have to be made again.
#[derive(Clone, PartialEq)]
struct Rack {
    seats: Vec<Seat>,
    font: Option<PathBuf>,
    /// How many SoundFonts have come since they were first asked for.
    arrived: u64,
}

struct Sound {
    // Before the speakers, so the keyboards leave the engine while it's there to let go of their notes.
    joined: Option<Joined>,
    /// The parts the keyboards' keys and pads play.
    plan: (u8, u8),
    way: Way,
    rack: Rack,
    /// Each part's level and pan, as the engine has been told them, and how loud it all is.
    mix: Vec<(f32, f32)>,
    level: Option<f32>,
    /// The song the engine has, by the count of changes to it.
    version: Option<(u64, super::record::Given)>,
    looping: Option<(u32, u32)>,
}

impl Sound {
    fn remote(&mut self) -> &mut Remote {
        match &mut self.way {
            Way::Speakers(speakers) => &mut speakers.remote,
            #[cfg(test)]
            Way::Test(remote) => remote,
        }
    }

    fn see(&self) -> &Remote {
        match &self.way {
            Way::Speakers(speakers) => &speakers.remote,
            #[cfg(test)]
            Way::Test(remote) => remote,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Going {
    #[default]
    Stopped,
    /// Asked for, and not yet seen to have begun from there.
    Starting(Instant),
    Playing,
}

pub struct Playing {
    /// The tab was drawn in the last frame.
    drawn: bool,
    /// It has asked for the speakers since it came to the front, so it doesn't ask again in every frame.
    asked: bool,
    sound: Option<Sound>,
    pub(super) inputs: Option<Inputs>,
    hold: Option<Hold>,
    /// Only for what the pads have been set up to play, in Settings.
    learner: Learner,
    pub fonts: Fonts,
    /// Why there's no sound.
    pub trouble: Option<String>,
    /// What's to be said of an instrument that can't be had.
    pub missing: Option<String>,
    going: Going,
    /// Where the song was last played from.
    began: u64,
    /// 1 is as it comes.
    pub level: f32,
    /// A note to be heard, once the engine has what it's to be played with: its key and how hard.
    pub wants_trial: Option<(u8, u8)>,
    trial: Option<(u8, u8, Instant)>,
    /// For a picture: no speakers are asked for, and the song is where it's said to be.
    pretend: bool,
}

impl Default for Playing {
    fn default() -> Playing {
        Playing {
            drawn: false,
            asked: false,
            sound: None,
            inputs: None,
            hold: None,
            learner: Learner::new(Book::default(), &[]),
            fonts: Fonts::default(),
            trouble: None,
            missing: None,
            going: Going::Stopped,
            began: 0,
            level: 1.0,
            wants_trial: None,
            trial: None,
            pretend: false,
        }
    }
}

impl Playing {
    /// The notes sounding.
    pub fn voices(&self) -> usize {
        self.sound.as_ref().map_or(0, |s| s.see().voices())
    }

    pub fn inputs(&self) -> Option<&Inputs> {
        self.inputs.as_ref()
    }

    pub(super) fn remote(&mut self) -> Option<&mut Remote> {
        self.sound.as_mut().map(Sound::remote)
    }

    #[cfg(test)]
    pub fn is_holding(&self) -> bool {
        self.hold.is_some()
    }
}

impl RollTab {
    /// At the start of each frame: lets everything go if the tab wasn't drawn in the last.
    pub fn before_frame(&mut self) {
        if !std::mem::take(&mut self.playing.drawn) {
            self.let_go();
        }
    }

    /// Gives up the speakers and the keyboards. The song stops where it is.
    pub fn let_go(&mut self) {
        // What's been played is written while it's still known where the song was.
        self.finish_recording();
        self.place = self.position().round() as u64;
        let playing = &mut self.playing;
        playing.going = Going::Stopped;
        (playing.sound, playing.hold, playing.trial, playing.trouble) = (None, None, None, None);
        (playing.asked, playing.wants_trial) = (false, None);
        self.held.clear();
        self.forget_heard();
    }

    /// Asks for the speakers again.
    pub fn try_again(&mut self) {
        self.playing.asked = false;
    }

    fn rack(&self) -> Rack {
        Rack { seats: self.shown.layout.seats.clone(), font: self.playing.fonts.for_programs(), arrived: self.playing.fonts.arrived }
    }

    /// Each part's level and pan. After the tracks' come the pads', where no track has drums, and the metronome's.
    fn mix(&self) -> Vec<(f32, f32)> {
        let of = |t: &usize| (self.song.tracks[*t].setup.level, self.song.tracks[*t].setup.pan);
        self.shown.layout.tracks.iter().map(of).chain([(1.0, 0.0), (self.record.choices.click, 0.0)]).collect()
    }

    /// The instruments, each at its level.
    fn parts(&mut self) -> Vec<Part> {
        let folder = self.path.as_deref().and_then(std::path::Path::parent).map(std::path::Path::to_path_buf);
        let (mut parts, missing) = studio::parts(&self.shown.layout.seats, &mut self.playing.fonts, folder.as_deref());
        parts.push(Part::new(Drums::new()));
        for (part, (level, pan)) in parts.iter_mut().zip(self.mix()) {
            (part.level, part.pan) = (level, pan);
        }
        self.playing.missing = missing;
        parts
    }

    /// The parts the keyboards play: the chosen track's, and the drums'.
    pub(super) fn plan(&self) -> (u8, u8) {
        let layout = &self.shown.layout;
        let keys = layout.part(&self.song, self.track).unwrap_or(0);
        (keys, if self.is_drums(self.track) { keys } else { layout.drums() })
    }

    fn sound_by(&mut self, way: Way) -> Sound {
        let mut sound = Sound { joined: None, plan: self.plan(), way, rack: self.rack(), mix: self.mix(), level: None, version: None, looping: None };
        if let Some(inputs) = &self.playing.inputs {
            let (keys, drums) = sound.plan;
            sound.joined = Some(inputs.play(sound.remote().lines(), None, Plan::Play { keys, drums }));
        }
        sound
    }

    /// The tab is in front: takes what it needs, and what's arrived since the last frame.
    pub fn in_front(&mut self) {
        self.playing.drawn = true;
        self.take_up_choices();
        if self.playing.hold.is_none() {
            // Settings may have taught it something since.
            let inputs = match &self.playing.inputs {
                Some(inputs) if cfg!(test) || self.playing.pretend => inputs.clone(),
                _ => {
                    let (inputs, book) = crate::midi_keys::own_inputs();
                    self.playing.learner = Learner::new(book, &[]);
                    inputs
                }
            };
            self.playing.learner.touch_routes();
            self.playing.hold = Some(inputs.hold());
            self.playing.inputs = Some(inputs);
        }
        let Some(inputs) = self.playing.inputs.clone() else { return };
        if !std::mem::replace(&mut self.playing.asked, true) && !self.playing.pretend {
            self.playing.trouble = None;
            self.playing.fonts.forget_failures();
            let parts = self.parts();
            match Speakers::open(parts, None) {
                Ok(speakers) => self.playing.sound = Some(self.sound_by(Way::Speakers(speakers))),
                Err(why) => self.playing.trouble = Some(why),
            }
        }
        self.listen();
        // Only what Settings has been told of the keyboards is asked for here: nothing's learned, so nothing's saved.
        let _ = self.playing.learner.settle(&inputs, true);
        if let Some(Sound { way: Way::Speakers(speakers), .. }) = &self.playing.sound {
            speakers.remote.tidy();
            if speakers.blocks.lost() {
                self.let_go();
                (self.playing.drawn, self.playing.asked) = (true, true);
                self.playing.trouble = Some(tr("The sound device stopped.").to_string());
            }
        }
        self.look_at_transport();
        self.send();
    }

    /// A key or pad of a keyboard. The engine's had it already: here it's shown.
    pub(super) fn hear(&mut self, message: Message) {
        let part = self.plan().0;
        match message {
            Message::NoteOn { channel, key, .. } if channel != crate::midi_in::DRUM_CHANNEL => _ = self.held.insert((Held::Midi, part, key)),
            Message::NoteOff { key, .. } => self.held.retain(|(by, _, k)| (*by, *k) != (Held::Midi, key)),
            _ => {}
        }
    }

    /// Tells the engine whatever has changed. An edit is heard from here, at once.
    pub fn send(&mut self) {
        self.look_again();
        self.playing.fonts.look();
        self.look_at_font();
        if self.playing.sound.is_none() {
            self.playing.wants_trial = None;
            return;
        }
        let (rack, plan, mix, version, level) = (self.rack(), self.plan(), self.mix(), (self.version, self.given()), self.playing.level);
        let looping = self.loop_range().map(|(from, to)| (tick(from), tick(to)));
        let new_rack = self.playing.sound.as_ref().is_some_and(|s| s.rack != rack);
        let parts = new_rack.then(|| self.parts());
        let data = self.playing.sound.as_ref().is_some_and(|s| s.version != Some(version)).then(|| self.song_to_hear());
        let inputs = self.playing.inputs.clone();
        let Some(sound) = &mut self.playing.sound else { return };
        // Both are made before either's given, so that the engine has the two together.
        sound.see().set_both(parts, data.as_ref());
        if new_rack {
            (sound.rack, sound.mix) = (rack, mix.clone());
        }
        sound.version = Some(version);
        if sound.mix != mix {
            for (i, (level, pan)) in mix.iter().enumerate() {
                if sound.mix.get(i) != Some(&(*level, *pan)) {
                    sound.remote().level(i as u8, *level);
                    sound.remote().pan(i as u8, *pan);
                }
            }
            sound.mix = mix;
        }
        if sound.level != Some(level) {
            sound.remote().master_level(level);
            sound.level = Some(level);
        }
        if sound.looping != looping {
            sound.remote().set_loop(looping);
            sound.looping = looping;
        }
        if sound.plan != plan {
            // The keyboards leave the one part, which lets go of their notes, and join the other.
            sound.joined = None;
            let lines = sound.see().lines();
            sound.joined = inputs.map(|i| i.play(lines, None, Plan::Play { keys: plan.0, drums: plan.1 }));
            sound.plan = plan;
            self.held.retain(|(by, ..)| *by != Held::Midi);
        }
        if let Some((key, velocity)) = self.playing.wants_trial.take() {
            self.sound(key, velocity);
        }
        if let Some((part, key, at)) = self.playing.trial
            && at.elapsed() >= TRIAL_LASTS
        {
            self.release(Held::Trial, part, key);
            self.playing.trial = None;
        }
    }

    // The song.

    /// What's gone round: what's been marked, or the whole song to the end of its last bar.
    pub fn loop_range(&self) -> Option<(u64, u64)> {
        self.looping.then(|| self.marked.unwrap_or_else(|| (0, self.bars.bar(self.shown.end.saturating_sub(1)).1)))
    }

    pub fn is_looping(&self) -> bool {
        self.looping
    }

    pub fn set_looping(&mut self, on: bool) {
        self.looping = on;
    }

    pub fn is_playing(&self) -> bool {
        self.playing.going != Going::Stopped
    }

    /// Where the song is, in ticks: as it plays, or where it would play from.
    pub fn position(&self) -> f64 {
        match (&self.playing.going, &self.playing.sound) {
            (Going::Playing, Some(sound)) => sound.see().position(),
            _ => self.place as f64,
        }
    }

    pub fn play(&mut self) {
        self.begin(0);
    }

    /// Whether there's anything to play through, once it's been asked for again.
    pub(super) fn can_sound(&mut self) -> bool {
        if self.playing.sound.is_none() && !self.playing.pretend {
            self.try_again();
            self.in_front();
        }
        self.playing.sound.is_some() || self.playing.pretend
    }

    /// Plays from the place, after so many bars of counting in.
    pub(super) fn begin(&mut self, count_in: u8) {
        if self.playing.trouble.is_some() {
            // It may have been plugged in since.
            self.try_again();
            self.in_front();
        }
        self.send();
        let end = self.loop_range().map_or(self.shown.end, |(_, to)| to);
        // A recording may go on past the end.
        if self.place >= end && (self.looping || !self.is_recording()) {
            self.place = self.loop_range().map_or(0, |(from, _)| from);
        }
        self.bring_into_sight(self.place);
        let from = tick(self.place);
        self.listen();
        self.forget_heard();
        if let Some(sound) = &mut self.playing.sound {
            sound.remote().seek(from);
            if count_in == 0 {
                sound.remote().play();
            }
            self.playing.began = self.place;
            self.playing.going = Going::Starting(Instant::now());
        } else if self.playing.pretend {
            self.playing.going = Going::Playing;
        }
        if count_in > 0 {
            self.count_in(count_in);
        }
    }

    pub fn stop(&mut self) {
        self.finish_recording();
        if self.is_playing() {
            self.place = self.position().round() as u64;
            if let Some(sound) = &mut self.playing.sound {
                sound.remote().stop();
            }
            self.playing.going = Going::Stopped;
        }
    }

    pub fn play_or_stop(&mut self) {
        if self.is_playing() { self.stop() } else { self.play() }
    }

    /// Goes to a place in the song, and plays on from there if it's playing.
    pub fn go_to(&mut self, place: u64) {
        self.place = place;
        if self.is_playing()
            && let Some(sound) = &mut self.playing.sound
        {
            sound.remote().seek(tick(place));
            self.playing.going = Going::Starting(Instant::now());
        }
    }

    /// Sees whether the song's begun, or has come to its end, when it goes back to where it was played from.
    fn look_at_transport(&mut self) {
        let Some(sound) = &self.playing.sound else { return };
        let (on, at) = (sound.see().playing(), sound.see().position());
        match self.playing.going {
            Going::Starting(since) => {
                // Until it's there, the place it says is the one it had before.
                let near = at >= self.place as f64 - 1.0 && at < (self.place + self.bars.crotchet * 4) as f64;
                let late = since.elapsed() >= BEGUN_BY;
                if on && (near || late) {
                    self.playing.going = Going::Playing;
                } else if late {
                    self.ended();
                }
            }
            Going::Playing if !on => self.ended(),
            _ => {}
        }
    }

    fn ended(&mut self) {
        self.finish_recording();
        self.playing.going = Going::Stopped;
        self.place = self.playing.began;
    }

    // Notes played by hand.

    /// Plays a note for a moment, as one is touched on the screen.
    pub fn sound(&mut self, key: u8, velocity: u8) {
        if let Some((part, key, _)) = self.playing.trial.take() {
            self.release(Held::Trial, part, key);
        }
        let part = self.plan().0;
        self.press(Held::Trial, key, velocity);
        self.playing.trial = Some((part, key, Instant::now()));
    }

    /// A key of the screen's or the computer's goes down, on the chosen track.
    pub fn press(&mut self, by: Held, key: u8, velocity: u8) {
        let part = self.plan().0;
        if self.held.insert((by, part, key)) {
            self.played_here(by, key, Some(velocity));
            if let Some(sound) = &mut self.playing.sound {
                sound.remote().note_on(part, key, velocity);
            }
        }
    }

    fn release(&mut self, by: Held, part: u8, key: u8) {
        if self.held.remove(&(by, part, key)) {
            self.played_here(by, key, None);
            if let Some(sound) = &mut self.playing.sound {
                sound.remote().note_off(part, key);
            }
        }
    }

    /// Lets go of a key, whichever track it was pressed on.
    pub fn release_key(&mut self, by: Held, key: u8) {
        let parts: Vec<u8> = self.held.iter().filter(|(b, _, k)| (*b, *k) == (by, key)).map(|h| h.1).collect();
        parts.into_iter().for_each(|part| self.release(by, part, key));
    }

    pub fn release_all(&mut self, by: Held) {
        let keys: Vec<(u8, u8)> = self.held.iter().filter(|h| h.0 == by).map(|h| (h.1, h.2)).collect();
        keys.into_iter().for_each(|(part, key)| self.release(by, part, key));
    }

    pub fn held_by(&self, by: Held) -> Option<u8> {
        self.held.iter().find(|h| h.0 == by).map(|h| h.2)
    }

    pub fn is_held(&self, key: u8) -> bool {
        self.held.iter().any(|h| h.2 == key)
    }

    /// The song's own sound is over, but its echoes or a note played by hand may be dying away.
    pub fn is_lively(&self) -> bool {
        self.is_playing() || self.playing.voices() > 0 || self.playing.trial.is_some()
    }

    // For pictures and tests.

    /// One thing a picture's told to show: see `app::roll_host`.
    pub fn picture_step(&mut self, step: &str) {
        let (what, rest) = step.split_once('=').unwrap_or((step, ""));
        let number: usize = rest.parse().unwrap_or(0);
        match what {
            "track" => self.choose_track(number),
            "all" => self.pick_all(),
            "fm" => {
                let i = number.min(crate::fm::sounds::ALL.len() - 1);
                let sound = crate::midi_doc::setup::FmSound { name: crate::fm::sounds::ALL[i].name().to_string(), patch: crate::fm::sounds::patches()[i].clone(), rest: Vec::new() };
                self.set_instrument(self.track, crate::midi_doc::setup::Instrument::Fm(std::sync::Arc::new(sound)));
            }
            "made" => self.set_instrument(self.track, crate::midi_doc::setup::Instrument::Made(number.min(127) as u8)),
            "mix" => self.set_mix(self.track, number as f32 / 100.0, -0.4, false),
            "mute" => self.set_mute(number, true),
            "at" => self.place = number as u64,
            "playing" => self.playing.going = Going::Playing,
            "loop" => {
                self.marked = rest.split_once('-').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)));
                self.looping = true;
            }
            "font" => self.use_font(PathBuf::from(rest)),
            "keep" => self.set_keep(crate::midi_doc::setup::Keep::ALL[number.min(2)]),
            "keeping" => self.picture_of_keeping(),
            "save" => self.said = self.save(std::path::Path::new(rest)).err().map(|why| (why, true)),
            "recording" => self.picture_of_recording(number),
            "menu" => self.ui.open_menu = true,
            "draw" => self.tool = super::Tool::Draw,
            "some" => self.picked = self.song.tracks[self.track].notes.iter().take(number).map(|n| n.id).collect(),
            "add" => self.add_track(rest == "drums"),
            "asks" => self.asks = self.would_lose(std::path::Path::new("song.mid")),
            "trouble" => self.playing.trouble = Some(tr("There are no speakers or headphones to play through.").to_string()),
            _ => {}
        }
    }

    /// No speakers are asked for, and no real keyboards.
    pub fn silent_for_picture(&mut self) {
        let keyboard = crate::midi_in::MadeUp::default();
        keyboard.plug("1", "SMK-25 II");
        self.playing.inputs = Some(Inputs::made_up(&keyboard));
        self.playing.pretend = true;
        // What a picture's told to show is there before its first frame, and isn't to be let go of.
        self.playing.drawn = true;
    }

    #[cfg(test)]
    pub fn engine_for_test(&mut self, inputs: &Inputs) -> crate::engine::player::Engine {
        self.playing.fonts.chosen = || None;
        self.look_again();
        let parts = self.parts();
        let (engine, remote) = crate::engine::remote::engine(parts, 48_000);
        self.playing.inputs = Some(inputs.clone());
        self.playing.sound = Some(self.sound_by(Way::Test(remote)));
        (self.playing.asked, self.playing.drawn) = (true, true);
        self.send();
        engine
    }
}

fn tick(at: u64) -> u32 {
    u32::try_from(at).unwrap_or(u32::MAX)
}
