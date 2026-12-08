//! Sound files played one after another, round and round, as a single stream: when one runs out the next carries on
//! in the same buffer, so there is no gap between them. Each starts with a very short fade-up, so a join can't click.
//! After the last song there can be a stretch of silence (the gap) before the first starts again, so the stream's
//! position stays exact across a whole round. (Used by the hidden About intro's two songs.)

use crate::sound::SoundPlayer;

pub struct SoundQueue {
    players: Vec<SoundPlayer>,
    current: usize,
    /// How many songs (and gaps) have run out and been followed by the next.
    changes: u64,
    /// The silence after the last song, in frames (none if 0); while it plays `current` is `players.len()`.
    gap_frames: usize,
    gap_done: usize,
    rate: u32,
    /// Frames of fade-up still to do at the start of a song, and how long the whole fade is.
    ramp_left: usize,
    ramp: usize,
}

impl SoundQueue {
    /// The songs (their bytes and file names), to play in this order and again from the first.
    pub fn new(songs: &[(&[u8], &str)], gap_seconds: f64, out_rate: u32) -> Result<SoundQueue, String> {
        let players = songs.iter().map(|(bytes, name)| SoundPlayer::new(bytes.to_vec(), name, out_rate)).collect::<Result<Vec<_>, _>>()?;
        if players.is_empty() {
            return Err("no songs".to_string());
        }
        let ramp = (out_rate / 250).max(1) as usize;
        Ok(SoundQueue { players, current: 0, changes: 0, gap_frames: (gap_seconds.max(0.0) * f64::from(out_rate)).round() as usize, gap_done: 0, rate: out_rate, ramp_left: 0, ramp })
    }

    /// Plays into `out` (stereo, interleaved), going on to the next song in the same buffer when one runs out.
    pub fn render(&mut self, out: &mut [f32]) {
        let mut done = 0;
        // A song that makes no sound at all must not spin this round for ever.
        let mut empty = 0;
        while done < out.len() {
            let rest = &mut out[done..];
            if self.current == self.players.len() {
                // The silence after the last song.
                let frames = (rest.len() / 2).min(self.gap_frames - self.gap_done);
                rest[..frames * 2].fill(0.0);
                self.gap_done += frames;
                done += frames * 2;
                if done >= out.len() {
                    break;
                }
                self.next();
                continue;
            }
            let frames = self.players[self.current].render_part(rest);
            // The fade-up at the start of a song.
            for frame in rest.as_chunks_mut::<2>().0.iter_mut().take(frames.min(self.ramp_left)) {
                let gain = 1.0 - self.ramp_left as f32 / self.ramp as f32;
                frame[0] *= gain;
                frame[1] *= gain;
                self.ramp_left -= 1;
            }
            done += frames * 2;
            if done >= out.len() {
                break;
            }
            empty = if frames == 0 { empty + 1 } else { 0 };
            if empty > self.players.len() {
                out[done..].fill(0.0);
                break;
            }
            self.next();
        }
    }

    /// How many places there are in a round: the songs, and the gap if there is one.
    fn slots(&self) -> u64 {
        (self.players.len() + usize::from(self.gap_frames > 0)) as u64
    }

    /// Goes on to the next song, or to the gap after the last, or back to the first.
    fn next(&mut self) {
        self.changes += 1;
        self.current = (self.changes % self.slots()) as usize;
        self.gap_done = 0;
        if self.current < self.players.len() {
            self.players[self.current].seek(0.0);
            self.ramp_left = self.ramp;
        }
    }

    /// Goes to a place: the slot `finished % slots` (after `finished` songs or gaps have finished) at `seconds` into it.
    pub fn seek(&mut self, finished: u64, seconds: f64) {
        self.changes = finished;
        self.current = (finished % self.slots()) as usize;
        self.ramp_left = 0;
        self.gap_done = 0;
        if self.current < self.players.len() {
            self.players[self.current].seek(seconds);
        } else {
            self.gap_done = ((seconds * f64::from(self.rate)) as usize).min(self.gap_frames);
        }
    }

    /// Seconds into the song (or the gap) now playing.
    pub fn time(&self) -> f64 {
        if self.current < self.players.len() { self.players[self.current].time() } else { self.gap_done as f64 / f64::from(self.rate) }
    }

    /// How many songs have finished so far (the one playing is number `finished() % slots`).
    pub fn finished(&self) -> u64 {
        self.changes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn songs_follow_one_another_in_the_same_stream_round_and_round_with_no_gap() {
        let songs = [(crate::about_sae::SONGS[0].bytes, "a.mp3"), (crate::about_sae::SONGS[1].bytes, "b.mp3")];
        let mut queue = SoundQueue::new(&songs, 0.0, 44_100).unwrap();
        // Right up to the first song's end, with a piece that runs across the join.
        queue.seek(0, crate::about_sae::SONGS[0].seconds - 1.0);
        let mut out = vec![0.0f32; 44_100 * 2 * 3];
        queue.render(&mut out);
        assert_eq!(queue.finished(), 1, "the second song has begun");
        assert!(queue.time() > 1.5 && queue.time() < 2.5, "about two seconds into it: {}", queue.time());
        // No stretch of silence at the join (the fade-up is a few milliseconds), and no sample is beyond the range.
        let mut run = 0;
        let mut longest = 0;
        for frame in out.as_chunks::<2>().0 {
            run = if frame[0] == 0.0 && frame[1] == 0.0 { run + 1 } else { 0 };
            longest = longest.max(run);
        }
        assert!(longest < 400, "no gap: {longest} silent frames in a row");
        assert!(out.iter().all(|s| s.abs() <= 1.5));
        // The second ends and the first begins again.
        queue.seek(1, crate::about_sae::SONGS[1].seconds - 1.0);
        queue.render(&mut out);
        assert_eq!(queue.finished(), 2);
        assert!(queue.time() < 2.5, "the first song again: {}", queue.time());
    }

    #[test]
    fn a_gap_of_silence_follows_the_last_song_with_the_position_exact() {
        let songs = [(crate::about_sae::SONGS[0].bytes, "a.mp3"), (crate::about_sae::SONGS[1].bytes, "b.mp3")];
        let mut queue = SoundQueue::new(&songs, 2.0, 44_100).unwrap();
        queue.seek(1, crate::about_sae::SONGS[1].seconds - 0.5);
        let mut out = vec![0.0f32; 44_100 * 2];
        queue.render(&mut out);
        assert_eq!(queue.finished(), 2, "the gap has begun");
        // Seeking an MP3 lands on one of its frames (1152 samples, about 26 ms), so the song can end up to that much
        // either side of half a second; from then on the gap is silent to the sample, and as long as it should be.
        let frame = 2 * 1_323;
        assert!((queue.time() - 0.5).abs() < 0.03, "half a second into the gap: {}", queue.time());
        assert!(out[44_100 + frame..].iter().all(|s| *s == 0.0), "silent in the gap");
        // Through the rest of the gap and into the first song again.
        let mut more = vec![0.0f32; 44_100 * 2 * 2];
        queue.render(&mut more);
        assert_eq!(queue.finished(), 3);
        assert!((queue.time() - 0.5).abs() < 0.03, "half a second into the first song again: {}", queue.time());
        assert!(more[..44_100 * 2 * 3 / 2 - frame].iter().all(|s| *s == 0.0));
    }
}
