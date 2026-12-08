//! Playing a stretch of the editor's sound through the speakers, with a position that moves (for the play line), a
//! loop, and a stop. `Player` mixes and is all there is under test (nothing opens a sound device there); `Playback`
//! gives it a stream.

use cpal::traits::{DeviceTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// A stretch of sound being played.
pub struct Player {
    left: Vec<f32>,
    right: Vec<f32>,
    rate: f64,
    /// Where it is, in frames of the sound from the start of the stretch.
    pos: f64,
    /// The stretch's first frame in the whole sound.
    base: usize,
    pub looping: bool,
    ended: bool,
    /// Held where it is (by a view of the same file in another player): it makes no sound and doesn't move.
    paused: bool,
}

impl Player {
    pub fn new(wave: &super::sound_edit::Wave, from: usize, to: usize, looping: bool) -> Player {
        let to = to.min(wave.len());
        let from = from.min(to);
        let left = wave.chans[0][from..to].to_vec();
        let right = wave.chans.get(1).map_or_else(|| left.clone(), |r| r[from..to].to_vec());
        Player { left, right, rate: wave.rate.max(1.0), pos: 0.0, base: from, looping, ended: from >= to, paused: false }
    }

    /// The frame being played now, in the whole sound.
    pub fn position(&self) -> usize {
        self.base + (self.pos as usize).min(self.left.len())
    }

    pub fn ended(&self) -> bool {
        self.ended
    }

    pub fn paused(&self) -> bool {
        self.paused
    }

    /// Goes to a frame of the whole sound (one outside the stretch goes to its nearest end), to play on from there.
    pub fn seek_frame(&mut self, frame: usize) {
        let n = self.left.len();
        self.pos = frame.saturating_sub(self.base).min(n.saturating_sub(1)) as f64;
        self.ended = n == 0;
    }

    /// Mixes stereo frames (left, right, left, right) for speakers at `out_rate`, linearly interpolated.
    pub fn render(&mut self, out: &mut [f32], out_rate: f64) {
        let step = self.rate / out_rate.max(1.0);
        let n = self.left.len();
        for frame in out.as_chunks_mut::<2>().0 {
            if self.ended || n == 0 || self.paused {
                frame[0] = 0.0;
                frame[1] = 0.0;
                continue;
            }
            let i = self.pos as usize;
            let t = (self.pos - i as f64) as f32;
            let j = if i + 1 < n { i + 1 } else if self.looping { 0 } else { i };
            frame[0] = self.left[i] + (self.left[j] - self.left[i]) * t;
            frame[1] = self.right[i] + (self.right[j] - self.right[i]) * t;
            self.pos += step;
            if self.pos >= n as f64 {
                if self.looping {
                    self.pos -= n as f64;
                } else {
                    self.ended = true;
                }
            }
        }
    }
}

fn lock(shared: &Mutex<Player>) -> MutexGuard<'_, Player> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A player with its stream.
pub struct Playback {
    shared: Arc<Mutex<Player>>,
    _stream: Option<cpal::Stream>,
}

fn stream<T: SizedSample + FromSample<f32>>(device: &cpal::Device, config: &cpal::StreamConfig, shared: Arc<Mutex<Player>>) -> Result<cpal::Stream, String> {
    let channels = usize::from(config.channels).max(1);
    let out_rate = f64::from(config.sample_rate);
    let mut scratch: Vec<f32> = Vec::new();
    device
        .build_output_stream::<T, _, _>(
            *config,
            move |data: &mut [T], _| {
                let frames = data.len() / channels;
                scratch.resize(frames * 2, 0.0);
                lock(&shared).render(&mut scratch, out_rate);
                for (frame, sample) in data.chunks_mut(channels).zip(scratch.as_chunks::<2>().0.iter()) {
                    for (channel, out) in frame.iter_mut().enumerate() {
                        *out = T::from_sample(if channel % 2 == 0 { sample[0] } else { sample[1] });
                    }
                }
            },
            |_| {},
            None,
        )
        .map_err(|e| crate::i18n::tf!("The sound device wouldn't play ({e})."))
}

impl Playback {
    /// Starts playing through the speakers. (Never called by a test: they use `Playback::silent`.)
    pub fn start(player: Player) -> Result<Playback, String> {
        let (device, config) = crate::sound_device::speakers(crate::i18n::tr("There's no sound device to play through."))?;
        let format = config.sample_format();
        let config: cpal::StreamConfig = config.config();
        let shared = Arc::new(Mutex::new(player));
        let stream = match format {
            SampleFormat::F32 => stream::<f32>(&device, &config, shared.clone()),
            SampleFormat::I16 => stream::<i16>(&device, &config, shared.clone()),
            SampleFormat::U16 => stream::<u16>(&device, &config, shared.clone()),
            SampleFormat::I32 => stream::<i32>(&device, &config, shared.clone()),
            other => Err(crate::i18n::tf!("The sound device wants samples as {other}, which Limoniter doesn't make.")),
        }?;
        stream.play().map_err(|e| crate::i18n::tf!("The sound device wouldn't start ({e})."))?;
        Ok(Playback { shared, _stream: Some(stream) })
    }

    /// Playing with no speakers: the window moves it along by `advance`, as the speakers would. For tests and pictures.
    pub fn silent(player: Player) -> Playback {
        Playback { shared: Arc::new(Mutex::new(player)), _stream: None }
    }

    pub fn position(&self) -> usize {
        lock(&self.shared).position()
    }

    pub fn ended(&self) -> bool {
        lock(&self.shared).ended()
    }

    pub fn paused(&self) -> bool {
        lock(&self.shared).paused()
    }

    /// Holds it where it is, or lets it go on.
    pub fn set_paused(&self, on: bool) {
        lock(&self.shared).paused = on;
    }

    /// Goes to a frame of the whole sound.
    pub fn seek_frame(&self, frame: usize) {
        lock(&self.shared).seek_frame(frame);
    }

    /// Plays on by `seconds` of sound with no speakers.
    #[cfg(test)]
    pub fn advance(&self, seconds: f64) {
        let mut buf = vec![0.0f32; ((seconds * 1000.0) as usize).max(1) * 2];
        lock(&self.shared).render(&mut buf, 1000.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sound_edit::Wave;

    fn ramp() -> Wave {
        Wave { rate: 100.0, chans: vec![(0..100).map(|i| i as f32 / 100.0).collect()] }
    }

    #[test]
    fn it_plays_a_stretch_at_the_speakers_rate_and_ends() {
        let mut p = Player::new(&ramp(), 20, 60, false);
        assert_eq!(p.position(), 20);
        let mut out = vec![0.0f32; 2 * 200];
        p.render(&mut out, 200.0);
        // Twice the rate: each frame is two output frames; the first is the sound's 20th.
        assert!((out[0] - 0.2).abs() < 1e-6 && (out[2] - 0.205).abs() < 1e-6);
        assert!(p.ended());
        assert_eq!(out[2 * 150], 0.0);
        assert_eq!(out[1], out[0]);
    }

    #[test]
    fn a_loop_starts_again_and_the_position_follows() {
        let mut p = Player::new(&ramp(), 10, 20, true);
        let mut out = vec![0.0f32; 2 * 25];
        p.render(&mut out, 100.0);
        assert!(!p.ended());
        assert_eq!(p.position(), 15);
        assert!((out[2 * 10] - 0.10).abs() < 1e-6);
    }

    #[test]
    fn a_paused_player_holds_still_and_a_seek_goes_to_the_frame() {
        let play = Playback::silent(Player::new(&ramp(), 20, 80, false));
        play.advance(0.1);
        let held = play.position();
        play.set_paused(true);
        play.advance(0.2);
        assert_eq!(play.position(), held);
        play.seek_frame(70);
        assert_eq!(play.position(), 70);
        assert!(play.paused());
        play.set_paused(false);
        play.advance(0.05);
        assert!(play.position() >= 74 && !play.ended());
    }

    #[test]
    fn a_silent_playback_is_moved_along_by_hand() {
        let play = Playback::silent(Player::new(&ramp(), 0, 100, false));
        play.advance(0.5);
        assert!((49..=51).contains(&play.position()));
        play.advance(2.0);
        assert!(play.ended());
    }
}
