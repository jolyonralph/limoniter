//! A video played in a preview, through the person's own FFmpeg (`ffmpeg`): one started for the picture and, while it
//! plays, one for the sound. Each writes plain frames or samples down a pipe, and a thread here reads a few ahead and
//! then lets FFmpeg wait, so a long or large video never fills the memory or holds the window up. The picture is made
//! at the size it's shown, upright, with square pixels.
//!
//! The sound keeps the time: the picture shows the frame that belongs with what's being heard. With no sound (or no
//! speakers) the window's clock does. Each frame has the time the file gives it, so one with uneven frames is played as
//! it was made.

use crate::ffmpeg::{self, Info, Running, Tools};
use crate::i18n::tr;
use cpal::traits::{DeviceTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};
use eframe::egui::{self, Color32, ColorImage};
use std::collections::VecDeque;
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, channel, sync_channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Two times nearer than this are the same: less than any frame lasts, more than rounding moves one.
pub const SAME: f64 = 0.0005;

/// How much memory the frames made ahead may take, and the fewest and most of them.
const AHEAD_BYTES: usize = 96 << 20;
const AHEAD: (usize, usize) = (2, 12);

/// How many seconds of sound are kept ready.
const SOUND_AHEAD: f64 = 0.75;

pub struct Frame {
    /// When it's shown, in seconds from the start of the video.
    pub at: f64,
    pub image: Arc<ColorImage>,
}

enum Said {
    Frame(Frame),
    End,
    Trouble(String),
}

/// An FFmpeg that a thread reads from, stopped when told.
pub struct Guard {
    stop: AtomicBool,
    running: Mutex<Option<Running>>,
}

impl Guard {
    pub fn new() -> Arc<Guard> {
        Arc::new(Guard { stop: AtomicBool::new(false), running: Mutex::new(None) })
    }

    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    /// Starts one in place of the one before; None when it's been told to stop.
    pub fn start(&self, command: &mut std::process::Command) -> Result<Option<(std::process::ChildStdout, std::process::ChildStderr)>, String> {
        let mut held = lock(&self.running);
        *held = None;
        if self.stopped() {
            return Ok(None);
        }
        let mut running = Running::start(command)?;
        let pipes = running.child.stdout.take().zip(running.child.stderr.take());
        *held = Some(running);
        Ok(pipes)
    }

    /// Waits for it to end by itself, or to be stopped. True when all went well.
    pub fn wait(&self) -> bool {
        loop {
            match lock(&self.running).as_mut().map(|r| r.child.try_wait()) {
                Some(Ok(None)) => {}
                Some(Ok(Some(status))) => return status.success(),
                _ => return false,
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    pub fn end(&self) {
        self.stop.store(true, Ordering::SeqCst);
        *lock(&self.running) = None;
    }
}

/// The frames from a time on.
struct Decoder {
    frames: Receiver<Said>,
    guard: Arc<Guard>,
}

impl Drop for Decoder {
    fn drop(&mut self) {
        self.guard.end();
    }
}

/// Everything needed to start an FFmpeg on a video.
#[derive(Clone)]
pub struct Video {
    pub tools: Tools,
    pub path: PathBuf,
    pub info: Arc<Info>,
}

/// The time and number in a line of the `showinfo` filter: "[...] n:   3 pts:   1536 pts_time:0.12  pos: ...".
fn shown_line(line: &str) -> Option<f64> {
    if !line.contains("showinfo") || !line.contains(" n:") {
        return None;
    }
    line.split_once("pts_time:")?.1.split_whitespace().next()?.parse().ok()
}

/// Reads what FFmpeg says: the frames' times go down `times`, and what went wrong is returned at the end.
pub fn listen(said: impl Read + Send + 'static, times: std::sync::mpsc::Sender<f64>) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let mut trouble: VecDeque<String> = VecDeque::new();
        let mut reader = BufReader::new(said);
        let mut line = Vec::new();
        while reader.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
            let text = String::from_utf8_lossy(&line);
            if let Some(at) = shown_line(&text) {
                let _ = times.send(at);
            } else if text.contains("[error]") || text.contains("[fatal]") {
                trouble.push_back(text.trim().to_string());
                trouble.truncate(40);
            }
            line.clear();
        }
        trouble.make_contiguous().join("\n")
    })
}

/// The arguments for the frames from `from` on, at a size, red, green, blue and alpha.
fn picture_arguments(video: &Video, (w, h): (usize, usize), from: f64) -> Vec<OsString> {
    let Some(picture) = &video.info.picture else { return Vec::new() };
    let abilities = ffmpeg::abilities(&video.tools);
    let mut args: Vec<OsString> = ["-loglevel", "level+info", "-nostats"].map(OsString::from).to_vec();
    args.extend(ffmpeg::decoder_for(picture, &abilities));
    if from > 0.0 {
        args.extend(["-ss".into(), ffmpeg::seconds(from).into()]);
    }
    args.extend(ffmpeg::input(&video.path));
    let mut filters = ffmpeg::picture_filters(picture, Some((w, h)), "bicubic");
    filters.extend(["format=rgba".into(), "showinfo".into()]);
    args.extend(["-map".into(), format!("0:{}", picture.index).into(), "-an".into(), "-sn".into(), "-dn".into(), "-vf".into(), filters.join(",").into()]);
    args.extend(abilities.own_times("passthrough"));
    args.extend(["-f", "rawvideo", "-pix_fmt", "rgba", "pipe:1"].map(OsString::from));
    args
}

/// How far before the time wanted it starts, each tried when the one before found no frame in time: the frame shown at
/// a time is the last that came before it, which in a still part of a video can have been long ago.
const LEADS: [f64; 4] = [0.3, 4.0, 40.0, f64::INFINITY];

impl Decoder {
    /// Starts making frames: first the one on the screen at `at`, then all that follow.
    fn open(video: &Video, size: (usize, usize), at: f64, wake: egui::Context) -> Decoder {
        let ahead = (AHEAD_BYTES / (size.0 * size.1 * 4)).clamp(AHEAD.0, AHEAD.1);
        let (send, frames) = sync_channel(ahead);
        let guard = Guard::new();
        let (held, video) = (guard.clone(), video.clone());
        std::thread::spawn(move || {
            let last = match decode(&video, size, at, &held, &send, &wake) {
                Ok(true) => Said::End,
                Ok(false) => return,
                Err(why) => Said::Trouble(why),
            };
            let _ = send.send(last);
            wake.request_repaint();
        });
        Decoder { frames, guard }
    }
}

/// A frame as it came.
struct Raw {
    at: f64,
    bytes: Vec<u8>,
}

/// The time of the next frame, waited for so long. One that came too late belongs to a frame already shown, so it's let go,
/// or each after it would be given the time of the one before.
fn next_time(times: &Receiver<f64>, owed: &mut usize, patience: Duration) -> Option<f64> {
    loop {
        match times.recv_timeout(patience) {
            Ok(_) if *owed > 0 => *owed -= 1,
            Ok(time) => return Some(time),
            Err(_) => {
                *owed += 1;
                return None;
            }
        }
    }
}

/// Reads the frames and passes them on. False when nobody wants them any more.
fn decode(video: &Video, (w, h): (usize, usize), at: f64, guard: &Guard, send: &SyncSender<Said>, wake: &egui::Context) -> Result<bool, String> {
    let picture = video.info.picture.as_ref().ok_or_else(|| tr("There's no picture in this file.").to_string())?;
    let solid = !picture.see_through;
    let pass = |raw: Raw| -> bool {
        // Solid pixels need no working out.
        let image = if solid { ColorImage::from_rgba_premultiplied([w, h], &raw.bytes) } else { ColorImage::from_rgba_unmultiplied([w, h], &raw.bytes) };
        send.send(Said::Frame(Frame { at: raw.at, image: Arc::new(image) })).is_ok()
    };
    for lead in LEADS {
        let from = if at <= lead { 0.0 } else { at - lead };
        let mut command = ffmpeg::command(&video.tools);
        command.args(picture_arguments(video, (w, h), from));
        if let Some(hdr) = picture.hdr {
            command.current_dir(ffmpeg::hdr_table(hdr)?.0);
        }
        let Some((mut out, said)) = guard.start(&mut command)? else { return Ok(false) };
        let (tell, times) = channel();
        let listener = listen(said, tell);
        let mut before: Option<Raw> = None;
        let mut started = false;
        let mut last = from - 1.0 / picture.rate;
        let mut owed = 0;
        loop {
            let mut bytes = vec![0u8; w * h * 4];
            if out.read_exact(&mut bytes).is_err() {
                break;
            }
            // The time was said before the frame was written.
            last = next_time(&times, &mut owed, Duration::from_secs(5)).map_or(last + 1.0 / picture.rate, |t| from + t);
            let raw = Raw { at: last, bytes };
            if started {
                if !pass(raw) {
                    return Ok(false);
                }
                continue;
            }
            if raw.at <= at + SAME {
                before = Some(raw);
                continue;
            }
            if before.is_none() && from > 0.0 {
                break;
            }
            started = true;
            if !(before.take().is_none_or(&pass) && pass(raw)) {
                return Ok(false);
            }
            wake.request_repaint();
        }
        if guard.stopped() {
            return Ok(false);
        }
        if !started && before.is_none() && from > 0.0 {
            continue;
        }
        if let Some(raw) = before.take()
            && !pass(raw)
        {
            return Ok(false);
        }
        drop(out);
        let trouble = listener.join().unwrap_or_default();
        if !started && last < from && !trouble.is_empty() {
            return Err(ffmpeg::why(&trouble, &video.path));
        }
        return Ok(true);
    }
    Ok(true)
}

// The sound.

/// What the thread that reads the sound shares with the speakers.
#[derive(Default)]
struct Heard {
    waiting: VecDeque<f32>,
    /// There's no more to come.
    ended: bool,
    paused: bool,
    gain: f32,
    /// How many samples have gone to the speakers, and when the last of them were to be heard.
    played: u64,
    before: u64,
    heard_at: Option<Instant>,
}

impl Heard {
    /// The next samples, left and right. When there are none to come it plays silence, which keeps the time going;
    /// when they're only late, it waits for them.
    fn fill(&mut self, out: &mut [f32], heard_at: Instant) {
        out.fill(0.0);
        if self.paused {
            return;
        }
        let mut frames = 0;
        for pair in out.as_chunks_mut::<2>().0 {
            match (self.waiting.pop_front(), self.waiting.pop_front()) {
                (Some(left), Some(right)) => *pair = [left * self.gain, right * self.gain],
                _ if self.ended => {}
                _ => break,
            }
            frames += 1;
        }
        if frames > 0 {
            self.before = self.played;
            self.played += frames;
            self.heard_at = Some(heard_at);
        }
    }

    /// How many samples have been heard by now.
    fn reached(&self, rate: u32, now: Instant) -> Option<f64> {
        let since = now.saturating_duration_since(self.heard_at?).as_secs_f64();
        Some((self.before as f64 + since * f64::from(rate)).min(self.played as f64))
    }
}

struct Sound {
    shared: Arc<Mutex<Heard>>,
    guard: Arc<Guard>,
    _stream: Option<cpal::Stream>,
    rate: u32,
    /// The time in the video its first sample belongs to, and how fast it's played.
    from: f64,
    speed: f32,
}

impl Drop for Sound {
    fn drop(&mut self) {
        self.guard.end();
    }
}

/// The filters that play sound at another speed with its pitch kept: each can only halve or double it.
fn speed_filters(speed: f32) -> Vec<String> {
    let mut left = speed;
    let mut all = Vec::new();
    while left < 0.5 {
        all.push("atempo=0.5".to_string());
        left /= 0.5;
    }
    while left > 2.0 {
        all.push("atempo=2".to_string());
        left /= 2.0;
    }
    if (left - 1.0).abs() > 1e-3 {
        all.push(format!("atempo={left}"));
    }
    all
}

fn sound_arguments(video: &Video, index: usize, from: f64, speed: f32, rate: u32) -> Vec<OsString> {
    let mut args: Vec<OsString> = ["-loglevel", "level+error", "-nostats"].map(OsString::from).to_vec();
    if from > 0.0 {
        args.extend(["-ss".into(), ffmpeg::seconds(from).into()]);
    }
    args.extend(ffmpeg::input(&video.path));
    // Silence goes in where there's none, so the samples' number is always their time.
    let mut filters = vec![format!("aresample={rate}:async=1:first_pts=0")];
    filters.extend(speed_filters(speed));
    args.extend(["-map".into(), format!("0:{index}").into(), "-vn".into(), "-sn".into(), "-dn".into(), "-af".into(), filters.join(",").into()]);
    args.extend(["-f", "f32le", "-ac", "2", "-ar", &rate.to_string(), "pipe:1"].map(OsString::from));
    args
}

impl Sound {
    /// Starts the sound from a time through the speakers, or None when there's none to hear it through.
    fn open(video: &Video, from: f64, speed: f32, gain: f32) -> Option<Sound> {
        let (device, config) = crate::sound_device::speakers("").ok()?;
        let format = config.sample_format();
        let config: cpal::StreamConfig = config.config();
        let mut sound = Sound::silent(video, from, speed, gain, config.sample_rate)?;
        let stream = match format {
            SampleFormat::F32 => speakers::<f32>(&device, &config, sound.shared.clone()),
            SampleFormat::I16 => speakers::<i16>(&device, &config, sound.shared.clone()),
            SampleFormat::U16 => speakers::<u16>(&device, &config, sound.shared.clone()),
            SampleFormat::I32 => speakers::<i32>(&device, &config, sound.shared.clone()),
            _ => None,
        }?;
        stream.play().ok()?;
        sound._stream = Some(stream);
        Some(sound)
    }

    /// The sound made ready with no speakers to play it.
    fn silent(video: &Video, from: f64, speed: f32, gain: f32, rate: u32) -> Option<Sound> {
        let index = video.info.sound.as_ref()?.index;
        let shared = Arc::new(Mutex::new(Heard { gain, ..Heard::default() }));
        let guard = Guard::new();
        let (held, put, video) = (guard.clone(), shared.clone(), video.clone());
        std::thread::spawn(move || {
            let mut command = ffmpeg::command(&video.tools);
            command.args(sound_arguments(&video, index, from, speed, rate));
            if let Ok(Some((mut out, said))) = held.start(&mut command) {
                let listener = listen(said, channel().0);
                let most = (f64::from(rate) * SOUND_AHEAD) as usize * 2;
                let (mut bytes, mut have) = (vec![0u8; 16 << 10], 0);
                while let Ok(n) = out.read(&mut bytes[have..]) {
                    have += n;
                    let whole = have - have % 8;
                    lock(&put).waiting.extend(bytes[..whole].as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)));
                    bytes.copy_within(whole..have, 0);
                    have -= whole;
                    if n == 0 {
                        break;
                    }
                    while lock(&put).waiting.len() > most && !held.stopped() {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                }
                drop(out);
                let _ = listener.join();
            }
            lock(&put).ended = true;
        });
        Some(Sound { shared, guard, _stream: None, rate, from, speed })
    }

    /// The time in the video that's being heard; None until it begins.
    fn position(&self) -> Option<f64> {
        let reached = lock(&self.shared).reached(self.rate, Instant::now())?;
        Some(self.from + reached / f64::from(self.rate) * f64::from(self.speed))
    }

    fn set_paused(&self, on: bool) {
        lock(&self.shared).paused = on;
    }
}

fn speakers<T: SizedSample + FromSample<f32>>(device: &cpal::Device, config: &cpal::StreamConfig, shared: Arc<Mutex<Heard>>) -> Option<cpal::Stream> {
    let channels = usize::from(config.channels).max(1);
    let mut scratch: Vec<f32> = Vec::new();
    device
        .build_output_stream::<T, _, _>(
            *config,
            move |data: &mut [T], about| {
                let stamp = about.timestamp();
                // How long until these samples come out of the speakers.
                let delay = stamp.playback.duration_since(stamp.callback);
                scratch.resize(data.len() / channels * 2, 0.0);
                lock(&shared).fill(&mut scratch, Instant::now() + delay);
                for (frame, sample) in data.chunks_mut(channels).zip(scratch.as_chunks::<2>().0) {
                    for (channel, out) in frame.iter_mut().enumerate() {
                        // One speaker hears both sides.
                        *out = T::from_sample(if channels == 1 { (sample[0] + sample[1]) / 2.0 } else { sample[channel % 2] });
                    }
                }
            },
            |_| {},
            None,
        )
        .ok()
}

// The player.

/// What keeps the time while it plays.
enum Clock {
    /// Nothing yet: it's waiting for the first frame.
    Waiting,
    /// The window's: the time in the video there was at a time of the window's.
    Window { at: f64, since: f64 },
    Sound,
}

/// How far behind the picture may fall before the sound waits for it.
const BEHIND: f64 = 0.4;

/// How long a paused video keeps its FFmpeg waiting, in seconds. Windows lets nobody rename or delete a file that's being
/// read, so it isn't kept for long.
const IDLE: f64 = 4.0;

pub struct Player {
    pub video: Video,
    /// The time of the frame that's shown.
    pub at: f64,
    texture: Option<egui::TextureHandle>,
    /// The frame after it.
    next: Option<Frame>,
    decoder: Option<Decoder>,
    /// The size frames are made at, and the one wanted since a time.
    size: (usize, usize),
    resize: Option<((usize, usize), f64)>,
    /// All its frames have come.
    ended: bool,
    /// The first frame after a move hasn't come yet, and where that move was to.
    arriving: bool,
    target: f64,
    /// Where to go once it has: only the last place the slider was dragged to matters.
    wanted: Option<f64>,
    /// One step on is wanted, as soon as there's a frame for it.
    stepping: bool,
    pub playing: bool,
    pub finished: bool,
    pub looping: bool,
    /// The part that's played; None for all of it.
    pub part: Option<(f64, f64)>,
    speed: f32,
    gain: f32,
    clock: Clock,
    sound: Option<Sound>,
    /// The sound is waiting for the picture.
    held: bool,
    idle: Option<f64>,
    pub trouble: Option<String>,
    /// With no speakers asked for: for pictures of the window.
    pub silent: bool,
    pub zoom: f32,
}

impl Player {
    pub fn new(video: Video, at: f64) -> Player {
        Player {
            video,
            at,
            texture: None,
            next: None,
            decoder: None,
            size: (0, 0),
            resize: None,
            ended: false,
            arriving: false,
            target: at,
            wanted: None,
            stepping: false,
            playing: false,
            finished: false,
            looping: false,
            part: None,
            speed: 1.0,
            gain: 1.0,
            clock: Clock::Waiting,
            sound: None,
            held: false,
            idle: None,
            trouble: None,
            silent: false,
            zoom: 0.0,
        }
    }

    pub fn length(&self) -> f64 {
        self.video.info.seconds
    }

    pub fn speed(&self) -> f32 {
        self.speed
    }

    /// Whether it's being heard.
    pub fn sounding(&self) -> bool {
        self.playing && self.gain > 0.0 && self.video.info.sound.is_some()
    }

    pub fn set_gain(&mut self, gain: f32) {
        if self.gain != gain {
            self.gain = gain;
            if let Some(sound) = &self.sound {
                lock(&sound.shared).gain = gain;
            }
        }
    }

    /// The part that's played, from its start to its end.
    fn bounds(&self) -> (f64, f64) {
        self.part.unwrap_or((0.0, f64::INFINITY))
    }

    /// Plays on from here, or from the start again when it has come to the end.
    pub fn play(&mut self, ctx: &egui::Context) {
        let (start, end) = self.bounds();
        if self.finished || self.at < start - SAME || self.at >= end - SAME {
            self.go_to(start, ctx);
        }
        self.playing = true;
        self.finished = false;
        self.stepping = false;
        ctx.request_repaint();
    }

    pub fn pause(&mut self) {
        self.playing = false;
        self.held = false;
        match &self.sound {
            Some(sound) => sound.set_paused(true),
            None => self.clock = Clock::Waiting,
        }
    }

    /// Goes to a time, and shows the frame that's on the screen then. It plays on from there if it was playing.
    pub fn go_to(&mut self, at: f64, ctx: &egui::Context) {
        let at = at.clamp(0.0, self.length().max(0.0));
        (self.finished, self.stepping) = (false, false);
        self.silence();
        self.at = at;
        if self.arriving && self.decoder.is_some() {
            // One move at a time, so dragging the slider doesn't start an FFmpeg for every place it passes.
            self.wanted = Some(at);
        } else {
            self.start(at, ctx);
        }
    }

    /// The frame before the one shown, or the one after.
    pub fn step(&mut self, forwards: bool, ctx: &egui::Context) {
        self.pause();
        self.silence();
        self.finished = false;
        if !forwards {
            if self.at > SAME {
                self.go_to(self.at - 2.0 * SAME, ctx);
            }
        } else if !self.arriving {
            self.stepping = true;
            if self.decoder.is_none() && !self.ended {
                self.start(self.at, ctx);
            }
            ctx.request_repaint();
        }
    }

    pub fn set_speed(&mut self, speed: f32) {
        self.speed = speed;
        self.silence();
    }

    fn silence(&mut self) {
        self.sound = None;
        self.clock = Clock::Waiting;
        self.held = false;
    }

    fn start(&mut self, at: f64, ctx: &egui::Context) {
        self.wanted = None;
        self.next = None;
        self.ended = false;
        self.idle = None;
        self.decoder = None;
        self.target = at;
        if self.video.info.picture.is_none() {
            (self.at, self.ended) = (at, true);
            return;
        }
        if self.size == (0, 0) {
            // It isn't known how big it's shown yet: `tick` starts it.
            self.at = at;
            return;
        }
        self.arriving = true;
        self.decoder = Some(Decoder::open(&self.video, self.size, at, ctx.clone()));
    }

    /// The next frame, if it has come.
    fn take(&mut self) -> Option<Frame> {
        if self.next.is_none() {
            match self.decoder.as_ref()?.frames.try_recv() {
                Ok(Said::Frame(frame)) => self.next = Some(frame),
                Ok(Said::End) => self.ended = true,
                Ok(Said::Trouble(why)) => {
                    self.trouble = Some(why);
                    self.ended = true;
                }
                Err(TryRecvError::Disconnected) => self.ended = true,
                Err(TryRecvError::Empty) => {}
            }
            if self.ended {
                self.decoder = None;
            }
        }
        self.next.take()
    }

    fn show(&mut self, frame: Frame, ctx: &egui::Context) {
        let options = egui::TextureOptions::LINEAR;
        self.at = frame.at.max(0.0);
        match &mut self.texture {
            Some(texture) => texture.set(frame.image, options),
            None => self.texture = Some(ctx.load_texture("video", frame.image, options)),
        }
    }

    /// The time in the video by the clock, at the window's time `now`.
    fn clock(&self, now: f64) -> Option<f64> {
        match &self.clock {
            Clock::Waiting => None,
            Clock::Window { at, since } => Some(at + (now - since) * f64::from(self.speed)),
            Clock::Sound => self.sound.as_ref()?.position(),
        }
    }

    /// Where it is, for the slider: by the clock while it plays.
    pub fn position(&self, now: f64) -> f64 {
        let at = if self.playing && !self.held { self.clock(now).unwrap_or(self.at).max(self.at) } else { self.at };
        at.min(self.length())
    }

    /// Moves on to the window's time `now`, with the picture `size` pixels big on the screen. Returns how long until it's
    /// to be drawn again, if it is.
    pub fn tick(&mut self, now: f64, size: (usize, usize), ctx: &egui::Context) -> Option<f64> {
        let mut again: Option<f64> = None;
        let mut sooner = |wait: f64| again = Some(again.map_or(wait, |a| a.min(wait)));
        if self.video.info.picture.is_some() {
            self.fit_size(now, size, ctx, &mut sooner);
        }
        if self.arriving {
            if let Some(frame) = self.take() {
                self.show(frame, ctx);
                // The sound can begin before the picture does.
                self.at = self.at.min(self.target);
                self.arriving = false;
            } else if self.ended {
                self.arriving = false;
            }
            if !self.arriving
                && let Some(at) = self.wanted.take()
            {
                self.start(at, ctx);
            }
        }
        if self.stepping && !self.arriving {
            match self.take() {
                Some(frame) => {
                    self.show(frame, ctx);
                    self.stepping = false;
                }
                None if self.ended => self.stepping = false,
                None => {}
            }
        }
        if self.playing {
            if !self.arriving {
                let wait = self.play_on(now, ctx);
                if self.playing {
                    sooner(wait);
                }
            }
        } else if (self.decoder.is_some() || self.sound.is_some()) && !self.arriving && !self.stepping {
            let since = *self.idle.get_or_insert(now);
            if now - since >= IDLE {
                self.decoder = None;
                self.next = None;
                self.silence();
            } else {
                sooner(since + IDLE - now);
            }
        }
        if self.playing {
            self.idle = None;
        }
        again
    }

    /// Sees that the frames are made at the size they're shown, once that has settled.
    fn fit_size(&mut self, now: f64, size: (usize, usize), ctx: &egui::Context, sooner: &mut impl FnMut(f64)) {
        if size == self.size || size.0 == 0 || size.1 == 0 {
            self.resize = None;
            return;
        }
        if self.size != (0, 0) {
            let since = match self.resize {
                Some((to, since)) if to == size => since,
                _ => {
                    self.resize = Some((size, now));
                    now
                }
            };
            if now - since < 0.25 {
                sooner(since + 0.25 - now);
                return;
            }
        }
        (self.size, self.resize) = (size, None);
        let at = self.wanted.unwrap_or_else(|| if self.arriving { self.at } else { self.position(now) });
        self.start(at, ctx);
    }

    /// Plays on to `now`, and returns how long until the next frame is due.
    fn play_on(&mut self, now: f64, ctx: &egui::Context) -> f64 {
        const SOON: f64 = 0.01;
        if self.decoder.is_none() && !self.ended && self.next.is_none() {
            self.start(self.at, ctx);
            return SOON;
        }
        if matches!(self.clock, Clock::Waiting) {
            self.clock = Clock::Window { at: self.at, since: now };
            if self.video.info.sound.is_some() && !self.silent {
                self.sound = Sound::open(&self.video, self.at, self.speed, self.gain);
                if self.sound.is_some() {
                    self.clock = Clock::Sound;
                }
            }
        }
        if let (Some(sound), false) = (&self.sound, self.held) {
            sound.set_paused(false);
        }
        if self.held {
            // The sound waited for the picture; now there's some again.
            self.next = self.take();
            if self.next.is_none() && !self.ended {
                return SOON;
            }
            self.held = false;
            match &self.sound {
                Some(sound) => sound.set_paused(false),
                None => self.clock = Clock::Window { at: self.at, since: now },
            }
        }
        let Some(at) = self.clock(now) else { return SOON };
        // Every frame that's due by now; only the last of them is shown.
        let mut due = None;
        while let Some(frame) = self.take() {
            if frame.at > at + SAME {
                self.next = Some(frame);
                break;
            }
            due = Some(frame);
        }
        if let Some(frame) = due {
            self.show(frame, ctx);
        }
        let (start, end) = self.bounds();
        let rate = self.video.info.picture.as_ref().map_or(25.0, |p| p.rate);
        let over = at >= end - SAME || (self.ended && self.next.is_none() && at >= self.length().max(self.at + 1.0 / rate) - SAME);
        if over {
            self.silence();
            if self.looping {
                self.start(start, ctx);
                return SOON;
            }
            (self.playing, self.finished) = (false, true);
            return SOON;
        }
        match &self.next {
            Some(frame) => ((frame.at - at) / f64::from(self.speed)).clamp(0.001, 0.1),
            None if self.ended => 0.05,
            None => {
                if at - self.at > BEHIND.max(2.0 / rate) {
                    self.held = true;
                    if let Some(sound) = &self.sound {
                        sound.set_paused(true);
                    }
                }
                SOON
            }
        }
    }

    /// Whether there's still something to wait for, for a picture of the window.
    pub fn busy(&self) -> bool {
        self.trouble.is_none() && self.video.info.picture.is_some() && (self.texture.is_none() || self.arriving || self.stepping)
    }

    /// Draws the frame that's on, and sees to its being drawn again when the next is due.
    pub fn paint(&mut self, ui: &egui::Ui, rect: egui::Rect) {
        let (now, scale) = (ui.input(|i| i.time), ui.ctx().pixels_per_point());
        let size = self.size_for((rect.width() * scale, rect.height() * scale));
        if let Some(wait) = self.tick(now, size, ui.ctx()) {
            ui.ctx().request_repaint_after(Duration::from_secs_f64(wait.max(0.0)));
        }
        if let Some(texture) = &self.texture {
            let all = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            ui.painter().image(texture.id(), rect, all, Color32::WHITE);
        }
    }

    /// The size to make frames at to be seen this big: no bigger than the video, and in steps, so that a panel being
    /// dragged wider doesn't start again at every pixel.
    fn size_for(&self, (w, h): (f32, f32)) -> (usize, usize) {
        let Some(picture) = &self.video.info.picture else { return (0, 0) };
        let (full_w, full_h) = picture.shown_size();
        let share = (w / full_w as f32).max(h / full_h as f32).clamp(0.0, 1.0);
        let wide = ((full_w as f32 * share / 32.0).ceil() as usize * 32).clamp(1, full_w);
        (wide, (full_h * wide).div_ceil(full_w).clamp(1, full_h))
    }

    /// Waits until the frame wanted is on the screen, for tests.
    #[cfg(test)]
    pub fn settle(&mut self, now: f64, size: (usize, usize), ctx: &egui::Context) {
        for _ in 0..4000 {
            self.tick(now, size, ctx);
            if !self.busy() {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the frame never came: {:?}", self.trouble);
    }

    #[cfg(test)]
    pub fn size(&self) -> (usize, usize) {
        self.size
    }
}

/// A video being looked into on a thread of its own, and then its player.
pub enum Opening {
    /// Asked at a time, for a slow one to be explained.
    Asking(Receiver<Result<Video, String>>, Instant),
    Ready(Box<Player>),
    Failed(String),
}

impl Opening {
    pub fn start(tools: Tools, path: &Path, ctx: &egui::Context) -> Opening {
        let (send, answer) = channel();
        let (path, ctx) = (path.to_path_buf(), ctx.clone());
        std::thread::spawn(move || {
            let asked = ffmpeg::probe(&tools, &path).map(|info| {
                // Asked here, so nothing waits for it later.
                ffmpeg::abilities(&tools);
                Video { tools, path, info: Arc::new(info) }
            });
            let _ = send.send(asked);
            ctx.request_repaint();
        });
        Opening::Asking(answer, Instant::now())
    }

    /// Takes the answer in when it has come, to start at a time.
    pub fn poll(&mut self, at: f64) {
        if let Opening::Asking(answer, _) = self {
            *self = match answer.try_recv() {
                Ok(Ok(video)) => Opening::Ready(Box::new(Player::new(video, at))),
                Ok(Err(why)) => Opening::Failed(why),
                Err(TryRecvError::Disconnected) => Opening::Failed(tr("FFmpeg's answer couldn't be read.").to_string()),
                Err(TryRecvError::Empty) => return,
            };
        }
    }

    /// What's said while it's waited for. On one PC, winget's FFmpeg 9.1 takes 21 seconds
    /// to start about once a minute, whatever it's asked.
    pub fn waiting(&self) -> &'static str {
        match self {
            Opening::Asking(_, since) if since.elapsed() > Duration::from_secs(3) => tr("Waiting for FFmpeg, which is slow to start this time\u{2026}"),
            _ => tr("Reading the video\u{2026}"),
        }
    }

    pub fn player(&mut self) -> Option<&mut Player> {
        if let Opening::Ready(player) = self { Some(player) } else { None }
    }

    pub fn busy(&self) -> bool {
        match self {
            Opening::Asking(..) => true,
            Opening::Ready(player) => player.busy(),
            Opening::Failed(_) => false,
        }
    }
}

#[cfg(test)]
#[path = "video_play_tests.rs"]
mod tests;
