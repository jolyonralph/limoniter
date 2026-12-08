//! Recording into the sound editor: an input (a microphone or line input) listened to, the frames it hands over
//! kept as they come with a level meter, optionally heard through the speakers, then made into a sound at the rate
//! and channels chosen. `Capture` holds what's recorded and is all the tests use, fed by a fake source; `Recorder` gives
//! it a device (and is never started by a test).

use crate::sound_edit::Wave;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// What's been recorded so far, shared with the input's thread.
#[derive(Default)]
pub struct Capture {
    pub left: Vec<f32>,
    pub right: Vec<f32>,
    /// Whether the input has two channels.
    pub stereo: bool,
    /// The loudest sample since the meter last looked.
    pub peak: f32,
    /// Whether frames are being kept (they are heard and metered while waiting).
    pub recording: bool,
    pub monitor_on: bool,
    monitor: VecDeque<f32>,
    pub error: Option<String>,
}

impl Capture {
    /// Frames from an input: left and right (the same for a one-channel input).
    pub fn push(&mut self, frames: impl Iterator<Item = (f32, f32)>) {
        for (l, r) in frames {
            self.peak = self.peak.max(l.abs()).max(r.abs());
            if self.recording {
                self.left.push(l);
                if self.stereo {
                    self.right.push(r);
                }
            }
            if self.monitor_on {
                self.monitor.push_back((l + r) * 0.5);
                if self.monitor.len() > 48_000 {
                    self.monitor.pop_front();
                }
            }
        }
    }

    pub fn frames(&self) -> usize {
        self.left.len()
    }

    /// The level since the last look, 0 to 1, starting again from nothing.
    pub fn take_peak(&mut self) -> f32 {
        std::mem::take(&mut self.peak)
    }

    /// What was recorded as a sound at `rate` Hz (the input's rate), in one channel or two, then at `to` Hz.
    pub fn wave(&self, rate: f64, stereo: bool, to: f64) -> Wave {
        let chans = if stereo && self.stereo {
            vec![self.left.clone(), self.right.clone()]
        } else if self.stereo {
            vec![self.left.iter().zip(&self.right).map(|(a, b)| (a + b) * 0.5).collect()]
        } else if stereo {
            vec![self.left.clone(), self.left.clone()]
        } else {
            vec![self.left.clone()]
        };
        let mut wave = Wave { rate, chans };
        if (to - rate).abs() > 1e-9 && to >= 1.0 {
            wave.chans = wave.chans.iter().map(|c| crate::audio_out::resample(c, rate, to)).collect();
            wave.rate = to;
        }
        wave
    }
}

fn lock(shared: &Mutex<Capture>) -> MutexGuard<'_, Capture> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The names of the inputs the system has.
pub fn input_names() -> Vec<String> {
    // A test never reaches the system's inputs (as on a computer with none).
    if cfg!(test) {
        return Vec::new();
    }
    cpal::default_host().input_devices().map(|devices| devices.map(|d| d.to_string()).collect()).unwrap_or_default()
}

/// An input being listened to.
pub struct Recorder {
    pub shared: Arc<Mutex<Capture>>,
    _input: Option<cpal::Stream>,
    _monitor: Option<cpal::Stream>,
    pub rate: f64,
    started: Option<std::time::Instant>,
}

fn input_callback<T: SizedSample>(device: &cpal::Device, config: &cpal::StreamConfig, shared: Arc<Mutex<Capture>>) -> Result<cpal::Stream, String>
where
    f32: FromSample<T>,
{
    let channels = usize::from(config.channels).max(1);
    let failed = shared.clone();
    device
        .build_input_stream::<T, _, _>(
            *config,
            move |data: &[T], _| {
                let frames = data.chunks(channels).map(|f| {
                    let l = f32::from_sample_(f[0]);
                    (l, if channels > 1 { f32::from_sample_(f[1]) } else { l })
                });
                lock(&shared).push(frames);
            },
            move |e| lock(&failed).error = Some(e.to_string()),
            None,
        )
        .map_err(|e| crate::i18n::tf!("The input wouldn't open ({e})."))
}

fn monitor_stream(shared: Arc<Mutex<Capture>>, in_rate: f64) -> Result<cpal::Stream, String> {
    let (device, config) = crate::sound_device::speakers(crate::i18n::tr("There's no sound device to play through."))?;
    let format = config.sample_format();
    let config: cpal::StreamConfig = config.config();
    let channels = usize::from(config.channels).max(1);
    let step = in_rate / f64::from(config.sample_rate);
    fn build<T: SizedSample + FromSample<f32>>(device: &cpal::Device, config: &cpal::StreamConfig, shared: Arc<Mutex<Capture>>, channels: usize, step: f64) -> Result<cpal::Stream, String> {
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

impl Recorder {
    /// Opens the input called `name` (or the default one) and starts listening: the meter moves, nothing is kept yet.
    pub fn open(name: &str, monitor: bool) -> Result<Recorder, String> {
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
        let rate = f64::from(config.sample_rate());
        let stereo = config.channels() > 1;
        let config: cpal::StreamConfig = config.config();
        let shared = Arc::new(Mutex::new(Capture { stereo, monitor_on: monitor, ..Capture::default() }));
        let input = match format {
            SampleFormat::F32 => input_callback::<f32>(&device, &config, shared.clone()),
            SampleFormat::I16 => input_callback::<i16>(&device, &config, shared.clone()),
            SampleFormat::U16 => input_callback::<u16>(&device, &config, shared.clone()),
            SampleFormat::I32 => input_callback::<i32>(&device, &config, shared.clone()),
            other => Err(crate::i18n::tf!("The input gives samples as {other}, which Limoniter doesn't read.")),
        }?;
        input.play().map_err(|e| crate::i18n::tf!("The input wouldn't start ({e})."))?;
        let monitor_stream = monitor_stream(shared.clone(), rate).ok();
        Ok(Recorder { shared, _input: Some(input), _monitor: monitor_stream, rate, started: None })
    }

    /// A recorder with no device, which a test feeds by hand.
    #[cfg(test)]
    pub fn fake(rate: f64, stereo: bool) -> Recorder {
        Recorder { shared: Arc::new(Mutex::new(Capture { stereo, ..Capture::default() })), _input: None, _monitor: None, rate, started: None }
    }

    pub fn set_monitor(&self, on: bool) {
        let mut s = lock(&self.shared);
        s.monitor_on = on;
        s.monitor.clear();
    }

    pub fn start(&mut self) {
        let mut s = lock(&self.shared);
        s.left.clear();
        s.right.clear();
        s.recording = true;
        self.started = Some(std::time::Instant::now());
    }

    pub fn stop(&mut self) {
        lock(&self.shared).recording = false;
        self.started = None;
    }

    pub fn recording(&self) -> bool {
        lock(&self.shared).recording
    }

    /// The level now (0 to 1) and the seconds recorded.
    pub fn look(&self) -> (f32, f64) {
        let mut s = lock(&self.shared);
        (s.take_peak(), s.frames() as f64 / self.rate.max(1.0))
    }

    pub fn error(&self) -> Option<String> {
        lock(&self.shared).error.take()
    }

    pub fn wave(&self, stereo: bool, to: f64) -> Wave {
        lock(&self.shared).wave(self.rate, stereo, to)
    }

    /// Frames fed by hand (a fake source).
    #[cfg(test)]
    pub fn feed(&self, frames: impl Iterator<Item = (f32, f32)>) {
        lock(&self.shared).push(frames);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fake_source_is_metered_then_kept_once_recording_starts() {
        let mut r = Recorder::fake(8000.0, false);
        r.feed((0..100).map(|i| (i as f32 / 200.0, 0.0)));
        let (level, seconds) = r.look();
        assert!((level - 0.495).abs() < 1e-3 && seconds == 0.0);
        assert!(!r.recording());
        r.start();
        r.feed((0..4000).map(|i| ((i as f32 * 0.1).sin() * 0.5, 0.0)));
        r.stop();
        r.feed((0..50).map(|_| (0.9, 0.0)));
        let (level, seconds) = r.look();
        assert!(level > 0.89 && (seconds - 0.5).abs() < 1e-9);
        let w = r.wave(false, 8000.0);
        assert_eq!((w.channels(), w.len(), w.rate), (1, 4000, 8000.0));
    }

    #[test]
    fn what_was_recorded_is_made_stereo_mono_or_another_rate() {
        let r = Recorder::fake(8000.0, true);
        r.shared.lock().unwrap().recording = true;
        r.feed((0..800).map(|_| (0.5, -0.5)));
        let both = r.wave(true, 8000.0);
        assert_eq!((both.channels(), both.chans[1][0]), (2, -0.5));
        let mixed = r.wave(false, 4000.0);
        assert_eq!((mixed.channels(), mixed.len(), mixed.rate), (1, 400, 4000.0));
        assert!(mixed.chans[0][200].abs() < 1e-3);
        let mono = Recorder::fake(8000.0, false);
        mono.shared.lock().unwrap().recording = true;
        mono.feed((0..10).map(|_| (0.25, 0.25)));
        assert_eq!(mono.wave(true, 8000.0).chans[1].len(), 10);
    }

    #[test]
    fn the_monitor_keeps_only_a_second_of_what_comes() {
        let r = Recorder::fake(8000.0, false);
        r.set_monitor(true);
        r.feed((0..60_000).map(|_| (0.1, 0.1)));
        assert_eq!(r.shared.lock().unwrap().monitor.len(), 48_000);
    }
}
