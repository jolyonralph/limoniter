//! The Read a tape recording box: a sound file (or an input: a microphone or line input, listened to live) read into
//! a tape image. It shows the recording's waveform with each block marked good or bad, the block list with the bytes
//! of the one chosen, and the options the reading can be made again with.

use crate::tape_read::{self, Block, EdgeFinder, Edges, Machine, Options, Reading};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};
use eframe::egui::{self, Color32, RichText, Sense, Stroke, Ui, vec2};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// What the box asks the window to do, which needs a dialog or a file.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Asked {
    Browse,
    SaveImage,
    SaveFiles,
    OpenImage,
    SaveWav,
    Repair,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Source {
    File,
    Input,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Pick {
    Auto,
    Left,
    Right,
    Both,
}

impl Pick {
    fn name(self) -> &'static str {
        match self {
            Pick::Auto => crate::i18n::tr("The louder"),
            Pick::Left => crate::i18n::tr("Left"),
            Pick::Right => crate::i18n::tr("Right"),
            Pick::Both => crate::i18n::tr("Both mixed"),
        }
    }
}

/// What the input callbacks hand over, and what they're told.
#[derive(Default)]
struct Shared {
    left: Vec<f32>,
    right: Vec<f32>,
    stereo: bool,
    /// The loudest sample since the meter last looked.
    peak: f32,
    /// Which channel is listened to, and heard through the monitor.
    pick: Option<Pick>,
    monitor: VecDeque<f32>,
    monitor_on: bool,
    monitor_gain: f32,
    error: Option<String>,
}

fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// An input being listened to.
struct Live {
    shared: Arc<Mutex<Shared>>,
    _input: cpal::Stream,
    _monitor: Option<cpal::Stream>,
    rate: u32,
    finder: EdgeFinder,
    /// What's been recorded, a list a channel, all of it, so it can be saved and read again.
    captured: [Vec<f32>; 2],
    stereo: bool,
    pick: Pick,
    meter: f32,
    last_read: std::time::Instant,
}

/// The names of the inputs the system has.
pub fn input_names() -> Vec<String> {
    // A test never reaches the system's inputs (as on a computer with none).
    if cfg!(test) {
        return Vec::new();
    }
    let host = cpal::default_host();
    host.input_devices().map(|devices| devices.map(|d| d.to_string()).collect()).unwrap_or_default()
}

fn input_callback<T: SizedSample>(device: &cpal::Device, config: &cpal::StreamConfig, shared: Arc<Mutex<Shared>>) -> Result<cpal::Stream, String>
where
    f32: FromSample<T>,
{
    let channels = usize::from(config.channels).max(1);
    let failed = shared.clone();
    device
        .build_input_stream::<T, _, _>(
            *config,
            move |data: &[T], _| {
                let mut s = lock(&shared);
                for frame in data.chunks(channels) {
                    let l = f32::from_sample_(frame[0]);
                    let r = if channels > 1 { f32::from_sample_(frame[1]) } else { l };
                    s.left.push(l);
                    if s.stereo {
                        s.right.push(r);
                    }
                    s.peak = s.peak.max(l.abs()).max(r.abs());
                    if s.monitor_on {
                        let heard = match s.pick {
                            Some(Pick::Left) => l,
                            Some(Pick::Right) => r,
                            _ => (l + r) / 2.0,
                        };
                        let gain = s.monitor_gain;
                        s.monitor.push_back(heard * gain);
                        if s.monitor.len() > 48_000 {
                            s.monitor.pop_front();
                        }
                    }
                }
            },
            move |e| lock(&failed).error = Some(e.to_string()),
            None,
        )
        .map_err(|e| crate::i18n::tf!("The input wouldn't open ({e})."))
}

/// What the monitor plays: the input as it comes, to the speakers, which isn't what's decoded.
fn monitor_stream(shared: Arc<Mutex<Shared>>, in_rate: u32) -> Result<cpal::Stream, String> {
    let (device, config) = crate::sound_device::speakers(crate::i18n::tr("There's no sound device to play through."))?;
    let format = config.sample_format();
    let config: cpal::StreamConfig = config.config();
    let channels = usize::from(config.channels).max(1);
    let step = f64::from(in_rate) / f64::from(config.sample_rate);
    fn build<T: SizedSample + FromSample<f32>>(device: &cpal::Device, config: &cpal::StreamConfig, shared: Arc<Mutex<Shared>>, channels: usize, step: f64) -> Result<cpal::Stream, String> {
        let mut along = 0.0f64;
        let mut last = 0.0f32;
        device
            .build_output_stream::<T, _, _>(
                *config,
                move |data: &mut [T], _| {
                    let mut s = lock(&shared);
                    for frame in data.chunks_mut(channels) {
                        along += step;
                        while along >= 1.0 {
                            along -= 1.0;
                            last = s.monitor.pop_front().unwrap_or(0.0);
                        }
                        for out in frame.iter_mut() {
                            *out = T::from_sample(last.clamp(-1.0, 1.0));
                        }
                    }
                },
                |_| {},
                None,
            )
            .map_err(|e| crate::i18n::tf!("The sound device wouldn't play ({e})."))
    }
    let stream = match format {
        SampleFormat::F32 => build::<f32>(&device, &config, shared, channels, step),
        SampleFormat::I16 => build::<i16>(&device, &config, shared, channels, step),
        SampleFormat::U16 => build::<u16>(&device, &config, shared, channels, step),
        SampleFormat::I32 => build::<i32>(&device, &config, shared, channels, step),
        other => Err(crate::i18n::tf!("The sound device wants samples as {other}, which Limoniter doesn't make.")),
    }?;
    stream.play().map_err(|e| crate::i18n::tf!("The sound device wouldn't start ({e})."))?;
    Ok(stream)
}

impl Live {
    fn start(name: &str, pick: Pick, monitor: bool, gain: f32, options: &Options) -> Result<Live, String> {
        if cfg!(test) {
            return Err(crate::i18n::tr("There's no microphone or line input on this computer.").into());
        }
        let host = cpal::default_host();
        let device = host
            .input_devices()
            .map_err(|e| crate::i18n::tf!("The system's inputs couldn't be listed ({e})."))?
            .find(|d| d.to_string() == name)
            .or_else(|| host.default_input_device())
            .ok_or(crate::i18n::tr("There's no microphone or line input on this computer."))?;
        let config = device.default_input_config().map_err(|e| crate::i18n::tf!("The input can't be used ({e})."))?;
        let format = config.sample_format();
        let rate = config.sample_rate();
        let stereo = config.channels() > 1;
        let config: cpal::StreamConfig = config.config();
        let shared = Arc::new(Mutex::new(Shared { stereo, pick: Some(pick), monitor_on: monitor, monitor_gain: gain, ..Shared::default() }));
        let input = match format {
            SampleFormat::F32 => input_callback::<f32>(&device, &config, shared.clone()),
            SampleFormat::I16 => input_callback::<i16>(&device, &config, shared.clone()),
            SampleFormat::U16 => input_callback::<u16>(&device, &config, shared.clone()),
            SampleFormat::I32 => input_callback::<i32>(&device, &config, shared.clone()),
            other => Err(crate::i18n::tf!("The input gives samples as {other}, which Limoniter doesn't read.")),
        }?;
        input.play().map_err(|e| crate::i18n::tf!("The input wouldn't start ({e})."))?;
        let monitor_stream = monitor_stream(shared.clone(), rate).ok();
        Ok(Live { shared, _input: input, _monitor: monitor_stream, rate, finder: EdgeFinder::new(rate, options), captured: [Vec::new(), Vec::new()], stereo, pick, meter: 0.0, last_read: std::time::Instant::now() })
    }

    /// The samples that have come since last time, taken into the edge finder and kept.
    fn take(&mut self) -> usize {
        let (left, right, peak) = {
            let mut s = lock(&self.shared);
            (std::mem::take(&mut s.left), std::mem::take(&mut s.right), std::mem::take(&mut s.peak))
        };
        self.meter = (self.meter * 0.8).max(peak);
        let mono: Vec<f32> = match (self.pick, self.stereo) {
            (Pick::Right, true) => right.clone(),
            (Pick::Both, true) | (Pick::Auto, true) => left.iter().zip(&right).map(|(a, b)| (a + b) / 2.0).collect(),
            _ => left.clone(),
        };
        self.finder.push(&mono);
        let count = left.len();
        self.captured[0].extend(left);
        if self.stereo {
            self.captured[1].extend(right);
        }
        count
    }
}

/// A min and max for each stretch of samples, to draw a long recording quickly.
const BLOCK: usize = 256;

fn peaks(samples: &[f32], from: usize, into: &mut Vec<(f32, f32)>) {
    for chunk in samples[from..].chunks(BLOCK) {
        into.push(chunk.iter().fold((0.0f32, 0.0f32), |(lo, hi), &x| (lo.min(x), hi.max(x))));
    }
}

/// The box's state.
pub struct TapeReader {
    source: Source,
    pub name: String,
    recording: Option<tape_read::Recording>,
    pick: Pick,
    pub options: Options,
    /// None for "find by itself".
    machine: Option<Machine>,
    /// 0 try both, 1 as it is, 2 turned over.
    polarity: u8,
    mono: Vec<f32>,
    rate: u32,
    peaks: Vec<(f32, f32)>,
    edges: Edges,
    pub reading: Option<Reading>,
    selected: Option<usize>,
    view: (f64, f64),
    pub status: String,
    dirty: bool,
    inputs: Vec<String>,
    input_pick: usize,
    live: Option<Live>,
    monitor: bool,
    gain: f32,
    wanted_start: bool,
    problem: Option<String>,
}

impl Default for TapeReader {
    fn default() -> Self {
        TapeReader {
            source: Source::File,
            name: String::new(),
            recording: None,
            pick: Pick::Auto,
            options: Options::default(),
            machine: None,
            polarity: 0,
            mono: Vec::new(),
            rate: 44_100,
            peaks: Vec::new(),
            edges: Edges::default(),
            reading: None,
            selected: None,
            view: (0.0, 1.0),
            status: String::new(),
            dirty: false,
            inputs: Vec::new(),
            input_pick: 0,
            live: None,
            monitor: false,
            gain: 0.7,
            wanted_start: false,
            problem: None,
        }
    }
}

impl TapeReader {
    /// A recording brought in from a sound file's bytes.
    pub fn set_file(&mut self, name: &str, bytes: &[u8]) -> Result<(), String> {
        let recording = tape_read::load(bytes, name)?;
        self.live = None;
        self.source = Source::File;
        self.name = name.to_string();
        self.rate = recording.rate;
        self.recording = Some(recording);
        self.dirty = true;
        Ok(())
    }

    pub fn listening(&self) -> bool {
        self.live.is_some()
    }

    pub fn working(&self) -> bool {
        self.live.is_some()
    }

    fn options_now(&self) -> Options {
        let mut o = self.options.clone();
        o.machine = self.machine;
        o.invert = match self.polarity {
            1 => Some(false),
            2 => Some(true),
            _ => None,
        };
        o
    }

    /// The recording read again with the options as they are.
    fn process(&mut self) {
        self.dirty = false;
        let Some(recording) = &self.recording else { return };
        let which = match self.pick {
            Pick::Left => Some(0),
            Pick::Right => Some(1),
            _ => None,
        };
        self.mono = if self.pick == Pick::Both && recording.channels.len() > 1 {
            recording.channels[0].iter().zip(&recording.channels[1]).map(|(a, b)| (a + b) / 2.0).collect()
        } else {
            recording.channels[tape_read::better_channel(recording, which)].clone()
        };
        self.peaks.clear();
        peaks(&self.mono, 0, &mut self.peaks);
        let options = self.options_now();
        self.edges = tape_read::edges(&self.mono, recording.rate, &options);
        self.reading = Some(tape_read::read(&self.edges, &options));
        self.selected = None;
        self.view = (0.0, self.mono.len() as f64 / f64::from(recording.rate));
        self.say();
    }

    fn say(&mut self) {
        if let Some(reading) = &self.reading {
            self.status = reading.summary();
            if !reading.others.is_empty() {
                let others: Vec<&str> = reading.others.iter().map(|(m, _)| m.name()).collect();
                self.status = crate::i18n::tf!("{} Something that looks like {} was also heard.", self.status, others.join(", "));
            }
        }
    }

    /// What the listening has so far: the tape read from the edges that have come.
    fn listen(&mut self, ui: &Ui) {
        let options = self.options_now();
        let Some(live) = &mut self.live else { return };
        let before = live.captured[0].len();
        live.take();
        let grew = live.captured[0].len() > before;
        let error = lock(&live.shared).error.take();
        if let Some(error) = error {
            self.problem = Some(crate::i18n::tf!("The input stopped: {error}"));
            self.live = None;
            return;
        }
        let seconds = live.finder.seconds();
        let due = live.last_read.elapsed().as_millis() > 400;
        let edges_now = if due {
            live.last_read = std::time::Instant::now();
            Some(live.finder.edges.clone())
        } else {
            None
        };
        if grew {
            self.mono_live_peaks();
        }
        if let Some(edges) = edges_now {
            self.reading = Some(tape_read::read(&edges, &options));
            self.edges = edges;
            self.say_live();
        }
        self.view = ((seconds - 20.0).max(0.0), seconds.max(1.0));
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(80));
    }

    fn mono_live_peaks(&mut self) {
        let Some(live) = &self.live else { return };
        let done = self.mono.len();
        let all = &live.captured[0];
        let stereo = live.stereo;
        let new: Vec<f32> = match (live.pick, stereo) {
            (Pick::Right, true) => live.captured[1][done..].to_vec(),
            (Pick::Both | Pick::Auto, true) => all[done..].iter().zip(&live.captured[1][done..]).map(|(a, b)| (a + b) / 2.0).collect(),
            _ => all[done..].to_vec(),
        };
        self.mono.extend(new);
        let from = (self.peaks.len() * BLOCK).min(self.mono.len());
        self.peaks.truncate(from / BLOCK);
        peaks(&self.mono, from, &mut self.peaks);
    }

    /// "Listening… pilot found… loading BYTES…": what the tape is doing now.
    fn say_live(&mut self) {
        let Some(live) = &self.live else { return };
        let now = live.finder.seconds();
        let mut text = crate::i18n::tf!("Listening, {} so far.", crate::sound::clock(now));
        if let Some(reading) = &self.reading {
            let heard = reading.summary();
            if let Some(last) = reading.blocks.last() {
                if now - last.end < 1.5 {
                    text = crate::i18n::tf!("Loading {}\u{2026} {heard}", last.label);
                } else if self.tone_now() {
                    text = crate::i18n::tf!("Pilot found\u{2026} {heard}");
                } else {
                    text = crate::i18n::tf!("Listening, {} so far. {heard}", crate::sound::clock(now));
                }
            } else if self.tone_now() {
                text = crate::i18n::tr("Pilot found\u{2026}").to_string();
            }
        }
        self.status = text;
    }

    /// Whether the last hundred or so pulses are all about the same length: a tape's pilot tone or carrier.
    fn tone_now(&self) -> bool {
        let t = &self.edges.times;
        if t.len() < 120 {
            return false;
        }
        let recent: Vec<f64> = t[t.len() - 100..].windows(2).map(|w| w[1] - w[0]).collect();
        let mean = recent.iter().sum::<f64>() / recent.len() as f64;
        mean > 0.0 && recent.iter().filter(|p| (**p - mean).abs() < 0.2 * mean).count() > 90 && self.live.as_ref().is_some_and(|l| l.finder.seconds() - t[t.len() - 1] < 0.3)
    }

    fn start(&mut self) {
        self.problem = None;
        let Some(name) = self.inputs.get(self.input_pick).cloned() else {
            self.problem = Some(crate::i18n::tr("There's no microphone or line input on this computer.").to_string());
            return;
        };
        let pick = if self.pick == Pick::Auto { Pick::Left } else { self.pick };
        self.pick = pick;
        match Live::start(&name, pick, self.monitor, self.gain, &self.options_now()) {
            Ok(live) => {
                self.rate = live.rate;
                self.recording = None;
                self.mono.clear();
                self.peaks.clear();
                self.edges = Edges::default();
                self.reading = None;
                self.selected = None;
                self.name = crate::i18n::tf!("Recording from {name}");
                self.live = Some(live);
            }
            Err(why) => self.problem = Some(why),
        }
    }

    /// Stops listening: what was heard becomes a recording, read in full and to be read again with other options.
    /// Whether the input is being heard through the speakers.
    pub fn monitoring(&self) -> bool {
        self.live.is_some() && self.monitor
    }

    /// Turns the monitor off (a newer sound has the speakers); listening carries on.
    pub fn stop_monitor(&mut self) {
        self.monitor = false;
        if let Some(live) = &self.live {
            let mut s = lock(&live.shared);
            s.monitor_on = false;
            s.monitor.clear();
        }
    }

    fn stop(&mut self) {
        let Some(live) = self.live.take() else { return };
        let mut channels = vec![live.captured[0].clone()];
        if live.stereo {
            channels.push(live.captured[1].clone());
        }
        self.recording = Some(tape_read::Recording { rate: live.rate, channels });
        self.dirty = true;
    }

    /// The recording as a 16-bit WAV, to keep.
    pub fn wav(&self) -> Option<Vec<u8>> {
        let (rate, channels): (u32, Vec<&Vec<f32>>) = if let Some(live) = &self.live {
            (live.rate, if live.stereo { vec![&live.captured[0], &live.captured[1]] } else { vec![&live.captured[0]] })
        } else {
            let r = self.recording.as_ref()?;
            (r.rate, r.channels.iter().collect())
        };
        let frames = channels.first()?.len();
        let count = channels.len() as u32;
        let mut out = Vec::with_capacity(44 + frames * channels.len() * 2);
        out.extend(b"RIFF");
        out.extend((36 + frames as u32 * count * 2).to_le_bytes());
        out.extend(b"WAVEfmt ");
        out.extend(16u32.to_le_bytes());
        out.extend(1u16.to_le_bytes());
        out.extend((count as u16).to_le_bytes());
        out.extend(rate.to_le_bytes());
        out.extend((rate * count * 2).to_le_bytes());
        out.extend(((count * 2) as u16).to_le_bytes());
        out.extend(16u16.to_le_bytes());
        out.extend(b"data");
        out.extend((frames as u32 * count * 2).to_le_bytes());
        for i in 0..frames {
            for c in &channels {
                out.extend(((c.get(i).copied().unwrap_or(0.0).clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
            }
        }
        Some(out)
    }

    /// The tape image of what's been read, with its ending and kind.
    pub fn image(&self) -> Option<(&'static str, String, Vec<u8>, Vec<String>)> {
        let reading = self.reading.as_ref()?;
        tape_read::image(reading, &self.edges).map(|i| (i.ending, i.kind, i.bytes, i.notes))
    }

    /// The files found on the tape, with whether each read right.
    pub fn files(&self) -> Vec<(String, Vec<u8>, bool)> {
        self.reading.as_ref().map_or_else(Vec::new, |r| tape_read::files(r).into_iter().map(|f| (f.name, f.bytes, f.good)).collect())
    }

    /// Mends this reading's bad blocks from another recording of the same tape, read with the same options.
    pub fn repair_with(&mut self, name: &str, bytes: &[u8]) -> Result<String, String> {
        let other = tape_read::load(bytes, name)?;
        let options = self.options_now();
        let channel = tape_read::better_channel(&other, None);
        let edges = tape_read::edges(&other.channels[channel], other.rate, &options);
        let theirs = tape_read::read(&edges, &options);
        let Some(mine) = self.reading.as_mut() else {
            return Err(crate::i18n::tr("Read a recording first.").to_string());
        };
        let done = tape_read::repair(mine, &theirs);
        self.say();
        Ok(format!("{}\n\n{}", crate::i18n::tf!("{name}: {}", theirs.summary()), done.notes.join("\n")))
    }

    pub fn has_recording(&self) -> bool {
        self.recording.is_some() || self.live.is_some()
    }

    /// Draws the box; what it asks of the window is returned.
    pub fn draw(&mut self, ui: &mut Ui) -> Option<Asked> {
        let mut asked = None;
        if self.live.is_some() {
            self.listen(ui);
        }
        if self.dirty {
            self.process();
        }
        let mut changed = false;
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tr("Read from"));
            let before = self.source;
            ui.selectable_value(&mut self.source, Source::File, crate::i18n::tr("A sound file"));
            ui.selectable_value(&mut self.source, Source::Input, crate::i18n::tr("Listen to an input"));
            if before != self.source && self.source == Source::Input && self.inputs.is_empty() {
                self.inputs = input_names();
            }
        });
        ui.separator();
        match self.source {
            Source::File => {
                ui.horizontal(|ui| {
                    if ui.button(crate::i18n::tr("Browse\u{2026}")).on_hover_text(crate::i18n::tr("Choose a recording: WAV, FLAC, Ogg or MP3")).clicked() {
                        asked = Some(Asked::Browse);
                    }
                    if self.name.is_empty() {
                        ui.label(RichText::new(crate::i18n::tr("No recording chosen yet.")).color(crate::theme::text_faint()));
                    } else {
                        ui.label(&self.name);
                        if let Some(r) = &self.recording {
                            ui.label(RichText::new(crate::i18n::tf!("{} \u{B7} {} Hz \u{B7} {}", crate::sound::clock(r.seconds()), r.rate, if r.channels.len() > 1 { crate::i18n::tr("stereo") } else { crate::i18n::tr("mono") })).color(crate::theme::text_faint()));
                        }
                    }
                });
            }
            Source::Input => self.draw_input(ui),
        }
        if let Some(problem) = &self.problem {
            ui.label(RichText::new(problem).color(crate::theme::git_deleted()));
        }
        ui.add_space(4.0);
        let listening = self.live.is_some();
        ui.horizontal_wrapped(|ui| {
            ui.label(crate::i18n::tr("Tape"));
            egui::ComboBox::from_id_salt("tape-machine").selected_text(self.machine.map_or(crate::i18n::tr("Find by itself"), Machine::name)).show_ui(ui, |ui| {
                changed |= ui.selectable_value(&mut self.machine, None, crate::i18n::tr("Find by itself")).changed();
                for m in Machine::ALL {
                    changed |= ui.selectable_value(&mut self.machine, Some(m), m.name()).changed();
                }
            });
            ui.label(crate::i18n::tr("Signal"));
            egui::ComboBox::from_id_salt("tape-polarity").selected_text(match self.polarity { 1 => crate::i18n::tr("As it is"), 2 => crate::i18n::tr("Turned over"), _ => crate::i18n::tr("Try both") }).show_ui(ui, |ui| {
                changed |= ui.selectable_value(&mut self.polarity, 0, crate::i18n::tr("Try both")).changed();
                changed |= ui.selectable_value(&mut self.polarity, 1, crate::i18n::tr("As it is")).changed();
                changed |= ui.selectable_value(&mut self.polarity, 2, crate::i18n::tr("Turned over")).changed();
            });
            ui.label(crate::i18n::tr("Level"));
            let mut percent = self.options.threshold * 100.0;
            if ui.add(egui::Slider::new(&mut percent, 5.0..=60.0).suffix("%")).on_hover_text(crate::i18n::tr("How far the signal has to go, as a share of the recent loudest sound, to count as an edge. Raise it for a hissy tape.")).changed() {
                self.options.threshold = percent / 100.0;
                changed = true;
            }
            changed |= ui.checkbox(&mut self.options.filter, crate::i18n::tr("Filter")).on_hover_text(crate::i18n::tr("Take out hum and hiss above and below what tape uses")).changed();
            ui.label(crate::i18n::tr("Speed"));
            let mut speed = self.options.speed * 100.0;
            if ui.add(egui::DragValue::new(&mut speed).range(50.0..=150.0).suffix("%").speed(0.1)).on_hover_text(crate::i18n::tr("For a tape recorded at the wrong speed. The reading follows small changes by itself.")).changed() {
                self.options.speed = speed / 100.0;
                changed = true;
            }
            if self.source == Source::File || !listening {
                ui.label(crate::i18n::tr("Channel"));
                egui::ComboBox::from_id_salt("tape-channel").selected_text(self.pick.name()).show_ui(ui, |ui| {
                    for p in [Pick::Auto, Pick::Left, Pick::Right, Pick::Both] {
                        changed |= ui.selectable_value(&mut self.pick, p, p.name()).changed();
                    }
                });
            }
        });
        if changed && self.recording.is_some() && !listening {
            self.dirty = true;
        }
        ui.add_space(4.0);
        if !self.status.is_empty() {
            ui.label(RichText::new(&self.status).strong());
        }
        self.draw_wave(ui);
        self.draw_blocks(ui);
        ui.add_space(6.0);
        let have = self.reading.as_ref().is_some_and(|r| r.real().count() > 0);
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(have, egui::Button::new(crate::i18n::tr("Save the tape image\u{2026}"))).on_hover_text(crate::i18n::tr("A .tzx, .cdt, .uef, .cas, .p, .o or Commodore .tap, as the machine's emulators read them")).clicked() {
                asked = Some(Asked::SaveImage);
            }
            if ui.add_enabled(have, egui::Button::new(crate::i18n::tr("Save the files\u{2026}"))).on_hover_text(crate::i18n::tr("The programs and files on the tape, each by itself")).clicked() {
                asked = Some(Asked::SaveFiles);
            }
            if ui.add_enabled(have, egui::Button::new(crate::i18n::tr("Open in the tape browser"))).on_hover_text(crate::i18n::tr("Open the tape image as a tape, to list its files and open them")).clicked() {
                asked = Some(Asked::OpenImage);
            }
            if ui.add_enabled(have && self.recording.is_some(), egui::Button::new(crate::i18n::tr("Repair from another recording\u{2026}"))).on_hover_text(crate::i18n::tr("Read a second recording of the same tape: a block that's bad here is taken from it if it read right there, and a block bad in both is joined byte by byte")).clicked() {
                asked = Some(Asked::Repair);
            }
            if ui.add_enabled(self.has_recording(), egui::Button::new(crate::i18n::tr("Save the recording as WAV\u{2026}"))).on_hover_text(crate::i18n::tr("Keep the sound, to read it again with other settings")).clicked() {
                asked = Some(Asked::SaveWav);
            }
        });
        asked
    }

    fn draw_input(&mut self, ui: &mut Ui) {
        let listening = self.live.is_some();
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(!listening, |ui| {
                if self.inputs.is_empty() {
                    ui.label(RichText::new(crate::i18n::tr("No microphone or line input was found.")).color(crate::theme::text_faint()));
                } else {
                    let shown = self.inputs.get(self.input_pick).cloned().unwrap_or_default();
                    egui::ComboBox::from_id_salt("tape-input").width(260.0).selected_text(shown).show_ui(ui, |ui| {
                        for (n, name) in self.inputs.clone().iter().enumerate() {
                            ui.selectable_value(&mut self.input_pick, n, name);
                        }
                    });
                }
                if ui.button(crate::i18n::tr("Look again")).on_hover_text(crate::i18n::tr("List the system's inputs again")).clicked() {
                    self.inputs = input_names();
                    self.input_pick = 0;
                }
                ui.label(crate::i18n::tr("Channel"));
                egui::ComboBox::from_id_salt("tape-live-channel").selected_text(self.pick.name()).show_ui(ui, |ui| {
                    for p in [Pick::Left, Pick::Right, Pick::Both] {
                        ui.selectable_value(&mut self.pick, p, p.name());
                    }
                });
            });
            if let Some(live) = &self.live {
                ui.label(crate::i18n::tf!("{} Hz", live.rate));
            }
        });
        ui.horizontal(|ui| {
            if self.live.is_none() {
                if ui.add_enabled(!self.inputs.is_empty(), egui::Button::new(crate::i18n::tr("\u{25CF} Start"))).on_hover_text(crate::i18n::tr("Start listening: play the tape now")).clicked() {
                    self.wanted_start = true;
                }
            } else if ui.button(crate::i18n::tr("\u{25A0} Stop")).on_hover_text(crate::i18n::tr("Stop listening; the tape image is ready to save")).clicked() {
                self.stop();
            }
            let mut monitor = self.monitor;
            if ui.checkbox(&mut monitor, crate::i18n::tr("Monitor")).on_hover_text(crate::i18n::tr("Hear the input through the speakers while it records. This isn't what's read.")).changed() {
                self.monitor = monitor;
                if let Some(live) = &self.live {
                    let mut s = lock(&live.shared);
                    s.monitor_on = monitor;
                    s.monitor.clear();
                }
            }
            if ui.add(egui::Slider::new(&mut self.gain, 0.0..=1.5).show_value(false)).on_hover_text(crate::i18n::tr("The monitor's level")).changed()
                && let Some(live) = &self.live
            {
                lock(&live.shared).monitor_gain = self.gain;
            }
            // The input level, as a meter.
            let level = self.live.as_ref().map_or(0.0, |l| l.meter.clamp(0.0, 1.0));
            let (rect, _) = ui.allocate_exact_size(vec2(160.0, 12.0), Sense::hover());
            ui.painter().rect_filled(rect, 2.0, crate::theme::field());
            let mut fill = rect;
            fill.set_width(rect.width() * level);
            ui.painter().rect_filled(fill, 2.0, if level > 0.95 { crate::theme::git_deleted() } else { crate::theme::git_added() });
            ui.label(RichText::new(crate::i18n::tr("Input level")).color(crate::theme::text_faint()));
        });
        if self.wanted_start {
            self.wanted_start = false;
            self.start();
        }
    }

    fn draw_wave(&mut self, ui: &mut Ui) {
        let width = ui.available_width().max(200.0);
        let (response, painter) = ui.allocate_painter(vec2(width, 130.0), Sense::click_and_drag());
        let rect = response.rect;
        painter.rect_filled(rect, 2.0, crate::theme::field());
        let total = self.mono.len() as f64 / f64::from(self.rate.max(1));
        if self.mono.is_empty() || total <= 0.0 {
            painter.text(rect.center(), egui::Align2::CENTER_CENTER, if self.live.is_some() { crate::i18n::tr("Waiting for sound\u{2026}") } else { crate::i18n::tr("The recording's waveform shows here.") }, egui::FontId::proportional(13.0), crate::theme::text_faint());
            return;
        }
        // Zoom with the wheel around the pointer, move by dragging.
        let (t0, t1) = self.view;
        let span = (t1 - t0).max(0.001);
        if let Some(pos) = response.hover_pos() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll != 0.0 {
                let at = t0 + span * f64::from((pos.x - rect.left()) / rect.width());
                let factor = (1.0 - f64::from(scroll) * 0.002).clamp(0.5, 2.0);
                let new_span = (span * factor).clamp(0.01, total.max(0.01));
                let start = (at - (at - t0) * new_span / span).clamp(0.0, (total - new_span).max(0.0));
                self.view = (start, start + new_span);
            }
        }
        if response.dragged() && self.live.is_none() {
            let dt = -f64::from(response.drag_delta().x / rect.width()) * span;
            let start = (t0 + dt).clamp(0.0, (total - span).max(0.0));
            self.view = (start, start + span);
        }
        let (t0, t1) = self.view;
        let span = (t1 - t0).max(0.001);
        let rate = f64::from(self.rate);
        let mid = rect.center().y;
        let half = rect.height() / 2.0 - 3.0;
        // The blocks, behind the wave.
        if let Some(reading) = &self.reading {
            for (n, b) in reading.blocks.iter().enumerate() {
                if b.end < t0 || b.start > t1 {
                    continue;
                }
                let x0 = rect.left() + ((b.start - t0) / span) as f32 * rect.width();
                let x1 = rect.left() + ((b.end - t0) / span) as f32 * rect.width();
                let r = egui::Rect::from_min_max(egui::pos2(x0.max(rect.left()), rect.top()), egui::pos2(x1.min(rect.right()).max(x0.max(rect.left()) + 1.0), rect.bottom()));
                let colour = block_colour(b);
                painter.rect_filled(r, 0.0, colour.gamma_multiply(if self.selected == Some(n) { 0.45 } else { 0.22 }));
            }
        }
        let wave = crate::theme::text_dim();
        let columns = rect.width() as usize;
        for c in 0..columns {
            let a = t0 + span * c as f64 / columns as f64;
            let b = t0 + span * (c + 1) as f64 / columns as f64;
            let (i0, i1) = ((a * rate) as usize, ((b * rate) as usize).max((a * rate) as usize + 1));
            let (i0, i1) = (i0.min(self.mono.len()), i1.min(self.mono.len()));
            if i0 >= i1 {
                continue;
            }
            let (lo, hi) = if i1 - i0 >= BLOCK * 2 {
                self.peaks[i0 / BLOCK..(i1 / BLOCK).min(self.peaks.len())].iter().fold((0.0f32, 0.0f32), |(l, h), &(a, b)| (l.min(a), h.max(b)))
            } else {
                self.mono[i0..i1].iter().fold((0.0f32, 0.0f32), |(l, h), &x| (l.min(x), h.max(x)))
            };
            let x = rect.left() + c as f32 + 0.5;
            painter.line_segment([egui::pos2(x, mid - hi * half), egui::pos2(x, mid - lo * half - 0.5)], Stroke::new(1.0, wave));
        }
        painter.text(rect.left_top() + vec2(4.0, 2.0), egui::Align2::LEFT_TOP, crate::sound::clock(t0), egui::FontId::monospace(10.0), crate::theme::text_faint());
        painter.text(rect.right_top() + vec2(-4.0, 2.0), egui::Align2::RIGHT_TOP, crate::sound::clock(t1), egui::FontId::monospace(10.0), crate::theme::text_faint());
        if response.clicked()
            && let (Some(pos), Some(reading)) = (response.interact_pointer_pos(), &self.reading)
        {
            let at = t0 + span * f64::from((pos.x - rect.left()) / rect.width());
            self.selected = reading.blocks.iter().position(|b| b.start <= at && at <= b.end);
        }
        if response.double_clicked() && self.live.is_none() {
            self.view = (0.0, total);
        }
        response.on_hover_text(crate::i18n::tr("Scroll to zoom, drag to move, double-click for the whole recording. Click a block to see its bytes."));
    }

    fn draw_blocks(&mut self, ui: &mut Ui) {
        let Some(reading) = &self.reading else { return };
        let mut picked = self.selected;
        egui::ScrollArea::vertical().id_salt("tape-blocks").max_height(150.0).auto_shrink([false, true]).show(ui, |ui| {
            for (n, b) in reading.blocks.iter().enumerate() {
                let state = if b.meta == tape_read::Meta::Unknown {
                    crate::i18n::tr("not a block")
                } else if !b.good {
                    crate::i18n::tr("bad")
                } else if b.unchecked {
                    crate::i18n::tr("not checked")
                } else {
                    crate::i18n::tr("good")
                };
                let line = format!("{}  {}  {}", crate::sound::clock(b.start), b.label, state);
                let text = RichText::new(line).color(block_colour(b));
                if ui.selectable_label(picked == Some(n), text).clicked() {
                    picked = Some(n);
                }
            }
        });
        self.selected = picked;
        if let Some(b) = self.selected.and_then(|n| reading.blocks.get(n)) {
            describe(ui, b);
        }
    }
}

fn block_colour(b: &Block) -> Color32 {
    if b.meta == tape_read::Meta::Unknown {
        crate::theme::text_faint()
    } else if b.good {
        crate::theme::git_added()
    } else {
        crate::theme::git_deleted()
    }
}

/// A block's place, what's wrong with it, and its bytes.
fn describe(ui: &mut Ui, b: &Block) {
    ui.separator();
    ui.label(crate::i18n::tf!("From {:.2} s to {:.2} s, {} bytes, tape speed {:.0}%", b.start, b.end, b.bytes.len(), b.speed * 100.0));
    if !b.problem.is_empty() {
        ui.label(RichText::new(&b.problem).color(crate::theme::git_deleted()));
    }
    if b.meta == tape_read::Meta::Acorn {
        ui.label(crate::i18n::tf!("Block {} of the file; loads at &{:X}, runs at &{:X}.", b.acorn.number, b.acorn.load, b.acorn.exec));
    }
    if !b.note.is_empty() {
        ui.label(RichText::new(&b.note).color(crate::theme::text_faint()));
    }
    if !b.alternate.is_empty() {
        ui.label(RichText::new(crate::i18n::tf!("The other copy is {} bytes.", b.alternate.len())).color(crate::theme::text_faint()));
    }
    let mut dump = String::new();
    for (row, chunk) in b.bytes.chunks(16).take(16).enumerate() {
        dump.push_str(&format!("{:04X}  ", row * 16));
        for k in 0..16 {
            match chunk.get(k) {
                Some(x) => dump.push_str(&format!("{x:02X} ")),
                None => dump.push_str("   "),
            }
        }
        dump.push(' ');
        dump.extend(chunk.iter().map(|x| if (0x20..0x7F).contains(x) { *x as char } else { '.' }));
        dump.push('\n');
    }
    if b.bytes.len() > 256 {
        dump.push_str(&crate::i18n::tf!("\u{2026} and {} more bytes\n", b.bytes.len() - 256));
    }
    ui.label(RichText::new(dump).monospace().size(11.0));
}
