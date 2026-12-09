// Parts of this file are ported from libwebp (https://chromium.googlesource.com/webm/libwebp): the forward
// transform's rounding constants, as its encoder uses them. libwebp's licence follows.
//
// Copyright (c) 2010, Google Inc. All rights reserved.
//
// Redistribution and use in source and binary forms, with or without modification, are permitted provided that the
// following conditions are met:
//
//   * Redistributions of source code must retain the above copyright notice, this list of conditions and the
//     following disclaimer.
//
//   * Redistributions in binary form must reproduce the above copyright notice, this list of conditions and the
//     following disclaimer in the documentation and/or other materials provided with the distribution.
//
//   * Neither the name of Google nor the names of its contributors may be used to endorse or promote products
//     derived from this software without specific prior written permission.
//
// THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES,
// INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
// DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
// SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
// SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY,
// WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE
// USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

//! The work on small blocks: the intra predictions of RFC 6386 (sections 12.2 and 12.3), the forward transforms that
//! the decoder's inverse ones (section 14) undo, quantising, and the inverse transforms exactly as the decoder does
//! them, so that what the encoder predicts from is what the decoder will have.

use super::tables::ZIGZAG;

#[inline]
fn avg2(a: u8, b: u8) -> u8 {
    ((u16::from(a) + u16::from(b) + 1) >> 1) as u8
}

#[inline]
fn avg3(a: u8, b: u8, c: u8) -> u8 {
    ((u16::from(a) + 2 * u16::from(b) + u16::from(c) + 2) >> 2) as u8
}

#[inline]
fn clamp255(v: i32) -> u8 {
    v.clamp(0, 255) as u8
}

/// What a 4×4 block is predicted from: the pixel above-left, the eight above (the last four above and to the right)
/// and the four to the left.
pub(super) struct Edge4 {
    pub(super) top_left: u8,
    pub(super) above: [u8; 8],
    pub(super) left: [u8; 4],
}

/// The ten sub-block modes, numbered as the RFC does.
pub(super) const B_DC: u8 = 0;
pub(super) const B_TM: u8 = 1;
pub(super) const B_VE: u8 = 2;
pub(super) const B_HE: u8 = 3;
const B_LD: u8 = 4;
const B_RD: u8 = 5;
const B_VR: u8 = 6;
const B_VL: u8 = 7;
const B_HD: u8 = 8;

/// The prediction of a 4×4 block in a mode, row by row.
pub(super) fn predict4(mode: u8, e: &Edge4) -> [u8; 16] {
    let mut b = [0u8; 16];
    let p = e.top_left;
    let a = &e.above;
    let l = &e.left;
    // The edge from the bottom left, up through the corner, to the top right.
    let edge = [l[3], l[2], l[1], l[0], p, a[0], a[1], a[2], a[3]];
    let mut set = |r: usize, c: usize, v: u8| b[r * 4 + c] = v;
    match mode {
        B_DC => {
            let sum: u32 = a[..4].iter().chain(l.iter()).map(|&v| u32::from(v)).sum();
            let v = ((sum + 4) >> 3) as u8;
            return [v; 16];
        }
        B_TM => {
            for (r, &lr) in l.iter().enumerate() {
                for (c, &ac) in a[..4].iter().enumerate() {
                    set(r, c, clamp255(i32::from(lr) + i32::from(ac) - i32::from(p)));
                }
            }
        }
        B_VE => {
            let row = [avg3(p, a[0], a[1]), avg3(a[0], a[1], a[2]), avg3(a[1], a[2], a[3]), avg3(a[2], a[3], a[4])];
            for r in 0..4 {
                for (c, &v) in row.iter().enumerate() {
                    set(r, c, v);
                }
            }
        }
        B_HE => {
            let col = [avg3(p, l[0], l[1]), avg3(l[0], l[1], l[2]), avg3(l[1], l[2], l[3]), avg3(l[2], l[3], l[3])];
            for (r, &v) in col.iter().enumerate() {
                for c in 0..4 {
                    set(r, c, v);
                }
            }
        }
        B_LD => {
            let d = [
                avg3(a[0], a[1], a[2]),
                avg3(a[1], a[2], a[3]),
                avg3(a[2], a[3], a[4]),
                avg3(a[3], a[4], a[5]),
                avg3(a[4], a[5], a[6]),
                avg3(a[5], a[6], a[7]),
                avg3(a[6], a[7], a[7]),
            ];
            for r in 0..4 {
                for c in 0..4 {
                    set(r, c, d[r + c]);
                }
            }
        }
        B_RD => {
            let d: [u8; 7] = std::array::from_fn(|i| avg3(edge[i], edge[i + 1], edge[i + 2]));
            for r in 0..4 {
                for c in 0..4 {
                    set(r, c, d[3 - r + c]);
                }
            }
        }
        B_VR => {
            let e = &edge;
            set(3, 0, avg3(e[1], e[2], e[3]));
            set(2, 0, avg3(e[2], e[3], e[4]));
            set(3, 1, avg3(e[3], e[4], e[5]));
            set(1, 0, avg3(e[3], e[4], e[5]));
            set(2, 1, avg2(e[4], e[5]));
            set(0, 0, avg2(e[4], e[5]));
            set(3, 2, avg3(e[4], e[5], e[6]));
            set(1, 1, avg3(e[4], e[5], e[6]));
            set(2, 2, avg2(e[5], e[6]));
            set(0, 1, avg2(e[5], e[6]));
            set(3, 3, avg3(e[5], e[6], e[7]));
            set(1, 2, avg3(e[5], e[6], e[7]));
            set(2, 3, avg2(e[6], e[7]));
            set(0, 2, avg2(e[6], e[7]));
            set(1, 3, avg3(e[6], e[7], e[8]));
            set(0, 3, avg2(e[7], e[8]));
        }
        B_VL => {
            set(0, 0, avg2(a[0], a[1]));
            set(1, 0, avg3(a[0], a[1], a[2]));
            set(2, 0, avg2(a[1], a[2]));
            set(0, 1, avg2(a[1], a[2]));
            set(1, 1, avg3(a[1], a[2], a[3]));
            set(3, 0, avg3(a[1], a[2], a[3]));
            set(2, 1, avg2(a[2], a[3]));
            set(0, 2, avg2(a[2], a[3]));
            set(3, 1, avg3(a[2], a[3], a[4]));
            set(1, 2, avg3(a[2], a[3], a[4]));
            set(2, 2, avg2(a[3], a[4]));
            set(0, 3, avg2(a[3], a[4]));
            set(3, 2, avg3(a[3], a[4], a[5]));
            set(1, 3, avg3(a[3], a[4], a[5]));
            // The last two don't follow the pattern, as the RFC says.
            set(2, 3, avg3(a[4], a[5], a[6]));
            set(3, 3, avg3(a[5], a[6], a[7]));
        }
        B_HD => {
            let e = &edge;
            set(3, 0, avg2(e[0], e[1]));
            set(3, 1, avg3(e[0], e[1], e[2]));
            set(2, 0, avg2(e[1], e[2]));
            set(3, 2, avg2(e[1], e[2]));
            set(2, 1, avg3(e[1], e[2], e[3]));
            set(3, 3, avg3(e[1], e[2], e[3]));
            set(2, 2, avg2(e[2], e[3]));
            set(1, 0, avg2(e[2], e[3]));
            set(2, 3, avg3(e[2], e[3], e[4]));
            set(1, 1, avg3(e[2], e[3], e[4]));
            set(1, 2, avg2(e[3], e[4]));
            set(0, 0, avg2(e[3], e[4]));
            set(1, 3, avg3(e[3], e[4], e[5]));
            set(0, 1, avg3(e[3], e[4], e[5]));
            set(0, 2, avg3(e[4], e[5], e[6]));
            set(0, 3, avg3(e[5], e[6], e[7]));
        }
        _ => {
            // HU (9): up from the left column, the bottom filled with its last pixel.
            set(0, 0, avg2(l[0], l[1]));
            set(0, 1, avg3(l[0], l[1], l[2]));
            set(0, 2, avg2(l[1], l[2]));
            set(1, 0, avg2(l[1], l[2]));
            set(0, 3, avg3(l[1], l[2], l[3]));
            set(1, 1, avg3(l[1], l[2], l[3]));
            set(1, 2, avg2(l[2], l[3]));
            set(2, 0, avg2(l[2], l[3]));
            set(1, 3, avg3(l[2], l[3], l[3]));
            set(2, 1, avg3(l[2], l[3], l[3]));
            for (r, c) in [(2, 2), (2, 3), (3, 0), (3, 1), (3, 2), (3, 3)] {
                set(r, c, l[3]);
            }
        }
    }
    b
}

/// What a whole 16×16 luma or 8×8 chroma block is predicted from. At the picture's top the row above is 127s, at
/// its left the column is 129s, as the decoder makes them; DC prediction leaves out the edges that aren't there.
pub(super) struct EdgeN<'a> {
    pub(super) top_left: u8,
    pub(super) above: &'a [u8],
    pub(super) left: &'a [u8],
    pub(super) have_above: bool,
    pub(super) have_left: bool,
}

/// The four whole-block modes: DC, V, H and TM.
pub(super) const DC_PRED: u8 = 0;
pub(super) const V_PRED: u8 = 1;
pub(super) const H_PRED: u8 = 2;
pub(super) const TM_PRED: u8 = 3;
/// The luma mode that predicts each 4×4 sub-block on its own.
pub(super) const B_PRED: u8 = 4;

/// The prediction of a `size`×`size` block, row by row into `out`.
pub(super) fn predict_n(mode: u8, size: usize, e: &EdgeN, out: &mut [u8]) {
    match mode {
        DC_PRED => {
            let mut sum = 0u32;
            let mut shift = if size == 8 { 2 } else { 3 };
            if e.have_above {
                sum += e.above[..size].iter().map(|&v| u32::from(v)).sum::<u32>();
                shift += 1;
            }
            if e.have_left {
                sum += e.left[..size].iter().map(|&v| u32::from(v)).sum::<u32>();
                shift += 1;
            }
            let v = if e.have_above || e.have_left { ((sum + (1 << (shift - 1))) >> shift) as u8 } else { 128 };
            out[..size * size].fill(v);
        }
        V_PRED => {
            for row in out.chunks_exact_mut(size).take(size) {
                row.copy_from_slice(&e.above[..size]);
            }
        }
        H_PRED => {
            for (row, &l) in out.chunks_exact_mut(size).take(size).zip(e.left) {
                row.fill(l);
            }
        }
        _ => {
            let p = i32::from(e.top_left);
            for (row, &l) in out.chunks_exact_mut(size).take(size).zip(e.left) {
                let lp = i32::from(l) - p;
                for (o, &a) in row.iter_mut().zip(e.above) {
                    *o = clamp255(lp + i32::from(a));
                }
            }
        }
    }
}

/// The forward DCT of the 4×4 difference between `src` and `pred` (each at its own stride). A flat difference of d
/// comes out as 8d in the DC, which the decoder's inverse brings back.
pub(super) fn fdct(src: &[u8], src_stride: usize, pred: &[u8], pred_stride: usize) -> [i32; 16] {
    let mut tmp = [0i32; 16];
    for i in 0..4 {
        let s = &src[i * src_stride..];
        let p = &pred[i * pred_stride..];
        let d0 = i32::from(s[0]) - i32::from(p[0]);
        let d1 = i32::from(s[1]) - i32::from(p[1]);
        let d2 = i32::from(s[2]) - i32::from(p[2]);
        let d3 = i32::from(s[3]) - i32::from(p[3]);
        let a0 = d0 + d3;
        let a1 = d1 + d2;
        let a2 = d1 - d2;
        let a3 = d0 - d3;
        tmp[i * 4] = (a0 + a1) * 8;
        tmp[i * 4 + 1] = (a2 * 2217 + a3 * 5352 + 1812) >> 9;
        tmp[i * 4 + 2] = (a0 - a1) * 8;
        tmp[i * 4 + 3] = (a3 * 2217 - a2 * 5352 + 937) >> 9;
    }
    let mut out = [0i32; 16];
    for i in 0..4 {
        let a0 = tmp[i] + tmp[12 + i];
        let a1 = tmp[4 + i] + tmp[8 + i];
        let a2 = tmp[4 + i] - tmp[8 + i];
        let a3 = tmp[i] - tmp[12 + i];
        out[i] = (a0 + a1 + 7) >> 4;
        out[4 + i] = ((a2 * 2217 + a3 * 5352 + 12000) >> 16) + i32::from(a3 != 0);
        out[8 + i] = (a0 - a1 + 7) >> 4;
        out[12 + i] = (a3 * 2217 - a2 * 5352 + 51000) >> 16;
    }
    out
}

/// The decoder's inverse DCT (RFC 6386, section 14.3), added to the prediction and clamped to a byte.
pub(super) fn idct_add(coeffs: &[i32; 16], pred: &[u8], pred_stride: usize, out: &mut [u8], out_stride: usize) {
    const C1: i64 = 20091;
    const C2: i64 = 35468;
    let mut b = [0i64; 16];
    for (d, &c) in b.iter_mut().zip(coeffs) {
        *d = i64::from(c);
    }
    for i in 0..4 {
        let a1 = b[i] + b[8 + i];
        let b1 = b[i] - b[8 + i];
        let c1 = ((b[4 + i] * C2) >> 16) - (b[12 + i] + ((b[12 + i] * C1) >> 16));
        let d1 = (b[4 + i] + ((b[4 + i] * C1) >> 16)) + ((b[12 + i] * C2) >> 16);
        b[i] = a1 + d1;
        b[4 + i] = b1 + c1;
        b[12 + i] = a1 - d1;
        b[8 + i] = b1 - c1;
    }
    for r in 0..4 {
        let row = &b[r * 4..r * 4 + 4];
        let a1 = row[0] + row[2];
        let b1 = row[0] - row[2];
        let c1 = ((row[1] * C2) >> 16) - (row[3] + ((row[3] * C1) >> 16));
        let d1 = (row[1] + ((row[1] * C1) >> 16)) + ((row[3] * C2) >> 16);
        let v = [(a1 + d1 + 4) >> 3, (b1 + c1 + 4) >> 3, (b1 - c1 + 4) >> 3, (a1 - d1 + 4) >> 3];
        for c in 0..4 {
            let p = i64::from(pred[r * pred_stride + c]);
            out[r * out_stride + c] = (p + v[c]).clamp(0, 255) as u8;
        }
    }
}

/// The forward Walsh-Hadamard transform of the sixteen luma DCs of a macroblock (in raster order of their blocks).
pub(super) fn fwht(dc: &[i32; 16]) -> [i32; 16] {
    let mut tmp = [0i32; 16];
    for i in 0..4 {
        let d = &dc[i * 4..i * 4 + 4];
        let a0 = d[0] + d[2];
        let a1 = d[1] + d[3];
        let a2 = d[1] - d[3];
        let a3 = d[0] - d[2];
        tmp[i * 4] = a0 + a1;
        tmp[i * 4 + 1] = a3 + a2;
        tmp[i * 4 + 2] = a3 - a2;
        tmp[i * 4 + 3] = a0 - a1;
    }
    let mut out = [0i32; 16];
    for i in 0..4 {
        let a0 = tmp[i] + tmp[8 + i];
        let a1 = tmp[4 + i] + tmp[12 + i];
        let a2 = tmp[4 + i] - tmp[12 + i];
        let a3 = tmp[i] - tmp[8 + i];
        out[i] = (a0 + a1) >> 1;
        out[4 + i] = (a3 + a2) >> 1;
        out[8 + i] = (a3 - a2) >> 1;
        out[12 + i] = (a0 - a1) >> 1;
    }
    out
}

/// The decoder's inverse Walsh-Hadamard transform (RFC 6386, section 14.3): the sixteen DCs back.
pub(super) fn iwht(y2: &[i32; 16]) -> [i32; 16] {
    let mut b = *y2;
    for i in 0..4 {
        let a1 = b[i] + b[12 + i];
        let b1 = b[4 + i] + b[8 + i];
        let c1 = b[4 + i] - b[8 + i];
        let d1 = b[i] - b[12 + i];
        b[i] = a1 + b1;
        b[4 + i] = c1 + d1;
        b[8 + i] = a1 - b1;
        b[12 + i] = d1 - c1;
    }
    for row in b.as_chunks_mut::<4>().0 {
        let a1 = row[0] + row[3];
        let b1 = row[1] + row[2];
        let c1 = row[1] - row[2];
        let d1 = row[0] - row[3];
        row[0] = (a1 + b1 + 3) >> 3;
        row[1] = (c1 + d1 + 3) >> 3;
        row[2] = (a1 - b1 + 3) >> 3;
        row[3] = (d1 - c1 + 3) >> 3;
    }
    b
}

/// How one kind of block is quantised: the step of each position (in zigzag order, the DC first), its reciprocal and
/// the rounding added before dividing, which is a little under a half so that values just over a half step become 0.
#[derive(Clone)]
pub(super) struct Matrix {
    pub(super) q: [i32; 16],
    iq: [u32; 16],
    bias: [u32; 16],
}

const QFIX: u32 = 17;

impl Matrix {
    /// From the DC and AC steps, and the rounding of each (out of 256).
    pub(super) fn new(dc: i32, ac: i32, dc_round: u32, ac_round: u32) -> Matrix {
        let mut m = Matrix { q: [ac; 16], iq: [0; 16], bias: [0; 16] };
        m.q[0] = dc;
        for i in 0..16 {
            let q = m.q[i].max(1) as u32;
            m.iq[i] = (1 << QFIX) / q;
            m.bias[i] = (if i == 0 { dc_round } else { ac_round }) << (QFIX - 8);
        }
        m
    }

    /// The average step, which sets how much a bit is worth against the error.
    pub(super) fn average(&self) -> i32 {
        (self.q.iter().sum::<i32>() + 8) >> 4
    }
}

/// Quantises a transformed block from position `first` on: the levels come out in zigzag order, and what the decoder
/// will make of them in `dequant` (in the block's own order). Says whether any level isn't zero.
pub(super) fn quantise(coeffs: &[i32; 16], m: &Matrix, first: usize, levels: &mut [i16; 16], dequant: &mut [i32; 16]) -> bool {
    let mut any = false;
    for n in first..16 {
        let j = ZIGZAG[n];
        let c = coeffs[j];
        let level = ((c.unsigned_abs() * m.iq[n] + m.bias[n]) >> QFIX).min(2047) as i32;
        let level = if c < 0 { -level } else { level };
        levels[n] = level as i16;
        dequant[j] = level * m.q[n];
        any |= level != 0;
    }
    any
}

/// The sum of squared differences of two blocks of `w`×`h`, each at its own stride.
pub(super) fn sse(a: &[u8], a_stride: usize, b: &[u8], b_stride: usize, w: usize, h: usize) -> u32 {
    let mut sum = 0u32;
    for r in 0..h {
        for (x, y) in a[r * a_stride..r * a_stride + w].iter().zip(&b[r * b_stride..r * b_stride + w]) {
            let d = i32::from(*x) - i32::from(*y);
            sum += (d * d) as u32;
        }
    }
    sum
}
