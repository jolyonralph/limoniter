//! Sound out of the computer's speakers, for the built-in Spectrum: samples are queued as the emulator makes
//! them and played as the system asks for them. If there's no sound device, there's simply no sound.

use cpal::traits::{DeviceTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

/// At most this much sound waits to be played, so it never falls behind the picture.
const MOST_WAITING_SECONDS: f32 = 0.15;

pub struct Speaker {
    /// None for a fake one (a test's), which only keeps what's queued.
    _stream: Option<cpal::Stream>,
    /// Set while a newer sound has the speakers (see `one_sound`): what's pushed is let go of.
    hushed: std::sync::atomic::AtomicBool,
    /// Left and right samples, one after the other.
    queue: Arc<Mutex<VecDeque<f32>>>,
    pub rate: u32,
}

impl Speaker {
    /// The system's speakers, if it has any.
    pub fn open() -> Option<Speaker> {
        let (device, supported) = crate::sound_device::speakers("").ok()?;
        let config = supported.config();
        let channels = usize::from(config.channels).max(1);
        let queue = Arc::new(Mutex::new(VecDeque::with_capacity(config.sample_rate as usize)));
        let stream = match supported.sample_format() {
            SampleFormat::F32 => play::<f32>(&device, &config, queue.clone(), channels),
            SampleFormat::I16 => play::<i16>(&device, &config, queue.clone(), channels),
            SampleFormat::U16 => play::<u16>(&device, &config, queue.clone(), channels),
            SampleFormat::I32 => play::<i32>(&device, &config, queue.clone(), channels),
            _ => None,
        }?;
        stream.play().ok()?;
        Some(Speaker { _stream: Some(stream), hushed: std::sync::atomic::AtomicBool::new(false), queue, rate: config.sample_rate })
    }

    /// A speaker with no sound device behind it, for tests.
    #[cfg(test)]
    pub fn fake() -> Speaker {
        Speaker { _stream: None, hushed: std::sync::atomic::AtomicBool::new(false), queue: Arc::new(Mutex::new(VecDeque::new())), rate: 44_100 }
    }

    /// Lets go of what's pushed (and what's waiting) while a newer sound is heard, or takes it up again.
    pub fn hush(&self, on: bool) {
        self.hushed.store(on, std::sync::atomic::Ordering::Relaxed);
        if on {
            self.clear();
        }
    }

    pub fn hushed(&self) -> bool {
        self.hushed.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Queues one stereo sample; the oldest go if too much is waiting.
    pub fn push(&self, left: f32, right: f32) {
        if self.hushed() {
            return;
        }
        let mut queue = self.queue.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let most = (self.rate as f32 * MOST_WAITING_SECONDS) as usize * 2;
        while queue.len() >= most {
            queue.pop_front();
        }
        queue.push_back(left);
        queue.push_back(right);
    }

    /// Lets go of whatever's waiting, as when the machine is paused.
    pub fn clear(&self) {
        self.queue.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clear();
    }
}

fn play<T: SizedSample + FromSample<f32>>(device: &cpal::Device, config: &cpal::StreamConfig, queue: Arc<Mutex<VecDeque<f32>>>, channels: usize) -> Option<cpal::Stream> {
    device
        .build_output_stream::<T, _, _>(
            *config,
            move |data: &mut [T], _| {
                let mut queue = queue.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                for frame in data.chunks_mut(channels) {
                    // Silence when nothing's waiting.
                    let (left, right) = if queue.len() >= 2 { (queue.pop_front().unwrap_or(0.0), queue.pop_front().unwrap_or(0.0)) } else { (0.0, 0.0) };
                    for (channel, sample) in frame.iter_mut().enumerate() {
                        *sample = T::from_sample(if channel % 2 == 0 { left } else { right });
                    }
                }
            },
            |_| {},
            None,
        )
        .ok()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_hushed_speaker_lets_go_of_what_is_pushed() {
        let s = super::Speaker::fake();
        s.push(0.5, 0.5);
        assert_eq!(s.queue.lock().unwrap().len(), 2);
        s.hush(true);
        assert!(s.queue.lock().unwrap().is_empty(), "what waited is let go of");
        s.push(0.5, 0.5);
        assert!(s.queue.lock().unwrap().is_empty());
        s.hush(false);
        s.push(0.5, 0.5);
        assert_eq!(s.queue.lock().unwrap().len(), 2);
    }
}
