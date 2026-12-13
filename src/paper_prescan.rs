//! The prescan: which parts of a page look like printed program listings. It's free and local, run on every page
//! of an issue scaled down, so that only pages with something listing-shaped are ever sent to an assistant.
//!
//! A listing is set in a fixed-width font in regular rows. So a small window of the page is listing-shaped when
//! the ink across it repeats at one steady pitch (the characters' width: body text's letters don't) and the ink
//! down it repeats at a steady pitch too (the rows). Neighbouring windows that are listing-shaped make one block;
//! its edges are trimmed to the ink, and a block as wide as several of the machine's rows is cut into its columns.
// The Paper tab, which uses these, is in `paper_host`.
#![cfg_attr(not(test), allow(dead_code))]

use crate::paper_read::{Grey, evened_picture};

/// A listing-shaped part of a page, as fractions of the page: `[left, top, right, bottom]`.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Block {
    pub rect: [f32; 4],
    /// How strongly it looks like a listing, from 0 to 1.
    pub strength: f32,
}

/// The width the page is scaled to for the prescan: a character of a listing 32 to a row in one of three columns is
/// then about six pixels across.
pub const WIDTH: f32 = 700.0;
const TILE: usize = 72;
const STEP: usize = 36;
/// How listing-shaped a window must be, across (the characters' pitch) and down (the rows').
const ACROSS: f32 = 0.22;
const DOWN: f32 = 0.32;
/// How many times stronger the characters' pitch must repeat than a typical period does.
const PEAK: f32 = 3.0;
/// The fewest windows a block is made of.
const MOST_SMALL: usize = 6;

/// How strongly a profile repeats at its best period in `from..to` (in steps), from 0 to 1, with that period and
/// how strongly it repeats at a typical period in the range. A fixed pitch stands out from the rest as a peak;
/// ink scattered at random (or body text) repeats a little at every period and has no peak.
fn repeat(profile: &[f32], from: f32, to: f32, step: f32) -> (f32, f32, f32) {
    let mean = profile.iter().sum::<f32>() / profile.len().max(1) as f32;
    let centred: Vec<f32> = profile.iter().map(|p| p - mean).collect();
    let weight: f32 = centred.iter().map(|c| c.abs()).sum::<f32>() + 1e-6;
    let mut best = (0.0, from);
    let mut period = from;
    let mut all = Vec::new();
    while period <= to {
        let (mut re, mut im) = (0.0f32, 0.0f32);
        for (i, c) in centred.iter().enumerate() {
            let angle = std::f32::consts::TAU * (i as f32 + 0.5) / period;
            re += c * angle.cos();
            im += c * angle.sin();
        }
        let strength = (re * re + im * im).sqrt() / weight;
        all.push(strength);
        if strength > best.0 {
            best = (strength, period);
        }
        period += step;
    }
    all.sort_by(f32::total_cmp);
    (best.0, best.1, all.get(all.len() / 2).copied().unwrap_or(0.0))
}

/// The blocks of a page that look like listings, in reading order: top to bottom, left to right within a row of
/// them. Quick: a page's few hundred windows are each looked at for a moment.
pub fn prescan(page: &Grey) -> Vec<Block> {
    if page.width < 64 || page.height < 64 {
        return Vec::new();
    }
    let factor = (WIDTH / page.width as f32).min(1.0);
    let small = crate::paper_ai::scale(&evened_picture(page), factor);
    let (width, height) = (small.width as usize, small.height as usize);
    let on: Vec<bool> = small.pixels.iter().map(|&p| p < 140).collect();
    if width < TILE || height < TILE {
        return Vec::new();
    }
    // Which windows look like listings.
    let (across_n, down_n) = ((width - TILE) / STEP + 1, (height - TILE) / STEP + 1);
    let mut marks = vec![0.0f32; across_n * down_n];
    for ty in 0..down_n {
        for tx in 0..across_n {
            let (x0, y0) = (tx * STEP, ty * STEP);
            let mut across = vec![0.0f32; TILE];
            let mut down = vec![0.0f32; TILE];
            let mut count = 0.0;
            for y in 0..TILE {
                for x in 0..TILE {
                    if on[(y0 + y) * width + x0 + x] {
                        across[x] += 1.0;
                        down[y] += 1.0;
                        count += 1.0;
                    }
                }
            }
            let density = count / (TILE * TILE) as f32;
            if !(0.04..=0.5).contains(&density) {
                continue;
            }
            let (a, _, typical) = repeat(&across, 4.0, 10.0, 0.1);
            let (d, _, _) = repeat(&down, 6.0, 16.0, 0.2);
            if a >= ACROSS && d >= DOWN && a >= PEAK * typical {
                marks[ty * across_n + tx] = ((a / ACROSS).min(2.0) * (d / DOWN).min(2.0) / 4.0).clamp(0.0, 1.0);
            }
        }
    }
    // Neighbouring windows make a block.
    let mut seen = vec![false; marks.len()];
    let mut blocks = Vec::new();
    for start in 0..marks.len() {
        if marks[start] == 0.0 || seen[start] {
            continue;
        }
        let mut stack = vec![start];
        seen[start] = true;
        let mut members = Vec::new();
        while let Some(i) = stack.pop() {
            members.push(i);
            let (x, y) = ((i % across_n) as i64, (i / across_n) as i64);
            for dy in -1..=1i64 {
                for dx in -1..=1i64 {
                    let (nx, ny) = (x + dx, y + dy);
                    if nx < 0 || ny < 0 || nx >= across_n as i64 || ny >= down_n as i64 {
                        continue;
                    }
                    let n = ny as usize * across_n + nx as usize;
                    if marks[n] > 0.0 && !seen[n] {
                        seen[n] = true;
                        stack.push(n);
                    }
                }
            }
        }
        if members.len() < MOST_SMALL {
            continue;
        }
        let left = members.iter().map(|i| (i % across_n) * STEP).min().unwrap_or(0);
        let right = members.iter().map(|i| (i % across_n) * STEP + TILE).max().unwrap_or(0);
        let top = members.iter().map(|i| (i / across_n) * STEP).min().unwrap_or(0);
        let bottom = members.iter().map(|i| (i / across_n) * STEP + TILE).max().unwrap_or(0);
        let strength = members.iter().map(|&i| marks[i]).sum::<f32>() / members.len() as f32;
        if let Some(rect) = trim(&on, width, [left, top, right.min(width), bottom.min(height)]) {
            for rect in columns_of(&on, width, rect) {
                blocks.push(Block { rect: [rect[0] as f32 / width as f32, rect[1] as f32 / height as f32, rect[2] as f32 / width as f32, rect[3] as f32 / height as f32], strength });
            }
        }
    }
    // A row of blocks is those whose tops are within a twentieth of the page of each other.
    blocks.sort_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
    let mut ordered: Vec<Block> = Vec::new();
    let mut row: Vec<Block> = Vec::new();
    for block in blocks {
        if row.first().is_some_and(|first| block.rect[1] - first.rect[1] > 0.05) {
            row.sort_by(|a, b| a.rect[0].total_cmp(&b.rect[0]));
            ordered.append(&mut row);
        }
        row.push(block);
    }
    row.sort_by(|a, b| a.rect[0].total_cmp(&b.rect[0]));
    ordered.append(&mut row);
    ordered
}

/// A block's edges moved in to the ink: past the edges that have almost none (a window reaches past the text).
fn trim(on: &[bool], width: usize, rect: [usize; 4]) -> Option<[usize; 4]> {
    let [left, top, right, bottom] = rect;
    let across: Vec<usize> = (left..right).map(|x| (top..bottom).filter(|&y| on[y * width + x]).count()).collect();
    let down: Vec<usize> = (top..bottom).map(|y| (left..right).filter(|&x| on[y * width + x]).count()).collect();
    let (min_across, min_down) = (2, 2);
    let first = across.iter().position(|&c| c >= min_across)?;
    let last = across.iter().rposition(|&c| c >= min_across)?;
    let first_row = down.iter().position(|&c| c >= min_down)?;
    let last_row = down.iter().rposition(|&c| c >= min_down)?;
    ((last > first + 16) && (last_row > first_row + 16)).then_some([left + first, top + first_row, left + last + 1, top + last_row + 1])
}

/// A block as wide as two, three or four listing columns (at 32 characters a row) cut into them. A block that isn't
/// near a whole number of them stays whole.
fn columns_of(on: &[bool], width: usize, rect: [usize; 4]) -> Vec<[usize; 4]> {
    let [left, top, right, bottom] = rect;
    let across: Vec<f32> = (left..right).map(|x| (top..bottom).filter(|&y| on[y * (width) + x]).count() as f32).collect();
    let (_, pitch, _) = repeat(&across, 4.0, 10.0, 0.05);
    let each = 32.0 * pitch;
    let count = (right - left) as f32 / each;
    let k = count.round();
    if (2.0..=4.0).contains(&k) && (count - k).abs() < 0.2 {
        let k = k as usize;
        return (0..k).map(|c| [left + (right - left) * c / k, top, left + (right - left) * (c + 1) / k, bottom]).collect();
    }
    vec![rect]
}

#[cfg(test)]
#[path = "paper_prescan_tests.rs"]
pub(crate) mod tests;
