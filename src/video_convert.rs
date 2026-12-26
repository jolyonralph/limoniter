//! Videos turned from MP4 to WebM and back through the person's own FFmpeg (`ffmpeg`): what's to be done is planned
//! from what the video is made of, what was asked for and what this FFmpeg can make; then done one file after another
//! on a thread, under a name nobody has, beside the original.
//!
//! An MP4 is made of H.264 and AAC, which play everywhere, and a WebM of VP9 (or AV1) and Opus. A picture or sound that's
//! already one of those goes over as it is, with nothing lost. What's made is written beside its place, its length is
//! checked, and only then does it get its name; one that's cancelled or fails leaves nothing behind.

use crate::ffmpeg::{self, Abilities, Info, Tools};
use crate::i18n::{tf, tr};
use crate::video_play::{Guard, listen};
use std::ffi::OsString;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum To {
    WebM,
    Mp4,
}

impl To {
    pub fn name(self) -> &'static str {
        match self {
            To::WebM => "WebM",
            To::Mp4 => "MP4",
        }
    }

    pub fn ending(self) -> &'static str {
        match self {
            To::WebM => "webm",
            To::Mp4 => "mp4",
        }
    }

    /// What a video can be turned into at one press: the other kind, or either for one that's neither.
    pub fn others(path: &Path) -> &'static [To] {
        let is = |e: &str| path.extension().is_some_and(|x| x.eq_ignore_ascii_case(e));
        if is("webm") {
            &[To::Mp4]
        } else if is("mp4") || is("m4v") {
            &[To::WebM]
        } else {
            &[To::Mp4, To::WebM]
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quality {
    Small,
    Good,
    Best,
}

impl Quality {
    pub const ALL: [Quality; 3] = [Quality::Small, Quality::Good, Quality::Best];

    pub fn label(self) -> &'static str {
        match self {
            Quality::Small => "Small file",
            Quality::Good => "Good",
            Quality::Best => "Best",
        }
    }

    pub fn note(self) -> &'static str {
        match self {
            Quality::Small => "Softer where much is moving, for sending",
            Quality::Good => "Hard to tell from the original",
            Quality::Best => "As near to the original as makes sense: larger, and slower to make",
        }
    }

    /// One of three, by this.
    fn of<T: Copy>(self, three: [T; 3]) -> T {
        three[self as usize]
    }
}

/// The short sides a video can be brought down to.
pub const SIDES: [usize; 4] = [2160, 1080, 720, 480];

#[derive(Clone, Debug, PartialEq)]
pub struct Choices {
    pub to: To,
    /// AV1 for a WebM's picture, in place of VP9.
    pub av1: bool,
    pub quality: Quality,
    /// The most its short side may be; None leaves its size alone.
    pub side: Option<usize>,
    /// The part kept, in seconds; None is the start or the end.
    pub start: Option<f64>,
    pub end: Option<f64>,
    pub sound: bool,
    /// Where results go; None is beside each original.
    pub folder: Option<PathBuf>,
}

impl Choices {
    pub fn quick(to: To) -> Choices {
        Choices { to, av1: false, quality: Quality::Good, side: None, start: None, end: None, sound: true, folder: None }
    }
}

/// What becomes of the picture, or the sound.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Track {
    /// Taken over as it is.
    Copied,
    /// Made again, as this.
    Made(&'static str),
    None,
}

#[derive(Debug)]
pub struct Plan {
    /// All but the file it's written to.
    pub args: Vec<OsString>,
    /// How long the result is to be.
    pub seconds: f64,
    pub picture: Track,
    pub sound: Track,
    /// What the person should know of it.
    pub notes: Vec<String>,
}

/// The encoder to use of these, the first this FFmpeg has.
fn encoder(abilities: &Abilities, of: &[&'static str], what: &str) -> Result<&'static str, String> {
    of.iter().copied().find(|e| abilities.encoders.contains(*e)).ok_or_else(|| tf!("This FFmpeg can't make {what}. A full build of it can."))
}

/// The size a picture is brought to: square pixels, its short side no more than asked, and both sides even, as H.264
/// needs. None when it's that already.
fn new_size(picture: &ffmpeg::Picture, side: Option<usize>) -> Option<(usize, usize)> {
    let (w, h) = picture.shown_size();
    let scale = side.map_or(1.0, |most| most as f64 / w.min(h) as f64).min(1.0);
    let even = |v: usize| (((v as f64 * scale) / 2.0).round() as usize * 2).max(2);
    let to = (even(w), even(h));
    (to != (w, h) || picture.pixel.0 != picture.pixel.1).then_some(to)
}

/// `held` is how long the picture at the start had been on the screen.
pub fn plan(path: &Path, info: &Info, choices: &Choices, abilities: &Abilities, may_copy: bool, held: f64) -> Result<Plan, String> {
    let start = choices.start.unwrap_or(0.0).max(0.0);
    let whole = if choices.sound || info.sound.is_none() { info.seconds } else { info.picture.as_ref().and_then(|p| p.seconds).unwrap_or(info.seconds) };
    let end = choices.end.unwrap_or(f64::INFINITY).min(whole);
    if end - start < 0.01 {
        return Err(tf!("The part to keep ends before it starts, or starts after the end: the video is {} long.", ffmpeg::time_text(whole)));
    }
    // A start in a long still part is begun early, at the frame it shows, which then is put at the start.
    let usual = info.picture.as_ref().map_or(0.0, |p| 1.5 / p.rate.max(1.0));
    let lead = if held > usual { (held + 0.002).min(start) } else { 0.0 };
    let mut notes = Vec::new();
    let mut input: Vec<OsString> = ["-loglevel", "level+error", "-progress", "pipe:1", "-nostats", "-y"].map(OsString::from).to_vec();
    let mut output: Vec<OsString> = Vec::new();
    let say = |out: &mut Vec<OsString>, words: &[&str]| out.extend(words.iter().map(OsString::from));

    let mut picture = Track::None;
    if let Some(p) = &info.picture {
        say(&mut output, &["-map", &format!("0:{}", p.index)]);
        let size = new_size(p, choices.side);
        // A start can't be cut into a copied picture: it can only begin at one of its key frames.
        let fits = match choices.to {
            To::Mp4 => p.codec == "h264" && ["yuv420p", "yuvj420p"].contains(&p.format.as_str()),
            // WebM has no way to say a picture is turned that every player knows.
            To::WebM => ["vp8", "vp9", "av1"].contains(&p.codec.as_str()) && p.rotation == 0 && (!choices.av1 || p.codec == "av1"),
        };
        let smaller = choices.side.is_some_and(|most| p.shown_size().0.min(p.shown_size().1) > most);
        if may_copy && fits && start == 0.0 && !smaller {
            say(&mut output, &["-c:v", "copy"]);
            picture = Track::Copied;
        } else {
            let (name, seen_through) = picture_encoder(&mut output, p, size.unwrap_or_else(|| p.shown_size()), choices, abilities)?;
            if lead > 0.0 && name == "H.264" && !abilities.fps_mode {
                // FFmpeg 4.2 writes the length wrong when the first frame is a long one and others are stored out of order.
                say(&mut output, &["-bf", "0"]);
            }
            input.extend(ffmpeg::decoder_for(p, abilities));
            let mut filters = ffmpeg::picture_filters(p, size, "lanczos");
            if lead > 0.0 {
                filters.insert(0, format!("setpts='max(PTS-{lead:.6}/TB,0)'"));
            }
            if p.hdr.is_some() {
                filters.push("scale=out_color_matrix=bt709:out_range=tv".into());
                notes.push(tr("Its HDR is brought to ordinary brightness, to be seen on any screen.").to_string());
            }
            if p.see_through && !seen_through {
                // Put on black, frame by frame, or what's hidden in the see-through parts would show.
                filters.push("split[over][under];[under]drawbox=t=fill:c=black:replace=1[black];[black][over]overlay=format=auto".into());
                notes.push(tf!("{name} has no see-through parts, so they're black."));
            }
            filters.push(format!("format={}", if p.see_through && seen_through { "yuva420p" } else { "yuv420p" }));
            if p.hdr.is_some() {
                filters.push("setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709:range=tv".into());
            }
            say(&mut output, &["-vf", &filters.join(",")]);
            output.extend(abilities.own_times("vfr"));
            picture = Track::Made(name);
        }
    }
    let mut sound = Track::None;
    if let (Some(s), true) = (&info.sound, choices.sound) {
        say(&mut output, &["-map", &format!("0:{}", s.index)]);
        let fits = match choices.to {
            To::Mp4 => ["aac", "mp3"].contains(&s.codec.as_str()),
            To::WebM => ["opus", "vorbis"].contains(&s.codec.as_str()),
        };
        if may_copy && fits && start == 0.0 {
            say(&mut output, &["-c:a", "copy"]);
            sound = Track::Copied;
        } else {
            let (codec, name, rate) = match choices.to {
                To::Mp4 => (encoder(abilities, &["aac"], "AAC")?, "AAC", choices.quality.of(["128k", "160k", "256k"])),
                To::WebM => match encoder(abilities, &["libopus", "libvorbis"], "Opus")? {
                    "libopus" => ("libopus", "Opus", choices.quality.of(["96k", "128k", "192k"])),
                    other => (other, "Vorbis", choices.quality.of(["112k", "160k", "224k"])),
                },
            };
            say(&mut output, &["-c:a", codec, "-b:a", rate]);
            if lead > 0.0 {
                say(&mut output, &["-af", &format!("atrim=start={lead:.6},asetpts=PTS-{lead:.6}/TB")]);
            }
            if s.channels > 2 {
                say(&mut output, &["-ac", "2"]);
                notes.push(tf!("Its {} channels of sound are mixed to stereo.", s.channels));
            }
            sound = Track::Made(name);
        }
    }
    if picture == Track::None && sound == Track::None {
        return Err(tr("There'd be nothing left: it has no picture, and the sound is left out.").to_string());
    }
    if start > 0.0 {
        say(&mut input, &["-ss", &ffmpeg::seconds(start - lead)]);
    }
    if choices.end.is_some() {
        say(&mut input, &["-t", &ffmpeg::seconds(end - start + lead)]);
    }
    input.extend(ffmpeg::input(path));
    say(&mut output, &["-sn", "-dn", "-max_muxing_queue_size", "4096"]);
    match choices.to {
        // Its table of contents first, so it starts playing before it has all come down a line.
        To::Mp4 => say(&mut output, &["-movflags", "+faststart", "-f", "mp4"]),
        To::WebM => say(&mut output, &["-f", "webm"]),
    }
    input.extend(output);
    Ok(Plan { args: input, seconds: end - start, picture, sound, notes })
}

/// Chooses how the picture is made. Returns what it's called, and whether it keeps what's see-through.
fn picture_encoder(out: &mut Vec<OsString>, p: &ffmpeg::Picture, (w, h): (usize, usize), choices: &Choices, abilities: &Abilities) -> Result<(&'static str, bool), String> {
    let q = choices.quality;
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get().min(16)).to_string();
    // For those that only take a rate: so many bits a pixel.
    let bits = ((w * h) as f64 * p.rate.min(60.0) * q.of([0.06, 0.1, 0.2])).clamp(200e3, 80e6) as u64;
    let bits = bits.to_string();
    let (args, name, clear): (Vec<&str>, _, _) = match (choices.to, choices.av1) {
        (To::Mp4, _) => {
            let own: &[&'static str] = if cfg!(windows) {
                &["libx264", "libopenh264", "h264_mf"]
            } else if cfg!(target_os = "macos") {
                &["libx264", "h264_videotoolbox", "libopenh264"]
            } else {
                &["libx264", "libopenh264"]
            };
            let args = match encoder(abilities, own, "H.264")? {
                "libx264" => vec!["-c:v", "libx264", "-preset", q.of(["medium", "fast", "slow"]), "-crf", q.of(["28", "22", "17"])],
                other => vec!["-c:v", other, "-b:v", &bits],
            };
            (args, "H.264", false)
        }
        (To::WebM, true) => {
            let args = match encoder(abilities, &["libsvtav1", "libaom-av1", "librav1e"], "AV1")? {
                // Before 5.1 it only took a fixed quantiser.
                "libsvtav1" => vec!["-c:v", "libsvtav1", "-preset", q.of(["8", "8", "6"]), if abilities.fps_mode { "-crf" } else { "-qp" }, q.of(["45", "35", "25"])],
                "libaom-av1" => vec!["-c:v", "libaom-av1", "-crf", q.of(["42", "32", "23"]), "-b:v", "0", "-cpu-used", q.of(["6", "6", "4"]), "-row-mt", "1", "-tiles", "2x2", "-threads", &threads],
                other => vec!["-c:v", other, "-qp", q.of(["130", "95", "60"]), "-speed", q.of(["8", "8", "6"])],
            };
            (args, "AV1", false)
        }
        (To::WebM, false) => {
            encoder(abilities, &["libvpx-vp9"], "VP9")?;
            let mut args = vec!["-c:v", "libvpx-vp9", "-crf", q.of(["40", "32", "22"]), "-b:v", "0", "-deadline", "good", "-cpu-used", q.of(["5", "4", "2"]), "-row-mt", "1", "-tile-columns", "2", "-threads", &threads];
            if p.see_through {
                args.extend(["-auto-alt-ref", "0"]);
            }
            (args, "VP9", true)
        }
    };
    out.extend(args.into_iter().map(OsString::from));
    Ok((name, clear))
}

/// A name nobody has, from the original's: "clip.webm", or "clip-2.webm" when there is one.
pub fn free_name(folder: &Path, stem: &str, ending: &str) -> PathBuf {
    let mut path = folder.join(format!("{stem}.{ending}"));
    let mut n = 2;
    while path.symlink_metadata().is_ok() {
        path = folder.join(format!("{stem}-{n}.{ending}"));
        n += 1;
    }
    path
}

/// A file still being written, taken away again unless it's kept.
struct Part(PathBuf);

impl Part {
    /// Beside where the result goes, under a name nobody has.
    fn new(folder: &Path, stem: &str) -> Result<Part, String> {
        for n in 0..1000 {
            let path = folder.join(format!("{stem}.converting-{n}.part"));
            match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(_) => return Ok(Part(path)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(tf!("Nothing can be written in {} ({e}). Choose another folder for the results.", folder.display())),
            }
        }
        Err(tf!("Nothing can be written in {}.", folder.display()))
    }

    /// Gives it its own name, one that's still free.
    fn keep(self, stem: &str, ending: &str) -> Result<PathBuf, String> {
        let folder = self.0.parent().unwrap_or(Path::new(".")).to_path_buf();
        loop {
            let path = free_name(&folder, stem, ending);
            // Taken first, so that a file made by someone else at this moment isn't written over.
            match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.to_string()),
            }
            return match std::fs::rename(&self.0, &path) {
                Ok(()) => Ok(path),
                Err(e) => {
                    let _ = std::fs::remove_file(&path);
                    Err(e.to_string())
                }
            };
        }
    }
}

impl Drop for Part {
    fn drop(&mut self) {
        // Once it has its own name there's nothing here to take away.
        let _ = std::fs::remove_file(&self.0);
    }
}

#[derive(Clone, Debug)]
pub struct Made {
    pub path: PathBuf,
    pub bytes: u64,
    /// What was done, in words.
    pub words: String,
}

#[derive(Debug, PartialEq)]
pub enum Not {
    Cancelled,
    Failed(String),
}

/// Runs one, telling how far it is in seconds of the result.
fn run(tools: &Tools, plan: &Plan, source: &Path, info: &Info, to: &Path, guard: &Guard, tell: &dyn Fn(f64)) -> Result<(), Not> {
    let mut command = ffmpeg::command(tools);
    command.args(&plan.args).arg(ffmpeg::file_argument(to));
    if let Some(hdr) = info.picture.as_ref().and_then(|p| p.hdr).filter(|_| matches!(plan.picture, Track::Made(_))) {
        command.current_dir(ffmpeg::hdr_table(hdr).map_err(Not::Failed)?.0);
    }
    let Some((out, said)) = guard.start(&mut command).map_err(Not::Failed)? else { return Err(Not::Cancelled) };
    let listener = listen(said, std::sync::mpsc::channel().0);
    for line in BufReader::new(out).lines().map_while(Result::ok) {
        if let Some(at) = ffmpeg::progress_seconds(&line) {
            tell(at);
        }
    }
    let trouble = listener.join().unwrap_or_default();
    let well = guard.wait();
    if guard.stopped() {
        return Err(Not::Cancelled);
    }
    if well { Ok(()) } else { Err(Not::Failed(ffmpeg::why(&trouble, source))) }
}

/// Whether what was made is all there.
fn check(tools: &Tools, plan: &Plan, made: &Path, rate: f64) -> Result<(), String> {
    let info = ffmpeg::probe(tools, made).map_err(|why| tf!("What was made can't be read, so it wasn't kept. {why}"))?;
    if (plan.picture != Track::None && info.picture.is_none()) || (plan.sound != Track::None && info.sound.is_none()) {
        return Err(tr("The picture or the sound was lost on the way, so it wasn't kept.").to_string());
    }
    // The last frame or two can be counted differently, and sound comes in small blocks.
    let off = (info.seconds - plan.seconds).abs();
    if off > 0.5 + 2.0 / rate + plan.seconds * 0.005 {
        return Err(tf!("What was made is {} long and not {}, so it wasn't kept.", ffmpeg::time_text(info.seconds), ffmpeg::time_text(plan.seconds)));
    }
    Ok(())
}

/// Converts one file, and gives the new one once it's whole.
pub fn convert(tools: &Tools, source: &Path, choices: &Choices, guard: &Guard, tell: &dyn Fn(f64)) -> Result<Made, Not> {
    let info = ffmpeg::probe(tools, source).map_err(Not::Failed)?;
    let abilities = ffmpeg::abilities(tools);
    let folder = choices.folder.clone().or_else(|| source.parent().map(Path::to_path_buf)).unwrap_or_default();
    let stem = source.file_stem().map_or_else(|| "video".into(), |s| s.to_string_lossy().into_owned());
    let rate = info.picture.as_ref().map_or(25.0, |p| p.rate);
    let held = choices.start.filter(|s| *s > 0.0).map_or(0.0, |s| ffmpeg::held(tools, source, &info, s));
    let mut may_copy = true;
    loop {
        let plan = plan(source, &info, choices, &abilities, may_copy, held).map_err(Not::Failed)?;
        let part = Part::new(&folder, &stem).map_err(Not::Failed)?;
        let done = run(tools, &plan, source, &info, &part.0, guard, &|at| tell((at / plan.seconds).clamp(0.0, 1.0)));
        match done.and_then(|()| check(tools, &plan, &part.0, rate).map_err(Not::Failed)) {
            Ok(()) => {}
            // Some files say they're made of one thing and won't go over as they are: then it's made again.
            Err(Not::Failed(_)) if may_copy && (plan.picture == Track::Copied || plan.sound == Track::Copied) => {
                may_copy = false;
                continue;
            }
            Err(not) => return Err(not),
        }
        if guard.stopped() {
            return Err(Not::Cancelled);
        }
        // A short one can end before FFmpeg has said how far it was.
        tell(1.0);
        let path = part.keep(&stem, choices.to.ending()).map_err(Not::Failed)?;
        let bytes = std::fs::metadata(&path).map_or(0, |m| m.len());
        return Ok(Made { path, bytes, words: words(&plan) });
    }
}

/// What was done, in words.
fn words(plan: &Plan) -> String {
    let track = |track: &Track, copied: &'static str, made: fn(&str) -> String| match track {
        Track::Copied => Some(tr(copied).to_string()),
        Track::Made(name) => Some(made(name)),
        Track::None => None,
    };
    let only_copied = [&plan.picture, &plan.sound].iter().all(|t| !matches!(t, Track::Made(_)));
    let mut all = if only_copied {
        vec![tr("Copied as it was into the new kind of file, so nothing was lost.").to_string()]
    } else {
        [
            track(&plan.picture, "The picture was copied as it was, so it lost nothing.", |name| tf!("The picture was made again as {name}.")),
            track(&plan.sound, "The sound was copied as it was, so it lost nothing.", |name| tf!("The sound was made again as {name}.")),
        ]
        .into_iter()
        .flatten()
        .collect()
    };
    all.extend(plan.notes.iter().cloned());
    all.join(" ")
}

// Several, one after another.

#[derive(Clone, Debug)]
pub enum State {
    Waiting,
    /// How far it is, 0 to 1, and how many seconds are left once that can be told.
    Working(f64, Option<f64>),
    Done(Made),
    Failed(String),
    Cancelled,
}

pub struct Job {
    pub source: PathBuf,
    /// How big the original is.
    pub bytes: u64,
    pub choices: Choices,
    state: Mutex<State>,
    guard: Arc<Guard>,
}

impl Job {
    pub fn state(&self) -> State {
        lock(&self.state).clone()
    }

    pub fn unfinished(&self) -> bool {
        matches!(*lock(&self.state), State::Waiting | State::Working(..))
    }

    pub fn cancel(&self) {
        self.guard.end();
        let mut state = lock(&self.state);
        if matches!(*state, State::Waiting) {
            *state = State::Cancelled;
        }
    }
}

/// The conversions asked for. One is done at a time, as each uses the whole processor.
#[derive(Default)]
pub struct Queue {
    jobs: Arc<Mutex<Vec<Arc<Job>>>>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl Queue {
    pub fn add(&mut self, tools: &Tools, source: &Path, choices: &Choices, wake: &eframe::egui::Context) {
        let bytes = std::fs::metadata(source).map_or(0, |m| m.len());
        let job = Job { source: source.to_path_buf(), bytes, choices: choices.clone(), state: Mutex::new(State::Waiting), guard: Guard::new() };
        let mut jobs = lock(&self.jobs);
        // The worker looks for more under the same lock before it ends, so one is never left waiting.
        let idle = !jobs.iter().any(|j| j.unfinished());
        jobs.push(Arc::new(job));
        drop(jobs);
        if idle || self.worker.as_ref().is_none_or(|w| w.is_finished()) {
            let (jobs, tools, wake) = (self.jobs.clone(), tools.clone(), wake.clone());
            let before = self.worker.take();
            self.worker = Some(std::thread::spawn(move || {
                if let Some(before) = before {
                    let _ = before.join();
                }
                work(&jobs, &tools, &wake);
            }));
        }
    }

    pub fn jobs(&self) -> Vec<Arc<Job>> {
        lock(&self.jobs).clone()
    }

    #[cfg(test)]
    pub fn working(&self) -> bool {
        lock(&self.jobs).iter().any(|j| j.unfinished())
    }

    /// Takes the finished ones off the list.
    pub fn clear(&self) {
        lock(&self.jobs).retain(|j| j.unfinished());
    }

    /// Stops them all, and waits until what was being written has been taken away.
    pub fn close(&mut self) {
        self.jobs().iter().for_each(|j| j.cancel());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn work(jobs: &Mutex<Vec<Arc<Job>>>, tools: &Tools, wake: &eframe::egui::Context) {
    loop {
        let next = lock(jobs).iter().find(|j| matches!(*lock(&j.state), State::Waiting)).cloned();
        let Some(job) = next else { return };
        *lock(&job.state) = State::Working(0.0, None);
        let began = Instant::now();
        let tell = |share: f64| {
            let gone = began.elapsed().as_secs_f64();
            // Too early to tell, it isn't said.
            let left = (share > 0.02 && gone > 1.0).then_some(gone * (1.0 - share) / share);
            *lock(&job.state) = State::Working(share, left);
            wake.request_repaint();
        };
        let done = convert(tools, &job.source, &job.choices, &job.guard, &tell);
        *lock(&job.state) = match done {
            Ok(made) => State::Done(made),
            Err(Not::Cancelled) => State::Cancelled,
            Err(Not::Failed(why)) => State::Failed(why),
        };
        wake.request_repaint();
    }
}

#[cfg(test)]
#[path = "video_convert_tests.rs"]
mod tests;
