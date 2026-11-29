//! A picture's palette: its colours, how many bits a machine keeps of each, which are locked, the ranges that cycle,
//! and the usual operations of a paint program's palette (spread, copy, exchange) and nearest-colour search.

use crate::quantise::{as_f32, nearest, oklab};
use std::collections::HashMap;

pub type Rgb = [u8; 3];

/// A run of colours that cycle together, as a range of Deluxe Paint does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Range {
    pub low: u8,
    pub high: u8,
    /// How fast it turns, as an IFF CRNG chunk counts: 16384 is sixty steps a second.
    pub rate: u16,
    pub reverse: bool,
    pub active: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    pub colours: Vec<Rgb>,
    /// Bits a machine keeps of each of red, green and blue (4 for the Amiga's chips, 8 for AGA).
    pub depth: u8,
    pub locked: Vec<bool>,
    /// The colours that can be chosen from, for the machines with a fixed list to pick from (the CPC's 27); empty
    /// when any colour of the depth will do.
    pub pool: Vec<Rgb>,
    /// Extra Halfbrite: the colours after the first half are the first half at half brightness.
    pub half_bright: bool,
    /// The index that shows nothing, for sprites (the Next's $E3, the arcade's transparent colour).
    pub transparent: Option<u8>,
    pub ranges: Vec<Range>,
}

/// A colour as a machine with `depth` bits for each level keeps it, spread back over 0 to 255.
pub fn snap(depth: u8, c: Rgb) -> Rgb {
    if depth >= 8 || depth == 0 {
        return c;
    }
    let max = (1u32 << depth) - 1;
    c.map(|v| {
        let q = (u32::from(v) * max + 127) / 255;
        ((q * 255 + max / 2) / max) as u8
    })
}

/// The colour at half brightness, as Extra Halfbrite shows it.
pub fn half(c: Rgb) -> Rgb {
    c.map(|v| v >> 1)
}

impl Palette {
    pub fn new(colours: Vec<Rgb>, depth: u8) -> Palette {
        let n = colours.len();
        let colours = colours.into_iter().map(|c| snap(depth, c)).collect();
        Palette { colours, depth, locked: vec![false; n], pool: Vec::new(), half_bright: false, transparent: None, ranges: Vec::new() }
    }

    /// A palette the machine fixes: every colour locked.
    pub fn fixed(colours: Vec<Rgb>) -> Palette {
        let n = colours.len();
        Palette { colours, depth: 8, locked: vec![true; n], pool: Vec::new(), half_bright: false, transparent: None, ranges: Vec::new() }
    }

    /// Extra Halfbrite: `base` free colours, then the same again at half brightness, which can't be changed.
    pub fn extra_halfbrite(base: Vec<Rgb>, depth: u8) -> Palette {
        let mut p = Palette::new(base, depth);
        p.half_bright = true;
        let n = p.colours.len();
        p.colours.extend(p.colours.clone().into_iter().map(half));
        p.locked.extend(std::iter::repeat_n(true, n));
        p
    }

    pub fn len(&self) -> usize {
        self.colours.len()
    }

    pub fn is_empty(&self) -> bool {
        self.colours.is_empty()
    }

    /// The colour at an index, black beyond the palette.
    pub fn get(&self, index: u8) -> Rgb {
        self.colours.get(usize::from(index)).copied().unwrap_or([0, 0, 0])
    }

    pub fn is_locked(&self, index: u8) -> bool {
        self.locked.get(usize::from(index)).copied().unwrap_or(true)
    }

    fn refresh_half(&mut self) {
        if self.half_bright {
            let base = self.colours.len() / 2;
            for i in 0..base {
                self.colours[base + i] = half(self.colours[i]);
            }
        }
    }

    /// What the machine would keep of a colour: the nearest of the pool, or the depth's levels.
    pub fn snapped(&self, c: Rgb) -> Rgb {
        if self.pool.is_empty() {
            return snap(self.depth, c);
        }
        let labs: Vec<[f32; 3]> = self.pool.iter().map(|&p| oklab(as_f32(p))).collect();
        self.pool[nearest(&labs, oklab(as_f32(c))).0]
    }

    /// Changes a colour, as the machine would keep it. Refused (false) when it's locked or off the end.
    pub fn set(&mut self, index: u8, c: Rgb) -> bool {
        let i = usize::from(index);
        if i >= self.colours.len() || self.locked[i] {
            return false;
        }
        self.colours[i] = self.snapped(c);
        self.refresh_half();
        true
    }

    /// The colours between `a` and `b` (not including them) made a smooth run from one to the other, in red, green
    /// and blue. Locked colours are left. Returns how many changed.
    pub fn spread(&mut self, a: u8, b: u8) -> usize {
        let (lo, hi) = (a.min(b), a.max(b));
        if usize::from(hi) >= self.colours.len() {
            return 0;
        }
        let (from, to) = (self.get(if a <= b { a } else { b }), self.get(if a <= b { b } else { a }));
        let span = f32::from(hi - lo);
        let mut changed = 0;
        for i in lo.saturating_add(1)..hi {
            let t = f32::from(i - lo) / span;
            let mix = |k: usize| (f32::from(from[k]) + (f32::from(to[k]) - f32::from(from[k])) * t).round() as u8;
            if self.set(i, [mix(0), mix(1), mix(2)]) {
                changed += 1;
            }
        }
        changed
    }

    /// Colour `from` copied over `to`.
    pub fn copy(&mut self, from: u8, to: u8) -> bool {
        let c = self.get(from);
        self.set(to, c)
    }

    /// The run `first` to `last` copied so that it starts at `to`; what runs off the end or is locked is left.
    pub fn copy_run(&mut self, first: u8, last: u8, to: u8) {
        let run: Vec<Rgb> = (first.min(last)..=first.max(last)).map(|i| self.get(i)).collect();
        for (k, c) in run.into_iter().enumerate() {
            if let Ok(at) = u8::try_from(usize::from(to) + k) {
                self.set(at, c);
            }
        }
    }

    /// Two colours swapped. Refused when either is locked.
    pub fn exchange(&mut self, a: u8, b: u8) -> bool {
        let (ca, cb) = (self.get(a), self.get(b));
        if usize::from(a.max(b)) >= self.colours.len() || self.is_locked(a) || self.is_locked(b) {
            return false;
        }
        self.colours[usize::from(a)] = cb;
        self.colours[usize::from(b)] = ca;
        self.refresh_half();
        true
    }

    /// The index of the colour nearest `c` (in Oklab, as the picture converters judge it). The first of equals.
    pub fn nearest(&self, c: Rgb) -> u8 {
        Matcher::new(self).index(c)
    }

    /// The nearest to `c` among the listed indexes. `among` must not be empty.
    pub fn nearest_of(&self, c: Rgb, among: &[u8]) -> u8 {
        let labs: Vec<[f32; 3]> = among.iter().map(|&i| oklab(as_f32(self.get(i)))).collect();
        among[nearest(&labs, oklab(as_f32(c))).0]
    }

    pub fn add_range(&mut self, low: u8, high: u8, rate: u16) {
        self.ranges.push(Range { low: low.min(high), high: low.max(high), rate, reverse: false, active: true });
    }

    /// Turns a range one step, so each colour moves to the next place (and the last comes round to the first).
    /// Colours that are locked stay where they are, but the run is turned as if they didn't.
    pub fn cycle(&mut self, range: usize, forward: bool) {
        let Some(r) = self.ranges.get(range).cloned() else { return };
        let (lo, hi) = (usize::from(r.low), usize::from(r.high));
        if hi >= self.colours.len() || lo >= hi {
            return;
        }
        let free: Vec<usize> = (lo..=hi).filter(|&i| !self.locked[i]).collect();
        let mut run: Vec<Rgb> = free.iter().map(|&i| self.colours[i]).collect();
        if forward {
            run.rotate_right(1);
        } else {
            run.rotate_left(1);
        }
        for (&i, c) in free.iter().zip(run) {
            self.colours[i] = c;
        }
        self.refresh_half();
    }
}

/// Finds nearest colours quickly, many times over: the Oklab of each palette entry once, and every answer kept.
pub struct Matcher {
    labs: Vec<[f32; 3]>,
    seen: HashMap<Rgb, u8>,
}

impl Matcher {
    pub fn new(palette: &Palette) -> Matcher {
        Matcher { labs: palette.colours.iter().map(|&c| oklab(as_f32(c))).collect(), seen: HashMap::new() }
    }

    pub fn index(&mut self, c: Rgb) -> u8 {
        if let Some(&i) = self.seen.get(&c) {
            return i;
        }
        let i = nearest(&self.labs, oklab(as_f32(c))).0 as u8;
        self.seen.insert(c, i);
        i
    }
}

/// A starting palette of `n` colours (at least 2) for a picture with no palette of its own: black, a run of hues
/// with the lighter ones between the darker, and white. A stand-in until Paint has a default of its own.
pub fn starting_colours(n: usize) -> Vec<Rgb> {
    let n = n.max(2);
    let mut out = vec![[0, 0, 0]];
    let middle = n.saturating_sub(2);
    for i in 0..middle {
        let hue = (i as f32 / middle as f32) * 360.0;
        let value = if i % 2 == 0 { 0.95 } else { 0.6 };
        out.push(hsv(hue, 0.8, value));
    }
    out.push([255, 255, 255]);
    out.truncate(n);
    out
}

fn hsv(h: f32, s: f32, v: f32) -> Rgb {
    let k = |n: f32| {
        let x = (n + h / 60.0) % 6.0;
        v - v * s * x.min(4.0 - x).clamp(0.0, 1.0)
    };
    [k(5.0), k(3.0), k(1.0)].map(|c| (c * 255.0).round() as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn depth_snaps_to_the_machines_levels() {
        assert_eq!(snap(4, [128, 0, 255]), [136, 0, 255]);
        assert_eq!(snap(4, [17, 34, 51]), [17, 34, 51]);
        assert_eq!(snap(3, [255, 0, 100]), [255, 0, 109]);
        assert_eq!(snap(8, [1, 2, 3]), [1, 2, 3]);
    }

    #[test]
    fn spread_runs_evenly_between_the_ends() {
        let mut p = Palette::new(vec![[0, 0, 0]; 5], 8);
        p.colours[4] = [255, 255, 255];
        assert_eq!(p.spread(0, 4), 3);
        let greys: Vec<u8> = p.colours.iter().map(|c| c[0]).collect();
        assert_eq!(greys, vec![0, 64, 128, 191, 255]);
        // Backwards is the same run.
        let mut q = Palette::new(vec![[0, 0, 0]; 5], 8);
        q.colours[4] = [255, 255, 255];
        q.spread(4, 0);
        assert_eq!(p.colours, q.colours);
    }

    #[test]
    fn spread_keeps_to_the_depth_and_leaves_locked_colours() {
        let mut p = Palette::new(vec![[0, 0, 0]; 4], 4);
        p.colours[3] = [255, 255, 255];
        p.locked[2] = true;
        p.colours[2] = [9, 9, 9];
        assert_eq!(p.spread(0, 3), 1);
        assert_eq!(p.colours[1], [85, 85, 85]);
        assert_eq!(p.colours[2], [9, 9, 9]);
    }

    #[test]
    fn copy_and_exchange_obey_locks() {
        let mut p = Palette::new(vec![[255, 0, 0], [0, 255, 0], [0, 0, 255]], 8);
        assert!(p.copy(0, 1));
        assert_eq!(p.colours[1], [255, 0, 0]);
        p.locked[2] = true;
        assert!(!p.copy(0, 2));
        assert!(!p.exchange(0, 2));
        assert!(p.exchange(0, 1));
        let mut q = Palette::new(vec![[1, 1, 1], [2, 2, 2], [3, 3, 3], [0, 0, 0]], 8);
        q.copy_run(0, 1, 2);
        assert_eq!(q.colours, vec![[1, 1, 1], [2, 2, 2], [1, 1, 1], [2, 2, 2]]);
    }

    #[test]
    fn nearest_finds_the_closest_and_the_first_of_equals() {
        let p = Palette::new(vec![[0, 0, 0], [255, 0, 0], [0, 0, 255], [250, 0, 0]], 8);
        assert_eq!(p.nearest([10, 0, 0]), 0);
        assert_eq!(p.nearest([255, 10, 0]), 1);
        assert_eq!(p.nearest([0, 0, 200]), 2);
        assert_eq!(p.nearest_of([255, 0, 0], &[0, 3]), 3);
    }

    #[test]
    fn halfbrite_follows_the_first_half() {
        let mut p = Palette::extra_halfbrite(vec![[200, 100, 50]; 32], 8);
        assert_eq!(p.len(), 64);
        assert_eq!(p.get(32), [100, 50, 25]);
        assert!(!p.set(40, [1, 2, 3]));
        assert!(p.set(0, [100, 100, 100]));
        assert_eq!(p.get(32), [50, 50, 50]);
    }

    #[test]
    fn a_pool_limits_what_can_be_chosen() {
        let mut p = Palette::new(vec![[0, 0, 0]; 2], 8);
        p.pool = vec![[0, 0, 0], [255, 255, 255], [255, 0, 0]];
        assert!(p.set(1, [240, 20, 10]));
        assert_eq!(p.get(1), [255, 0, 0]);
    }

    #[test]
    fn cycling_turns_a_range_round() {
        let mut p = Palette::new(vec![[1, 0, 0], [2, 0, 0], [3, 0, 0], [4, 0, 0]], 8);
        p.add_range(3, 1, 8000);
        p.cycle(0, true);
        let reds: Vec<u8> = p.colours.iter().map(|c| c[0]).collect();
        assert_eq!(reds, vec![1, 4, 2, 3]);
        p.cycle(0, false);
        assert_eq!(p.colours[1], [2, 0, 0]);
    }

    #[test]
    fn starting_colours_have_black_first_and_white_last() {
        for n in [2, 4, 16, 32, 256] {
            let c = starting_colours(n);
            assert_eq!(c.len(), n);
            assert_eq!(c[0], [0, 0, 0]);
            assert_eq!(c[n - 1], [255, 255, 255]);
        }
    }
}
