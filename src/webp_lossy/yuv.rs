//! RGB to the Y′CbCr that VP8 codes (ITU-R BT.601, luma 16 to 235), with the two colour planes at half the width
//! and height. Each colour sample starts as the average of its 2×2 pixels; then each pixel's luma is chosen so that,
//! with the colour the decoder will smooth back up from those samples, the pixel comes back as close to its own red,
//! green and blue as it can; then each colour sample is moved by the error its pixels still have, and the luma chosen
//! again. That keeps the edges of coloured things from going light, dark or washed out where the colour is shared
//! with a neighbour (what libwebp calls "sharp" conversion, done more simply).

/// The three planes, each padded out to whole macroblocks by repeating the last column and row.
pub(super) struct Planes {
    pub(super) y: Vec<u8>,
    pub(super) u: Vec<u8>,
    pub(super) v: Vec<u8>,
    pub(super) mbw: usize,
    pub(super) mbh: usize,
}

impl Planes {
    pub(super) fn y_stride(&self) -> usize {
        self.mbw * 16
    }

    pub(super) fn uv_stride(&self) -> usize {
        self.mbw * 8
    }
}

// How the decoder turns Y′CbCr back into RGB (the same factors as libwebp's and image-webp's fixed-point ones).
const KY: f32 = 1.164_38;
const KRV: f32 = 1.596_03;
const KGU: f32 = 0.391_76;
const KGV: f32 = 0.812_97;
const KBU: f32 = 2.017_23;

fn to_u(r: f32, g: f32, b: f32) -> f32 {
    128.0 - 0.148_223 * r - 0.290_993 * g + 0.439_216 * b
}

fn to_v(r: f32, g: f32, b: f32) -> f32 {
    128.0 + 0.439_216 * r - 0.367_788 * g - 0.071_427 * b
}

/// The luma that brings the pixel `target` back best with the colour `u`, `v` (centred on 0): least squares over the
/// three channels, leaving out any that the decoder would clip at 0 or 255 whatever the luma, which can't be helped.
fn best_luma(target: [f32; 3], u: f32, v: f32) -> u8 {
    let offset = [KRV * v, -KGU * u - KGV * v, KBU * u];
    let mut active = [true; 3];
    let mut y = 0.0f32;
    for _ in 0..3 {
        let (mut sum, mut n) = (0.0f32, 0);
        for c in 0..3 {
            if active[c] {
                sum += (target[c] - offset[c]) / KY;
                n += 1;
            }
        }
        if n == 0 {
            break;
        }
        y = sum / n as f32;
        let mut changed = false;
        for c in 0..3 {
            let made = KY * y + offset[c];
            // A channel clipped on the side its target lies is as good as it can be, so the others decide.
            let clipped = (made > 255.0 && target[c] >= 254.5) || (made < 0.0 && target[c] <= 0.5);
            if active[c] == clipped {
                active[c] = !clipped;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    (16.0 + y).round().clamp(0.0, 255.0) as u8
}

/// The picture's planes. Pixels that are wholly see-through in an 8×8 block are flattened to the block's average,
/// since nothing of them shows and a flat block costs almost nothing.
pub(super) fn from_rgba(rgba: &[u8], width: usize, height: usize) -> Planes {
    let mbw = width.div_ceil(16);
    let mbh = height.div_ceil(16);
    let (ys, cs) = (mbw * 16, mbw * 8);
    let (cw, ch) = (width.div_ceil(2), height.div_ceil(2));
    let mut planes = Planes { y: vec![0; ys * mbh * 16], u: vec![128; cs * mbh * 8], v: vec![128; cs * mbh * 8], mbw, mbh };
    let px = |x: usize, y: usize| {
        let i = (y * width + x) * 4;
        [f32::from(rgba[i]), f32::from(rgba[i + 1]), f32::from(rgba[i + 2])]
    };

    // The colour of each 2×2 block, from the average of the pixels in it.
    for cy in 0..ch {
        for cx in 0..cw {
            let (mut sum, mut n) = ([0.0f32; 3], 0.0f32);
            for y in cy * 2..(cy * 2 + 2).min(height) {
                for x in cx * 2..(cx * 2 + 2).min(width) {
                    let p = px(x, y);
                    for c in 0..3 {
                        sum[c] += p[c];
                    }
                    n += 1.0;
                }
            }
            let (r, g, b) = (sum[0] / n, sum[1] / n, sum[2] / n);
            planes.u[cy * cs + cx] = to_u(r, g, b).round().clamp(0.0, 255.0) as u8;
            planes.v[cy * cs + cx] = to_v(r, g, b).round().clamp(0.0, 255.0) as u8;
        }
    }

    // Each pixel's luma, against the colour the decoder smooths up from the samples (9:3:3:1 from the nearest four).
    // Then once more after the colour samples are moved by the average error left in their pixels: the colour that
    // brings the block back best, given the luma, isn't quite the average of its pixels.
    for pass in 0..2 {
        let refine = pass == 0;
        let mut err = if refine { vec![[0f32; 3]; cs * ch] } else { Vec::new() };
        for y in 0..height {
            let cy = y / 2;
            let ny = if y % 2 == 1 { (cy + 1).min(ch - 1) } else { cy.saturating_sub(1) };
            for x in 0..width {
                let cx = x / 2;
                let nx = if x % 2 == 1 { (cx + 1).min(cw - 1) } else { cx.saturating_sub(1) };
                let up = |p: &[u8]| {
                    let s = 9 * u32::from(p[cy * cs + cx]) + 3 * u32::from(p[cy * cs + nx]) + 3 * u32::from(p[ny * cs + cx]) + u32::from(p[ny * cs + nx]);
                    ((s + 8) >> 4) as f32 - 128.0
                };
                let (u, v) = (up(&planes.u), up(&planes.v));
                let t = px(x, y);
                let luma = best_luma(t, u, v);
                planes.y[y * ys + x] = luma;
                if refine {
                    let yy = KY * (f32::from(luma) - 16.0);
                    let made = [yy + KRV * v, yy - KGU * u - KGV * v, yy + KBU * u];
                    let e = &mut err[cy * cs + cx];
                    for c in 0..3 {
                        e[c] += t[c] - made[c].clamp(0.0, 255.0);
                    }
                }
            }
        }
        if refine {
            for cy in 0..ch {
                for cx in 0..cw {
                    let n = (((cx * 2 + 2).min(width) - cx * 2) * ((cy * 2 + 2).min(height) - cy * 2)) as f32;
                    let e = err[cy * cs + cx];
                    let (r, g, b) = (e[0] / n, e[1] / n, e[2] / n);
                    let i = cy * cs + cx;
                    planes.u[i] = (f32::from(planes.u[i]) + to_u(r, g, b) - 128.0).round().clamp(0.0, 255.0) as u8;
                    planes.v[i] = (f32::from(planes.v[i]) + to_v(r, g, b) - 128.0).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
    }

    if rgba.as_chunks::<4>().0.iter().any(|p| p[3] == 0) {
        flatten_hidden(&mut planes, rgba, width, height);
    }
    pad(&mut planes.y, ys, width, height, mbh * 16);
    pad(&mut planes.u, cs, cw, ch, mbh * 8);
    pad(&mut planes.v, cs, cw, ch, mbh * 8);
    planes
}

/// Flattens each 8×8 block (and its 4×4 of colour) whose pixels in the picture are all wholly see-through.
fn flatten_hidden(planes: &mut Planes, rgba: &[u8], width: usize, height: usize) {
    let (ys, cs) = (planes.y_stride(), planes.uv_stride());
    for by in (0..height).step_by(8) {
        for bx in (0..width).step_by(8) {
            let (x1, y1) = ((bx + 8).min(width), (by + 8).min(height));
            let hidden = (by..y1).all(|y| (bx..x1).all(|x| rgba[(y * width + x) * 4 + 3] == 0));
            if !hidden {
                continue;
            }
            let mean = |plane: &[u8], stride: usize, xs: std::ops::Range<usize>, rows: std::ops::Range<usize>| {
                let (mut sum, mut n) = (0u32, 0u32);
                for y in rows.clone() {
                    for x in xs.clone() {
                        sum += u32::from(plane[y * stride + x]);
                        n += 1;
                    }
                }
                ((sum + n / 2) / n.max(1)) as u8
            };
            let m = mean(&planes.y, ys, bx..x1, by..y1);
            for y in by..y1 {
                planes.y[y * ys + bx..y * ys + x1].fill(m);
            }
            let (cx0, cy0, cx1, cy1) = (bx / 2, by / 2, x1.div_ceil(2), y1.div_ceil(2));
            for plane in [&mut planes.u, &mut planes.v] {
                let m = mean(plane, cs, cx0..cx1, cy0..cy1);
                for y in cy0..cy1 {
                    plane[y * cs + cx0..y * cs + cx1].fill(m);
                }
            }
        }
    }
}

/// Repeats the last column of a plane to its full width, then its last row to its full height.
fn pad(plane: &mut [u8], stride: usize, width: usize, height: usize, rows: usize) {
    for y in 0..height {
        let last = plane[y * stride + width - 1];
        plane[y * stride + width..(y + 1) * stride].fill(last);
    }
    for y in height..rows {
        plane.copy_within((height - 1) * stride..height * stride, y * stride);
    }
}
