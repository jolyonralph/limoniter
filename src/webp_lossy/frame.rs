// Parts of this file are ported from libwebp (https://chromium.googlesource.com/webm/libwebp): the rounding of the
// quantisers, the weights of bits against error in choosing modes, and the choice of which token probabilities to
// send. libwebp's licence follows.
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

//! One VP8 key frame (RFC 6386): each macroblock's modes chosen by trying them all and weighing the error left
//! against the bits spent, the coefficients quantised and kept, then the token probabilities worth sending chosen
//! from what was kept, and the two partitions written: the frame header and modes, then the coefficients.

use super::bool_writer::{BoolWriter, bit_cost, cost_table, tree_path};
use super::dsp::{self, B_DC, B_HE, B_PRED, B_TM, B_VE, DC_PRED, Edge4, EdgeN, H_PRED, Matrix, TM_PRED, V_PRED};
use super::tables::*;
use super::yuv::Planes;

/// The largest first partition the frame header can give the size of (19 bits).
const MOST_PARTITION0: usize = (1 << 19) - 1;

/// One segment's quantisers, loop filter and the weights of a bit against squared error in its choices.
pub(super) struct Segment {
    pub(super) q_index: i32,
    pub(super) filter_level: i32,
    y1: Matrix,
    y2: Matrix,
    uv: Matrix,
    lambda_i16: i64,
    lambda_i4: i64,
    lambda_uv: i64,
    lambda_mode: i64,
}

/// How far the chroma DC quantiser is below the rest, so that flat colour keeps its shade (libwebp's choice).
pub(super) const UV_DC_DELTA: i32 = -2;

impl Segment {
    pub(super) fn new(q_index: i32, filter_level: i32) -> Segment {
        let at = |delta: i32| (q_index + delta).clamp(0, 127) as usize;
        let y1 = Matrix::new(DC_STEP[at(0)], AC_STEP[at(0)], 96, 110);
        let y2 = Matrix::new(DC_STEP[at(0)] * 2, (AC_STEP[at(0)] * 155 / 100).max(8), 96, 108);
        let uv = Matrix::new(DC_STEP[at(UV_DC_DELTA)].min(132), AC_STEP[at(0)], 110, 115);
        let (q_i4, q_i16, q_uv) = (i64::from(y1.average()), i64::from(y2.average()), i64::from(uv.average()));
        Segment {
            q_index,
            filter_level,
            lambda_i16: 3 * q_i16 * q_i16,
            lambda_i4: (3 * q_i4 * q_i4) >> 7,
            // Half libwebp's weight for chroma: more of its bits are worth spending, measured on photographs.
            lambda_uv: (3 * q_uv * q_uv) >> 7,
            lambda_mode: (q_i4 * q_i4) >> 7,
            y1,
            y2,
            uv,
        }
    }
}

/// Everything the frame is made with.
pub(super) struct Config {
    /// One segment, or four.
    pub(super) segments: Vec<Segment>,
    /// Each macroblock's segment (empty with one segment).
    pub(super) segment_map: Vec<u8>,
    /// Whether sub-block prediction may be used (left out if the first partition would be too big otherwise).
    pub(super) allow_i4: bool,
}

/// The costs, in 1/256ths of a bit, of the things a macroblock spends bits on, with the default probabilities.
struct Costs {
    bit: [u32; 257],
    /// By block type, band, context and size (0 to 67): the token from the node after end-of-block, and the sign.
    level: Vec<u32>,
    /// The extra bits of the largest category, by how far over 67 the size is.
    cat6: Vec<u32>,
    eob: [[[u32; 3]; 8]; 4],
    not_eob: [[[u32; 3]; 8]; 4],
    ymode: [u32; 5],
    uvmode: [u32; 4],
    bmode: Vec<u32>,
}

/// The tree of a coefficient's token from the node after end-of-block: `node` gets each node and bit. Gives the
/// category, for a size of 5 or more, whose extra bits follow (see `extra_bits`). The sign isn't included.
fn walk_token(v: u32, node: &mut impl FnMut(usize, bool)) -> Option<usize> {
    if v == 0 {
        node(1, false);
        return None;
    }
    node(1, true);
    if v == 1 {
        node(2, false);
        return None;
    }
    node(2, true);
    if v <= 4 {
        node(3, false);
        if v == 2 {
            node(4, false);
        } else {
            node(4, true);
            node(5, v == 4);
        }
        return None;
    }
    node(3, true);
    let cat = match v {
        5..=6 => 0,
        7..=10 => 1,
        11..=18 => 2,
        19..=34 => 3,
        35..=66 => 4,
        _ => 5,
    };
    match cat {
        0 | 1 => {
            node(6, false);
            node(7, cat == 1);
        }
        2 | 3 => {
            node(6, true);
            node(8, false);
            node(9, cat == 3);
        }
        _ => {
            node(6, true);
            node(8, true);
            node(10, cat == 5);
        }
    }
    Some(cat)
}

/// The extra bits of a size in a category, the highest first, each with its probability.
fn extra_bits(v: u32, cat: usize, mut f: impl FnMut(u8, bool)) {
    let probs = CAT_PROBS[cat];
    let e = v - CAT_BASE[cat] as u32;
    for (i, &p) in probs.iter().enumerate() {
        f(p, (e >> (probs.len() - 1 - i)) & 1 != 0);
    }
}

fn slot(t: usize, b: usize, c: usize, node: usize) -> usize {
    ((t * 8 + b) * 3 + c) * 11 + node
}

impl Costs {
    fn new() -> Costs {
        let bit = cost_table();
        let probs = &DEFAULT_PROBS;
        let mut level = vec![0u32; 4 * 8 * 3 * 68];
        let mut eob = [[[0u32; 3]; 8]; 4];
        let mut not_eob = [[[0u32; 3]; 8]; 4];
        for t in 0..4 {
            for b in 0..8 {
                for c in 0..3 {
                    let p = &probs[t][b][c];
                    eob[t][b][c] = bit_cost(&bit, false, p[0]);
                    not_eob[t][b][c] = bit_cost(&bit, true, p[0]);
                    for v in 0..68u32 {
                        let mut cost = if v > 0 { 256 } else { 0 };
                        if let Some(cat) = walk_token(v, &mut |n, x| cost += bit_cost(&bit, x, p[n])) {
                            extra_bits(v, cat, |q, x| cost += bit_cost(&bit, x, q));
                        }
                        level[((t * 8 + b) * 3 + c) * 68 + v as usize] = cost;
                    }
                }
            }
        }
        let cat6 = (0..2048u32)
            .map(|e| {
                let probs = CAT_PROBS[5];
                probs.iter().enumerate().map(|(i, &p)| bit_cost(&bit, (e >> (probs.len() - 1 - i)) & 1 != 0, p)).sum()
            })
            .collect();
        let tree_cost = |tree: &[i8], probs: &[u8], value: u8| tree_path(tree, value).iter().map(|&(n, x)| bit_cost(&bit, x, probs[n])).sum::<u32>();
        let ymode = std::array::from_fn(|m| tree_cost(&YMODE_TREE, &YMODE_PROBS, m as u8));
        let uvmode = std::array::from_fn(|m| tree_cost(&UVMODE_TREE, &UVMODE_PROBS, m as u8));
        let mut bmode = vec![0u32; 1000];
        for above in 0..10 {
            for left in 0..10 {
                for m in 0..10 {
                    bmode[(above * 10 + left) * 10 + m] = tree_cost(&BMODE_TREE, &BMODE_PROBS[above][left], m as u8);
                }
            }
        }
        Costs { bit, level, cat6, eob, not_eob, ymode, uvmode, bmode }
    }

    #[inline]
    fn level(&self, t: usize, b: usize, c: usize, v: u32) -> u32 {
        let base = ((t * 8 + b) * 3 + c) * 68;
        if v < 67 { self.level[base + v as usize] } else { self.level[base + 67] - self.cat6[0] + self.cat6[(v - 67).min(2047) as usize] }
    }

    #[inline]
    fn bmode(&self, above: u8, left: u8, mode: u8) -> u32 {
        self.bmode[(usize::from(above) * 10 + usize::from(left)) * 10 + usize::from(mode)]
    }

    /// The bits of a block's levels (in zigzag order) from `first` on, in a context.
    fn block(&self, levels: &[i16; 16], first: usize, ctx: u8, t: usize) -> u32 {
        let Some(last) = (first..16).rev().find(|&n| levels[n] != 0) else {
            return self.eob[t][BANDS[first]][usize::from(ctx)];
        };
        let mut cost = 0;
        let mut c = usize::from(ctx);
        let mut after_zero = false;
        for (n, &level) in levels.iter().enumerate().take(last + 1).skip(first) {
            let b = BANDS[n];
            if !after_zero {
                cost += self.not_eob[t][b][c];
            }
            let v = u32::from(level.unsigned_abs());
            cost += self.level(t, b, c, v);
            c = v.min(2) as usize;
            after_zero = v == 0;
        }
        if last < 15 {
            cost += self.eob[t][BANDS[last + 1]][c];
        }
        cost
    }
}

/// What was decided for a macroblock.
#[derive(Clone, Copy)]
struct MbInfo {
    segment: u8,
    ymode: u8,
    bmodes: [u8; 16],
    uvmode: u8,
    /// Every coefficient is zero, so none need be written.
    skip: bool,
}

/// The luma of a macroblock as one way of coding it would make it.
#[derive(Clone)]
struct Luma {
    mode: u8,
    bmodes: [u8; 16],
    /// The Y2 block (for whole-block modes), then the sixteen 4×4 blocks, each in zigzag order.
    levels: [[i16; 16]; 17],
    recon: [u8; 256],
    /// The non-zero flags left for the blocks below and to the right: Y2, then the four columns or rows.
    top_nz: [u8; 5],
    left_nz: [u8; 5],
    distortion: i64,
    rate: i64,
}

/// The chroma of a macroblock as one mode makes it: U's four blocks then V's.
#[derive(Clone)]
struct Chroma {
    mode: u8,
    levels: [[i16; 16]; 8],
    recon: [u8; 128],
    top_nz: [u8; 4],
    left_nz: [u8; 4],
    distortion: i64,
    rate: i64,
}

struct Encoder<'a> {
    planes: &'a Planes,
    cfg: &'a Config,
    costs: Costs,
    ry: Vec<u8>,
    ru: Vec<u8>,
    rv: Vec<u8>,
    /// Non-zero flags of the blocks along the bottom of the row above, per macroblock: Y2, four Y, two U, two V.
    top_nz: Vec<[u8; 9]>,
    left_nz: [u8; 9],
    /// The sub-block modes along the bottom of the row above, and down the right of the macroblock to the left.
    top_bmodes: Vec<[u8; 4]>,
    left_bmodes: [u8; 4],
    mbs: Vec<MbInfo>,
    /// The levels of the macroblocks that aren't skipped: each block as its length then its levels.
    tokens: Vec<i16>,
}

/// The sub-block mode a whole-block luma mode counts as, for the contexts of the sub-blocks next to it.
fn implied_bmode(mode: u8) -> u8 {
    match mode {
        V_PRED => B_VE,
        H_PRED => B_HE,
        TM_PRED => B_TM,
        _ => B_DC,
    }
}

impl<'a> Encoder<'a> {
    fn new(planes: &'a Planes, cfg: &'a Config) -> Encoder<'a> {
        let mbw = planes.mbw;
        Encoder {
            planes,
            cfg,
            costs: Costs::new(),
            ry: vec![0; planes.y.len()],
            ru: vec![0; planes.u.len()],
            rv: vec![0; planes.v.len()],
            top_nz: vec![[0; 9]; mbw],
            left_nz: [0; 9],
            top_bmodes: vec![[B_DC; 4]; mbw],
            left_bmodes: [B_DC; 4],
            mbs: Vec::with_capacity(mbw * planes.mbh),
            tokens: Vec::new(),
        }
    }

    /// The row above a block (with four more to its right for luma), the column to its left and the corner, from
    /// what has been reconstructed, with the decoder's 127s and 129s outside the picture.
    fn edges<const N: usize>(&self, plane: &[u8], stride: usize, size: usize, mbx: usize, mby: usize) -> ([u8; N], [u8; 16], u8) {
        let (x0, y0) = (mbx * size, mby * size);
        let mut above = [127u8; N];
        let mut left = [129u8; 16];
        if mby > 0 {
            let row = &plane[(y0 - 1) * stride..y0 * stride];
            above[..size].copy_from_slice(&row[x0..x0 + size]);
            if N > size {
                if mbx + 1 < self.planes.mbw {
                    above[size..N].copy_from_slice(&row[x0 + size..x0 + N]);
                } else {
                    above[size..N].fill(row[x0 + size - 1]);
                }
            }
        }
        if mbx > 0 {
            for (i, l) in left.iter_mut().take(size).enumerate() {
                *l = plane[(y0 + i) * stride + x0 - 1];
            }
        }
        let corner = if mby == 0 {
            127
        } else if mbx == 0 {
            129
        } else {
            plane[(y0 - 1) * stride + x0 - 1]
        };
        (above, left, corner)
    }

    fn encode_mb(&mut self, mbx: usize, mby: usize) {
        let index = mby * self.planes.mbw + mbx;
        let segment = self.cfg.segment_map.get(index).copied().unwrap_or(0);
        let seg = &self.cfg.segments[usize::from(segment)];
        let (ys, cs) = (self.planes.y_stride(), self.planes.uv_stride());
        let mut src = [0u8; 256];
        for r in 0..16 {
            let at = (mby * 16 + r) * ys + mbx * 16;
            src[r * 16..r * 16 + 16].copy_from_slice(&self.planes.y[at..at + 16]);
        }
        let mut src_uv = [0u8; 128];
        for r in 0..8 {
            let at = (mby * 8 + r) * cs + mbx * 8;
            src_uv[r * 8..r * 8 + 8].copy_from_slice(&self.planes.u[at..at + 8]);
            src_uv[64 + r * 8..64 + r * 8 + 8].copy_from_slice(&self.planes.v[at..at + 8]);
        }

        let (above, left, corner) = self.edges::<20>(&self.ry, ys, 16, mbx, mby);
        let top_nz = self.top_nz[mbx];
        let left_nz = self.left_nz;

        // The best whole-block mode, then sub-blocks if they do better.
        let edge = EdgeN { top_left: corner, above: &above, left: &left, have_above: mby > 0, have_left: mbx > 0 };
        let i16_score = |luma: &Luma, lambda: i64| 256 * luma.distortion + lambda * (luma.rate + i64::from(self.costs.ymode[usize::from(luma.mode)]));
        let mut luma = self.try_i16(DC_PRED, &src, &edge, seg, top_nz, left_nz);
        let mut best = i16_score(&luma, seg.lambda_i16);
        for mode in [V_PRED, H_PRED, TM_PRED] {
            let other = self.try_i16(mode, &src, &edge, seg, top_nz, left_nz);
            let score = i16_score(&other, seg.lambda_i16);
            if score < best {
                (best, luma) = (score, other);
            }
        }
        let to_beat = i16_score(&luma, seg.lambda_mode);
        if self.cfg.allow_i4
            && let Some(i4) = self.try_i4(&src, &above, &left, corner, seg, top_nz, left_nz, self.top_bmodes[mbx], to_beat)
        {
            luma = i4;
        }

        let chroma = self.choose_chroma(&src_uv, mbx, mby, seg, top_nz, left_nz);

        // Keep what was chosen: the reconstruction, the contexts and the levels.
        for r in 0..16 {
            let at = (mby * 16 + r) * ys + mbx * 16;
            self.ry[at..at + 16].copy_from_slice(&luma.recon[r * 16..r * 16 + 16]);
        }
        for r in 0..8 {
            let at = (mby * 8 + r) * cs + mbx * 8;
            self.ru[at..at + 8].copy_from_slice(&chroma.recon[r * 8..r * 8 + 8]);
            self.rv[at..at + 8].copy_from_slice(&chroma.recon[64 + r * 8..64 + r * 8 + 8]);
        }
        let whole = luma.mode != B_PRED;
        let first = usize::from(whole);
        let skip = (!whole || luma.levels[0].iter().all(|&l| l == 0))
            && luma.levels[1..].iter().all(|b| b[first..].iter().all(|&l| l == 0))
            && chroma.levels.iter().all(|b| b.iter().all(|&l| l == 0));
        let t = &mut self.top_nz[mbx];
        if whole {
            t[0] = luma.top_nz[0];
            self.left_nz[0] = luma.left_nz[0];
        }
        t[1..5].copy_from_slice(&luma.top_nz[1..5]);
        self.left_nz[1..5].copy_from_slice(&luma.left_nz[1..5]);
        t[5..9].copy_from_slice(&chroma.top_nz);
        self.left_nz[5..9].copy_from_slice(&chroma.left_nz);
        if whole {
            let b = implied_bmode(luma.mode);
            self.top_bmodes[mbx] = [b; 4];
            self.left_bmodes = [b; 4];
        } else {
            self.top_bmodes[mbx].copy_from_slice(&luma.bmodes[12..16]);
            self.left_bmodes = [luma.bmodes[3], luma.bmodes[7], luma.bmodes[11], luma.bmodes[15]];
        }
        self.mbs.push(MbInfo { segment, ymode: luma.mode, bmodes: luma.bmodes, uvmode: chroma.mode, skip });
        if !skip {
            let mut push = |levels: &[i16; 16], first: usize| {
                let n = (first..16).rev().find(|&n| levels[n] != 0).map_or(0, |last| last + 1);
                self.tokens.push(n as i16);
                self.tokens.extend_from_slice(&levels[..n]);
            };
            if whole {
                push(&luma.levels[0], 0);
            }
            for b in &luma.levels[1..] {
                push(b, first);
            }
            for b in &chroma.levels {
                push(b, 0);
            }
        }
    }

    /// The luma coded with one whole-block mode.
    fn try_i16(&self, mode: u8, src: &[u8; 256], edge: &EdgeN, seg: &Segment, top_nz: [u8; 9], left_nz: [u8; 9]) -> Luma {
        let mut pred = [0u8; 256];
        dsp::predict_n(mode, 16, edge, &mut pred);
        let mut coeffs = [[0i32; 16]; 16];
        let mut dc = [0i32; 16];
        for (b, c) in coeffs.iter_mut().enumerate() {
            let at = (b / 4) * 64 + (b % 4) * 4;
            *c = dsp::fdct(&src[at..], 16, &pred[at..], 16);
            dc[b] = c[0];
        }
        let mut luma = Luma { mode, bmodes: [implied_bmode(mode); 16], levels: [[0; 16]; 17], recon: [0; 256], top_nz: [0; 5], left_nz: [0; 5], distortion: 0, rate: 0 };
        let y2 = dsp::fwht(&dc);
        let mut y2_dequant = [0i32; 16];
        let y2_any = dsp::quantise(&y2, &seg.y2, 0, &mut luma.levels[0], &mut y2_dequant);
        let dc_back = dsp::iwht(&y2_dequant);
        let mut rate = self.costs.block(&luma.levels[0], 0, top_nz[0] + left_nz[0], 1);
        luma.top_nz[0] = u8::from(y2_any);
        luma.left_nz[0] = u8::from(y2_any);
        let mut tnz = [top_nz[1], top_nz[2], top_nz[3], top_nz[4]];
        let mut lnz = [left_nz[1], left_nz[2], left_nz[3], left_nz[4]];
        for b in 0..16 {
            let (x, y) = (b % 4, b / 4);
            let mut dequant = [0i32; 16];
            let any = dsp::quantise(&coeffs[b], &seg.y1, 1, &mut luma.levels[1 + b], &mut dequant);
            dequant[0] = dc_back[b];
            let at = y * 64 + x * 4;
            dsp::idct_add(&dequant, &pred[at..], 16, &mut luma.recon[at..], 16);
            rate += self.costs.block(&luma.levels[1 + b], 1, tnz[x] + lnz[y], 0);
            tnz[x] = u8::from(any);
            lnz[y] = u8::from(any);
        }
        luma.top_nz[1..5].copy_from_slice(&tnz);
        luma.left_nz[1..5].copy_from_slice(&lnz);
        luma.distortion = i64::from(dsp::sse(src, 16, &luma.recon, 16, 16, 16));
        luma.rate = i64::from(rate);
        luma
    }

    /// The luma coded as sixteen sub-blocks, each with its best mode; None as soon as it can't beat `to_beat`.
    fn try_i4(&self, src: &[u8; 256], above: &[u8; 20], left: &[u8; 16], corner: u8, seg: &Segment, top_nz: [u8; 9], left_nz: [u8; 9], top_bmodes: [u8; 4], to_beat: i64) -> Option<Luma> {
        let mut luma = Luma { mode: B_PRED, bmodes: [B_DC; 16], levels: [[0; 16]; 17], recon: [0; 256], top_nz: [0; 5], left_nz: [0; 5], distortion: 0, rate: 0 };
        let mut tnz = [top_nz[1], top_nz[2], top_nz[3], top_nz[4]];
        let mut lnz = [left_nz[1], left_nz[2], left_nz[3], left_nz[4]];
        let mut tbm = top_bmodes;
        let mut lbm = self.left_bmodes;
        let mut total = seg.lambda_mode * i64::from(self.costs.ymode[usize::from(B_PRED)]);
        for b in 0..16 {
            let (x, y) = (b % 4, b / 4);
            let at = y * 64 + x * 4;
            let r = &luma.recon;
            let mut e = Edge4 { top_left: 0, above: [0; 8], left: [0; 4] };
            if y == 0 {
                e.above.copy_from_slice(&above[x * 4..x * 4 + 8]);
            } else {
                let row = (y * 4 - 1) * 16;
                e.above[..4].copy_from_slice(&r[row + x * 4..row + x * 4 + 4]);
                if x < 3 {
                    e.above[4..].copy_from_slice(&r[row + x * 4 + 4..row + x * 4 + 8]);
                } else {
                    e.above[4..].copy_from_slice(&above[16..20]);
                }
            }
            for i in 0..4 {
                e.left[i] = if x == 0 { left[y * 4 + i] } else { r[(y * 4 + i) * 16 + x * 4 - 1] };
            }
            e.top_left = match (x, y) {
                (0, 0) => corner,
                (_, 0) => above[x * 4 - 1],
                (0, _) => left[y * 4 - 1],
                _ => r[(y * 4 - 1) * 16 + x * 4 - 1],
            };
            let ctx = tnz[x] + lnz[y];
            // Every mode's prediction, the likeliest first by how near it comes before any coefficients. Only the
            // nearest four are coded in full: trying all ten makes files only about 1% smaller, and takes twice as long.
            let mut tried: [(i64, u8, [u8; 16]); 10] = std::array::from_fn(|m| {
                let pred = dsp::predict4(m as u8, &e);
                let d = i64::from(dsp::sse(&src[at..], 16, &pred, 4, 4, 4));
                (256 * d + seg.lambda_i4 * i64::from(self.costs.bmode(tbm[x], lbm[y], m as u8)), m as u8, pred)
            });
            tried.sort_unstable_by_key(|t| t.0);
            let mut best: Option<(i64, u8, [i16; 16], [u8; 16], i64, i64)> = None;
            for &(_, mode, pred) in tried.iter().take(4) {
                let coeffs = dsp::fdct(&src[at..], 16, &pred, 4);
                let mut levels = [0i16; 16];
                let mut dequant = [0i32; 16];
                dsp::quantise(&coeffs, &seg.y1, 0, &mut levels, &mut dequant);
                let mut rec = [0u8; 16];
                dsp::idct_add(&dequant, &pred, 4, &mut rec, 4);
                let d = i64::from(dsp::sse(&src[at..], 16, &rec, 4, 4, 4));
                let mode_cost = i64::from(self.costs.bmode(tbm[x], lbm[y], mode));
                if let Some((s, ..)) = best
                    && 256 * d + seg.lambda_i4 * mode_cost >= s
                {
                    continue;
                }
                let rate = i64::from(self.costs.block(&levels, 0, ctx, 3)) + mode_cost;
                let score = 256 * d + seg.lambda_i4 * rate;
                if best.is_none_or(|(s, ..)| score < s) {
                    best = Some((score, mode, levels, rec, d, rate));
                }
            }
            let (_, mode, levels, rec, d, rate) = best?;
            for i in 0..4 {
                luma.recon[at + i * 16..at + i * 16 + 4].copy_from_slice(&rec[i * 4..i * 4 + 4]);
            }
            let any = levels.iter().any(|&l| l != 0);
            tnz[x] = u8::from(any);
            lnz[y] = u8::from(any);
            tbm[x] = mode;
            lbm[y] = mode;
            luma.bmodes[b] = mode;
            luma.levels[1 + b] = levels;
            luma.distortion += d;
            luma.rate += rate;
            total += 256 * d + seg.lambda_mode * rate;
            if total >= to_beat {
                return None;
            }
        }
        luma.top_nz[1..5].copy_from_slice(&tnz);
        luma.left_nz[1..5].copy_from_slice(&lnz);
        Some(luma)
    }

    /// The chroma with the best of its four modes.
    fn choose_chroma(&self, src: &[u8; 128], mbx: usize, mby: usize, seg: &Segment, top_nz: [u8; 9], left_nz: [u8; 9]) -> Chroma {
        let cs = self.planes.uv_stride();
        let (ua, ul, uc) = self.edges::<8>(&self.ru, cs, 8, mbx, mby);
        let (va, vl, vc) = self.edges::<8>(&self.rv, cs, 8, mbx, mby);
        let ue = EdgeN { top_left: uc, above: &ua, left: &ul, have_above: mby > 0, have_left: mbx > 0 };
        let ve = EdgeN { top_left: vc, above: &va, left: &vl, have_above: mby > 0, have_left: mbx > 0 };
        let try_mode = |mode: u8| {
            let mut pred = [0u8; 128];
            dsp::predict_n(mode, 8, &ue, &mut pred[..64]);
            dsp::predict_n(mode, 8, &ve, &mut pred[64..]);
            let mut c = Chroma { mode, levels: [[0; 16]; 8], recon: [0; 128], top_nz: [0; 4], left_nz: [0; 4], distortion: 0, rate: 0 };
            let mut rate = 0u32;
            for plane in 0..2 {
                let mut tnz = [top_nz[5 + plane * 2], top_nz[6 + plane * 2]];
                let mut lnz = [left_nz[5 + plane * 2], left_nz[6 + plane * 2]];
                for b in 0..4 {
                    let (x, y) = (b % 2, b / 2);
                    let at = plane * 64 + y * 32 + x * 4;
                    let coeffs = dsp::fdct(&src[at..], 8, &pred[at..], 8);
                    let mut dequant = [0i32; 16];
                    let k = plane * 4 + b;
                    let any = dsp::quantise(&coeffs, &seg.uv, 0, &mut c.levels[k], &mut dequant);
                    dsp::idct_add(&dequant, &pred[at..], 8, &mut c.recon[at..], 8);
                    rate += self.costs.block(&c.levels[k], 0, tnz[x] + lnz[y], 2);
                    tnz[x] = u8::from(any);
                    lnz[y] = u8::from(any);
                }
                c.top_nz[plane * 2..plane * 2 + 2].copy_from_slice(&tnz);
                c.left_nz[plane * 2..plane * 2 + 2].copy_from_slice(&lnz);
            }
            c.distortion = i64::from(dsp::sse(src, 8, &c.recon, 8, 8, 16));
            c.rate = i64::from(rate);
            let score = 256 * c.distortion + seg.lambda_uv * (c.rate + i64::from(self.costs.uvmode[usize::from(mode)]));
            (score, c)
        };
        let (mut best, mut chroma) = try_mode(DC_PRED);
        for mode in [V_PRED, H_PRED, TM_PRED] {
            let (score, c) = try_mode(mode);
            if score < best {
                (best, chroma) = (score, c);
            }
        }
        chroma
    }
}

/// Where the tokens' bits go: counted, or written.
trait Sink {
    fn token(&mut self, slot: usize, bit: bool);
    fn plain(&mut self, prob: u8, bit: bool);
}

struct Counter(Vec<[u32; 2]>);

impl Sink for Counter {
    fn token(&mut self, slot: usize, bit: bool) {
        self.0[slot][usize::from(bit)] += 1;
    }
    fn plain(&mut self, _prob: u8, _bit: bool) {}
}

struct Writer<'p> {
    bw: BoolWriter,
    probs: &'p [u8],
}

impl Sink for Writer<'_> {
    fn token(&mut self, slot: usize, bit: bool) {
        self.bw.put(bit, self.probs[slot]);
    }
    fn plain(&mut self, prob: u8, bit: bool) {
        self.bw.put(bit, prob);
    }
}

/// Writes one block's levels (as kept: only up to the last that isn't zero) from `first` on, and says whether any
/// isn't zero, which is the context of the blocks after it.
fn put_block(sink: &mut impl Sink, levels: &[i16], first: usize, ctx: u8, t: usize) -> bool {
    let n = levels.len();
    if n <= first {
        sink.token(slot(t, BANDS[first], usize::from(ctx), 0), false);
        return false;
    }
    let mut c = usize::from(ctx);
    let mut after_zero = false;
    for (i, &level) in levels.iter().enumerate().skip(first) {
        let b = BANDS[i];
        if !after_zero {
            sink.token(slot(t, b, c, 0), true);
        }
        let v = u32::from(level.unsigned_abs());
        if let Some(cat) = walk_token(v, &mut |node, bit| sink.token(slot(t, b, c, node), bit)) {
            extra_bits(v, cat, |p, bit| sink.plain(p, bit));
        }
        if v > 0 {
            sink.plain(128, level < 0);
        }
        c = v.min(2) as usize;
        after_zero = v == 0;
    }
    if n < 16 {
        sink.token(slot(t, BANDS[n], c, 0), false);
    }
    true
}

/// Goes through every macroblock's tokens in the order they are written, keeping the contexts as the decoder does.
fn put_tokens(sink: &mut impl Sink, mbs: &[MbInfo], tokens: &[i16], mbw: usize, skip_on: bool) {
    let mut top = vec![[0u8; 9]; mbw];
    let mut at = 0;
    for row in mbs.chunks(mbw) {
        let mut left = [0u8; 9];
        for (mbx, mb) in row.iter().enumerate() {
            let whole = mb.ymode != B_PRED;
            if mb.skip && skip_on {
                if whole {
                    top[mbx][0] = 0;
                    left[0] = 0;
                }
                top[mbx][1..].fill(0);
                left[1..].fill(0);
                continue;
            }
            let mut next = |first: usize, ctx: u8, t: usize| {
                let n = tokens[at] as usize;
                let levels = &tokens[at + 1..at + 1 + n];
                at += 1 + n;
                u8::from(put_block(sink, levels, first, ctx, t))
            };
            let (first, t) = if whole {
                let nz = next(0, top[mbx][0] + left[0], 1);
                top[mbx][0] = nz;
                left[0] = nz;
                (1, 0)
            } else {
                (0, 3)
            };
            for y in 0..4 {
                for x in 0..4 {
                    let nz = next(first, top[mbx][1 + x] + left[1 + y], t);
                    top[mbx][1 + x] = nz;
                    left[1 + y] = nz;
                }
            }
            for base in [5, 7] {
                for y in 0..2 {
                    for x in 0..2 {
                        let nz = next(0, top[mbx][base + x] + left[base + y], 2);
                        top[mbx][base + x] = nz;
                        left[base + y] = nz;
                    }
                }
            }
        }
    }
}

/// The probability of a 0 from counts of 0s and 1s, kept between 1 and 255.
fn probability(zeros: u64, ones: u64) -> u8 {
    (ones * 255).checked_div(zeros + ones).map_or(255, |p| (255 - p).clamp(1, 255) as u8)
}

/// Encodes the frame: the VP8 bitstream, frame tag and all. None if the modes don't fit in the first partition.
pub(super) fn encode(planes: &Planes, width: usize, height: usize, cfg: &Config) -> Option<Vec<u8>> {
    let mut enc = Encoder::new(planes, cfg);
    for mby in 0..planes.mbh {
        enc.left_nz = [0; 9];
        enc.left_bmodes = [B_DC; 4];
        for mbx in 0..planes.mbw {
            enc.encode_mb(mbx, mby);
        }
    }
    let skip_on = enc.mbs.iter().any(|m| m.skip);

    // Which token probabilities are worth sending, from how often each branch was taken.
    let mut counter = Counter(vec![[0; 2]; 4 * 8 * 3 * 11]);
    put_tokens(&mut counter, &enc.mbs, &enc.tokens, planes.mbw, skip_on);
    let bit = &enc.costs.bit;
    let mut probs = vec![0u8; 4 * 8 * 3 * 11];
    let mut updates = vec![false; 4 * 8 * 3 * 11];
    for t in 0..4 {
        for b in 0..8 {
            for c in 0..3 {
                for node in 0..11 {
                    let s = slot(t, b, c, node);
                    let (old, chance) = (DEFAULT_PROBS[t][b][c][node], UPDATE_PROBS[t][b][c][node]);
                    let [zeros, ones] = counter.0[s];
                    let (zeros, ones) = (u64::from(zeros), u64::from(ones));
                    let new = probability(zeros, ones);
                    let cost = |p: u8| zeros * u64::from(bit_cost(bit, false, p)) + ones * u64::from(bit_cost(bit, true, p));
                    let keep = cost(old) + u64::from(bit_cost(bit, false, chance));
                    let send = cost(new) + u64::from(bit_cost(bit, true, chance)) + 8 * 256;
                    updates[s] = send < keep;
                    probs[s] = if updates[s] { new } else { old };
                }
            }
        }
    }

    let skipped = enc.mbs.iter().filter(|m| m.skip).count() as u64;
    let prob_skip = probability(enc.mbs.len() as u64 - skipped, skipped);
    let segments = cfg.segments.len() > 1;
    let mut segment_probs = [255u8; 3];
    if segments {
        let mut n = [0u64; 4];
        for m in &enc.mbs {
            n[usize::from(m.segment)] += 1;
        }
        segment_probs = [probability(n[0] + n[1], n[2] + n[3]), probability(n[0], n[1]), probability(n[2], n[3])];
    }

    // The first partition: the frame header, then each macroblock's modes.
    let mut bw = BoolWriter::new();
    bw.literal(0, 1); // colour space
    bw.literal(0, 1); // clamping needed
    bw.flag(segments);
    if segments {
        bw.flag(true); // the map is sent
        bw.flag(true); // and the segments' values
        bw.flag(true); // as absolute values
        for s in &cfg.segments {
            bw.optional_signed(s.q_index, 7);
        }
        for s in &cfg.segments {
            bw.optional_signed(s.filter_level, 6);
        }
        for p in segment_probs {
            bw.flag(true);
            bw.literal(u32::from(p), 8);
        }
    }
    bw.flag(false); // the normal loop filter, not the simple one
    // With segments, each has its own level; the frame's must still not be 0, or the decoder filters nothing.
    bw.literal(cfg.segments.iter().map(|s| s.filter_level).max().unwrap_or(0).clamp(0, 63) as u32, 6);
    bw.literal(0, 3); // sharpness
    bw.flag(false); // no filter adjustments by mode
    bw.literal(0, 2); // one coefficient partition
    bw.literal(cfg.segments[0].q_index as u32, 7);
    bw.optional_signed(0, 4); // Y DC
    bw.optional_signed(0, 4); // Y2 DC
    bw.optional_signed(0, 4); // Y2 AC
    bw.optional_signed(UV_DC_DELTA, 4);
    bw.optional_signed(0, 4); // UV AC
    bw.flag(false); // the probabilities are for this frame only
    for (t, by_band) in UPDATE_PROBS.iter().enumerate() {
        for (b, by_context) in by_band.iter().enumerate() {
            for (c, by_node) in by_context.iter().enumerate() {
                for (node, &chance) in by_node.iter().enumerate() {
                    let s = slot(t, b, c, node);
                    bw.put(updates[s], chance);
                    if updates[s] {
                        bw.literal(u32::from(probs[s]), 8);
                    }
                }
            }
        }
    }
    bw.flag(skip_on);
    if skip_on {
        bw.literal(u32::from(prob_skip), 8);
    }
    let mut top_bmodes = vec![[B_DC; 4]; planes.mbw];
    for row in enc.mbs.chunks(planes.mbw) {
        let mut left = [B_DC; 4];
        for (mbx, mb) in row.iter().enumerate() {
            if segments {
                bw.tree(&SEGMENT_TREE, &segment_probs, mb.segment);
            }
            if skip_on {
                bw.put(mb.skip, prob_skip);
            }
            bw.tree(&YMODE_TREE, &YMODE_PROBS, mb.ymode);
            if mb.ymode == B_PRED {
                for y in 0..4 {
                    for x in 0..4 {
                        let m = mb.bmodes[y * 4 + x];
                        bw.tree(&BMODE_TREE, &BMODE_PROBS[usize::from(top_bmodes[mbx][x])][usize::from(left[y])], m);
                        top_bmodes[mbx][x] = m;
                        left[y] = m;
                    }
                }
            } else {
                let b = implied_bmode(mb.ymode);
                top_bmodes[mbx] = [b; 4];
                left = [b; 4];
            }
            bw.tree(&UVMODE_TREE, &UVMODE_PROBS, mb.uvmode);
        }
        if bw.len() > MOST_PARTITION0 {
            break;
        }
    }
    let first = bw.finish();
    if first.len() > MOST_PARTITION0 {
        return None;
    }

    // The second: every coefficient.
    let mut writer = Writer { bw: BoolWriter::new(), probs: &probs };
    put_tokens(&mut writer, &enc.mbs, &enc.tokens, planes.mbw, skip_on);
    let second = writer.bw.finish();

    let mut out = Vec::with_capacity(10 + first.len() + second.len());
    // The frame tag: a key frame, version 0, shown, and the first partition's size.
    let tag = (1u32 << 4) | ((first.len() as u32) << 5);
    out.extend_from_slice(&tag.to_le_bytes()[..3]);
    out.extend_from_slice(&[0x9d, 0x01, 0x2a]);
    out.extend_from_slice(&(width as u16).to_le_bytes());
    out.extend_from_slice(&(height as u16).to_le_bytes());
    out.extend_from_slice(&first);
    out.extend_from_slice(&second);
    Some(out)
}
