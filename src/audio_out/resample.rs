//! Resampling with a windowed-sinc low-pass: the new rate's Nyquist is the cutoff when going down, so nothing
//! above it folds back as noise; going up, the old Nyquist is.

fn bessel_i0(x: f64) -> f64 {
    let (mut sum, mut term) = (1.0, 1.0);
    let q = x * x / 4.0;
    for k in 1..60 {
        term *= q / (f64::from(k) * f64::from(k));
        sum += term;
        if term < sum * 1e-17 {
            break;
        }
    }
    sum
}

/// `input` (one channel, at `from` Hz) at `to` Hz.
pub fn resample(input: &[f32], from: f64, to: f64) -> Vec<f32> {
    if input.is_empty() || (from - to).abs() < 1e-9 {
        return input.to_vec();
    }
    let step = from / to;
    let out_len = ((input.len() as f64) / step).floor() as usize;
    // The lower of the two rates sets the cutoff, a little under its Nyquist.
    let ratio = (to / from).min(1.0);
    let cutoff = ratio * 0.95;
    // Half the kernel's width, in input samples: sixteen zero crossings of the cutoff's sinc each side.
    let half = (16.0 / cutoff).max(8.0);
    const OVER: usize = 256;
    let beta = 9.0;
    let norm = bessel_i0(beta);
    let size = (half * OVER as f64).ceil() as usize + 2;
    let table: Vec<f32> = (0..=size)
        .map(|i| {
            let x = i as f64 / OVER as f64;
            if x >= half {
                return 0.0;
            }
            let sinc = if x == 0.0 { cutoff } else { (std::f64::consts::PI * cutoff * x).sin() / (std::f64::consts::PI * x) };
            let r = x / half;
            let window = bessel_i0(beta * (1.0 - r * r).sqrt()) / norm;
            (sinc * window) as f32
        })
        .collect();
    let mut out = Vec::with_capacity(out_len);
    let last = input.len() as isize - 1;
    for n in 0..out_len {
        let t = n as f64 * step;
        let lo = ((t - half).ceil() as isize).max(0);
        let hi = ((t + half).floor() as isize).min(last);
        let mut sum = 0f64;
        for i in lo..=hi {
            let d = (t - i as f64).abs() * OVER as f64;
            let k = d as usize;
            let f = (d - k as f64) as f32;
            let h = table[k] * (1.0 - f) + table[(k + 1).min(table.len() - 1)] * f;
            sum += f64::from(h) * f64::from(input[i as usize]);
        }
        out.push(sum as f32);
    }
    out
}
