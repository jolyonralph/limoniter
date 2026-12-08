//! The forward MDCT by way of a DCT-IV, which is a complex FFT of a quarter of the length, and the Vorbis window.

use std::f64::consts::PI;

pub struct Mdct {
    /// Spectral lines.
    n: usize,
    #[allow(dead_code)]
    window: Vec<f64>,
    pre: Vec<(f64, f64)>,
    post: Vec<(f64, f64)>,
    fft_twiddle: Vec<(f64, f64)>,
    bitrev: Vec<usize>,
}

impl Mdct {
    /// For `n` spectral lines (the block is 2n samples long).
    pub fn new(n: usize) -> Mdct {
        let size = 2 * n;
        let window = (0..size).map(|i| (PI / 2.0 * (PI * (i as f64 + 0.5) / size as f64).sin().powi(2)).sin()).collect();
        let half = n / 2;
        let pre = (0..half).map(|m| {
            let a = -PI * (4 * m + 1) as f64 / (4 * n) as f64;
            (a.cos(), a.sin())
        }).collect();
        let post = (0..half).map(|k| {
            let a = -PI * k as f64 / n as f64;
            (a.cos(), a.sin())
        }).collect();
        let fft_twiddle = (0..half / 2).map(|k| {
            let a = -2.0 * PI * k as f64 / half as f64;
            (a.cos(), a.sin())
        }).collect();
        let bits = half.trailing_zeros();
        let bitrev = (0..half).map(|i| i.reverse_bits() >> (usize::BITS - bits)).collect();
        Mdct { n, window, pre, post, fft_twiddle, bitrev }
    }

    #[cfg(test)]
    pub fn window(&self) -> &[f64] {
        &self.window
    }

    fn fft(&self, data: &mut [(f64, f64)]) {
        let n = data.len();
        for (i, &j) in self.bitrev.iter().enumerate() {
            if j > i {
                data.swap(i, j);
            }
        }
        let mut len = 2;
        while len <= n {
            let step = n / len;
            for start in (0..n).step_by(len) {
                for k in 0..len / 2 {
                    let (wr, wi) = self.fft_twiddle[k * step];
                    let (ar, ai) = data[start + k];
                    let (br, bi) = data[start + k + len / 2];
                    let (tr, ti) = (br * wr - bi * wi, br * wi + bi * wr);
                    data[start + k] = (ar + tr, ai + ti);
                    data[start + k + len / 2] = (ar - tr, ai - ti);
                }
            }
            len *= 2;
        }
    }

    /// DCT-IV of `u` (length n): X[k] = sum u[j] cos(pi/n (j+1/2)(k+1/2)).
    fn dct4(&self, u: &[f64], out: &mut [f64]) {
        let n = self.n;
        let half = n / 2;
        let mut t: Vec<(f64, f64)> = (0..half)
            .map(|m| {
                let (a, b) = (u[2 * m], u[n - 1 - 2 * m]);
                let (c, s) = self.pre[m];
                (a * c - b * s, a * s + b * c)
            })
            .collect();
        self.fft(&mut t);
        for k in 0..half {
            let (c, s) = self.post[k];
            let (re, im) = (t[k].0 * c - t[k].1 * s, t[k].0 * s + t[k].1 * c);
            out[2 * k] = re;
            out[n - 1 - 2 * k] = -im;
        }
    }

    /// The MDCT of 2n samples (windowed here) as n lines, scaled so that the decoder's unscaled inverse gives the
    /// samples back.
    #[allow(dead_code)]
    pub fn forward(&self, samples: &[f32], out: &mut [f64]) {
        self.forward_windowed(samples, &self.window, out);
    }

    /// The same with a window of the caller's own (for the blocks beside a short one).
    pub fn forward_windowed(&self, samples: &[f32], window: &[f64], out: &mut [f64]) {
        let n = self.n;
        let z: Vec<f64> = (0..2 * n).map(|i| f64::from(samples[i]) * window[i]).collect();
        let mut u = vec![0f64; n];
        for i in 0..n / 2 {
            u[i] = -z[3 * n / 2 - 1 - i] - z[3 * n / 2 + i];
            u[n / 2 + i] = z[i] - z[n - 1 - i];
        }
        self.dct4(&u, out);
        let scale = 2.0 / n as f64;
        out.iter_mut().for_each(|v| *v *= scale);
    }
}

#[cfg(test)]
pub fn direct(samples: &[f32], n: usize, window: &[f64]) -> Vec<f64> {
    (0..n)
        .map(|k| {
            let mut s = 0.0;
            for i in 0..2 * n {
                s += f64::from(samples[i]) * window[i] * (PI / n as f64 * (i as f64 + 0.5 + n as f64 / 2.0) * (k as f64 + 0.5)).cos();
            }
            s * 2.0 / n as f64
        })
        .collect()
}
