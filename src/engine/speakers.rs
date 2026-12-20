//! The engine playing through the speakers. `Feed` is all that runs in the sound thread, and is under test; `Speakers`
//! opens the device and gives it to the feed, which no test does.

use super::instrument::Part;
use super::live::{self, Clock};
use super::player::{Engine, Moment};
use super::remote::{self, Remote};
use super::MAX_BLOCK;
use cpal::traits::{DeviceTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::time::Instant;

/// The blocks the system has really asked for, and what went wrong.
#[derive(Default)]
pub struct Blocks {
    count: AtomicU64,
    smallest: AtomicU32,
    largest: AtomicU32,
    ran_dry: AtomicU32,
    lost: AtomicBool,
}

/// The first few blocks fill the system's buffer as it starts, so they aren't like the rest.
const STARTING: u64 = 4;

impl Blocks {
    pub(super) fn note(&self, frames: usize) {
        let frames = u32::try_from(frames).unwrap_or(u32::MAX);
        let count = self.count.load(Ordering::Relaxed);
        if count == STARTING {
            self.smallest.store(frames, Ordering::Relaxed);
            self.largest.store(frames, Ordering::Relaxed);
        } else if count > STARTING {
            self.smallest.fetch_min(frames, Ordering::Relaxed);
            self.largest.fetch_max(frames, Ordering::Relaxed);
        }
        self.count.store(count + 1, Ordering::Relaxed);
    }

    /// The smallest and largest block asked for, in samples, once it has settled.
    pub fn sizes(&self) -> Option<(u32, u32)> {
        (self.count.load(Ordering::Relaxed) > STARTING).then(|| (self.smallest.load(Ordering::Relaxed), self.largest.load(Ordering::Relaxed)))
    }

    /// How many times the system says it had no sound ready in time.
    pub fn ran_dry(&self) -> u32 {
        self.ran_dry.load(Ordering::Relaxed)
    }

    /// Whether the device has gone, or has stopped taking sound.
    pub fn lost(&self) -> bool {
        self.lost.load(Ordering::Relaxed)
    }
}

/// Fills the system's blocks from the engine, whatever their size, kind of sample and number of channels.
pub struct Feed {
    engine: Engine,
    left: Vec<f32>,
    right: Vec<f32>,
    blocks: Arc<Blocks>,
}

impl Feed {
    pub fn new(engine: Engine, blocks: Arc<Blocks>) -> Feed {
        Feed { engine, left: vec![0.0; MAX_BLOCK], right: vec![0.0; MAX_BLOCK], blocks }
    }

    pub fn fill<T: SizedSample + FromSample<f32>>(&mut self, data: &mut [T], channels: usize, moment: Moment) {
        let channels = channels.max(1);
        self.blocks.note(data.len() / channels);
        self.engine.at_moment(moment);
        for piece in data.chunks_mut(channels * MAX_BLOCK) {
            let frames = piece.len() / channels;
            let (left, right) = (&mut self.left[..frames], &mut self.right[..frames]);
            self.engine.render(left, right);
            for ((out, l), r) in piece.chunks_mut(channels).zip(&*left).zip(&*right) {
                if let [only] = out {
                    *only = T::from_sample((l + r) / 2.0);
                    continue;
                }
                for (channel, out) in out.iter_mut().enumerate() {
                    *out = T::from_sample(if channel % 2 == 0 { *l } else { *r });
                }
            }
        }
    }
}

/// The engine's speakers, open and playing. Dropping it closes them.
pub struct Speakers {
    pub remote: Remote,
    pub blocks: Arc<Blocks>,
    pub device: String,
    pub rate: u32,
    pub channels: u16,
    /// The smallest and largest block that can be asked for, if there's any choice.
    pub choice: Option<(u32, u32)>,
    stream: cpal::Stream,
}

fn nanos(at: cpal::StreamInstant) -> u64 {
    u64::try_from(at.as_nanos()).unwrap_or(u64::MAX)
}

fn stream<T: SizedSample + FromSample<f32>>(device: &cpal::Device, config: cpal::StreamConfig, mut feed: Feed) -> Result<cpal::Stream, cpal::Error> {
    let channels = usize::from(config.channels);
    let blocks = feed.blocks.clone();
    device.build_output_stream::<T, _, _>(
        config,
        move |data: &mut [T], info| {
            let at = info.timestamp();
            let delay = u64::try_from(at.playback.saturating_duration_since(at.callback).as_nanos()).unwrap_or(u64::MAX);
            feed.fill(data, channels, Moment { asked: nanos(at.callback), delay, heard: live::now().saturating_add(delay) });
        },
        move |error| match error.kind() {
            cpal::ErrorKind::Xrun => {
                blocks.ran_dry.fetch_add(1, Ordering::Relaxed);
            }
            // It plays on in both.
            cpal::ErrorKind::DeviceChanged | cpal::ErrorKind::RealtimeDenied => {}
            _ => blocks.lost.store(true, Ordering::Relaxed),
        },
        None,
    )
}

impl Speakers {
    /// Opens the speakers with these instruments. `block` asks for a size in samples; without it, the system's own.
    pub fn open(parts: Vec<Part>, block: Option<u32>) -> Result<Speakers, String> {
        Speakers::open_with(parts, block, |_, _| ())
    }

    /// The same, with something done to the engine, told its rate, before it's given to the sound thread.
    pub fn open_with(parts: Vec<Part>, block: Option<u32>, prepare: impl FnOnce(&mut Engine, u32)) -> Result<Speakers, String> {
        let (device, setup) = crate::sound_device::speakers(crate::i18n::tr("There's no sound device to play through."))?;
        let choice = match setup.buffer_size() {
            cpal::SupportedBufferSize::Range { min, max } if min < max => Some((*min, *max)),
            _ => None,
        };
        let format = setup.sample_format();
        let mut config: cpal::StreamConfig = setup.config();
        if let Some(block) = block {
            config.buffer_size = cpal::BufferSize::Fixed(block);
        }
        // What time is counted from is settled here, so that the sound thread never has to.
        live::began();
        let (mut engine, remote) = remote::engine(parts, config.sample_rate);
        prepare(&mut engine, config.sample_rate);
        let blocks = Arc::new(Blocks::default());
        let feed = Feed::new(engine, blocks.clone());
        let stream = match format {
            SampleFormat::F32 => stream::<f32>(&device, config, feed),
            SampleFormat::I16 => stream::<i16>(&device, config, feed),
            SampleFormat::U16 => stream::<u16>(&device, config, feed),
            SampleFormat::I32 => stream::<i32>(&device, config, feed),
            other => return Err(crate::i18n::tf!("The sound device wants samples as {other}, which Limoniter doesn't make.")),
        }
        .map_err(|e| crate::i18n::tf!("The sound device wouldn't play ({e})."))?;
        stream.play().map_err(|e| crate::i18n::tf!("The sound device wouldn't start ({e})."))?;
        Ok(Speakers { remote, blocks, device: device.to_string(), rate: config.sample_rate, channels: config.channels, choice, stream })
    }

    /// The same clock, for a thread that can't ask the speakers: a MIDI keyboard's.
    pub fn clock(&self) -> Clock {
        // Asked a few times, and the quickest answer kept: it's the one with least doubt about when it was true.
        let ask = |_| {
            let before = Instant::now();
            let said = self.now();
            (before.elapsed(), Clock { then: before, said })
        };
        (0..5).map(ask).min_by_key(|(took, _)| *took).map_or_else(|| Clock { then: Instant::now(), said: self.now() }, |(_, clock)| clock)
    }

    /// Now, on the clock the speakers' blocks are timed by.
    pub fn now(&self) -> u64 {
        nanos(self.stream.now())
    }
}
