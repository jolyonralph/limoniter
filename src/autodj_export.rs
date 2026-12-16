//! Auto DJ's export: a playlist mixed exactly as Auto DJ plays it in its mode and written as one file (WAV, FLAC or
//! MP3), with, if asked, a cue sheet beside it giving each track's start in the mix.
//!
//! The mixing is not done here: `theme_audio::render_mix` runs LimAmp's own lane feeder (the same plans, levels,
//! limiter and transitions) as fast as it can go, so what's saved is what's heard, apart from the person's volume and
//! LimAmp's equaliser, which come after the lane. This module analyses the tracks not yet analysed first, keeps the
//! progress and the Cancel, and encodes and writes the file. It runs on its own thread.

use crate::audio_out::{self as ao, Channels, Format};
use crate::autodj::Choice;
use crate::autodj_store::Shelf;
use crate::theme_audio::{Opener, render_mix};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};

/// The rate a mix is made and saved at.
pub const RATE: u32 = crate::music_export::RATE;

/// The longest mix that's made, in seconds: the sound is kept in memory while it's made and encoded.
pub const LONGEST: f64 = 2.0 * 3600.0;

/// The formats a mix is saved as.
pub const FORMATS: [Format; 3] = [Format::Wav, Format::Flac, Format::Mp3];

/// What the person asked for.
#[derive(Clone)]
pub struct Request {
    /// The playlist, in its order.
    pub files: Vec<String>,
    /// Each file's title and artist, for the cue sheet.
    pub names: HashMap<String, (String, String)>,
    pub choice: Choice,
    pub settings: ao::Settings,
    /// Where the mix is written; the cue sheet goes beside it, with `.cue` in place of its ending.
    pub path: PathBuf,
    pub cue: bool,
}

/// What the work is doing now.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Phase {
    #[default]
    Starting,
    /// Analysing track `done` of `of`.
    Analysing { done: usize, of: usize },
    /// Mixing: seconds made of an estimate of how many there'll be.
    Mixing { made: f64, of: f64 },
    Encoding,
    Writing,
}

/// What the work and the window share.
#[derive(Default)]
pub struct Shared {
    pub phase: Mutex<Phase>,
    pub stop: AtomicBool,
}

impl Shared {
    fn say(&self, phase: Phase) {
        *crate::theme_audio::lock(&self.phase) = phase;
    }

    pub fn phase(&self) -> Phase {
        *crate::theme_audio::lock(&self.phase)
    }

    pub fn cancel(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}

/// What came of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Done {
    pub path: PathBuf,
    pub cue: Option<PathBuf>,
    pub seconds: f64,
    pub bytes: usize,
    /// Files that couldn't be opened and were left out.
    pub skipped: Vec<String>,
}

/// What an export ends in: done, or why not. Cancelled is not a failure.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    Done(Done),
    Cancelled,
    Failed(String),
}

/// A running export.
pub struct Job {
    pub shared: Arc<Shared>,
    result: Receiver<Outcome>,
}

impl Job {
    /// The result, once there is one.
    pub fn poll(&self) -> Option<Outcome> {
        self.result.try_recv().ok()
    }
}

/// For a picture: a job that is somewhere in its work, and never ends.
pub fn demo(phase: Phase) -> Job {
    let shared = Arc::new(Shared::default());
    shared.say(phase);
    Job { shared, result: channel().1 }
}

/// Starts an export on a thread of its own. `wake` is called when it has something to show.
pub fn start(request: Request, wake: impl Fn() + Send + 'static) -> Job {
    let shared = Arc::new(Shared::default());
    let (send, result) = channel();
    let work = shared.clone();
    std::thread::spawn(move || {
        let shelf = Shelf::new(crate::autodj_store::folder());
        let outcome = run(&request, &crate::theme_audio::real_opener(), &shelf, &work);
        let _ = send.send(outcome);
        wake();
    });
    Job { shared, result }
}

/// Does the whole export, on the calling thread.
pub fn run(request: &Request, open: &Opener, shelf: &Arc<Shelf>, shared: &Shared) -> Outcome {
    let stop = || shared.stopped();
    // Each track not yet analysed is analysed first, as the mixing only looks at what the shelf holds.
    let mut seen = std::collections::HashSet::new();
    let unique: Vec<&String> = request.files.iter().filter(|f| seen.insert((*f).clone())).collect();
    let mut estimate = 0.0;
    for (done, file) in unique.iter().enumerate() {
        shared.say(Phase::Analysing { done, of: unique.len() });
        if stop() {
            return Outcome::Cancelled;
        }
        if shelf.peek(file).is_none()
            && let Some(a) = shelf.analyse(file, open, RATE, &stop)
        {
            shelf.put(file, a);
        }
        if stop() {
            return Outcome::Cancelled;
        }
    }
    for file in &request.files {
        estimate += shelf.peek(file).map_or(0.0, |a| a.silence.length);
    }
    shared.say(Phase::Mixing { made: 0.0, of: estimate });
    let mut frames: Vec<f32> = Vec::new();
    let mut progress = |made: f64| shared.say(Phase::Mixing { made, of: estimate.max(made) });
    let mixed = render_mix(&request.files, request.choice, open, shelf, RATE, LONGEST, &stop, &mut progress, &mut |chunk| {
        frames.reserve(chunk.len() * 2);
        for f in chunk {
            frames.extend_from_slice(f);
        }
    });
    let Some(mixed) = mixed else { return Outcome::Cancelled };
    if mixed.cut {
        return Outcome::Failed(crate::i18n::tr("That mix is longer than two hours, which is more than can be made in one go. Export part of the playlist, or shorter lists, and join them.").to_string());
    }
    if frames.is_empty() {
        return Outcome::Failed(crate::i18n::tr("There's no sound to save: none of the playlist's tracks could be played.").to_string());
    }
    shared.say(Phase::Encoding);
    if stop() {
        return Outcome::Cancelled;
    }
    let mut settings = request.settings.clone();
    // A mix is stereo at its own rate, as it was made, and left as it is: no levelling, trimming or fading on top.
    settings.rate = f64::from(RATE);
    settings.channels = Channels::Stereo;
    settings.normalise = None;
    settings.trim = false;
    settings.fade = 0.0;
    settings.fix();
    let encoded = match ao::encode(&frames, RATE, &settings) {
        Ok(e) => e,
        Err(why) => return Outcome::Failed(why),
    };
    drop(frames);
    if stop() {
        return Outcome::Cancelled;
    }
    shared.say(Phase::Writing);
    if let Err(e) = std::fs::write(&request.path, &encoded.bytes) {
        return Outcome::Failed(crate::i18n::tf!("Couldn't save {}: {e}", request.path.display()));
    }
    let mut cue = None;
    if request.cue {
        let file = request.path.with_extension("cue");
        let name = request.path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let text = cue_sheet(&name, settings.format, &mixed.starts, &request.names);
        match std::fs::write(&file, text) {
            Ok(()) => cue = Some(file),
            Err(e) => return Outcome::Failed(crate::i18n::tf!("The mix was saved, but its cue sheet couldn't be: {e}")),
        }
    }
    Outcome::Done(Done { path: request.path.clone(), cue, seconds: encoded.seconds, bytes: encoded.bytes.len(), skipped: mixed.skipped })
}

/// A time in a cue sheet: minutes, seconds and 75ths of a second.
pub fn cue_time(seconds: f64) -> String {
    let frames = (seconds.max(0.0) * 75.0).round() as u64;
    format!("{:02}:{:02}:{:02}", frames / 75 / 60, frames / 75 % 60, frames % 75)
}

/// Text in a cue sheet's quotes.
fn quoted(text: &str) -> String {
    text.replace('"', "'").replace(['\n', '\r'], " ")
}

/// The cue sheet for a mix: its file, and each track's title, artist and start.
pub fn cue_sheet(file_name: &str, format: Format, starts: &[(String, f64)], names: &HashMap<String, (String, String)>) -> String {
    let kind = if format == Format::Mp3 { "MP3" } else { "WAVE" };
    let mut out = String::new();
    out.push_str("REM Made by Limoniter's Auto DJ\n");
    out.push_str(&format!("FILE \"{}\" {kind}\n", quoted(file_name)));
    for (i, (file, at)) in starts.iter().enumerate() {
        let (title, artist) = names.get(file).cloned().unwrap_or_else(|| (Path::new(file).file_stem().map_or_else(String::new, |s| s.to_string_lossy().into_owned()), String::new()));
        out.push_str(&format!("  TRACK {:02} AUDIO\n", i + 1));
        out.push_str(&format!("    TITLE \"{}\"\n", quoted(&title)));
        if !artist.is_empty() {
            out.push_str(&format!("    PERFORMER \"{}\"\n", quoted(&artist)));
        }
        out.push_str(&format!("    INDEX 01 {}\n", cue_time(*at)));
    }
    out
}

#[cfg(test)]
#[path = "autodj_export_tests.rs"]
mod tests;
