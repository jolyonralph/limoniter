//! FFmpeg, the program that reads and writes video for Limoniter: found where it's installed, asked what it can do and
//! what a video is made of, and started safely. It's never bundled and never fetched without asking: no decoder in Rust
//! covers H.264, HEVC, VP9 and AV1, so the person's own copy does that work (see `video_play`, `video_convert` and
//! `video_gif`).
//!
//! A file's name goes to it as one argument of its own, never through a shell, as `file:` and its whole path, so a name
//! that begins with `-` or holds a colon is still a name. Its network protocols stay off, and only the formats shown
//! here are read, so a file that's really a playlist can't send it elsewhere.

use crate::i18n::{tf, tr};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// The endings of the videos shown.
pub const ENDINGS: [&str; 5] = ["mp4", "m4v", "webm", "mov", "mkv"];

pub fn is_video_name(name: &str) -> bool {
    Path::new(name).extension().and_then(|e| e.to_str()).is_some_and(|e| ENDINGS.iter().any(|known| e.eq_ignore_ascii_case(known)))
}

/// The two programs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tools {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
}

fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

// Finding it.

/// Where it was last found, or when it was last looked for and wasn't there.
enum Looked {
    NotYet,
    Missing(Instant),
    Found(Tools),
}

static LOOKED: Mutex<Looked> = Mutex::new(Looked::NotYet);

/// How long a search that found nothing stands: short, so one just installed is found with no restart.
const LOOK_AGAIN: Duration = Duration::from_secs(2);

/// FFmpeg, if it's on this computer: where Settings says, on the PATH, or where the usual installers put it.
pub fn find() -> Option<Tools> {
    let mut looked = lock(&LOOKED);
    match &*looked {
        Looked::Found(tools) if tools.ffmpeg.is_file() && tools.ffprobe.is_file() => return Some(tools.clone()),
        Looked::Missing(when) if when.elapsed() < LOOK_AGAIN => return None,
        _ => {}
    }
    let found = look(own().as_deref(), &crate::program_search::searched(), &usual_folders());
    *looked = found.clone().map_or_else(|| Looked::Missing(Instant::now()), Looked::Found);
    found
}

/// Where the choice in Settings is kept: a file of its own beside the settings.
fn own_file() -> Option<PathBuf> {
    if cfg!(test) { None } else { crate::app::settings_folder().map(|folder| folder.join("ffmpeg.path")) }
}

/// The program, or the folder it's in, as chosen in Settings.
pub fn own() -> Option<PathBuf> {
    let text = std::fs::read_to_string(own_file()?).ok()?;
    Some(text.trim()).filter(|t| !t.is_empty()).map(PathBuf::from)
}

/// Keeps the choice made in Settings; None goes back to looking for it.
pub fn set_own(path: Option<&Path>) -> Result<(), String> {
    if let Some(file) = own_file() {
        match path {
            Some(path) => std::fs::write(&file, path.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?,
            None if file.exists() => std::fs::remove_file(&file).map_err(|e| e.to_string())?,
            None => {}
        }
    }
    *lock(&LOOKED) = Looked::NotYet;
    Ok(())
}

/// Both programs from a place given: the program itself, the folder it's in, or the folder above that (`bin`).
pub fn at(place: &Path) -> Option<Tools> {
    let folder = if place.is_file() { place.parent()?.to_path_buf() } else { place.to_path_buf() };
    both(&[folder.join("bin"), folder])
}

/// The two beside each other, as they come. Other programs bring an old `ffmpeg` of their own without its `ffprobe`
/// (ImageMagick on Windows does), and one of those isn't to be paired with the `ffprobe` of another.
fn beside(folders: &[PathBuf]) -> Option<Tools> {
    folders.iter().find_map(|f| {
        let one = std::slice::from_ref(f);
        Some(Tools { ffmpeg: crate::program_search::find_in("ffmpeg", one)?, ffprobe: crate::program_search::find_in("ffprobe", one)? })
    })
}

/// Beside each other, or else each wherever it is.
fn both(folders: &[PathBuf]) -> Option<Tools> {
    beside(folders).or_else(|| Some(Tools { ffmpeg: crate::program_search::find_in("ffmpeg", folders)?, ffprobe: crate::program_search::find_in("ffprobe", folders)? }))
}

fn look(own: Option<&Path>, path: &[PathBuf], usual: &[PathBuf]) -> Option<Tools> {
    if let Some(tools) = own.and_then(at) {
        return Some(tools);
    }
    // Scoop and Chocolatey put a small program on the PATH that starts the real one, which would go on by itself when the
    // small one is stopped; so the real one is taken where it's there.
    match beside(path) {
        Some(tools) if !stands_in(&tools.ffmpeg) => Some(tools),
        found => beside(usual).or(found).or_else(|| both(&[path, usual].concat())),
    }
}

/// Whether this is one of Scoop's or Chocolatey's small programs that start the real one.
fn stands_in(program: &Path) -> bool {
    let path = program.to_string_lossy().to_lowercase().replace('\\', "/");
    path.contains("/scoop/shims/") || path.contains("/chocolatey/bin/")
}

/// Where winget, Scoop, Chocolatey, Homebrew, MacPorts and the distributions put it, the real programs first.
fn usual_folders() -> Vec<PathBuf> {
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    if cfg!(windows) { windows_folders(&var) } else { ["/opt/homebrew/bin", "/usr/local/bin", "/opt/local/bin", "/usr/bin", "/home/linuxbrew/.linuxbrew/bin", "/snap/bin"].map(PathBuf::from).to_vec() }
}

fn windows_folders(var: &dyn Fn(&str) -> Option<PathBuf>) -> Vec<PathBuf> {
    let mut all = Vec::new();
    let winget = |base: PathBuf, all: &mut Vec<PathBuf>| {
        // Packages\Gyan.FFmpeg_Microsoft.Winget.Source_...\ffmpeg-8.0-full_build\bin
        for package in subfolders(&base.join("Packages")).into_iter().filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().contains("ffmpeg"))) {
            all.extend(subfolders(&package).into_iter().rev().map(|version| version.join("bin")));
            all.push(package.join("bin"));
        }
        all.push(base.join("Links"));
    };
    if let Some(local) = var("LOCALAPPDATA") {
        winget(local.join("Microsoft").join("WinGet"), &mut all);
    }
    for files in ["ProgramFiles", "ProgramFiles(x86)"].iter().filter_map(|n| var(n)) {
        winget(files.join("WinGet"), &mut all);
        all.push(files.join("ffmpeg").join("bin"));
    }
    let scoops = [var("SCOOP"), var("USERPROFILE").map(|h| h.join("scoop")), var("SCOOP_GLOBAL"), var("ProgramData").map(|d| d.join("scoop"))];
    for scoop in scoops.into_iter().flatten() {
        all.push(scoop.join("apps").join("ffmpeg").join("current").join("bin"));
        all.push(scoop.join("shims"));
    }
    for choco in [var("ChocolateyInstall"), var("ProgramData").map(|d| d.join("chocolatey"))].into_iter().flatten() {
        for package in ["ffmpeg", "ffmpeg-full"] {
            all.push(choco.join("lib").join(package).join("tools").join("ffmpeg").join("bin"));
        }
        all.push(choco.join("bin"));
    }
    if let Some(drive) = var("SystemDrive") {
        all.push(PathBuf::from(format!("{}\\ffmpeg\\bin", drive.display())));
    }
    all
}

fn subfolders(of: &Path) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = std::fs::read_dir(of).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    all.sort();
    all
}

/// The command that installs it here, to be shown and then run in the Terminal panel; None where there's no one way.
pub fn install_command() -> Option<String> {
    let has = crate::lsp::on_path;
    install_for(cfg!(windows), cfg!(target_os = "macos"), &has)
}

fn install_for(windows: bool, mac: bool, has: &dyn Fn(&str) -> bool) -> Option<String> {
    if windows {
        let ways = [("winget", "winget install --id Gyan.FFmpeg --exact"), ("scoop", "scoop install ffmpeg"), ("choco", "choco install ffmpeg")];
        return ways.iter().find(|(program, _)| has(program)).map(|(_, command)| (*command).to_string());
    }
    if mac {
        return ["brew", "/opt/homebrew/bin/brew", "/usr/local/bin/brew"].into_iter().find(|b| has(b)).map(|b| format!("{b} install ffmpeg"));
    }
    let ways = [
        ("apt", "sudo apt install ffmpeg"),
        ("dnf", "sudo dnf install ffmpeg-free"),
        ("pacman", "sudo pacman -S ffmpeg"),
        ("zypper", "sudo zypper install ffmpeg"),
        ("apk", "sudo apk add ffmpeg"),
        ("pkg", "sudo pkg install ffmpeg"),
        ("brew", "brew install ffmpeg"),
    ];
    ways.iter().find(|(program, _)| has(program)).map(|(_, command)| (*command).to_string())
}

/// Its own page, where there's no command to install it with.
pub const WEBSITE: &str = "https://ffmpeg.org/download.html";

// Starting it.

/// How many that Limoniter started are running now.
static RUNNING: AtomicUsize = AtomicUsize::new(0);

#[cfg(test)]
pub fn running() -> usize {
    RUNNING.load(Ordering::SeqCst)
}

/// One started here, stopped when this goes.
pub struct Running {
    pub child: Child,
}

impl Running {
    pub fn start(command: &mut Command) -> Result<Running, String> {
        let child = command.spawn().map_err(|e| tf!("FFmpeg wouldn't start ({e})."))?;
        RUNNING.fetch_add(1, Ordering::SeqCst);
        Ok(Running { child })
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        // One that has ended by itself can't be stopped, which is no matter.
        let _ = self.child.kill();
        let _ = self.child.wait();
        RUNNING.fetch_sub(1, Ordering::SeqCst);
    }
}

/// FFmpeg about to be given its arguments: never waiting on the keyboard, and saying what's wrong in plain text.
pub fn command(tools: &Tools) -> Command {
    let mut command = quiet(&tools.ffmpeg);
    command.args(["-hide_banner", "-nostdin"]);
    command
}

fn quiet(program: &Path) -> Command {
    let mut command = crate::platform::command(program);
    command.env("AV_LOG_FORCE_NOCOLOR", "1").env_remove("AV_LOG_FORCE_COLOR").env_remove("FFREPORT");
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    command
}

/// A file as FFmpeg takes it: the `file:` protocol and the whole path.
pub fn file_argument(path: &Path) -> OsString {
    let whole = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut argument = OsString::from("file:");
    argument.push(crate::platform::without_verbatim(&whole));
    argument
}

/// The arguments that read a file: this computer's files only, and only the formats a video here is in.
pub fn input(path: &Path) -> Vec<OsString> {
    let mut args: Vec<OsString> = ["-protocol_whitelist", "file,pipe", "-format_whitelist", "mov,matroska", "-i"].map(OsString::from).to_vec();
    args.push(file_argument(path));
    args
}

/// Seconds as they're written for it.
pub fn seconds(value: f64) -> String {
    format!("{:.6}", value.max(0.0))
}

// What it can do.

/// What this copy of FFmpeg can do: builds differ.
#[derive(Clone, Debug, Default)]
pub struct Abilities {
    pub version: String,
    pub encoders: HashSet<String>,
    pub decoders: HashSet<String>,
    /// How frames are kept at their own times: `-fps_mode`, or `-vsync` before 5.1.
    pub fps_mode: bool,
}

impl Abilities {
    /// The arguments that keep each frame at its own time.
    pub fn own_times(&self, how: &str) -> [OsString; 2] {
        [if self.fps_mode { "-fps_mode" } else { "-vsync" }.into(), how.into()]
    }
}

/// Asks it, once for each copy; this takes a moment, so it's done on a thread.
pub fn abilities(tools: &Tools) -> Arc<Abilities> {
    type Asked = HashMap<(PathBuf, Option<std::time::SystemTime>), Arc<Abilities>>;
    static ASKED: Mutex<Option<Asked>> = Mutex::new(None);
    let key = (tools.ffmpeg.clone(), std::fs::metadata(&tools.ffmpeg).and_then(|m| m.modified()).ok());
    if let Some(known) = lock(&ASKED).as_ref().and_then(|all| all.get(&key)) {
        return known.clone();
    }
    let ask = |args: &[&str]| -> String {
        let out = quiet(&tools.ffmpeg).arg("-hide_banner").args(args).output();
        out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
    };
    let found = Arc::new(Abilities {
        version: version(&ask(&["-version"])),
        encoders: coders(&ask(&["-encoders"])),
        decoders: coders(&ask(&["-decoders"])),
        fps_mode: ask(&["-h", "long"]).contains("-fps_mode"),
    });
    lock(&ASKED).get_or_insert_default().insert(key, found.clone());
    found
}

/// "ffmpeg version 4.4.2-0ubuntu0.22.04.1 Copyright (c) ..." gives "4.4.2-0ubuntu0.22.04.1".
fn version(text: &str) -> String {
    text.split_whitespace().nth(2).unwrap_or_default().to_string()
}

/// The names in a list of encoders or decoders: " V..... libx264   libx264 H.264 / AVC ...", after a line of dashes.
fn coders(text: &str) -> HashSet<String> {
    let names = text.lines().skip_while(|l| !l.trim_start().starts_with("---")).skip(1);
    names.filter_map(|l| l.split_whitespace().nth(1)).map(str::to_string).collect()
}

// What a video is made of.

/// The two ways HDR brightness is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hdr {
    /// Perceptual quantiser: HDR10, HDR10+ and most Dolby Vision.
    Pq,
    /// Hybrid log-gamma, as broadcasters and some phones use.
    Hlg,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub index: usize,
    pub codec: String,
    pub profile: String,
    /// As stored, before it's turned or stretched.
    pub width: usize,
    pub height: usize,
    /// Degrees it's turned by to be upright, 0 to 359.
    pub rotation: u32,
    /// The shape of a pixel, across and down.
    pub pixel: (u32, u32),
    /// Frames a second, on average.
    pub rate: f64,
    /// Whether its frames don't come evenly.
    pub uneven: bool,
    pub format: String,
    pub see_through: bool,
    pub hdr: Option<Hdr>,
    pub interlaced: bool,
    pub bit_rate: Option<u64>,
    pub seconds: Option<f64>,
}

impl Picture {
    /// Its size as it's meant to be seen: upright, with square pixels.
    pub fn shown_size(&self) -> (usize, usize) {
        let (mut w, mut h) = (self.width as f64, self.height as f64);
        let shape = f64::from(self.pixel.0) / f64::from(self.pixel.1);
        if shape > 1.0 { w *= shape } else { h /= shape }
        let (w, h) = ((w.round() as usize).max(1), (h.round() as usize).max(1));
        if self.rotation % 180 == 90 { (h, w) } else { (w, h) }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sound {
    pub index: usize,
    pub codec: String,
    pub rate: u32,
    pub channels: u32,
    pub bit_rate: Option<u64>,
    pub seconds: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Info {
    /// FFmpeg's name for the kind of file, in words.
    pub format: String,
    pub bytes: u64,
    /// How long it plays.
    pub seconds: f64,
    /// The file's own time when it begins; times everywhere else here are counted from it.
    pub begins: f64,
    pub bit_rate: Option<u64>,
    pub picture: Option<Picture>,
    pub sound: Option<Sound>,
    /// What else is in it: subtitles, more sound, data.
    pub others: usize,
    /// Title, and the rest of what it says of itself.
    pub tags: Vec<(String, String)>,
}

/// Asks ffprobe what a video is made of. It takes a moment, so it's done on a thread.
pub fn probe(tools: &Tools, path: &Path) -> Result<Info, String> {
    let mut command = quiet(&tools.ffprobe);
    command.args(["-hide_banner", "-v", "error", "-print_format", "json", "-show_format", "-show_streams"]).args(input(path));
    let out = command.output().map_err(|e| tf!("FFmpeg wouldn't start ({e})."))?;
    if !out.status.success() {
        return Err(why(&String::from_utf8_lossy(&out.stderr), path));
    }
    let json: Value = serde_json::from_slice(&out.stdout).map_err(|_| tr("FFmpeg's answer couldn't be read.").to_string())?;
    let mut info = read_probe(&json);
    info.bytes = std::fs::metadata(path).map_or(0, |m| m.len());
    if info.picture.is_none() && info.sound.is_none() {
        return Err(tr("There's no picture or sound in this file.").to_string());
    }
    if info.seconds <= 0.0 {
        // A browser's own recordings don't say how long they are, so it's counted.
        info.seconds = counted_length(tools, path);
    }
    Ok(info)
}

/// How long the picture on the screen at a time had been there. A recording of a still screen can go minutes without a
/// frame, whatever rate it says it has; FFmpeg begins with the next one, so it's told to begin with this one.
pub fn held(tools: &Tools, path: &Path, info: &Info, at: f64) -> f64 {
    let Some(picture) = &info.picture else { return 0.0 };
    let at = at + info.begins;
    let mut command = quiet(&tools.ffprobe);
    // From the key frame before it; nothing is decoded.
    command.args(["-v", "error", "-select_streams", &picture.index.to_string(), "-read_intervals", &format!("{at:.6}%{:.6}", at + 0.5)]);
    command.args(["-show_entries", "packet=pts_time", "-of", "csv=p=0"]).args(input(path));
    let Ok(out) = command.output() else { return 0.0 };
    let times = String::from_utf8_lossy(&out.stdout).lines().filter_map(|l| l.split(',').next()?.trim().parse::<f64>().ok()).filter(|t| *t <= at + 1e-4).fold(f64::MIN, f64::max);
    if times == f64::MIN { 0.0 } else { (at - times).max(0.0) }
}

/// How long a file plays, by reading it through without decoding it.
fn counted_length(tools: &Tools, path: &Path) -> f64 {
    let mut command = command(tools);
    command.args(["-loglevel", "error", "-progress", "pipe:1", "-nostats"]).args(input(path)).args(["-map", "0:v?", "-map", "0:a?", "-c", "copy", "-f", "null", "-"]);
    let Ok(out) = command.output() else { return 0.0 };
    String::from_utf8_lossy(&out.stdout).lines().filter_map(progress_seconds).fold(0.0, f64::max)
}

/// The time reached, from a line of `-progress`: microseconds, whatever the name says.
pub fn progress_seconds(line: &str) -> Option<f64> {
    let (key, value) = line.split_once('=')?;
    if key != "out_time_us" && key != "out_time_ms" {
        return None;
    }
    value.trim().parse::<f64>().ok().map(|v| v / 1e6)
}

/// The last of what FFmpeg said went wrong, without the parts only it understands.
pub fn why(said: &str, path: &Path) -> String {
    if said.contains("not in allowed list") || said.contains("not on whitelist") || said.contains("not in whitelist") {
        return tr("This isn't an MP4, QuickTime, WebM or Matroska file, whatever its name says.").to_string();
    }
    let name = file_argument(path).to_string_lossy().into_owned();
    let last = said.lines().map(str::trim).rfind(|l| !l.is_empty()).unwrap_or_default();
    let last = last.strip_prefix(&name).map_or(last, |rest| rest.trim_start_matches([':', ' ']));
    // "[mov,mp4 @ 0x55d0] [error] moov atom not found": what's in brackets in front goes.
    let mut words = last;
    while let Some((_, rest)) = words.strip_prefix('[').and_then(|w| w.split_once(']')) {
        words = rest.trim_start();
    }
    if words.is_empty() { tr("FFmpeg couldn't read it, and didn't say why.").to_string() } else { tf!("FFmpeg couldn't read it: {words}") }
}

fn number(value: &Value) -> Option<f64> {
    value.as_f64().or_else(|| value.as_str()?.parse().ok()).filter(|v| v.is_finite())
}

/// "30000/1001" or "16:15".
fn fraction(value: &Value) -> Option<(f64, f64)> {
    let (a, b) = value.as_str()?.split_once(['/', ':'])?;
    let (a, b): (f64, f64) = (a.parse().ok()?, b.parse().ok()?);
    (a > 0.0 && b > 0.0).then_some((a, b))
}

/// "00:01:02.500000000", as Matroska's tags have it.
fn clock(text: &str) -> Option<f64> {
    text.split(':').try_fold(0.0, |sum, part| Some(sum * 60.0 + part.trim().parse::<f64>().ok()?))
}

/// A stream's tag, whatever case its name is in.
fn tag<'a>(of: &'a Value, name: &str) -> Option<&'a str> {
    of["tags"].as_object()?.iter().find(|(k, _)| k.eq_ignore_ascii_case(name))?.1.as_str()
}

pub fn read_probe(json: &Value) -> Info {
    let streams = json["streams"].as_array().map(Vec::as_slice).unwrap_or_default();
    let kind = |s: &Value, k: &str| s["codec_type"] == k;
    let set = |s: &Value, flag: &str| s["disposition"][flag] == 1;
    // A cover picture is a stream of video too, of one frame.
    let picture = streams.iter().find(|s| kind(s, "video") && !set(s, "attached_pic") && number(&s["width"]).unwrap_or(0.0) > 0.0);
    let sound = || streams.iter().filter(|s| kind(s, "audio"));
    let sound_one = sound().find(|s| set(s, "default")).or_else(|| sound().next());
    let length = |s: &Value| number(&s["duration"]).or_else(|| clock(tag(s, "duration")?)).filter(|v| *v > 0.0);
    let words = |s: &Value, k: &str| s[k].as_str().unwrap_or_default().to_string();
    let index = |s: &Value| s["index"].as_u64().unwrap_or(0) as usize;
    let bits = |s: &Value| number(&s["bit_rate"]).map(|v| v as u64).filter(|v| *v > 0);
    let picture = picture.map(|s| {
        let turned = s["side_data_list"].as_array().into_iter().flatten().find_map(|d| number(&d["rotation"])).or_else(|| tag(s, "rotate")?.parse().ok()).unwrap_or(0.0);
        let average = fraction(&s["avg_frame_rate"]).map(|(a, b)| a / b);
        let base = fraction(&s["r_frame_rate"]).map(|(a, b)| a / b);
        let format = words(s, "pix_fmt");
        Picture {
            index: index(s),
            codec: words(s, "codec_name"),
            profile: words(s, "profile"),
            width: number(&s["width"]).unwrap_or(1.0) as usize,
            height: number(&s["height"]).unwrap_or(1.0) as usize,
            rotation: (turned.round() as i64).rem_euclid(360) as u32,
            pixel: fraction(&s["sample_aspect_ratio"]).map_or((1, 1), |(a, b)| (a as u32, b as u32)),
            rate: average.or(base).unwrap_or(25.0).clamp(0.01, 1000.0),
            uneven: matches!((average, base), (Some(a), Some(b)) if (a - b).abs() / b > 0.01),
            // VP8 and VP9 keep their see-through part apart, and only a tag says it's there.
            see_through: tag(s, "alpha_mode") == Some("1") || format.starts_with("yuva") || format.starts_with("gbrap") || ["rgba", "bgra", "argb", "abgr", "ya8", "ya16"].iter().any(|f| format.starts_with(f)),
            format,
            hdr: match s["color_transfer"].as_str() {
                Some("smpte2084") => Some(Hdr::Pq),
                Some("arib-std-b67") => Some(Hdr::Hlg),
                _ => None,
            },
            interlaced: matches!(s["field_order"].as_str(), Some("tt" | "bb" | "tb" | "bt")),
            bit_rate: bits(s),
            seconds: length(s),
        }
    });
    let sound = sound_one.map(|s| Sound {
        index: index(s),
        codec: words(s, "codec_name"),
        rate: number(&s["sample_rate"]).unwrap_or(0.0) as u32,
        channels: number(&s["channels"]).unwrap_or(0.0) as u32,
        bit_rate: bits(s),
        seconds: length(s),
    });
    let format = &json["format"];
    let used = usize::from(picture.is_some()) + usize::from(sound.is_some());
    let longest = picture.as_ref().and_then(|p| p.seconds).into_iter().chain(sound.as_ref().and_then(|s| s.seconds)).fold(0.0, f64::max);
    Info {
        format: format["format_long_name"].as_str().unwrap_or_default().to_string(),
        bytes: 0,
        seconds: number(&format["duration"]).filter(|v| *v > 0.0).unwrap_or(longest),
        begins: number(&format["start_time"]).unwrap_or(0.0),
        bit_rate: bits(format),
        others: streams.len() - used,
        picture,
        sound,
        tags: format["tags"].as_object().into_iter().flatten().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect(),
    }
}

/// A codec's name as people know it.
pub fn codec_name(codec: &str) -> String {
    let known = [
        ("h264", "H.264"),
        ("hevc", "H.265 (HEVC)"),
        ("av1", "AV1"),
        ("vp8", "VP8"),
        ("vp9", "VP9"),
        ("mpeg4", "MPEG-4"),
        ("mpeg2video", "MPEG-2"),
        ("prores", "ProRes"),
        ("mjpeg", "Motion JPEG"),
        ("aac", "AAC"),
        ("opus", "Opus"),
        ("vorbis", "Vorbis"),
        ("mp3", "MP3"),
        ("flac", "FLAC"),
        ("ac3", "Dolby Digital"),
        ("eac3", "Dolby Digital Plus"),
    ];
    known.iter().find(|(id, _)| *id == codec).map_or_else(|| codec.to_uppercase(), |(_, name)| (*name).to_string())
}

/// Bits a second in words.
fn rate_text(bits: u64) -> String {
    if bits >= 1_000_000 { format!("{:.1} Mbit/s", bits as f64 / 1e6) } else { format!("{:.0} kbit/s", bits as f64 / 1e3) }
}

/// Minutes and seconds to the hundredth, with hours when there are any.
pub fn time_text(seconds: f64) -> String {
    let hundredths = (seconds.max(0.0) * 100.0).round() as u64;
    let (h, m, s) = (hundredths / 360_000, hundredths / 6000 % 60, (hundredths % 6000) as f64 / 100.0);
    if h > 0 { format!("{h}:{m:02}:{s:05.2}") } else { format!("{m}:{s:05.2}") }
}

/// A time as it's typed: "12.5", "1:02.5" or "1:00:00".
pub fn read_time(text: &str) -> Option<f64> {
    clock(&text.trim().replace(',', ".")).filter(|v| v.is_finite() && *v >= 0.0)
}

impl Info {
    /// What it's made of, as rows: for the preview and File properties.
    pub fn rows(&self) -> Vec<(&'static str, String)> {
        let mut rows = Vec::new();
        if let Some(p) = &self.picture {
            let (w, h) = p.shown_size();
            let mut size = format!("{w} \u{D7} {h}");
            if (p.width, p.height) != (w, h) {
                size = tf!("{size} (stored as {} \u{D7} {})", p.width, p.height);
            }
            rows.push(("Size", size));
        }
        rows.push(("Length", time_text(self.seconds)));
        if let Some(p) = &self.picture {
            let rate = format!("{:.2}", p.rate);
            let rate = rate.trim_end_matches('0').trim_end_matches('.');
            rows.push(("Frames a second", if p.uneven { tf!("{rate} on average; they don't come evenly") } else { rate.to_string() }));
            let mut codec = codec_name(&p.codec);
            let mut more = Vec::new();
            if !p.profile.is_empty() && p.profile != "unknown" {
                more.push(p.profile.clone());
            }
            match p.hdr {
                Some(Hdr::Pq) => more.push("HDR (PQ)".into()),
                Some(Hdr::Hlg) => more.push("HDR (HLG)".into()),
                None => {}
            }
            if p.see_through {
                more.push(tr("see-through").into());
            }
            if p.interlaced {
                more.push(tr("interlaced").into());
            }
            if !more.is_empty() {
                codec = format!("{codec}, {}", more.join(", "));
            }
            rows.push(("Video", with_rate(codec, p.bit_rate)));
        }
        rows.push(("Sound", match &self.sound {
            Some(s) => {
                let channels = match s.channels {
                    1 => tr("mono").to_string(),
                    2 => tr("stereo").to_string(),
                    n => tf!("{n} channels"),
                };
                with_rate(format!("{}, {} kHz, {channels}", codec_name(&s.codec), f64::from(s.rate) / 1000.0), s.bit_rate)
            }
            None => tr("None").to_string(),
        }));
        if let Some(bits) = self.bit_rate {
            rows.push(("Bit rate", rate_text(bits)));
        }
        rows
    }

    /// For File properties.
    pub fn report(&self) -> crate::image_meta::Report {
        use crate::image_format::{row, section, t};
        let mut about = section("Video");
        row(&mut about, "Format", self.format.clone());
        for (key, value) in self.rows() {
            row(&mut about, key, value);
        }
        if let Some(p) = &self.picture {
            row(&mut about, "Pixel format", p.format.clone());
            if p.rotation != 0 {
                row(&mut about, "Turned by", format!("{}\u{B0}", p.rotation));
            }
        }
        if self.others > 0 {
            row(&mut about, "Other tracks", self.others.to_string());
        }
        let mut sections = vec![about];
        if !self.tags.is_empty() {
            let mut tags = section("Tags");
            tags.rows.extend(self.tags.iter().cloned());
            sections.push(tags);
        }
        crate::image_meta::Report { summary: self.rows().into_iter().map(|(k, v)| (t(k), v)).collect(), sections, ..Default::default() }
    }
}

fn with_rate(text: String, bits: Option<u64>) -> String {
    match bits {
        Some(bits) => format!("{text}, {}", rate_text(bits)),
        None => text,
    }
}

/// A video's details for File properties, whatever comes of asking.
pub fn report(path: &Path) -> crate::image_meta::Report {
    let said = match find() {
        Some(tools) => probe(&tools, path).map(|info| info.report()),
        None => Err(tr("FFmpeg isn't installed, which Limoniter reads videos with.").to_string()),
    };
    said.unwrap_or_else(|why| crate::image_meta::Report { summary: vec![(tr("Not read").to_string(), why)], ..Default::default() })
}

// HDR made watchable.

/// How many places along each side of the table of colours.
const TABLE: usize = 33;

/// The brightness an ordinary white is shown at, and the most HLG is made for, in nits (ITU-R BT.2408, BT.2100).
const WHITE: f64 = 203.0;
const HLG_PEAK: f64 = 1000.0;

/// An HDR colour (red, green and blue as written, 0 to 1, in BT.2020) as an ordinary screen shows it.
pub fn to_ordinary(hdr: Hdr, rgb: [f64; 3]) -> [f64; 3] {
    // To light, with 1 as ordinary white.
    let light = match hdr {
        Hdr::Pq => rgb.map(|v| {
            let p = v.max(0.0).powf(1.0 / 78.84375);
            ((p - 0.8359375).max(0.0) / (18.8515625 - 18.6875 * p)).powf(1.0 / 0.1593017578125) * 10_000.0 / WHITE
        }),
        Hdr::Hlg => {
            const A: f64 = 0.178_832_77;
            let scene = rgb.map(|v| if v <= 0.5 { v * v / 3.0 } else { (((v - 0.559_910_73) / A).exp() + 0.284_668_92) / 12.0 });
            let level = 0.2627 * scene[0] + 0.678 * scene[1] + 0.0593 * scene[2];
            scene.map(|v| v * level.max(1e-9).powf(0.2) * HLG_PEAK / WHITE)
        }
    };
    // BT.2020's colours in BT.709's; those it hasn't got are brought to its edge.
    let [r, g, b] = light;
    let rows = [[1.660_491, -0.587_641, -0.072_850], [-0.124_550, 1.132_900, -0.008_349], [-0.018_151, -0.100_579, 1.118_730]];
    let colour = rows.map(|m| (m[0] * r + m[1] * g + m[2] * b).max(0.0));
    // As it was up to a knee, and what's brighter folded in below white, by the strongest of the three to keep the hue.
    const KNEE: f64 = 0.6;
    let most = colour[0].max(colour[1]).max(colour[2]);
    let folded = if most <= KNEE { most } else { KNEE + (1.0 - KNEE) * (1.0 - (-(most - KNEE) / (1.0 - KNEE)).exp()) };
    let by = if most > 0.0 { folded / most } else { 0.0 };
    // BT.1886's plain curve, which undoes what a screen does.
    colour.map(|v| (v * by).clamp(0.0, 1.0).powf(1.0 / 2.4))
}

/// The folder the tables of colours are written in for FFmpeg's `lut3d` filter, which every build has (the filters that
/// do this by themselves need a library many haven't).
fn table_folder() -> PathBuf {
    std::env::temp_dir().join(format!("limoniter-video-{}", std::process::id()))
}

/// The table's file name; written if it isn't there. FFmpeg is started in its folder, as a whole path inside a filter
/// would need its colons and backslashes escaped twice over.
pub fn hdr_table(hdr: Hdr) -> Result<(PathBuf, &'static str), String> {
    static WRITING: Mutex<()> = Mutex::new(());
    let _one = lock(&WRITING);
    let (folder, name) = (table_folder(), match hdr {
        Hdr::Pq => "pq.cube",
        Hdr::Hlg => "hlg.cube",
    });
    let file = folder.join(name);
    if !file.is_file() {
        use std::fmt::Write;
        let mut text = format!("LUT_3D_SIZE {TABLE}\n");
        let step = |n: usize| n as f64 / (TABLE - 1) as f64;
        // Red changes fastest.
        for n in 0..TABLE * TABLE * TABLE {
            let [r, g, b] = to_ordinary(hdr, [step(n % TABLE), step(n / TABLE % TABLE), step(n / TABLE / TABLE)]);
            let _ = writeln!(text, "{r:.6} {g:.6} {b:.6}");
        }
        std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(&file, text)).map_err(|e| e.to_string())?;
    }
    Ok((folder, name))
}

/// Lets go of the tables, as Limoniter closes.
pub fn tidy() {
    let _ = std::fs::remove_dir_all(table_folder());
}

/// How a picture is brought to a size with its pixels square, ordinary colours and no interlacing, as FFmpeg's filters.
/// It has turned it upright by itself already.
pub fn picture_filters(picture: &Picture, size: Option<(usize, usize)>, scaler: &str) -> Vec<String> {
    let mut all = Vec::new();
    if picture.interlaced {
        all.push("yadif=deint=interlaced".to_string());
    }
    if let Some((w, h)) = size {
        let colours = if picture.hdr.is_some() { ":in_color_matrix=bt2020" } else { "" };
        // Without the last two, FFmpeg's quick way makes colours a little darker and puts stripes in plain ones.
        all.push(format!("scale={w}:{h}:flags={scaler}+accurate_rnd+full_chroma_int{colours}"));
        all.push("setsar=1".into());
    } else if picture.hdr.is_some() {
        all.push("scale=in_color_matrix=bt2020".into());
    }
    if let Some(hdr) = picture.hdr {
        let table = if hdr == Hdr::Pq { "pq.cube" } else { "hlg.cube" };
        all.push("format=gbrp10le".into());
        all.push(format!("lut3d=file={table}"));
    }
    all
}

/// The decoder to be asked for by name: FFmpeg's own for VP8 and VP9 leave out what's see-through.
pub fn decoder_for(picture: &Picture, abilities: &Abilities) -> Vec<OsString> {
    let name = match picture.codec.as_str() {
        "vp8" => "libvpx",
        "vp9" => "libvpx-vp9",
        _ => return Vec::new(),
    };
    if picture.see_through && abilities.decoders.contains(name) { vec!["-c:v".into(), name.into()] } else { Vec::new() }
}

#[cfg(test)]
#[path = "ffmpeg_tests.rs"]
pub mod tests;
