//! Segments: the macroblocks sorted into four groups by how busy their luma is, so that busy texture (where the eye
//! misses small errors) can be quantised a little more coarsely and smooth areas (where blocks and banding show) a
//! little more finely, at the same overall size. This is the idea of libwebp's "spatial noise shaping", done simply.

use super::dsp;
use super::yuv::Planes;

/// How busy each macroblock is: the average size of the AC coefficients of its sixteen 4×4 luma blocks, on a log
/// scale so that the groups spread over textures of every strength.
fn busyness(planes: &Planes) -> Vec<f32> {
    let ys = planes.y_stride();
    let zero = [0u8; 16];
    let mut out = Vec::with_capacity(planes.mbw * planes.mbh);
    for mby in 0..planes.mbh {
        for mbx in 0..planes.mbw {
            let mut sum = 0u32;
            for b in 0..16 {
                let at = (mby * 16 + (b / 4) * 4) * ys + mbx * 16 + (b % 4) * 4;
                let c = dsp::fdct(&planes.y[at..], ys, &zero, 4);
                sum += c[1..].iter().map(|v| v.unsigned_abs()).sum::<u32>();
            }
            out.push((sum as f32 / 256.0 + 1.0).ln());
        }
    }
    out
}

/// Each macroblock's segment (0 the smoothest, 3 the busiest) and where each segment sits between the smoothest
/// and busiest, from -1 to 1. None when the picture is too even for segments to be worth their bits.
pub(super) fn analyse(planes: &Planes) -> Option<(Vec<u8>, [f32; 4])> {
    let values = busyness(planes);
    if values.len() < 16 {
        return None;
    }
    let mut sorted = values.clone();
    sorted.sort_by(f32::total_cmp);
    let at = |f: f32| sorted[((sorted.len() - 1) as f32 * f) as usize];
    let mut centres = [at(0.125), at(0.375), at(0.625), at(0.875)];
    let mut map = vec![0u8; values.len()];
    for _ in 0..12 {
        let mut sums = [0f32; 4];
        let mut counts = [0u32; 4];
        for (m, &v) in map.iter_mut().zip(&values) {
            let nearest = (0..4).min_by(|&a, &b| (v - centres[a]).abs().total_cmp(&(v - centres[b]).abs())).unwrap_or(0);
            *m = nearest as u8;
            sums[nearest] += v;
            counts[nearest] += 1;
        }
        for k in 0..4 {
            if counts[k] > 0 {
                centres[k] = sums[k] / counts[k] as f32;
            }
        }
    }
    let (low, high) = (centres.iter().copied().fold(f32::MAX, f32::min), centres.iter().copied().fold(f32::MIN, f32::max));
    if high - low < 0.3 {
        return None;
    }
    let mid = (low + high) / 2.0;
    let half = (high - low) / 2.0;
    Some((map, centres.map(|c| (c - mid) / half)))
}
