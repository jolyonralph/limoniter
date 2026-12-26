//! The DJ routing chosen, kept in a file of its own beside the settings (so an older Limoniter, rewriting the
//! settings, never loses it), and the live controls the mixing thread reads without waiting: the CUE buttons, the
//! headphones' volume and blend, split cue, and the master and booth levels.

use super::routing::{self, Preset, Routing};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

/// A level kept as an f32's bits, read and written without a lock.
pub struct Level(AtomicU32);

impl Level {
    pub fn new(v: f32) -> Level {
        Level(AtomicU32::new(v.to_bits()))
    }

    pub fn get(&self) -> f32 {
        f32::from_bits(self.0.load(Ordering::Relaxed))
    }

    pub fn set(&self, v: f32) {
        self.0.store(v.to_bits(), Ordering::Relaxed);
    }
}

/// What the DJ moves while the music plays.
pub struct Controls {
    cue: [AtomicBool; super::Strip::COUNT],
    master: Level,
    booth: Level,
    headphones: Level,
    /// 0 is the cue alone in the headphones, 1 is Master alone.
    blend: Level,
    pub split: AtomicBool,
    /// A bit for each output sounding its test tone.
    pub tones: AtomicU32,
    /// Bumped whenever something here changes, so the file is written.
    pub changes: AtomicU64,
}

impl Default for Controls {
    fn default() -> Self {
        Controls { cue: std::array::from_fn(|_| AtomicBool::new(false)), master: Level::new(1.0), booth: Level::new(1.0), headphones: Level::new(0.8), blend: Level::new(0.0), split: AtomicBool::new(false), tones: AtomicU32::new(0), changes: AtomicU64::new(0) }
    }
}

impl Controls {
    fn changed(&self) {
        self.changes.fetch_add(1, Ordering::Relaxed);
    }

    pub fn cued(&self, strip: super::Strip) -> bool {
        self.cue[strip.index()].load(Ordering::Relaxed)
    }

    /// Several strips can be cued at once.
    pub fn set_cue(&self, strip: super::Strip, on: bool) {
        self.cue[strip.index()].store(on, Ordering::Relaxed);
    }

    pub fn master(&self) -> f32 {
        self.master.get()
    }

    pub fn booth(&self) -> f32 {
        self.booth.get()
    }

    pub fn headphones(&self) -> f32 {
        self.headphones.get()
    }

    pub fn blend(&self) -> f32 {
        self.blend.get()
    }

    pub fn set_master(&self, v: f32) {
        self.master.set(v.clamp(0.0, 1.0));
        self.changed();
    }

    pub fn set_booth(&self, v: f32) {
        self.booth.set(v.clamp(0.0, 1.0));
        self.changed();
    }

    pub fn set_headphones(&self, v: f32) {
        self.headphones.set(v.clamp(0.0, 1.0));
        self.changed();
    }

    pub fn set_blend(&self, v: f32) {
        self.blend.set(v.clamp(0.0, 1.0));
        self.changed();
    }

    pub fn set_split(&self, on: bool) {
        self.split.store(on, Ordering::Relaxed);
        self.changed();
    }

    pub fn tone(&self, output: super::Output) -> bool {
        self.tones.load(Ordering::Relaxed) & (1 << output.index()) != 0
    }

    pub fn set_tone(&self, output: super::Output, on: bool) {
        let bit = 1 << output.index();
        if on {
            self.tones.fetch_or(bit, Ordering::Relaxed);
        } else {
            self.tones.fetch_and(!bit, Ordering::Relaxed);
        }
    }
}

/// The controls LimAmp's buttons and the Settings page move.
pub fn controls() -> Arc<Controls> {
    static CONTROLS: OnceLock<Arc<Controls>> = OnceLock::new();
    CONTROLS.get_or_init(|| Arc::new(Controls::default())).clone()
}

/// The routing chosen, and how big the devices' queues are.
#[derive(Clone, Debug, PartialEq)]
pub struct Setup {
    pub preset: Preset,
    pub routing: Routing,
    /// How much sound is kept queued for each device, in milliseconds: more is safer, less is quicker to the ear.
    pub buffer_ms: u32,
}

impl Default for Setup {
    fn default() -> Self {
        Setup { preset: Preset::Standard, routing: Routing::default(), buffer_ms: 40 }
    }
}

pub const BUFFER_CHOICES: [u32; 6] = [10, 20, 40, 80, 120, 200];

impl Setup {
    /// A DJ routing is in use (anything but ordinary playback).
    pub fn live(&self) -> bool {
        !self.routing.is_standard()
    }

    pub fn write(&self, controls: &Controls) -> String {
        let mut out = format!("# Limoniter's DJ routing\npreset {}\nbuffer {}\n", self.preset.key(), self.buffer_ms);
        out.push_str(&format!("levels {} {} {} {} {}\n", controls.master(), controls.booth(), controls.headphones(), controls.blend(), if controls.split.load(Ordering::Relaxed) { "split" } else { "blend" }));
        out.push_str(&routing::write(&self.routing));
        out
    }

    pub fn read(text: &str, controls: &Controls) -> Setup {
        let mut setup = Setup::default();
        for line in text.lines() {
            let mut words = line.split_whitespace();
            match words.next() {
                Some("preset") => setup.preset = words.next().and_then(Preset::from_key).unwrap_or(Preset::Custom),
                Some("buffer") => setup.buffer_ms = words.next().and_then(|w| w.parse().ok()).unwrap_or(40).clamp(5, 500),
                Some("levels") => {
                    let v: Vec<f32> = words.clone().take(4).filter_map(|w| w.parse().ok()).collect();
                    if v.len() == 4 {
                        controls.set_master(v[0]);
                        controls.set_booth(v[1]);
                        controls.set_headphones(v[2]);
                        controls.set_blend(v[3]);
                    }
                    controls.set_split(words.nth(4) == Some("split"));
                }
                Some("route" | "fallback") => routing::read_line(&mut setup.routing, line),
                _ => {}
            }
        }
        setup
    }
}

/// The setup in use, and a count bumped each time it changes (the engine follows it then).
struct Shared {
    setup: Setup,
    generation: u64,
    loaded: bool,
}

fn shared() -> &'static Mutex<Shared> {
    static SHARED: OnceLock<Mutex<Shared>> = OnceLock::new();
    SHARED.get_or_init(|| Mutex::new(Shared { setup: Setup::default(), generation: 0, loaded: false }))
}

fn file() -> Option<std::path::PathBuf> {
    if cfg!(test) {
        return None;
    }
    crate::app::settings_folder().map(|d| d.join("dj-routing.txt"))
}

/// The setup chosen, read from its file the first time.
pub fn current() -> (Setup, u64) {
    let mut s = crate::theme_audio::lock(shared());
    if !s.loaded {
        s.loaded = true;
        if let Some(text) = file().and_then(|f| std::fs::read_to_string(f).ok()) {
            s.setup = Setup::read(&text, &controls());
        }
    }
    (s.setup.clone(), s.generation)
}

/// Chooses a setup: kept, written to its file, and followed by the engine.
pub fn choose(setup: Setup) {
    let mut s = crate::theme_audio::lock(shared());
    s.loaded = true;
    if s.setup != setup {
        s.setup = setup;
        s.generation += 1;
    }
    let text = s.setup.write(&controls());
    drop(s);
    save(&text);
}

/// Has the engine look again for the devices it lost (it's told the routing again, which opens what's back).
pub fn retry() {
    crate::theme_audio::lock(shared()).generation += 1;
}

/// Writes the file again (after a level is moved).
pub fn save_levels() {
    let (setup, _) = current();
    save(&setup.write(&controls()));
}

fn save(text: &str) {
    if let Some(f) = file() {
        if let Some(dir) = f.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(f, text);
    }
}
