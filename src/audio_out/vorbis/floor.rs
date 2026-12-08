//! Floor type 1 (Vorbis I specification, section 7): a piecewise-linear spectral envelope on a dB scale, with the
//! points sent as differences from what their neighbours predict. The encoder side: choosing the points, wrapping
//! the differences, and plotting the curve the way the decoder will.

use super::floor_table::FLOOR_DB;

/// Y values go to 127 (a multiplier of 2 over the table's 256 steps).
pub const RANGE: i32 = 128;
pub const MULT: i32 = 2;

pub struct Layout {
    /// Spectral lines the floor covers.
    pub n: usize,
    /// X of each point, in the order they are sent (0 and n first).
    pub x: Vec<usize>,
    pub low: Vec<usize>,
    pub high: Vec<usize>,
    /// The points by ascending X.
    pub sorted: Vec<usize>,
}

impl Layout {
    /// `points` extra points between 0 and n, spaced between linearly and logarithmically.
    pub fn new(n: usize, points: usize) -> Layout {
        // The positions in ascending order: log spacing that never steps less than one line.
        let a = 4.5f64;
        let mut positions: Vec<usize> = Vec::new();
        let mut last = 0usize;
        for i in 1..=points {
            let t = i as f64 / (points + 1) as f64;
            let ideal = n as f64 * ((a * t).exp() - 1.0) / (a.exp() - 1.0);
            let mut x = ideal.round() as usize;
            if x <= last {
                x = last + 1;
            }
            positions.push(x);
            last = x;
        }
        // Keep them inside, then send them by bisection: the middle of each stretch before its halves.
        let over = positions.len() as isize - (n as isize - 1);
        if over > 0 {
            positions.truncate(n - 1);
        }
        let mut order = vec![0usize, n];
        let mut queue = std::collections::VecDeque::new();
        queue.push_back((-1isize, positions.len() as isize));
        while let Some((lo, hi)) = queue.pop_front() {
            if hi - lo < 2 {
                continue;
            }
            let mid = (lo + hi) / 2;
            order.push(positions[mid as usize]);
            queue.push_back((lo, mid));
            queue.push_back((mid, hi));
        }
        let count = order.len();
        let mut low = vec![0; count];
        let mut high = vec![1; count];
        for i in 2..count {
            let (mut lo, mut hi) = (0usize, 1usize);
            for j in 0..i {
                if order[j] < order[i] && order[j] > order[lo] {
                    lo = j;
                }
                if order[j] > order[i] && order[j] < order[hi] {
                    hi = j;
                }
            }
            low[i] = lo;
            high[i] = hi;
        }
        let mut sorted: Vec<usize> = (0..count).collect();
        sorted.sort_by_key(|&i| order[i]);
        Layout { n, x: order, low, high, sorted }
    }

    pub fn count(&self) -> usize {
        self.x.len()
    }
}

fn render_point(x0: i32, y0: i32, x1: i32, y1: i32, x: i32) -> i32 {
    let dy = y1 - y0;
    let adx = x1 - x0;
    let off = dy.abs() * (x - x0) / adx;
    if dy < 0 { y0 - off } else { y0 + off }
}

fn render_line(x0: i32, y0: i32, x1: i32, y1: i32, v: &mut [i32]) {
    let dy = y1 - y0;
    let adx = x1 - x0;
    let mut ady = dy.abs();
    let base = dy / adx;
    let sy = if dy < 0 { base - 1 } else { base + 1 };
    ady -= base.abs() * adx;
    let (mut y, mut err) = (y0, 0);
    v[x0 as usize] = y;
    for x in x0 + 1..x1 {
        err += ady;
        if err >= adx {
            err -= adx;
            y += sy;
        } else {
            y += base;
        }
        v[x as usize] = y;
    }
}

/// What coding one channel's floor makes: the values to send (in order), the curve, and each point's final Y.
pub struct Coded {
    pub vals: Vec<u32>,
    pub curve: Vec<f32>,
}

/// The Y values (0 to 127, in the points' order) as the numbers to send, and the curve the decoder will draw.
pub fn encode(layout: &Layout, target: &[i32]) -> Coded {
    let count = layout.count();
    let mut final_y = vec![0i32; count];
    let mut flag = vec![false; count];
    flag[0] = true;
    flag[1] = true;
    final_y[0] = target[0];
    final_y[1] = target[1];
    let mut vals = vec![target[0] as u32, target[1] as u32];
    for i in 2..count {
        let (lo, hi) = (layout.low[i], layout.high[i]);
        let predicted = render_point(layout.x[lo] as i32, final_y[lo], layout.x[hi] as i32, final_y[hi], layout.x[i] as i32);
        let t = target[i];
        let highroom = RANGE - predicted;
        let lowroom = predicted;
        let room = highroom.min(lowroom) * 2;
        let d = t - predicted;
        let val = if d == 0 {
            0
        } else if d > 0 && 2 * d < room {
            2 * d
        } else if d < 0 && 2 * (-d) - 1 < room {
            2 * (-d) - 1
        } else if highroom > lowroom {
            d + lowroom
        } else {
            highroom - 1 - d
        };
        // What the decoder makes of it.
        let fin = if val == 0 {
            predicted
        } else {
            flag[lo] = true;
            flag[hi] = true;
            flag[i] = true;
            if val >= room {
                if highroom > lowroom { val - lowroom + predicted } else { predicted - val + highroom - 1 }
            } else if val % 2 == 1 {
                predicted - (val + 1) / 2
            } else {
                predicted + val / 2
            }
        };
        final_y[i] = fin.clamp(0, RANGE - 1);
        vals.push(val as u32);
    }
    let mut v = vec![0i32; layout.n + 1];
    let (mut hx, mut lx) = (0i32, 0i32);
    let mut ly = final_y[layout.sorted[0]] * MULT;
    let mut hy = ly;
    for &i in layout.sorted.iter().skip(1) {
        if flag[i] {
            hy = final_y[i] * MULT;
            hx = layout.x[i] as i32;
            render_line(lx, ly, hx, hy, &mut v);
            lx = hx;
            ly = hy;
        }
    }
    if (hx as usize) < layout.n {
        render_line(hx, hy, layout.n as i32, hy, &mut v);
    }
    let curve = v[..layout.n].iter().map(|&y| FLOOR_DB[y.clamp(0, 255) as usize]).collect();
    Coded { vals, curve }
}

/// The Y (0 to 127) whose curve value is nearest to `amplitude`.
pub fn y_for(amplitude: f64) -> i32 {
    let a = amplitude.max(1e-9);
    let index = ((a / 1.0649863e-7).ln() / 1.064_985_6f64.ln()).round().clamp(0.0, 255.0);
    (index / f64::from(MULT)).round().clamp(0.0, f64::from(RANGE - 1)) as i32
}
