//! Sound out of the computer's speakers, for the built-in machines: samples are queued as the emulator makes
//! them and played as the system asks for them. If there's no sound device, there's simply no sound.

use cpal::traits::{DeviceTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, PoisonError};

/// How much sound is kept waiting, so that a machine's frame that comes late isn't heard as a gap.
const KEPT_SECONDS: f32 = 0.07;
/// What's waiting may go this much faster or slower to stay at that: seven hundredths of a semitone, which isn't heard.
const MOST_BEND: f64 = 0.004;

/// The sound that's waiting, and how it's played.
struct Flow {
    /// Left and right samples, one after the other.
    waiting: VecDeque<f32>,
    rate: f32,
    /// Stereo samples to keep waiting: more if the system asks for a great many at once.
    kept: f32,
    /// Off until enough waits, and again when it has run dry.
    playing: bool,
    /// Asked for while it was off and something waited.
    held: usize,
    /// How many wait, smoothed out: they come and go in lumps.
    level: f32,
    /// Between the first sample waiting and the next.
    along: f64,
    last: [f32; 2],
    /// It comes in and goes out over a few milliseconds, so there's no click.
    gain: f32,
}

impl Flow {
    fn new(rate: u32) -> Flow {
        Flow { waiting: VecDeque::with_capacity(rate as usize), rate: rate as f32, kept: rate as f32 * KEPT_SECONDS, playing: false, held: 0, level: 0.0, along: 0.0, last: [0.0; 2], gain: 0.0 }
    }

    fn there(&self) -> usize {
        self.waiting.len() / 2
    }

    fn push(&mut self, sound: impl IntoIterator<Item = [f32; 2]>) {
        self.waiting.extend(sound.into_iter().flatten());
        // It never falls far behind the picture. Letting go of a piece now and then is heard less than of a little all the time.
        if self.there() as f32 > self.kept * 3.0 {
            self.waiting.drain(..(self.there() - self.kept as usize) * 2);
            self.level = self.kept;
        }
    }

    /// The system asks for so many; `play` is given each.
    fn ask(&mut self, count: usize, mut play: impl FnMut([f32; 2])) {
        self.kept = self.kept.max(count as f32 * 1.5 + self.rate * 0.02);
        let there = self.there();
        if !self.playing && there > 0 {
            // A short sound by itself is heard too, a little later.
            self.held += count;
            if there as f32 >= self.kept || self.held as f32 > self.kept * 2.0 {
                (self.playing, self.held, self.level, self.along) = (true, 0, there as f32, 0.0);
            }
        }
        self.level += (there as f32 - self.level) * (count as f32 / self.rate).min(1.0);
        let step = 1.0 + (f64::from((self.level - self.kept) / self.kept) * 0.01).clamp(-MOST_BEND, MOST_BEND);
        let fade = 1.0 / (self.rate * 0.004);
        for _ in 0..count {
            if self.playing {
                if self.there() >= 2 {
                    let w = &self.waiting;
                    self.last = [0, 1].map(|side| w[side] + (w[side + 2] - w[side]) * self.along as f32);
                    self.along += step;
                    while self.along >= 1.0 && self.waiting.len() >= 2 {
                        self.along -= 1.0;
                        self.waiting.drain(..2);
                    }
                } else {
                    // Dry: silence until there's enough again, rather than a gap in every piece that comes.
                    self.playing = false;
                    self.waiting.clear();
                }
            }
            self.gain = (self.gain + if self.playing { fade } else { -fade }).clamp(0.0, 1.0);
            play(self.last.map(|sample| sample * self.gain));
        }
    }
}

/// Where a machine with a thread of its own puts its sound, without waiting for the window to be drawn.
pub struct Feed {
    flow: Arc<Mutex<Flow>>,
    hushed: Arc<AtomicBool>,
}

impl Feed {
    pub fn push(&self, sound: impl IntoIterator<Item = [f32; 2]>) {
        if !self.hushed.load(Relaxed) {
            self.flow.lock().unwrap_or_else(PoisonError::into_inner).push(sound);
        }
    }
}

pub struct Speaker {
    /// None for a fake one (a test's), which only keeps what's queued.
    _stream: Option<cpal::Stream>,
    /// Set while a newer sound has the speakers (see `one_sound`): what's pushed is let go of.
    hushed: Arc<AtomicBool>,
    flow: Arc<Mutex<Flow>>,
    pub rate: u32,
}

impl Speaker {
    /// The system's speakers, if it has any.
    pub fn open() -> Option<Speaker> {
        let (device, supported) = crate::sound_device::speakers("").ok()?;
        let config = supported.config();
        let channels = usize::from(config.channels).max(1);
        let flow = Arc::new(Mutex::new(Flow::new(config.sample_rate)));
        let stream = match supported.sample_format() {
            SampleFormat::F32 => play::<f32>(&device, &config, flow.clone(), channels),
            SampleFormat::I16 => play::<i16>(&device, &config, flow.clone(), channels),
            SampleFormat::U16 => play::<u16>(&device, &config, flow.clone(), channels),
            SampleFormat::I32 => play::<i32>(&device, &config, flow.clone(), channels),
            _ => None,
        }?;
        stream.play().ok()?;
        Some(Speaker { _stream: Some(stream), hushed: Arc::default(), flow, rate: config.sample_rate })
    }

    /// A speaker with no sound device behind it, for tests.
    #[cfg(test)]
    pub fn fake() -> Speaker {
        Speaker { _stream: None, hushed: Arc::default(), flow: Arc::new(Mutex::new(Flow::new(44_100))), rate: 44_100 }
    }

    /// Lets go of what's pushed (and what's waiting) while a newer sound is heard, or takes it up again.
    pub fn hush(&self, on: bool) {
        self.hushed.store(on, Relaxed);
        if on {
            self.clear();
        }
    }

    pub fn hushed(&self) -> bool {
        self.hushed.load(Relaxed)
    }

    /// For a machine that runs in a thread of its own.
    pub fn feed(&self) -> Feed {
        Feed { flow: self.flow.clone(), hushed: self.hushed.clone() }
    }

    /// Queues one stereo sample; the oldest go if too much is waiting.
    pub fn push(&self, left: f32, right: f32) {
        if self.hushed() {
            return;
        }
        self.flow.lock().unwrap_or_else(PoisonError::into_inner).push([[left, right]]);
    }

    /// Lets go of whatever's waiting, as when the machine is paused.
    pub fn clear(&self) {
        self.flow.lock().unwrap_or_else(PoisonError::into_inner).waiting.clear();
    }
}

fn play<T: SizedSample + FromSample<f32>>(device: &cpal::Device, config: &cpal::StreamConfig, flow: Arc<Mutex<Flow>>, channels: usize) -> Option<cpal::Stream> {
    device
        .build_output_stream::<T, _, _>(
            *config,
            move |data: &mut [T], _| {
                let mut frames = data.chunks_mut(channels);
                let count = frames.len();
                flow.lock().unwrap_or_else(PoisonError::into_inner).ask(count, |sound| {
                    for (channel, sample) in frames.next().into_iter().flatten().enumerate() {
                        *sample = T::from_sample(sound[channel % 2]);
                    }
                });
            },
            |_| {},
            None,
        )
        .ok()
}

#[cfg(test)]
mod tests {
    /// A machine's frames that come late and early, and a little slowly for the speaker: once it has begun there isn't
    /// a gap or a click in it, nor does the sound fall behind.
    #[test]
    fn uneven_frames_are_played_evenly() {
        for (rate, frame, drift) in [(48_000u32, 1.0 / 60.0, 0.999), (44_100, 1.0 / 50.0, 1.001), (48_000, 1.0 / 60.0, 1.0)] {
            let mut flow = super::Flow::new(rate);
            let tone = |n: usize| (n as f64 * 440.0 * std::f64::consts::TAU / f64::from(rate)).sin() as f32 * 0.5;
            let (mut made, mut heard, mut most) = (0, Vec::new(), 0);
            let (mut next, mut seed) = (0.0f64, 7u32);
            for block in 0..6_000 {
                // The speaker asks a hundred times a second.
                let now = f64::from(block) * 0.01;
                while next <= now {
                    let count = (f64::from(rate) * frame * drift) as usize;
                    flow.push((made..made + count).map(|n| [tone(n); 2]));
                    made += count;
                    // Up to 25 ms late, by chance, with the lost time made up after.
                    seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                    let late = f64::from(seed >> 16 & 0xFF) / 255.0 * 0.025;
                    next = (made as f64 / (f64::from(rate) * drift)) + late;
                }
                flow.ask(rate as usize / 100, |[left, _]| heard.push(left));
                most = most.max(flow.there());
            }
            let on = &heard[rate as usize / 2..];
            // No step is larger than the tone's own, but for the bend.
            let step = on.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
            assert!(step < 0.5 * 440.0 * std::f32::consts::TAU / rate as f32 * 1.02, "a click of {step}");
            // And it never stops for a while.
            let longest = on.chunk_by(|a, b| (a.abs() < 1e-3) == (b.abs() < 1e-3)).filter(|run| run[0].abs() < 1e-3).map(<[f32]>::len).max().unwrap_or(0);
            assert!(longest < 4, "silent for {longest}");
            assert!(most < rate as usize / 5, "{most} waited");
        }
    }

    #[test]
    fn a_hushed_speaker_lets_go_of_what_is_pushed() {
        let s = super::Speaker::fake();
        s.push(0.5, 0.5);
        assert_eq!(s.flow.lock().unwrap().waiting.len(), 2);
        s.hush(true);
        assert!(s.flow.lock().unwrap().waiting.is_empty(), "what waited is let go of");
        s.push(0.5, 0.5);
        assert!(s.flow.lock().unwrap().waiting.is_empty());
        s.hush(false);
        s.push(0.5, 0.5);
        assert_eq!(s.flow.lock().unwrap().waiting.len(), 2);
    }
}
