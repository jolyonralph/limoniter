//! Sound in Play: each `play the sound "..."` (the ready-made rules use it for jumping, collecting, dying...) plays
//! the release's sound effect for that name (a sound effect designer file named in the release), or a simple sound
//! of its own when the release has none; the release's music plays through the chip tracker's player. The mixing is
//! plain code over buffers (so tests can listen to it); the speakers are the same `speaker` the emulators use.

use super::game::{Game, Release};
use crate::chiptrack::ChipSong;
use crate::chiptrack::export::ChipPlayer;
use crate::sfx::{self, Machine, Preset, Shape};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

/// Sounds playing at once; a new one past this takes the oldest's place.
const VOICES: usize = 8;
/// How loud the music is against the effects.
pub const MUSIC_LEVEL: f32 = 0.6;
/// The most sound made at once when the window was slow to come back, in seconds.
const MOST_AT_ONCE: f64 = 0.1;

struct Voice {
    samples: Arc<Vec<f32>>,
    at: usize,
}

pub struct Audio {
    pub muted: bool,
    /// 0 to 1.
    pub volume: f32,
    /// Which release's sounds and music are used (an index into the game's releases).
    pub release: usize,
    rate: u32,
    folder: Option<PathBuf>,
    cache: HashMap<String, Arc<Vec<f32>>>,
    voices: Vec<Voice>,
    music: Option<ChipPlayer>,
    speaker: Option<crate::speaker::Speaker>,
    tried_speaker: bool,
    last_feed: Option<std::time::Instant>,
    /// What went wrong reading a release's sound or music file (shown once each).
    pub notes: Vec<String>,
    /// Sounds started, by name, since the start (what the tests and the screen can show).
    pub started: Vec<String>,
    /// A newer sound outside has the speakers: what this makes is let go of (the game keeps running).
    pub hushed: bool,
}

/// The sound effect designer's machine for a release.
fn machine_of(release: Option<&Release>) -> Machine {
    match release.map(|r| r.machine.as_str()) {
        Some("ZX Spectrum Next") => Machine::Spectrum128,
        _ => Machine::Spectrum48Beeper,
    }
}

/// The shape of the simple sound for a name nothing was set for.
fn default_shape(name: &str) -> Shape {
    let preset = match name {
        "collect" => Preset::Pickup,
        "exit opens" | "extra life" | "win" => Preset::PowerUp,
        "jump" => Preset::Jump,
        "land" => Preset::Blip,
        "die" => Preset::Explosion,
        "hurt" => Preset::Hit,
        _ => Preset::Blip,
    };
    Shape::preset(preset)
}

impl Audio {
    pub fn new() -> Audio {
        let (volume, muted) = remembered();
        Audio { muted, volume, release: 0, rate: 44100, folder: None, cache: HashMap::new(), voices: Vec::new(), music: None, speaker: None, tried_speaker: false, last_feed: None, notes: Vec::new(), started: Vec::new(), hushed: false }
    }

    /// The folder the game is saved in, where the release's files are looked for.
    pub fn set_folder(&mut self, folder: Option<PathBuf>) {
        self.folder = folder;
        self.cache.clear();
    }

    /// Makes sound at another rate (the speakers').
    pub fn set_rate(&mut self, rate: u32) {
        if rate != self.rate {
            self.rate = rate.max(8000);
            self.cache.clear();
            self.voices.clear();
            self.music = None;
        }
    }

    /// Chooses which release's sounds are used (and stops what was playing).
    pub fn choose_release(&mut self, release: usize) {
        if release != self.release {
            self.release = release;
            self.cache.clear();
            self.voices.clear();
            self.music = None;
        }
    }

    pub fn remember(&self) {
        remember(self.volume, self.muted);
    }

    /// The sound for a name: the release's file for it, or the simple one.
    fn samples_for(&mut self, g: &Game, name: &str) -> Arc<Vec<f32>> {
        if let Some(s) = self.cache.get(name) {
            return s.clone();
        }
        let release = g.releases.get(self.release);
        let machine = machine_of(release);
        let file = release.and_then(|r| r.sounds.iter().find(|(event, file)| event.eq_ignore_ascii_case(name) && !file.is_empty()).map(|(_, f)| f.clone()));
        let mut effect = None;
        if let Some(file) = file {
            match self.read_effect(&file, name, machine) {
                Ok(e) => effect = Some(e),
                Err(why) => self.notes.push(why),
            }
        }
        let effect = effect.unwrap_or_else(|| sfx::Effect::from_shape(name, machine, &default_shape(name)));
        let samples = Arc::new(sfx::sound::render(machine, &effect, self.rate));
        self.cache.insert(name.to_string(), samples.clone());
        samples
    }

    /// A sound effect file (the designer's source text): the effect called `name` in it, or its first.
    fn read_effect(&self, file: &str, name: &str, machine: Machine) -> Result<sfx::Effect, String> {
        let Some(folder) = &self.folder else {
            return Err(crate::i18n::tf!("The game isn't saved yet, so the sound file {file} can't be found: a simple sound is used."));
        };
        let text = std::fs::read_to_string(folder.join(file)).map_err(|e| crate::i18n::tf!("The sound file {file} can't be read ({e}): a simple sound is used."))?;
        let bank = sfx::from_source(&text, Machine::Spectrum128).map_err(|e| crate::i18n::tf!("The sound file {file} can't be used ({e}): a simple sound is used."))?;
        let label = sfx::label_of(name);
        let chosen = bank.effects.iter().find(|e| sfx::label_of(&e.name) == label).or(bank.effects.first()).cloned();
        let effect = chosen.ok_or_else(|| crate::i18n::tf!("The sound file {file} has no effects: a simple sound is used."))?;
        // An effect made for another chip is brought over to this release's.
        Ok(effect.for_machine(bank.machine, machine))
    }

    /// Whether the release names a sound file for `name`.
    pub fn has_file(&self, g: &Game, name: &str) -> bool {
        g.releases.get(self.release).is_some_and(|r| r.sounds.iter().any(|(event, file)| event.eq_ignore_ascii_case(name) && !file.is_empty()))
    }

    /// Starts the sound called `name` (nothing when muted).
    pub fn sound(&mut self, g: &Game, name: &str) {
        if self.muted || self.hushed {
            return;
        }
        let samples = self.samples_for(g, name);
        if samples.is_empty() {
            return;
        }
        if self.voices.len() >= VOICES {
            self.voices.remove(0);
        }
        self.voices.push(Voice { samples, at: 0 });
        self.started.push(name.to_string());
        if self.started.len() > 64 {
            self.started.remove(0);
        }
    }

    /// Starts the release's music from its start (or what the music file is, in the game's folder).
    pub fn play_music(&mut self, g: &Game) {
        self.music = None;
        let Some(file) = g.releases.get(self.release).and_then(|r| r.music.clone()).filter(|f| !f.is_empty()) else { return };
        let Some(folder) = self.folder.clone() else {
            self.notes.push(crate::i18n::tf!("The game isn't saved yet, so the music file {file} can't be found."));
            return;
        };
        let song: Result<ChipSong, String> = std::fs::read(folder.join(&file)).map_err(|e| crate::i18n::tf!("The music file {file} can't be read ({e}).")).and_then(|b| crate::chiptrack::file::read(&b).map_err(|e| crate::i18n::tf!("The music file {file} can't be used ({e}).")));
        match song {
            Ok(song) => self.music = Some(ChipPlayer::new(&song, self.rate)),
            Err(why) => self.notes.push(why),
        }
    }

    pub fn music_playing(&self) -> bool {
        self.music.is_some()
    }

    /// A sound that's playing, for tests.
    #[cfg(test)]
    pub fn fake_voice(&mut self) {
        self.voices.push(Voice { samples: Arc::new(vec![0.1; 44_100]), at: 0 });
    }

    /// Whether it's being heard: a sound or the music, not muted, and not let go of for a newer sound.
    pub fn sounding(&self) -> bool {
        !self.muted && !self.hushed && (!self.voices.is_empty() || self.music.is_some())
    }

    /// Lets a newer sound have the speakers (the game keeps running, silently), or takes them up again.
    pub fn hush(&mut self, on: bool) {
        self.hushed = on;
        if on {
            self.voices.clear();
            if let Some(s) = &self.speaker {
                s.clear();
            }
        }
    }

    /// Fills `out` (stereo, interleaved) with the next of the sound: the voices and the music, at the volume.
    pub fn render(&mut self, out: &mut [f32]) {
        out.fill(0.0);
        if let Some(m) = &mut self.music {
            m.render(out);
            // The music goes on while muted, so it is where it should be when the sound comes back.
            for v in out.iter_mut() {
                *v *= MUSIC_LEVEL;
            }
        }
        if self.muted {
            out.fill(0.0);
            self.voices.clear();
            return;
        }
        for voice in &mut self.voices {
            for frame in out.as_chunks_mut::<2>().0 {
                let Some(s) = voice.samples.get(voice.at) else { break };
                voice.at += 1;
                frame[0] += s;
                frame[1] += s;
            }
        }
        self.voices.retain(|v| v.at < v.samples.len());
        let volume = self.volume.clamp(0.0, 1.0);
        for v in out.iter_mut() {
            *v = (*v * volume).clamp(-1.0, 1.0);
        }
    }

    /// Sends the sound made since the last call to the speakers (the same way the emulators do); nothing when there
    /// is no sound device. Called each time the window draws Play.
    pub fn feed(&mut self, paused: bool) {
        if !self.tried_speaker {
            self.tried_speaker = true;
            self.speaker = crate::speaker::Speaker::open();
            if let Some(s) = &self.speaker {
                let rate = s.rate;
                self.set_rate(rate);
            }
        }
        let now = std::time::Instant::now();
        let since = self.last_feed.replace(now).map_or(0.0, |t| now.duration_since(t).as_secs_f64());
        if self.speaker.is_none() {
            return;
        }
        if paused || self.hushed {
            if let Some(s) = &self.speaker {
                s.clear();
            }
            return;
        }
        let frames = (since.min(MOST_AT_ONCE) * f64::from(self.rate)) as usize;
        let mut block = vec![0.0f32; frames * 2];
        self.render(&mut block);
        if let Some(s) = &self.speaker {
            for f in block.as_chunks::<2>().0 {
                s.push(f[0], f[1]);
            }
        }
    }
}

impl Default for Audio {
    fn default() -> Audio {
        Audio::new()
    }
}

fn side_file() -> Option<PathBuf> {
    if cfg!(test) { None } else { crate::settings::data_folder().map(|d| d.join("gamekit-play.txt")) }
}

/// The volume and mute kept from last time.
fn remembered() -> (f32, bool) {
    let text = side_file().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    let mut volume = 0.7;
    let mut muted = false;
    for line in text.lines() {
        match line.split_once('=') {
            Some(("volume", v)) => volume = v.trim().parse::<f32>().unwrap_or(0.7).clamp(0.0, 1.0),
            Some(("muted", v)) => muted = v.trim() == "1",
            _ => {}
        }
    }
    (volume, muted)
}

fn remember(volume: f32, muted: bool) {
    if let Some(path) = side_file() {
        if let Some(folder) = path.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        let _ = std::fs::write(path, format!("volume={volume:.2}\nmuted={}\n", u8::from(muted)));
    }
}
