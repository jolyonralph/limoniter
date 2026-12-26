//! The mixing thread: it asks the program (LimAmp's mixer) for a block of sound whenever the first device's queue
//! runs below its mark, makes every output from it on the buses, and writes each device's channels from the outputs
//! routed there. Only the routing that passed the check is ever used to place sound on a channel, so private sound
//! can't reach a public channel by any path, whatever happens to the devices.
//!
//! A device that goes away is let go of and named in the status; the others play on. An output on it is moved only
//! if the DJ gave it a fallback, and only if the routing with it moved passes the check.

use super::backend::{Backend, DeviceInfo, Stream, Wish};
use super::drift::Drift;
use super::mix::BusMixer;
use super::ring::Feed;
use super::routing::{self, Channels, Checked, Layout, Routing};
use super::{Block, Controls, Frame, Output, Program};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};

/// Frames made at a time: about five milliseconds.
pub const BLOCK: usize = 256;

/// How an output is doing, for the matrix.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum OutputState {
    #[default]
    Off,
    /// Made but kept inside (Record).
    Internal,
    Playing { device: String, latency_ms: f32 },
    /// Its device has gone, and it has no fallback (or the fallback couldn't be used): silent.
    Lost { device: String },
    /// Its device isn't there, or wouldn't open.
    Unavailable { device: String, why: String },
}

/// A device in use, for the status.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct DeviceState {
    pub name: String,
    pub rate: u32,
    pub channels: u16,
    /// The device's own buffer, in frames, as it runs (or as asked for, before it has).
    pub period: Option<u32>,
    pub latency_ms: f32,
    pub underruns: u64,
    /// How far its feed is steered against the first device's clock, in parts per million (none for the first).
    pub drift_ppm: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Status {
    pub outputs: [OutputState; 10],
    pub devices: Vec<DeviceState>,
    /// The last routing refused, and why.
    pub refusal: Option<String>,
    /// What has happened, in a line: a device lost, a fallback taken.
    pub line: String,
    /// The routing in use now (with any fallback taken).
    pub routing: Option<Routing>,
}

/// What the mixing thread and the window share.
#[derive(Default)]
pub struct Shared {
    /// Each output's loudest sample since the window last looked, as an f32's bits.
    pub meters: [AtomicU32; 10],
    pub status: Mutex<Status>,
    pub underruns: AtomicU64,
    /// The thread is running.
    pub alive: AtomicBool,
}

impl Shared {
    /// The loudest each output has been since the last look.
    pub fn take_meters(&self) -> [f32; 10] {
        std::array::from_fn(|k| f32::from_bits(self.meters[k].swap(0, Ordering::Relaxed)))
    }

    pub fn status(&self) -> Status {
        crate::theme_audio::lock(&self.status).clone()
    }
}

/// What the window asks of the thread.
pub enum Command {
    /// Use this routing (checked first; refused, the one before stays).
    Route(Box<Routing>, u32),
    Stop,
}

struct Open {
    name: String,
    feed: Arc<Feed>,
    _stream: Box<dyn Stream>,
    rate: u32,
    channels: usize,
    asked_buffer: Option<u32>,
    /// None for the first device, whose clock the others follow.
    drift: Option<Drift>,
    target: usize,
}

pub struct Core {
    backend: Box<dyn Backend>,
    program: Box<dyn Program>,
    controls: Arc<Controls>,
    pub shared: Arc<Shared>,
    /// What the DJ chose, and what's in use (the same, unless a fallback was taken).
    chosen: Routing,
    checked: Checked,
    buffer_ms: u32,
    devices: Vec<Open>,
    /// Devices that went away, and those that wouldn't open, with why.
    lost: Vec<String>,
    unavailable: Vec<(String, String)>,
    rate: u32,
    bus: BusMixer,
    block: Block,
    outputs: [Vec<Frame>; 10],
    scratch: Vec<f32>,
    resampled: Vec<f32>,
    /// Blocks since the status numbers were last written.
    since_status: usize,
}

impl Core {
    /// Starts with a routing; the reason if it's refused or no device of it will open.
    pub fn start(backend: Box<dyn Backend>, program: Box<dyn Program>, controls: Arc<Controls>, shared: Arc<Shared>, routing: Routing, buffer_ms: u32) -> Result<Core, String> {
        let devices = backend.devices();
        let checked = routing::check(&routing, &devices).map_err(|r| r.words())?;
        let mut core = Core { backend, program, controls, shared, chosen: routing.clone(), checked, buffer_ms: buffer_ms.clamp(5, 500), devices: Vec::new(), lost: Vec::new(), unavailable: Vec::new(), rate: 48_000, bus: BusMixer::new(48_000), block: Block::with_room(BLOCK), outputs: std::array::from_fn(|_| vec![[0.0; 2]; BLOCK]), scratch: Vec::new(), resampled: Vec::new(), since_status: 0 };
        core.open_devices(&devices);
        if core.devices.is_empty() && !core.checked.placed.is_empty() {
            let why = core.unavailable.first().map(|(n, w)| format!("{}: {w}", routing::shown_name(n))).unwrap_or_default();
            return Err(crate::i18n::tf!("None of the DJ routing's devices would open ({why})."));
        }
        core.shared.alive.store(true, Ordering::Relaxed);
        core.publish();
        Ok(core)
    }

    /// The routing in use now.
    #[cfg(test)]
    pub fn routing(&self) -> &Routing {
        &self.checked.routing
    }

    #[cfg(test)]
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// Opens what the checked routing needs and isn't open, and lets go of what it no longer needs.
    fn open_devices(&mut self, listed: &[DeviceInfo]) {
        let wanted = self.checked.devices();
        self.devices.retain(|d| wanted.contains(&d.name));
        self.unavailable.retain(|(n, _)| wanted.contains(n));
        for name in &wanted {
            if self.devices.iter().any(|d| d.name == *name) || self.lost.contains(name) {
                continue;
            }
            let needed = self.checked.on(name).map(|p| p.channels.last() + 1).max().unwrap_or(2).max(2);
            let first = self.devices.is_empty();
            let wish = Wish { rate: (!first).then_some(self.rate), channels: needed, buffer: Some(self.buffer_frames(self.rate) as u32 / 2) };
            let frames = self.buffer_frames(self.rate) * 4 + BLOCK * 4;
            let made: std::cell::RefCell<Option<Arc<Feed>>> = std::cell::RefCell::new(None);
            let real = if name == routing::DEFAULT_KEY { listed.iter().find(|d| d.default).map_or(name.clone(), |d| d.name.clone()) } else { name.clone() };
            let opened = self.backend.open(&real, wish, &|channels, _rate| {
                let feed = Arc::new(Feed::new(usize::from(channels), frames));
                *made.borrow_mut() = Some(feed.clone());
                feed
            });
            match (opened, made.into_inner()) {
                (Ok(stream), Some(feed)) => {
                    let rate = stream.rate();
                    if first {
                        self.rate = rate;
                        self.program.set_rate(rate);
                        if self.bus.rate() != rate {
                            self.bus = BusMixer::new(rate);
                        }
                    }
                    let target = self.buffer_frames(rate);
                    let drift = (!first).then(|| Drift::new(feed.channels, self.rate, rate, target));
                    self.unavailable.retain(|(n, _)| n != name);
                    self.devices.push(Open { name: name.clone(), feed, channels: usize::from(stream.channels()), asked_buffer: stream.buffer(), _stream: stream, rate, drift, target });
                }
                (Err(why), _) => {
                    self.unavailable.retain(|(n, _)| n != name);
                    self.unavailable.push((name.clone(), why));
                }
                (Ok(_), None) => self.unavailable.push((name.clone(), crate::i18n::tr("it gave no stream").to_string())),
            }
        }
        // The first device open sets the pace: if the one before it went, the next takes its place, unsteered.
        if let Some(first) = self.devices.first_mut()
            && first.drift.is_some()
        {
            first.drift = None;
            self.rate = first.rate;
            self.program.set_rate(self.rate);
            self.bus = BusMixer::new(self.rate);
            let rate = self.rate;
            for d in self.devices.iter_mut().skip(1) {
                d.drift = Some(Drift::new(d.feed.channels, rate, d.rate, d.target));
            }
        }
    }

    fn buffer_frames(&self, rate: u32) -> usize {
        (rate as usize * self.buffer_ms as usize / 1000).max(BLOCK)
    }

    /// The DJ has chosen another routing (or another buffer). Refused, nothing changes but the status saying why.
    pub fn route(&mut self, routing: Routing, buffer_ms: u32) -> Result<(), String> {
        let listed = self.backend.devices();
        let checked = match routing::check(&routing, &listed) {
            Ok(c) => c,
            Err(r) => {
                let words = r.words();
                crate::theme_audio::lock(&self.shared.status).refusal = Some(words.clone());
                return Err(words);
            }
        };
        if buffer_ms != self.buffer_ms {
            self.buffer_ms = buffer_ms.clamp(5, 500);
            // The queues are made again at the new size.
            self.devices.clear();
        }
        self.chosen = routing;
        self.checked = checked;
        self.lost.clear();
        self.open_devices(&listed);
        crate::theme_audio::lock(&self.shared.status).refusal = None;
        self.publish();
        Ok(())
    }

    /// Looks again for the devices lost, and opens them if they're back (with the routing the DJ chose, checked
    /// against the devices as they are now). The window asks for this by choosing the same routing again.
    #[cfg(test)]
    pub fn retry(&mut self) {
        let chosen = self.chosen.clone();
        let _ = self.route(chosen, self.buffer_ms);
    }

    /// A device has gone: it's let go of, its outputs fall silent, and any of them with a fallback is moved there if
    /// the routing with it moved passes the check.
    fn lose(&mut self, index: usize) {
        let gone = self.devices.remove(index);
        self.lost.push(gone.name.clone());
        let hit: Vec<Output> = self.checked.on(&gone.name).map(|p| p.output).collect();
        let mut moved = Vec::new();
        let listed = self.backend.devices();
        for output in &hit {
            if let Some(next) = self.checked.routing.with_fallback(*output)
                && let Ok(checked) = routing::check(&next, &listed)
                && checked.placed.iter().filter(|p| p.output == *output).all(|p| !self.lost.contains(&p.device))
            {
                self.checked = checked;
                moved.push(*output);
            }
        }
        if !moved.is_empty() {
            self.open_devices(&listed);
        }
        let names: Vec<String> = hit.iter().map(|o| crate::i18n::tr(o.label()).to_string()).collect();
        let mut line = crate::i18n::tf!("{device} has gone: {outputs} silent.", device = routing::shown_name(&gone.name), outputs = names.join(", "));
        if !moved.is_empty() {
            let names: Vec<String> = moved.iter().map(|o| crate::i18n::tr(o.label()).to_string()).collect();
            line = crate::i18n::tf!("{device} has gone: {outputs} moved to the fallback you set.", device = routing::shown_name(&gone.name), outputs = names.join(", "));
        }
        if self.devices.iter().any(|d| self.checked.on(&d.name).any(|p| p.output == Output::Master)) && !hit.contains(&Output::Master) {
            line.push(' ');
            line.push_str(crate::i18n::tr("Master plays on."));
        }
        crate::theme_audio::lock(&self.shared.status).line = line;
        self.publish();
    }

    /// Does what's due: notices lost devices, and fills the queues. False when there was nothing to do (the thread
    /// then rests a moment).
    pub fn tick(&mut self) -> bool {
        if let Some(i) = self.devices.iter().position(|d| d.feed.lost.load(Ordering::Relaxed)) {
            self.lose(i);
            return true;
        }
        let Some(clock) = self.devices.first() else { return false };
        if clock.feed.frames() >= clock.target {
            return false;
        }
        let n = BLOCK;
        self.block.clear(n);
        self.program.render(&mut self.block);
        self.bus.process(&self.block, &self.controls, &mut self.outputs);
        for (k, out) in self.outputs.iter().enumerate() {
            let peak = out[..n].iter().fold(0.0f32, |m, f| m.max(f[0].abs()).max(f[1].abs()));
            self.shared.meters[k].fetch_max(peak.to_bits(), Ordering::Relaxed);
        }
        let seconds = n as f64 / f64::from(self.rate.max(1));
        for d in &mut self.devices {
            let c = d.channels.max(1).min(d.feed.channels);
            self.scratch.clear();
            self.scratch.resize(n * d.feed.channels, 0.0);
            // Only what the checked routing puts on this device's channels is written there.
            for p in self.checked.placed.iter().filter(|p| p.device == d.name) {
                place(&mut self.scratch, d.feed.channels, c, &self.outputs[p.output.index()][..n], p.channels);
            }
            match d.drift.as_mut() {
                None => {
                    d.feed.ring.push(&self.scratch);
                }
                Some(drift) => {
                    self.resampled.resize(drift.most_out(n) * d.feed.channels, 0.0);
                    let made = drift.process(&self.scratch, &mut self.resampled);
                    d.feed.ring.push(&self.resampled[..made]);
                    drift.steer(d.feed.frames(), seconds);
                }
            }
            if d.feed.frames() >= d.target {
                d.feed.primed.store(true, Ordering::Relaxed);
            }
        }
        self.since_status += 1;
        if self.since_status >= 20 {
            self.since_status = 0;
            self.publish();
        }
        true
    }

    /// Writes the status for the window.
    fn publish(&mut self) {
        let mut outputs: [OutputState; 10] = std::array::from_fn(|_| OutputState::Off);
        let mut devices = Vec::new();
        let mut total = 0;
        for d in &self.devices {
            let period = Some(d.feed.period.load(Ordering::Relaxed) as u32).filter(|p| *p > 0).or(d.asked_buffer);
            let latency_ms = (d.target as f32 + period.unwrap_or(0) as f32) * 1000.0 / d.rate.max(1) as f32;
            let underruns = d.feed.underruns.load(Ordering::Relaxed);
            total += underruns;
            devices.push(DeviceState { name: d.name.clone(), rate: d.rate, channels: d.channels as u16, period, latency_ms, underruns, drift_ppm: d.drift.as_ref().map(|x| x.correction() * 1e6) });
        }
        for o in Output::ALL {
            let target = match self.checked.routing.get(o) {
                routing::Target::Follow(other) => self.checked.routing.get(*other),
                t => t,
            };
            outputs[o.index()] = match target {
                routing::Target::Off | routing::Target::Follow(_) => OutputState::Off,
                routing::Target::Internal => OutputState::Internal,
                routing::Target::Device(..) => {
                    let device = self.checked.placed.iter().find(|p| p.output == o).map(|p| p.device.clone()).unwrap_or_default();
                    if let Some(d) = devices.iter().find(|d| d.name == device) {
                        OutputState::Playing { device, latency_ms: d.latency_ms }
                    } else if self.lost.contains(&device) {
                        OutputState::Lost { device }
                    } else {
                        let why = self.unavailable.iter().find(|(n, _)| *n == device).map(|(_, w)| w.clone()).unwrap_or_default();
                        OutputState::Unavailable { device, why }
                    }
                }
            };
        }
        self.shared.underruns.store(total, Ordering::Relaxed);
        let mut status = crate::theme_audio::lock(&self.shared.status);
        status.outputs = outputs;
        status.devices = devices;
        status.routing = Some(self.checked.routing.clone());
    }
}

/// Adds an output's frames to the channels it's placed on, in a block of interleaved samples `stride` wide (of which
/// the first `usable` are the device's).
fn place(samples: &mut [f32], stride: usize, usable: usize, frames: &[Frame], channels: Channels) {
    let first = usize::from(channels.first);
    match channels.layout {
        Layout::Stereo if first + 1 < usable => {
            for (k, f) in frames.iter().enumerate() {
                samples[k * stride + first] += f[0];
                samples[k * stride + first + 1] += f[1];
            }
        }
        Layout::Mono if first < usable => {
            for (k, f) in frames.iter().enumerate() {
                samples[k * stride + first] += (f[0] + f[1]) * 0.5;
            }
        }
        _ => {}
    }
}

/// The mixing thread, running until dropped.
pub struct Running {
    tx: Sender<Command>,
    pub shared: Arc<Shared>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Running {
    /// Starts the thread with a routing; the reason if it can't start.
    pub fn start(backend: Box<dyn Backend>, program: Box<dyn Program>, controls: Arc<Controls>, routing: Routing, buffer_ms: u32) -> Result<Running, String> {
        let shared = Arc::new(Shared::default());
        let (tx, rx): (Sender<Command>, Receiver<Command>) = std::sync::mpsc::channel();
        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<(), String>>();
        let s = shared.clone();
        let thread = std::thread::Builder::new()
            .name("dj-audio".into())
            .spawn(move || {
                let mut core = match Core::start(backend, program, controls, s.clone(), routing, buffer_ms) {
                    Ok(c) => {
                        let _ = ready_tx.send(Ok(()));
                        c
                    }
                    Err(why) => {
                        let _ = ready_tx.send(Err(why));
                        return;
                    }
                };
                // While a DJ routing plays, the computer isn't let fall asleep.
                let _awake = super::awake::Awake::hold();
                loop {
                    let mut stop = false;
                    while let Ok(c) = rx.try_recv() {
                        match c {
                            Command::Route(r, b) => {
                                let _ = core.route(*r, b);
                            }
                            Command::Stop => stop = true,
                        }
                    }
                    if stop {
                        break;
                    }
                    if !core.tick() {
                        std::thread::sleep(std::time::Duration::from_millis(1));
                    }
                }
                s.alive.store(false, Ordering::Relaxed);
            })
            .map_err(|e| e.to_string())?;
        match ready_rx.recv() {
            Ok(Ok(())) => {
                super::panel::set_live(Some(shared.clone()));
                Ok(Running { tx, shared, thread: Some(thread) })
            }
            Ok(Err(why)) => {
                let _ = thread.join();
                Err(why)
            }
            Err(_) => Err(crate::i18n::tr("The DJ audio thread stopped.").to_string()),
        }
    }

    pub fn send(&self, command: Command) {
        let _ = self.tx.send(command);
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.tx.send(Command::Stop);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        super::panel::set_live(None);
    }
}
