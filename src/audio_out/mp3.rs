//! An MPEG-1/2 Layer III (MP3) encoder, written from ISO/IEC 11172-3 and 13818-3's descriptions (no code of LAME,
//! shine or any other encoder): the polyphase filter bank, the MDCT with its alias reduction, a simple masking
//! model that says how much noise each scalefactor band can take, power-law quantisation with scalefactors, Huffman
//! coding in three regions and the count-1 quadruples, mid/side stereo chosen for each frame, and constant bit rate
//! with the bit reservoir. Sharp attacks get short blocks (with start and stop windows round them) for the MPEG-1
//! rates; the lower rates use long blocks only.

use super::Prepared;
use super::mp3_tables::{QUAD_A_CODES, QUAD_A_LENS, QUAD_B_CODES, QUAD_B_LENS, SFB_LONG, SFB_SHORT, TABLES, WINDOW_D};
use std::sync::OnceLock;

pub const BITRATES: [u32; 14] = [32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320];
const LSF_BITRATES: [u32; 14] = [8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160];
/// MPEG-1, then MPEG-2, then MPEG-2.5's rates (the last is the usual extension for the lowest).
const RATES: [u32; 9] = [44_100, 48_000, 32_000, 22_050, 24_000, 16_000, 11_025, 12_000, 8000];

/// The nearest rate an MP3 can have.
pub fn nearest_rate(rate: f64) -> f64 {
    let best = RATES.iter().copied().min_by(|&a, &b| (f64::from(a).ln() - rate.ln()).abs().total_cmp(&(f64::from(b).ln() - rate.ln()).abs()));
    f64::from(best.unwrap_or(44_100))
}

/// The bit rates a rate has, in kbit/s.
pub fn bitrates(rate: f64) -> &'static [u32; 14] {
    if RATES.iter().position(|&r| f64::from(r) == nearest_rate(rate)).unwrap_or(0) < 3 { &BITRATES } else { &LSF_BITRATES }
}

pub fn nearest_bitrate(rate: f64, kbps: u32) -> u32 {
    *bitrates(rate).iter().min_by_key(|&&b| b.abs_diff(kbps)).unwrap_or(&128)
}

struct Bits {
    bytes: Vec<u8>,
    n: u32,
}

impl Bits {
    fn new() -> Bits {
        Bits { bytes: Vec::new(), n: 0 }
    }

    fn len(&self) -> usize {
        self.bytes.len() * 8 - if self.n == 0 { 0 } else { (8 - self.n) as usize }
    }

    fn put(&mut self, value: u32, bits: u32) {
        for i in (0..bits).rev() {
            if self.n == 0 {
                self.bytes.push(0);
            }
            let bit = ((value >> i) & 1) as u8;
            let last = self.bytes.len() - 1;
            self.bytes[last] |= bit << (7 - self.n);
            self.n = (self.n + 1) % 8;
        }
    }
}

/// How a granule's block is windowed: long, the start of a run of short ones, short (three of them) or the stop.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum BlockType {
    Normal = 0,
    Start = 1,
    Short = 2,
    Stop = 3,
}

/// One granule's subband samples: 18 times 32.
type Sub = [[f32; 32]; 18];

/// The analysis filter bank's cosines, the MDCTs', and the alias butterflies, made once.
struct Tables {
    window: [f32; 512],
    matrix: Vec<[f32; 64]>,
    /// The long MDCT with its window for normal, start and stop blocks.
    mdct: [Vec<[f32; 36]>; 3],
    mdct_short: Vec<[f32; 12]>,
    cs: [f32; 8],
    ca: [f32; 8],
    /// A line of the spectrum of noise of variance one has this much power: for long and for short blocks.
    noise_gain: [f32; 2],
}

fn tables() -> &'static Tables {
    static T: OnceLock<Tables> = OnceLock::new();
    T.get_or_init(|| {
        use std::f64::consts::PI;
        let mut window = [0f32; 512];
        for (w, d) in window.iter_mut().zip(WINDOW_D.iter()) {
            *w = d / 32.0;
        }
        let matrix = (0..32).map(|k| std::array::from_fn(|i| (f64::from((2 * k + 1) * (i as i32 - 16)) * PI / 64.0).cos() as f32)).collect();
        let sine36 = |n: usize| (PI / 36.0 * (n as f64 + 0.5)).sin();
        let sine12 = |n: usize| (PI / 12.0 * (n as f64 + 0.5)).sin();
        let window_of = |kind: usize, n: usize| -> f64 {
            match kind {
                0 => sine36(n),
                1 => match n {
                    0..=17 => sine36(n),
                    18..=23 => 1.0,
                    24..=29 => sine12(n - 18),
                    _ => 0.0,
                },
                _ => match n {
                    0..=5 => 0.0,
                    6..=11 => sine12(n - 6),
                    12..=17 => 1.0,
                    _ => sine36(n),
                },
            }
        };
        let long = |kind: usize| -> Vec<[f32; 36]> {
            (0..18).map(|k| std::array::from_fn(|n| ((window_of(kind, n) * (PI / 72.0 * f64::from((2 * n + 19) as i32) * f64::from(2 * k + 1)).cos()) / 9.0) as f32)).collect()
        };
        let mdct_short = (0..6).map(|k| std::array::from_fn(|n| ((sine12(n) * (PI / 24.0 * f64::from((2 * n + 7) as i32) * f64::from(2 * k + 1)).cos()) / 3.0) as f32)).collect();
        let c = [-0.6f64, -0.535, -0.33, -0.185, -0.095, -0.041, -0.0142, -0.0037];
        let cs = std::array::from_fn(|i| (1.0 / (1.0 + c[i] * c[i]).sqrt()) as f32);
        let ca = std::array::from_fn(|i| (c[i] / (1.0 + c[i] * c[i]).sqrt()) as f32);
        let mut t = Tables { window, matrix, mdct: [long(0), long(1), long(3)], mdct_short, cs, ca, noise_gain: [1.0, 1.0] };
        // The gains for noise, found by running some through.
        let mut state = ChannelState::new();
        let mut seed = 1u32;
        let mut subs: Vec<Sub> = Vec::new();
        for _ in 0..60 {
            let block: Vec<f32> = (0..576)
                .map(|_| {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    ((seed >> 8) as f32 / 8_388_608.0 - 1.0) * 3f32.sqrt()
                })
                .collect();
            subs.push(state.subbands(&t, &block));
        }
        for (slot, bt) in [BlockType::Normal, BlockType::Short].into_iter().enumerate() {
            let (mut sum, mut count) = (0f64, 0usize);
            for g in 4..60 {
                let xr = transform(&t, &subs[g - 1], &subs[g], bt, &SFB_SHORT[0]);
                sum += xr.iter().map(|&v| f64::from(v) * f64::from(v)).sum::<f64>();
                count += 576;
            }
            t.noise_gain[slot] = (sum / count as f64) as f32;
        }
        t
    })
}

struct ChannelState {
    x: [f32; 512],
}

impl ChannelState {
    fn new() -> ChannelState {
        ChannelState { x: [0.0; 512] }
    }

    /// 32 new samples through the polyphase filter bank: 32 subband samples.
    fn poly(&mut self, t: &Tables, new: &[f32]) -> [f32; 32] {
        self.x.copy_within(0..480, 32);
        for i in 0..32 {
            self.x[31 - i] = new[i];
        }
        let mut y = [0f32; 64];
        for (i, y) in y.iter_mut().enumerate() {
            let mut s = 0.0;
            for j in 0..8 {
                s += t.window[i + 64 * j] * self.x[i + 64 * j];
            }
            *y = s;
        }
        std::array::from_fn(|k| {
            let m = &t.matrix[k];
            let mut s = 0.0;
            for i in 0..64 {
                s += m[i] * y[i];
            }
            s
        })
    }

    /// 576 new samples: the granule's subband samples.
    fn subbands(&mut self, t: &Tables, samples: &[f32]) -> Sub {
        let mut now = [[0f32; 32]; 18];
        for (slot, chunk) in now.iter_mut().zip(samples.chunks(32)) {
            *slot = self.poly(t, chunk);
        }
        now
    }
}

/// The MDCT of a granule's block (the last granule's subband samples and this one's): 576 spectral lines. For a
/// long block (also start and stop) the alias reduction is done; for short blocks the lines come in the order they're
/// coded, each band's three windows one after the other (`short_edges` says where the bands are).
fn transform(t: &Tables, previous: &Sub, now: &Sub, bt: BlockType, short_edges: &[usize; 40]) -> [f32; 576] {
    let mut xr = [0f32; 576];
    let mut short_lines = [[0f32; 192]; 3];
    for sb in 0..32 {
        let mut z = [0f32; 36];
        for i in 0..18 {
            // The odd subbands' odd samples are turned over, as the decoder turns them back.
            let flip = if sb % 2 == 1 && i % 2 == 1 { -1.0 } else { 1.0 };
            z[i] = previous[i][sb] * flip;
            z[18 + i] = now[i][sb] * flip;
        }
        if bt == BlockType::Short {
            for (w, lines) in short_lines.iter_mut().enumerate() {
                for k in 0..6 {
                    let m = &t.mdct_short[k];
                    let mut s = 0.0;
                    for n in 0..12 {
                        s += m[n] * z[6 + 6 * w + n];
                    }
                    lines[sb * 6 + k] = s;
                }
            }
        } else {
            let kind = match bt {
                BlockType::Normal => 0,
                BlockType::Start => 1,
                _ => 2,
            };
            for k in 0..18 {
                let m = &t.mdct[kind][k];
                let mut s = 0.0;
                for n in 0..36 {
                    s += m[n] * z[n];
                }
                xr[sb * 18 + k] = s;
            }
        }
    }
    if bt == BlockType::Short {
        for sfb in 0..13 {
            let (from, to) = (short_edges[3 * sfb] / 3, short_edges[3 * sfb + 3] / 3);
            let mut at = short_edges[3 * sfb];
            for lines in &short_lines {
                for &v in &lines[from..to] {
                    xr[at] = v;
                    at += 1;
                }
            }
        }
        return xr;
    }
    for sb in 1..32 {
        for i in 0..8 {
            let (lo, hi) = (xr[18 * sb - 1 - i], xr[18 * sb + i]);
            xr[18 * sb - 1 - i] = lo * t.cs[i] + hi * t.ca[i];
            xr[18 * sb + i] = hi * t.cs[i] - lo * t.ca[i];
        }
    }
    xr
}

fn q_pow(x: f32) -> f32 {
    // x^(3/4).
    let r = x.sqrt();
    r * r.sqrt()
}

/// How a granule's quantised lines are coded: the regions, the tables and the size.
#[derive(Clone, Default)]
struct Plan {
    big_values: usize,
    r0c: usize,
    r1c: usize,
    tables: [usize; 3],
    count1_table: usize,
    quads: usize,
    bits: usize,
    /// Where the three regions end (in lines).
    ends: [usize; 3],
}

fn pair_bits(table: &super::mp3_tables::Table, x: u32, y: u32) -> usize {
    let mut bits = 0;
    let (mut xi, mut yi) = (x as usize, y as usize);
    if table.linbits > 0 {
        if xi >= 15 {
            xi = 15;
            bits += table.linbits as usize;
        }
        if yi >= 15 {
            yi = 15;
            bits += table.linbits as usize;
        }
    }
    bits += usize::from(table.lens[xi * table.wrap + yi]);
    bits + usize::from(x != 0) + usize::from(y != 0)
}

fn region_bits(q: &[u32; 576], a: usize, b: usize, table: usize) -> usize {
    if table == 0 {
        return 0;
    }
    let t = &TABLES[table];
    (a..b).step_by(2).map(|i| pair_bits(t, q[i], q[i + 1])).sum()
}

/// The table numbers that could hold values up to `max`.
fn candidates(max: u32) -> Vec<usize> {
    match max {
        0 => vec![0],
        1 => vec![1],
        2 => vec![2, 3],
        3 => vec![5, 6],
        4..=5 => vec![7, 8, 9],
        6..=7 => vec![10, 11, 12],
        8..=15 => vec![13, 15],
        _ => {
            let need = max - 15;
            let mut out = Vec::new();
            if let Some(t) = (16..24).find(|&t| (1u32 << TABLES[t].linbits) > need) {
                out.push(t);
            }
            if let Some(t) = (24..32).find(|&t| (1u32 << TABLES[t].linbits) > need) {
                out.push(t);
            }
            out
        }
    }
}

fn best_table(q: &[u32; 576], a: usize, b: usize) -> (usize, usize) {
    if a >= b {
        return (0, 0);
    }
    let max = q[a..b].iter().copied().max().unwrap_or(0);
    candidates(max).into_iter().map(|t| (t, region_bits(q, a, b, t))).min_by_key(|&(_, bits)| bits).unwrap_or((0, 0))
}

fn count1_bits(q: &[u32; 576], from: usize, quads: usize) -> [usize; 2] {
    let mut bits = [0usize; 2];
    for k in 0..quads {
        let i = from + 4 * k;
        let (v, w, x, y) = (q[i], q[i + 1], q[i + 2], q[i + 3]);
        let signs = (v + w + x + y) as usize;
        let idx = (v * 8 + w * 4 + x * 2 + y) as usize;
        bits[0] += usize::from(QUAD_A_LENS[idx]) + signs;
        bits[1] += usize::from(QUAD_B_LENS[idx]) + signs;
    }
    bits
}

/// How `q` (absolute values) is coded, with the regions tried or fixed.
fn plan(q: &[u32; 576], edges: &[usize], search: bool, switched: bool) -> Plan {
    let last_nz = q.iter().rposition(|&v| v != 0).map_or(0, |i| i + 1);
    let last_big = q.iter().rposition(|&v| v > 1).map_or(0, |i| i + 1);
    let mut big_lines = last_big.div_ceil(2) * 2;
    let mut quads = if last_nz > big_lines { (last_nz - big_lines).div_ceil(4) } else { 0 };
    while big_lines + 4 * quads > 576 {
        big_lines += 2;
        quads = if last_nz > big_lines { (last_nz - big_lines).div_ceil(4) } else { 0 };
    }
    let c1 = count1_bits(q, big_lines, quads);
    let (count1_table, c1_bits) = if c1[1] < c1[0] { (1, c1[1]) } else { (0, c1[0]) };
    if switched {
        // With window switching there are two regions: the first 36 lines, and the rest.
        let end0 = 36.min(big_lines);
        let (t0, b0) = best_table(q, 0, end0);
        let (t1, b1) = best_table(q, end0, big_lines);
        return Plan { big_values: big_lines / 2, r0c: 0, r1c: 0, tables: [t0, t1, 0], count1_table, quads, bits: b0 + b1 + c1_bits, ends: [end0, big_lines, big_lines] };
    }
    let eval = |r0c: usize, r1c: usize| -> Plan {
        let e = |i: usize| edges[i.min(22)].min(big_lines);
        let (end0, end1) = (e(r0c + 1), e(r0c + r1c + 2));
        let (t0, b0) = best_table(q, 0, end0);
        let (t1, b1) = best_table(q, end0, end1);
        let (t2, b2) = best_table(q, end1, big_lines);
        Plan { big_values: big_lines / 2, r0c, r1c, tables: [t0, t1, t2], count1_table, quads, bits: b0 + b1 + b2 + c1_bits, ends: [end0, end1, big_lines] }
    };
    if !search || big_lines == 0 {
        return eval(7, 3);
    }
    let mut best = eval(7, 3);
    for r0c in 0..16 {
        let p = eval(r0c, 3);
        if p.bits < best.bits {
            best = p;
        }
    }
    let r0c = best.r0c;
    for r1c in 0..8 {
        let p = eval(r0c, r1c);
        if p.bits < best.bits {
            best = p;
        }
    }
    best
}

/// The scalefactor compress values and bits for the scalefactors, MPEG-1.
const SLEN: [(u32, u32); 16] = [(0, 0), (0, 1), (0, 2), (0, 3), (3, 0), (1, 1), (1, 2), (1, 3), (2, 1), (2, 2), (2, 3), (3, 1), (3, 2), (3, 3), (4, 2), (4, 3)];

fn bits_for(max: u8) -> u32 {
    if max == 0 { 0 } else { 8 - max.leading_zeros() }
}

/// How the scalefactors are written: the scalefac_compress value and the width of each of the four groups.
fn scale_layout(sf: &[u8; 40], lsf: bool, short: bool) -> (u32, [u32; 4], usize) {
    if short {
        // Twelve bands of three windows: the first six bands in the first width, the next six in the second.
        let a = bits_for(sf[..18].iter().copied().max().unwrap_or(0));
        let b = bits_for(sf[18..36].iter().copied().max().unwrap_or(0));
        let mut best = (15usize, 4u32, 3u32);
        let mut best_cost = u32::MAX;
        for (index, &(s1, s2)) in SLEN.iter().enumerate() {
            if s1 >= a && s2 >= b && 18 * s1 + 18 * s2 < best_cost {
                best_cost = 18 * s1 + 18 * s2;
                best = (index, s1, s2);
            }
        }
        (best.0 as u32, [best.1, best.2, 0, 0], (18 * best.1 + 18 * best.2) as usize)
    } else if lsf {
        // Partitions of 6, 5, 5 and 5 bands.
        let m = |a: usize, b: usize| sf[a..b].iter().copied().max().unwrap_or(0);
        let w = [bits_for(m(0, 6)), bits_for(m(6, 11)), bits_for(m(11, 16)), bits_for(m(16, 21))];
        let w = [w[0].min(4), w[1].min(4), w[2].min(3), w[3].min(3)];
        let compress = ((w[0] * 5 + w[1]) << 4) + (w[2] << 2) + w[3];
        (compress, w, (6 * w[0] + 5 * w[1] + 5 * w[2] + 5 * w[3]) as usize)
    } else {
        let a = bits_for(sf[..11].iter().copied().max().unwrap_or(0));
        let b = bits_for(sf[11..21].iter().copied().max().unwrap_or(0));
        let mut best = (15usize, 4u32, 3u32);
        let mut best_cost = u32::MAX;
        for (index, &(s1, s2)) in SLEN.iter().enumerate() {
            if s1 >= a && s2 >= b && 11 * s1 + 10 * s2 < best_cost {
                best_cost = 11 * s1 + 10 * s2;
                best = (index, s1, s2);
            }
        }
        (best.0 as u32, [best.1, best.2, 0, 0], (11 * best.1 + 10 * best.2) as usize)
    }
}

/// One channel of one granule, quantised.
struct Unit {
    q: [u32; 576],
    negative: [bool; 576],
    sf: [u8; 40],
    bt: BlockType,
    gg: u32,
    plan: Plan,
    compress: u32,
    widths: [u32; 4],
    part2: usize,
}

struct Shape {
    /// What each band's scalefactor is, and the ideal global gain.
    sf: [u8; 40],
    gg1: i32,
}

/// Quantises the spectrum at a global gain.
fn quantise(xr: &[f32; 576], edges: &[usize], sf: &[u8; 40], gg: i32, q: &mut [u32; 576]) {
    for b in 0..edges.len() - 1 {
        let log_step = (gg as f32 - 210.0) / 4.0 - 0.5 * f32::from(sf[b]);
        let inv = (-log_step).exp2();
        for i in edges[b]..edges[b + 1] {
            let v = q_pow(xr[i].abs() * inv) + 0.4054;
            q[i] = (v as u32).min(8191 + 15);
        }
    }
}

fn plan_unit(xr: &[f32; 576], edges: &[usize], shape: &Shape, gg: i32, lsf: bool, search: bool, bt: BlockType) -> Unit {
    let mut q = [0u32; 576];
    quantise(xr, edges, &shape.sf, gg, &mut q);
    let p = plan(&q, edges, search, bt != BlockType::Normal);
    let (compress, widths, part2) = scale_layout(&shape.sf, lsf, bt == BlockType::Short);
    let mut negative = [false; 576];
    for i in 0..576 {
        negative[i] = xr[i] < 0.0;
    }
    Unit { q, negative, sf: shape.sf, bt, gg: gg as u32, plan: p, compress, widths, part2 }
}

impl Unit {
    fn bits(&self) -> usize {
        self.part2 + self.plan.bits
    }
}

/// The spectrum's bands: the masking each can take, and from it the scalefactors.
fn shape_for(xr: &[f32; 576], edges: &[usize], noise: &[f32], short: bool) -> Shape {
    let nb = edges.len() - 1;
    let mut ld = [f32::NAN; 40];
    for b in 0..nb {
        let (lo, hi) = (edges[b], edges[b + 1]);
        let n = (hi - lo) as f32;
        let energy: f32 = xr[lo..hi].iter().map(|v| v * v).sum::<f32>() / n;
        if energy <= noise[b] {
            continue;
        }
        let m: f32 = xr[lo..hi].iter().map(|v| v.abs().sqrt()).sum::<f32>() / n;
        let s = (6.75 * noise[b] / m.max(1e-9)).max(1e-30).powf(2.0 / 3.0);
        ld[b] = s.log2();
    }
    let top = ld.iter().copied().filter(|v| !v.is_nan()).fold(f32::NEG_INFINITY, f32::max);
    let top = if top.is_finite() { top } else { 0.0 };
    let mut sf = [0u8; 40];
    // The last band (or the last three, of the windows) has no scalefactor.
    let with_sf = if short { 36 } else { 21 };
    let first_part = if short { 18 } else { 11 };
    for b in 0..with_sf {
        if ld[b].is_nan() {
            continue;
        }
        let limit = if b < first_part { 15 } else { 7 };
        sf[b] = ((2.0 * (top - ld[b])).round().max(0.0) as u32).min(limit) as u8;
    }
    Shape { sf, gg1: (210.0 + 4.0 * top).round() as i32 }
}

/// How loud noise each band can be, in the units of white noise's variance: the spectrum's own level a few dB
/// down (more at the top, less at the bottom), the neighbours' masking spread across, and the floor of hearing.
/// Short blocks spread within each of their three windows.
fn masking(xr: &[f32; 576], edges: &[usize], rate: f64, floor_scale: f32, short: bool) -> Vec<f32> {
    let t = tables();
    let gain = t.noise_gain[usize::from(short)];
    let nb = edges.len() - 1;
    let stride = if short { 3 } else { 1 };
    let energy: Vec<f32> = (0..nb).map(|b| xr[edges[b]..edges[b + 1]].iter().map(|v| v * v).sum::<f32>() / (edges[b + 1] - edges[b]) as f32 / gain).collect();
    let mut out = vec![0f32; nb];
    for b in 0..nb {
        let centre = if short {
            let sfb = b / 3;
            (edges[3 * sfb] + edges[3 * sfb + 3]) as f64 / 6.0 / 192.0 * rate / 2.0 / 1000.0
        } else {
            (edges[b] + edges[b + 1]) as f64 / 2.0 / 576.0 * rate / 2.0 / 1000.0
        };
        // Threshold in quiet in dB, relative to its lowest.
        let f = centre.max(0.02);
        let ath = 3.64 * f.powf(-0.8) - 6.5 * (-0.6 * (f - 3.3).powi(2)).exp() + 0.001 * f.powi(4);
        let floor = 9.3e-10 * 3.0 * 10f64.powf((ath.min(60.0) + 5.0) / 10.0) as f32 * floor_scale;
        let mut m = energy[b] * 10f32.powf(-1.3);
        for j in (b % stride..nb).step_by(stride) {
            if j == b {
                continue;
            }
            let slope = if j < b { 8.0 } else { 25.0 };
            let d = (b as f32 - j as f32).abs() / stride as f32;
            let spread = energy[j] * 10f32.powf(-(1.2 + slope * d / 10.0));
            if spread > m {
                m = spread;
            }
        }
        out[b] = m.max(floor) * gain;
    }
    out
}

fn write_unit(w: &mut Bits, u: &Unit, lsf: bool) {
    // Scalefactors.
    if u.bt == BlockType::Short {
        for b in 0..18 {
            w.put(u32::from(u.sf[b]), u.widths[0]);
        }
        for b in 18..36 {
            w.put(u32::from(u.sf[b]), u.widths[1]);
        }
    } else if lsf {
        let mut at = 0;
        for (part, len) in [6usize, 5, 5, 5].iter().enumerate() {
            for b in at..at + len {
                w.put(u32::from(u.sf[b]), u.widths[part]);
            }
            at += len;
        }
    } else {
        for b in 0..11 {
            w.put(u32::from(u.sf[b]), u.widths[0]);
        }
        for b in 11..21 {
            w.put(u32::from(u.sf[b]), u.widths[1]);
        }
    }
    let p = &u.plan;
    let mut start = 0;
    for r in 0..3 {
        let table = &TABLES[p.tables[r]];
        if p.tables[r] == 0 {
            start = p.ends[r];
            continue;
        }
        for i in (start..p.ends[r]).step_by(2) {
            let (x, y) = (u.q[i], u.q[i + 1]);
            let (mut xi, mut yi) = (x as usize, y as usize);
            let linbits = table.linbits;
            if linbits > 0 {
                xi = xi.min(15);
                yi = yi.min(15);
            }
            let k = xi * table.wrap + yi;
            w.put(u32::from(table.codes[k]), u32::from(table.lens[k]));
            if linbits > 0 && x >= 15 {
                w.put(x - 15, linbits);
            }
            if x != 0 {
                w.put(u32::from(u.negative[i]), 1);
            }
            if linbits > 0 && y >= 15 {
                w.put(y - 15, linbits);
            }
            if y != 0 {
                w.put(u32::from(u.negative[i + 1]), 1);
            }
        }
        start = p.ends[r];
    }
    let (codes, lens) = if p.count1_table == 1 { (&QUAD_B_CODES, &QUAD_B_LENS) } else { (&QUAD_A_CODES, &QUAD_A_LENS) };
    for k in 0..p.quads {
        let i = p.ends[2] + 4 * k;
        let (v, wq, x, y) = (u.q[i], u.q[i + 1], u.q[i + 2], u.q[i + 3]);
        let idx = (v * 8 + wq * 4 + x * 2 + y) as usize;
        w.put(u32::from(codes[idx]), u32::from(lens[idx]));
        for (j, val) in [v, wq, x, y].into_iter().enumerate() {
            if val != 0 {
                w.put(u32::from(u.negative[i + j]), 1);
            }
        }
    }
}

fn side_info(w: &mut Bits, mdb: usize, units: &[Vec<Unit>], channels: usize, lsf: bool) {
    if lsf {
        w.put(mdb as u32, 8);
        w.put(0, if channels == 1 { 1 } else { 2 });
    } else {
        w.put(mdb as u32, 9);
        w.put(0, if channels == 1 { 5 } else { 3 });
        for _ in 0..channels {
            w.put(0, 4);
        }
    }
    for gr in units {
        for u in gr {
            let p = &u.plan;
            w.put(u.bits() as u32, 12);
            w.put(p.big_values as u32, 9);
            w.put(u.gg, 8);
            w.put(u.compress, if lsf { 9 } else { 4 });
            if u.bt == BlockType::Normal {
                w.put(0, 1);
                for t in p.tables {
                    w.put(t as u32, 5);
                }
                w.put(p.r0c as u32, 4);
                w.put(p.r1c as u32, 3);
            } else {
                // Window switching: the block type, no mixed block, two tables and the sub-block gains.
                w.put(1, 1);
                w.put(u.bt as u32, 2);
                w.put(0, 1);
                w.put(p.tables[0] as u32, 5);
                w.put(p.tables[1] as u32, 5);
                for _ in 0..3 {
                    w.put(0, 3);
                }
            }
            if !lsf {
                w.put(0, 1);
            }
            w.put(0, 1);
            w.put(p.count1_table as u32, 1);
        }
    }
}

/// The finest global gain whose granule fits `budget` bits, no finer than `finest`.
fn fit(xr: &[f32; 576], edges: &[usize], shape: &Shape, finest: i32, budget: usize, lsf: bool, bt: BlockType) -> Unit {
    let (mut lo, mut hi) = (finest.clamp(0, 255), 255);
    // lo is the finest (most bits). Find the smallest gg in [lo, hi] that fits.
    if plan_unit(xr, edges, shape, lo, lsf, false, bt).bits() <= budget {
        return plan_unit(xr, edges, shape, lo, lsf, true, bt);
    }
    while hi - lo > 1 {
        let mid = (lo + hi) / 2;
        if plan_unit(xr, edges, shape, mid, lsf, false, bt).bits() <= budget {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    let unit = plan_unit(xr, edges, shape, hi, lsf, true, bt);
    if unit.bits() > 4095 {
        // Past what a granule's length field holds: nothing left but the coarsest.
        return plan_unit(xr, edges, shape, 255, lsf, true, bt);
    }
    unit
}

/// How loud each moment of a granule's subband samples is above the lowest subbands (all channels, summed).
fn slot_energies(subs: &[Vec<Sub>]) -> Vec<f32> {
    let granules = subs[0].len();
    let mut e = Vec::with_capacity(granules * 18);
    for g in 0..granules {
        for i in 0..18 {
            e.push(subs.iter().map(|ch| ch[g][i][2..].iter().map(|v| v * v).sum::<f32>()).sum());
        }
    }
    e
}

/// Which block type each granule gets: where a slot's energy leaps over what came just before it, the blocks whose
/// short windows would reach it are short, with a start before a run of them and a stop after. (MPEG-1 only.)
fn block_types(subs: &[Vec<Sub>], lsf: bool, switching: bool) -> Vec<BlockType> {
    let granules = subs[0].len();
    let mut types = vec![BlockType::Normal; granules];
    if lsf || !switching {
        return types;
    }
    let e = slot_energies(subs);
    let mut short = vec![false; granules];
    for t in 12..e.len() {
        let before: f32 = e[t - 12..t].iter().sum::<f32>() / 12.0;
        if e[t] > ATTACK_RATIO * before + 1e-9 && e[t] > ATTACK_FLOOR {
            // The blocks centred (at 18 k) within 12 slots of it.
            let (first, last) = ((t / 18).saturating_sub(1), (t / 18 + 2).min(granules - 1));
            for (k, flag) in short.iter_mut().enumerate().take(last + 1).skip(first) {
                if (-12..12).contains(&(t as isize - 18 * k as isize)) {
                    *flag = true;
                }
            }
        }
    }
    // A single long block between two short ones would need to be a stop and a start at once.
    for k in 1..granules.saturating_sub(1) {
        if !short[k] && short[k - 1] && short[k + 1] {
            short[k] = true;
        }
    }
    for k in 0..granules {
        types[k] = if short[k] {
            BlockType::Short
        } else if k + 1 < granules && short[k + 1] {
            BlockType::Start
        } else if k > 0 && short[k - 1] {
            BlockType::Stop
        } else {
            BlockType::Normal
        };
    }
    types
}

/// A slot this many times louder than the average of the twelve before it is an attack, if it isn't just noise.
const ATTACK_RATIO: f32 = 5.0;
const ATTACK_FLOOR: f32 = 5e-4;

/// The Layer III file for the sound at one of the MP3 rates, at the constant bit rate.
pub fn encode(p: &Prepared, kbps: u32) -> Result<Vec<u8>, String> {
    encode_with(p, kbps, true)
}

/// The same, with short blocks for attacks (`switching`) or long blocks only.
pub fn encode_with(p: &Prepared, kbps: u32, switching: bool) -> Result<Vec<u8>, String> {
    let rate = p.rate.round() as u32;
    let rate_index = RATES.iter().position(|&r| r == rate).ok_or_else(|| crate::i18n::tf!("MP3 can't be made at {rate} Hz."))?;
    let lsf = rate_index >= 3;
    let kbps = nearest_bitrate(p.rate, kbps);
    let br_index = bitrates(p.rate).iter().position(|&b| b == kbps).unwrap_or(8) + 1;
    let channels = p.channels.len().min(2);
    let t = tables();
    let long_edges: &[usize] = &SFB_LONG[rate_index];
    let short_edges: &[usize; 40] = &SFB_SHORT[rate_index];
    let grs = if lsf { 1 } else { 2 };
    let per_frame = 576 * grs;
    // Frame size in bytes: 144000 (or 72000) times the rate over the sampling rate, with padding to make it average.
    let slot_numerator = (if lsf { 72_000u64 } else { 144_000 }) * u64::from(kbps);
    let base = (slot_numerator / u64::from(rate)) as usize;
    let rem = slot_numerator % u64::from(rate);
    let side_len = match (lsf, channels) {
        (false, 1) => 17,
        (false, _) => 32,
        (true, 1) => 9,
        (true, _) => 17,
    };
    // The sound, with silence after it for the filters to empty.
    let total = p.frames() + 1152 + 481 + per_frame;
    let frames_n = total.div_ceil(per_frame);
    let padded = frames_n * per_frame;
    // Every granule's subband samples, and from them where the sharp attacks are: the granules round one get short blocks.
    let granules = frames_n * grs;
    let zero: Sub = [[0f32; 32]; 18];
    let signal = |c: usize, i: usize| -> f32 { p.channels[c].get(i).copied().unwrap_or(0.0) };
    let subs: Vec<Vec<Sub>> = (0..channels)
        .map(|c| {
            let mut state = ChannelState::new();
            (0..granules).map(|g| state.subbands(t, &(0..576).map(|i| signal(c, g * 576 + i)).collect::<Vec<f32>>())).collect()
        })
        .collect();
    let types = block_types(&subs, lsf, switching);
    let mut headers: Vec<(Vec<u8>, usize)> = Vec::with_capacity(frames_n);
    let mut stream: Vec<u8> = Vec::new();
    let mut slots_before = 0usize;
    let mut acc = 0u64;
    let mut ms_on = 0usize;
    for f in 0..frames_n {
        acc += rem;
        let pad = acc >= u64::from(rate);
        if pad {
            acc -= u64::from(rate);
        }
        let frame_bytes = base + usize::from(pad);
        let capacity = frame_bytes - 4 - side_len;
        // Spectra of this frame's granules, with the bands they are coded in.
        let mut spectra: Vec<Vec<[f32; 576]>> = Vec::new();
        let mut edges_of: Vec<&[usize]> = Vec::new();
        for g in 0..grs {
            let gi = f * grs + g;
            let bt = types[gi];
            let row: Vec<[f32; 576]> = (0..channels).map(|c| transform(t, if gi == 0 { &zero } else { &subs[c][gi - 1] }, &subs[c][gi], bt, short_edges)).collect();
            spectra.push(row);
            edges_of.push(if bt == BlockType::Short { &short_edges[..] } else { long_edges });
        }
        // Masking for each, and whether mid/side saves bits.
        let floor_scale = 1.0;
        let masks: Vec<Vec<Vec<f32>>> = (0..grs).map(|g| spectra[g].iter().map(|xr| masking(xr, edges_of[g], p.rate, floor_scale, types[f * grs + g] == BlockType::Short)).collect()).collect();
        let mut use_ms = false;
        let mut ms_spectra = spectra.clone();
        let mut ms_masks = masks.clone();
        if channels == 2 {
            let mut cost_lr = 0f32;
            let mut cost_ms = 0f32;
            for g in 0..grs {
                let edges = edges_of[g];
                let (l, r) = (&spectra[g][0], &spectra[g][1]);
                let k = std::f32::consts::FRAC_1_SQRT_2;
                for i in 0..576 {
                    ms_spectra[g][0][i] = (l[i] + r[i]) * k;
                    ms_spectra[g][1][i] = (l[i] - r[i]) * k;
                }
                for b in 0..edges.len() - 1 {
                    let m = masks[g][0][b].min(masks[g][1][b]);
                    ms_masks[g][0][b] = m;
                    ms_masks[g][1][b] = m;
                    let n = (edges[b + 1] - edges[b]) as f32;
                    let level = |x: &[f32; 576]| -> f32 { x[edges[b]..edges[b + 1]].iter().map(|v| v * v).sum::<f32>() / n };
                    let cost = |e: f32, m: f32| -> f32 { n * (0.5 * (e / m.max(1e-20)).max(1.0).log2()) };
                    cost_lr += cost(level(l), masks[g][0][b]) + cost(level(r), masks[g][1][b]);
                    cost_ms += cost(level(&ms_spectra[g][0]), m) + cost(level(&ms_spectra[g][1]), m);
                }
            }
            use_ms = cost_ms < cost_lr * 0.97;
        }
        let (spec, mask) = if use_ms { (&ms_spectra, &ms_masks) } else { (&spectra, &masks) };
        if use_ms {
            ms_on += 1;
        }
        // The reservoir: how far back this frame's data may begin.
        let mut mdb = slots_before.saturating_sub(stream.len());
        if mdb > 511 || (lsf && mdb > 255) {
            let most = if lsf { 255 } else { 511 };
            stream.resize(slots_before - most, 0);
            mdb = most;
        }
        let avail = (capacity + mdb) * 8;
        let units_total = grs * channels;
        let mean = capacity * 8 / units_total;
        let mut units: Vec<Vec<Unit>> = Vec::new();
        let mut remaining = avail;
        let mut done = 0;
        for g in 0..grs {
            let mut row = Vec::new();
            for c in 0..channels {
                let later = units_total - done - 1;
                let reserve = later * mean * 6 / 10;
                let extra = remaining.saturating_sub(mean * (units_total - done));
                let cap = remaining.saturating_sub(reserve).min(mean + extra / 2).clamp(40, 4095);
                let bt = types[f * grs + g];
                let edges = edges_of[g];
                let shape = shape_for(&spec[g][c], edges, &mask[g][c], bt == BlockType::Short);
                let finest = shape.gg1 - 28;
                // What the model asks for takes this much; more than the cap is cut back.
                let want = plan_unit(&spec[g][c], edges, &shape, shape.gg1 - 4, lsf, false, bt).bits();
                let budget = cap.min((want * 3).max(mean * 85 / 100));
                let unit = fit(&spec[g][c], edges, &shape, finest, budget, lsf, bt);
                remaining = remaining.saturating_sub(unit.bits());
                row.push(unit);
                done += 1;
            }
            units.push(row);
        }
        let mut w = Bits::new();
        for row in &units {
            for u in row {
                write_unit(&mut w, u, lsf);
            }
        }
        let bits_used = w.len();
        let _ = bits_used;
        stream.extend_from_slice(&w.bytes);
        // The header and side information.
        let mut h = Bits::new();
        h.put(if rate_index < 6 { 0xFFF } else { 0xFFE }, 12);
        h.put(if rate_index < 3 { 1 } else { 0 }, 1);
        h.put(0b01, 2);
        h.put(1, 1);
        h.put(br_index as u32, 4);
        h.put((rate_index % 3) as u32, 2);
        h.put(u32::from(pad), 1);
        h.put(0, 1);
        h.put(if channels == 1 { 3 } else { 1 }, 2);
        h.put(if use_ms { 2 } else { 0 }, 2);
        h.put(0, 1);
        h.put(1, 1);
        h.put(0, 2);
        side_info(&mut h, mdb, &units, channels, lsf);
        debug_assert_eq!(h.bytes.len(), 4 + side_len);
        headers.push((h.bytes, capacity));
        slots_before += capacity;
    }
    let _ = (padded, ms_on);
    // The frames: each header, side information and the slots of the main data stream that are its own.
    stream.resize(stream.len().max(slots_before), 0);
    let mut out = Vec::with_capacity(headers.len() * (base + 1));
    let mut at = 0;
    for (head, capacity) in headers {
        out.extend_from_slice(&head);
        out.extend_from_slice(&stream[at..at + capacity]);
        at += capacity;
    }
    Ok(out)
}
