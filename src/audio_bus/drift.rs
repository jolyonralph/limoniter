//! Two sound devices each run by a clock of their own, and no two clocks agree: one a few parts in a hundred thousand
//! fast will, over an hour's set, have played a second more than the other. The first device (the one carrying
//! Master) sets the pace; every other device's feed is resampled here by a ratio that is steered, a little at a time,
//! by how full that device's queue is, so it stays near the middle and never runs dry or over.
//!
//! The resampling itself is a four-point Hermite curve through the frames either side, which is smooth enough for a
//! ratio that is within a fraction of a percent of 1 (or between the usual rates, such as 44.1 and 48 kHz, for
//! headphones), and costs little. Nothing here allocates once it's made.

/// The furthest the steering may move the ratio from its nominal one: half a percent, far more than any real
/// clock's error, but too little to hear as a change of pitch.
pub const MOST_CORRECTION: f64 = 0.005;
/// The steering: how much the ratio moves for the queue's error (as a share of its mark), and for that error kept up
/// over time, which settles a steady difference of clocks in twenty seconds or so without overshooting far.
const KP: f64 = 0.011;
const KI: f64 = 0.0016;
const SMOOTH_SECONDS: f64 = 1.5;

pub struct Drift {
    channels: usize,
    /// The device's rate over the mixing's.
    nominal: f64,
    /// How far the ratio is steered from the nominal one, and the steering's memory of the error.
    correction: f64,
    integral: f64,
    smoothed: f64,
    /// How far between the second and third remembered frames the next output frame is.
    pos: f64,
    /// The last four input frames, oldest first.
    history: Vec<f32>,
    /// The queue's fill aimed for, in frames.
    target: f64,
}

impl Drift {
    pub fn new(channels: usize, from_rate: u32, to_rate: u32, target_frames: usize) -> Drift {
        let channels = channels.max(1);
        Drift { channels, nominal: f64::from(to_rate.max(1)) / f64::from(from_rate.max(1)), correction: 0.0, integral: 0.0, smoothed: 0.0, pos: 0.0, history: vec![0.0; channels * 4], target: target_frames.max(1) as f64 }
    }

    /// The ratio of output frames to input frames now.
    pub fn ratio(&self) -> f64 {
        self.nominal * (1.0 + self.correction)
    }

    /// How far it's steered from nominal, as a fraction (so 0.0001 is a hundred parts per million).
    pub fn correction(&self) -> f64 {
        self.correction
    }

    /// The most output frames `input_frames` can make, for the buffer given to `process`.
    pub fn most_out(&self, input_frames: usize) -> usize {
        (input_frames as f64 * self.nominal * (1.0 + MOST_CORRECTION)).ceil() as usize + 2
    }

    /// Resamples `input` (whole frames of the channels), writing to the front of `out` and saying how many samples
    /// were made. `out` must have room for `most_out` frames.
    pub fn process(&mut self, input: &[f32], out: &mut [f32]) -> usize {
        let c = self.channels;
        let step = 1.0 / self.ratio();
        let mut made = 0;
        for frame in input.chunks_exact(c) {
            self.history.copy_within(c.., 0);
            self.history[3 * c..].copy_from_slice(frame);
            while self.pos < 1.0 {
                if made + c > out.len() {
                    break;
                }
                let t = self.pos as f32;
                for ch in 0..c {
                    let (y0, y1, y2, y3) = (self.history[ch], self.history[c + ch], self.history[2 * c + ch], self.history[3 * c + ch]);
                    // The Catmull-Rom (Hermite) curve through y1 and y2, shaped by the frames either side.
                    let a = -0.5 * y0 + 1.5 * y1 - 1.5 * y2 + 0.5 * y3;
                    let b = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
                    let d = -0.5 * y0 + 0.5 * y2;
                    out[made + ch] = ((a * t + b) * t + d) * t + y1;
                }
                made += c;
                self.pos += step;
            }
            self.pos -= 1.0;
        }
        made
    }

    /// Steers the ratio by how full the device's queue is (in frames), `seconds` after the last time.
    pub fn steer(&mut self, fill: usize, seconds: f64) {
        let error = (fill as f64 - self.target) / self.target;
        // The fill jumps about by a callback's worth from one look to the next; what's steered by is its average over
        // a second or so, which moves only as the clocks really part.
        let smoothing = (seconds / SMOOTH_SECONDS).min(1.0);
        self.smoothed += (error - self.smoothed) * smoothing;
        // A full queue means the device takes less than is made: fewer frames are made for it.
        self.integral = (self.integral + self.smoothed * seconds).clamp(-MOST_CORRECTION / KI, MOST_CORRECTION / KI);
        self.correction = (-(KP * self.smoothed + KI * self.integral)).clamp(-MOST_CORRECTION, MOST_CORRECTION);
    }
}
