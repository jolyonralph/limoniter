//! Frequency-shift keying as the BBC Micro, the Electron and the MSX use it: a carrier of 2400 Hz waves, a 0 bit one
//! wave of 1200 Hz and a 1 bit two of 2400 Hz (at 1200 baud; at 300 baud four of 1200 Hz and eight of 2400 Hz).
//! This reads the waves into bits, following the tape's speed from the carrier and then from the waves themselves.

/// A 2400 Hz wave, in seconds.
pub const SHORT: f64 = 1.0 / 2400.0;

/// The waves between same-way edges.
pub fn periods(times: &[f64]) -> Vec<f64> {
    times.windows(2).map(|w| w[1] - w[0]).collect()
}

/// A stretch of carrier: where it starts and ends (as indexes into the periods), and its wave's length.
pub struct Tone {
    pub start: usize,
    pub end: usize,
    pub wave: f64,
}

/// The next stretch of at least `min` equal short waves from `at` on.
pub fn find_tone(per: &[f64], mut at: usize, min: usize) -> Option<Tone> {
    while at + min < per.len() {
        let mut reference = per[at];
        if !(SHORT * 0.55..SHORT * 1.6).contains(&reference) {
            at += 1;
            continue;
        }
        let mut j = at;
        while j < per.len() && (per[j] - reference).abs() <= 0.18 * reference {
            reference += (per[j] - reference) * 0.01;
            j += 1;
        }
        if j - at >= min {
            return Some(Tone { start: at, end: j, wave: reference });
        }
        at = j.max(at + 1);
    }
    None
}

/// Bits, read one at a time from the waves after a tone.
pub struct Reader<'a> {
    per: &'a [f64],
    pub at: usize,
    /// A short wave's length now, which follows the tape's speed.
    pub wave: f64,
    /// Waves in a bit's half: 1 at 1200 baud, 4 at 300.
    per_bit: usize,
    /// Bits that weren't clean.
    pub doubtful: usize,
}

impl<'a> Reader<'a> {
    pub fn new(per: &'a [f64], at: usize, wave: f64, per_bit: usize) -> Self {
        Reader { per, at, wave, per_bit, doubtful: 0 }
    }

    fn long(&self, p: f64) -> bool {
        p > self.wave * 1.5
    }

    /// The next bit, or none at a gap or the end.
    pub fn bit(&mut self) -> Option<bool> {
        let p = *self.per.get(self.at)?;
        if p > self.wave * 2.9 {
            return None;
        }
        let long = self.long(p);
        let cells = if long { self.per_bit } else { 2 * self.per_bit };
        for n in 0..cells {
            let q = *self.per.get(self.at + n)?;
            if self.long(q) != long {
                self.doubtful += 1;
            }
            let short = if long { q / 2.0 } else { q };
            if (short - self.wave).abs() < 0.3 * self.wave {
                self.wave += (short - self.wave) * 0.02;
            }
        }
        self.at += cells;
        Some(!long)
    }

    /// A byte: a 0 start bit, eight bits lowest first and `stops` 1 bits; and whether its frame was right.
    pub fn byte(&mut self, stops: usize) -> Option<(u8, bool)> {
        if self.bit()? {
            return None;
        }
        let mut value = 0u8;
        for k in 0..8 {
            value |= u8::from(self.bit()?) << k;
        }
        let mut ok = true;
        for _ in 0..stops {
            ok &= self.bit()?;
        }
        Some((value, ok))
    }
}
