//! A FLAC encoder: lossless, with the fixed predictors of order 0 to 4, Rice-coded residuals in the best
//! partitions, constant blocks for silence, wasted low bits left out, and the stereo pair chosen between left and
//! right, left and side, side and right, and mid and side. Written from the format's public description.

struct Bits {
    bytes: Vec<u8>,
    acc: u64,
    n: u32,
}

impl Bits {
    fn new() -> Bits {
        Bits { bytes: Vec::new(), acc: 0, n: 0 }
    }

    fn put(&mut self, value: u64, bits: u32) {
        let mut bits = bits;
        while bits > 0 {
            let take = bits.min(32);
            let part = (value >> (bits - take)) & ((1u64 << take) - 1);
            self.acc = (self.acc << take) | part;
            self.n += take;
            bits -= take;
            while self.n >= 8 {
                self.bytes.push((self.acc >> (self.n - 8)) as u8);
                self.n -= 8;
            }
            self.acc &= (1u64 << self.n) - 1;
        }
    }

    fn put_signed(&mut self, value: i64, bits: u32) {
        self.put((value as u64) & ((1u64 << bits) - 1), bits);
    }

    fn align(&mut self) {
        if self.n > 0 {
            self.put(0, 8 - self.n);
        }
    }

    fn unary(&mut self, mut zeros: u64) {
        while zeros >= 32 {
            self.put(0, 32);
            zeros -= 32;
        }
        self.put(1, zeros as u32 + 1);
    }
}

fn crc8(data: &[u8]) -> u8 {
    let mut crc = 0u8;
    for &b in data {
        crc ^= b;
        for _ in 0..8 {
            crc = if crc & 0x80 != 0 { (crc << 1) ^ 0x07 } else { crc << 1 };
        }
    }
    crc
}

fn crc16(data: &[u8]) -> u16 {
    let mut crc = 0u16;
    for &b in data {
        crc ^= u16::from(b) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 { (crc << 1) ^ 0x8005 } else { crc << 1 };
        }
    }
    crc
}

fn utf8_number(n: u32) -> Vec<u8> {
    if n < 0x80 {
        return vec![n as u8];
    }
    let extra = if n < 0x800 { 1 } else if n < 0x1_0000 { 2 } else if n < 0x20_0000 { 3 } else if n < 0x400_0000 { 4 } else { 5 };
    let first_mark = [0xC0u8, 0xE0, 0xF0, 0xF8, 0xFC][extra - 1];
    let mut out = vec![first_mark | (n >> (6 * extra)) as u8];
    for i in (0..extra).rev() {
        out.push(0x80 | ((n >> (6 * i)) & 0x3F) as u8);
    }
    out
}

fn zigzag(v: i64) -> u64 {
    ((v << 1) ^ (v >> 63)) as u64
}

/// The residual of the fixed predictor of an order.
fn residual(x: &[i64], order: usize) -> Vec<i64> {
    (order..x.len())
        .map(|i| match order {
            0 => x[i],
            1 => x[i] - x[i - 1],
            2 => x[i] - 2 * x[i - 1] + x[i - 2],
            3 => x[i] - 3 * x[i - 1] + 3 * x[i - 2] - x[i - 3],
            _ => x[i] - 4 * x[i - 1] + 6 * x[i - 2] - 4 * x[i - 3] + x[i - 4],
        })
        .collect()
}

/// A residual's Rice coding: the partition order, each partition's parameter, and its size in bits.
struct Rice {
    order: u32,
    params: Vec<u32>,
    bits: u64,
    wide: bool,
}

fn best_param(sum: u64, n: u64) -> u32 {
    if n == 0 || sum == 0 {
        return 0;
    }
    let mean = (sum / n).max(1);
    let k0 = 63 - mean.leading_zeros();
    let mut best = (u64::MAX, 0);
    for k in k0.saturating_sub(1)..=(k0 + 1).min(30) {
        let cost = n * u64::from(k + 1) + (sum >> k);
        if cost < best.0 {
            best = (cost, k);
        }
    }
    best.1
}

fn rice_plan(res: &[i64], block: usize, predictor: usize) -> Rice {
    let u: Vec<u64> = res.iter().map(|&r| zigzag(r)).collect();
    let mut best: Option<Rice> = None;
    let mut max_order = 0;
    while max_order < 8 && block.is_multiple_of(1 << (max_order + 1)) && (block >> (max_order + 1)) > predictor && (block >> (max_order + 1)) >= 16 {
        max_order += 1;
    }
    for order in 0..=max_order {
        let parts = 1usize << order;
        let size = block >> order;
        let mut params = Vec::with_capacity(parts);
        let mut bits = 0u64;
        let mut at = 0;
        for part in 0..parts {
            let n = if part == 0 { size - predictor } else { size };
            let sum: u64 = u[at..at + n].iter().sum();
            at += n;
            let k = best_param(sum, n as u64);
            bits += n as u64 * u64::from(k + 1) + (sum >> k);
            params.push(k);
        }
        let wide = params.iter().any(|&k| k > 14);
        bits += parts as u64 * if wide { 5 } else { 4 };
        if best.as_ref().is_none_or(|b| bits < b.bits) {
            best = Some(Rice { order: order as u32, params, bits, wide });
        }
    }
    best.unwrap_or(Rice { order: 0, params: vec![0], bits: u64::MAX, wide: false })
}

/// One channel's subframe.
fn subframe(w: &mut Bits, samples: &[i64], bps: u32) {
    let n = samples.len();
    if samples.iter().all(|&s| s == samples[0]) {
        w.put(0, 1);
        w.put(0, 6);
        w.put(0, 1);
        w.put_signed(samples[0], bps);
        return;
    }
    let or = samples.iter().fold(0i64, |a, &s| a | s);
    let wasted = or.trailing_zeros().min(bps - 1);
    let shifted: Vec<i64> = samples.iter().map(|&s| s >> wasted).collect();
    let bps = bps - wasted;
    let mut best: Option<(usize, Rice)> = None;
    for order in 0..=4usize.min(n.saturating_sub(1)) {
        let res = residual(&shifted, order);
        let plan = rice_plan(&res, n, order);
        let total = plan.bits + order as u64 * u64::from(bps);
        if best.as_ref().is_none_or(|(_, b)| total < b.bits) {
            let rice = Rice { bits: total, ..plan };
            best = Some((order, rice));
        }
    }
    let verbatim = n as u64 * u64::from(bps);
    let (order, rice) = best.unwrap();
    w.put(0, 1);
    let use_fixed = rice.bits + 2 + 4 < verbatim;
    if use_fixed {
        w.put(0b001000 | order as u64, 6);
    } else {
        w.put(1, 6);
    }
    if wasted > 0 {
        w.put(1, 1);
        w.unary(u64::from(wasted - 1));
    } else {
        w.put(0, 1);
    }
    if !use_fixed {
        for &s in &shifted {
            w.put_signed(s, bps);
        }
        return;
    }
    for &s in &shifted[..order] {
        w.put_signed(s, bps);
    }
    let res = residual(&shifted, order);
    w.put(u64::from(rice.wide), 2);
    w.put(u64::from(rice.order), 4);
    let parts = 1usize << rice.order;
    let size = n >> rice.order;
    let mut at = 0;
    for part in 0..parts {
        let len = if part == 0 { size - order } else { size };
        let k = rice.params[part];
        w.put(u64::from(k), if rice.wide { 5 } else { 4 });
        for &r in &res[at..at + len] {
            let u = zigzag(r);
            w.unary(u >> k);
            if k > 0 {
                w.put(u & ((1u64 << k) - 1), k);
            }
        }
        at += len;
    }
}

fn block_size_code(n: usize) -> (u64, Option<(u64, u32)>) {
    match n {
        192 => (1, None),
        576 => (2, None),
        1152 => (3, None),
        2304 => (4, None),
        4608 => (5, None),
        256 => (8, None),
        512 => (9, None),
        1024 => (10, None),
        2048 => (11, None),
        4096 => (12, None),
        8192 => (13, None),
        16384 => (14, None),
        32768 => (15, None),
        n if n <= 256 => (6, Some(((n - 1) as u64, 8))),
        n => (7, Some(((n - 1) as u64, 16))),
    }
}

fn encode_with(chans: &[Vec<i32>], rate: u32, bits: u8, block: usize) -> Vec<u8> {
    let total = chans[0].len();
    let n = chans.len();
    let mut frames: Vec<u8> = Vec::new();
    let mut min_frame = usize::MAX;
    let mut max_frame = 0;
    let (mut frame_no, mut at) = (0u32, 0usize);
    while at < total {
        let len = block.min(total - at);
        let ch: Vec<Vec<i64>> = chans.iter().map(|c| c[at..at + len].iter().map(|&v| i64::from(v)).collect()).collect();
        // The channel assignment, and what each channel holds.
        let (assignment, parts): (u64, Vec<(Vec<i64>, u32)>) = if n == 2 {
            let (l, r) = (&ch[0], &ch[1]);
            let side: Vec<i64> = l.iter().zip(r).map(|(a, b)| a - b).collect();
            let mid: Vec<i64> = l.iter().zip(r).map(|(a, b)| (a + b) >> 1).collect();
            let cost = |x: &[i64]| -> u64 { x.windows(3).map(|w| (w[2] - 2 * w[1] + w[0]).unsigned_abs()).sum::<u64>() };
            let (cl, cr, cm, cs) = (cost(l), cost(r), cost(&mid), cost(&side));
            let options = [(cl + cr, 1u64), (cl + cs, 2), (cs + cr, 3), (cm + cs, 4)];
            let pick = options.iter().min_by_key(|o| o.0).map_or(1, |o| o.1);
            let b = u32::from(bits);
            match pick {
                1 => (1, vec![(l.clone(), b), (r.clone(), b)]),
                2 => (8, vec![(l.clone(), b), (side, b + 1)]),
                3 => (9, vec![(side, b + 1), (r.clone(), b)]),
                _ => (10, vec![(mid, b), (side, b + 1)]),
            }
        } else {
            (0, vec![(ch[0].clone(), u32::from(bits))])
        };
        let mut head = vec![0xFF, 0xF8];
        let (code, extra) = block_size_code(len);
        head.push((code << 4) as u8);
        head.push((assignment as u8) << 4);
        head.extend(utf8_number(frame_no));
        if let Some((value, width)) = extra {
            if width == 8 {
                head.push(value as u8);
            } else {
                head.extend_from_slice(&(value as u16).to_be_bytes());
            }
        }
        let crc = crc8(&head);
        head.push(crc);
        let mut w = Bits::new();
        for (samples, b) in &parts {
            subframe(&mut w, samples, *b);
        }
        w.align();
        let mut frame = head;
        frame.extend(w.bytes);
        let crc = crc16(&frame);
        frame.extend_from_slice(&crc.to_be_bytes());
        min_frame = min_frame.min(frame.len());
        max_frame = max_frame.max(frame.len());
        frames.extend(frame);
        frame_no += 1;
        at += len;
    }
    let mut out = b"fLaC".to_vec();
    out.push(0x80);
    out.extend_from_slice(&[0, 0, 34]);
    out.extend_from_slice(&(block as u16).to_be_bytes());
    out.extend_from_slice(&(block as u16).to_be_bytes());
    out.extend_from_slice(&(min_frame.min(0xFF_FFFF) as u32).to_be_bytes()[1..]);
    out.extend_from_slice(&(max_frame.min(0xFF_FFFF) as u32).to_be_bytes()[1..]);
    let packed: u64 = (u64::from(rate) << 44) | ((n as u64 - 1) << 41) | ((u64::from(bits) - 1) << 36) | total as u64;
    out.extend_from_slice(&packed.to_be_bytes());
    out.extend_from_slice(&[0; 16]);
    out.extend(frames);
    out
}

/// The samples (a vector a channel, whole numbers of `bits` bits) as a FLAC file. Two block sizes are tried.
pub fn encode(chans: &[Vec<i32>], rate: u32, bits: u8) -> Vec<u8> {
    let long = if rate >= 32_000 { 4096 } else { 2304 };
    let a = encode_with(chans, rate, bits, long);
    let b = encode_with(chans, rate, bits, 1152);
    if b.len() < a.len() { b } else { a }
}
