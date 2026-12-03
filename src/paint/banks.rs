//! Palette banks: the consoles and later arcade boards keep several small palettes, and each tile (cell) of the
//! picture takes all its colours from one of them. Bank `b` of a rule with banks `(count, size)` is palette entries
//! `b * size .. b * size + size`. Where the rule has a background, the first entry of every bank is its see-through
//! place: a tile's pixel there shows the backdrop (the picture's background colour), which every tile may have, so
//! the NES's four background palettes share one backdrop and the Mega Drive's see-through pixels show the backdrop
//! too. Without a background (the Game Boy Color, the Master System) every entry of a bank is a colour of its own.
//!
//! Here are the rule itself (which bank a cell is in, and how a cell that has strayed is put back into one) and the
//! conversion of a picture to banks: palettes found from the picture's tiles, each tile given the bank that serves it
//! best, and dithered within it.

use super::format::{CellRule, Clash};
use super::palette::{Palette, Rgb};
use crate::quantise::{self, Dither};

/// The bank a palette index belongs to, if it is in one.
pub fn bank_of(rule: &CellRule, c: u8) -> Option<usize> {
    let (count, size) = rule.banks?;
    let b = usize::from(c) / size.max(1);
    (b < count).then_some(b)
}

/// Whether the index is a bank's see-through place (its first entry, where the rule has a background).
pub fn is_see_through(rule: &CellRule, c: u8) -> bool {
    rule.background && bank_of(rule, c).is_some() && rule.banks.is_some_and(|(_, size)| usize::from(c) % size == 0)
}

/// The indexes a cell in bank `bank` may hold: the bank's colours (after its see-through place, with a background)
/// and the backdrop.
pub fn allowed(rule: &CellRule, bank: usize, backdrop: Option<u8>) -> Vec<u8> {
    let Some((count, size)) = rule.banks else { return Vec::new() };
    let bank = bank.min(count.saturating_sub(1));
    let first = if rule.background { 1 } else { 0 };
    let mut out: Vec<u8> = (bank * size + first..bank * size + size).filter(|&i| i < 256).map(|i| i as u8).collect();
    if let Some(b) = backdrop
        && !out.contains(&b)
    {
        out.insert(0, b);
    }
    out
}

/// How many of the pixels are in each bank: the backdrop and the see-through places don't count for any.
pub fn votes(rule: &CellRule, backdrop: Option<u8>, pixels: &[u8]) -> Vec<usize> {
    let count = rule.banks.map_or(0, |(n, _)| n);
    let mut v = vec![0; count];
    for &p in pixels {
        if backdrop == Some(p) || is_see_through(rule, p) {
            continue;
        }
        if let Some(b) = bank_of(rule, p) {
            v[b] += 1;
        }
    }
    v
}

/// The bank holding most of a cell's pixels (the first, if two hold as many), or none for a cell of only the backdrop.
pub fn cell_bank(rule: &CellRule, backdrop: Option<u8>, pixels: &[u8]) -> Option<usize> {
    most(&votes(rule, backdrop, pixels), None)
}

/// The place of the largest count, if any is more than nought; a tie goes to `prefer` if it is one of them.
fn most(votes: &[usize], prefer: Option<usize>) -> Option<usize> {
    let top = *votes.iter().max()?;
    if top == 0 {
        return None;
    }
    if let Some(p) = prefer.filter(|&p| votes.get(p) == Some(&top)) {
        return Some(p);
    }
    votes.iter().position(|&v| v == top)
}

/// Whether every pixel of the cell is one a single bank allows.
pub fn valid(rule: &CellRule, backdrop: Option<u8>, cell: &[u8]) -> bool {
    let Some((count, _)) = rule.banks else { return true };
    (0..count).any(|b| {
        let ok = allowed(rule, b, backdrop);
        cell.iter().all(|p| ok.contains(p))
    })
}

/// A cell's pixels put into one bank: `before` is how it was, `after` how the stroke left it. Recolour lets the
/// stroke's bank win (the bank most of the changed pixels are in); Lock and Nearest keep the bank the cell had. Then
/// Lock puts back a changed pixel the bank can't hold, and everything else the bank can't hold becomes its nearest
/// colour in the bank (a see-through place of another bank becomes the backdrop).
pub fn fix(rule: &CellRule, clash: Clash, palette: &Palette, backdrop: Option<u8>, before: &[u8], after: &[u8]) -> Vec<u8> {
    if valid(rule, backdrop, after) {
        return after.to_vec();
    }
    let had = cell_bank(rule, backdrop, before);
    let bank = match clash {
        Clash::Recolour => {
            let changed: Vec<u8> = (0..after.len()).filter(|&i| after[i] != before[i]).map(|i| after[i]).collect();
            most(&votes(rule, backdrop, &changed), had).or(had)
        }
        Clash::Lock | Clash::Nearest => had,
    }
    .or_else(|| cell_bank(rule, backdrop, after))
    .unwrap_or(0);
    let ok = allowed(rule, bank, backdrop);
    let mut out = after.to_vec();
    for i in 0..out.len() {
        let p = after[i];
        if ok.contains(&p) {
            continue;
        }
        out[i] = if let (true, Some(b)) = (is_see_through(rule, p), backdrop) {
            b
        } else if clash == Clash::Lock && p != before[i] && ok.contains(&before[i]) {
            before[i]
        } else {
            palette.nearest_of(palette.get(p), &ok)
        };
    }
    out
}

/// The palette's places in rows, one to a bank, and any places after the banks as a row of their own: how the
/// palette is shown for a machine with banks.
pub fn sections(count: usize, size: usize, len: usize) -> Vec<Vec<u8>> {
    let size = size.max(1);
    let mut out: Vec<Vec<u8>> = (0..count).map(|b| (b * size..(b * size + size).min(len)).map(|i| i as u8).collect()).filter(|v: &Vec<u8>| !v.is_empty()).collect();
    if count * size < len {
        out.push((count * size..len).map(|i| i as u8).collect());
    }
    out
}

/// A picture made into banks: the palette found for it and each pixel's index.
pub struct Banked {
    pub palette: Palette,
    pub indices: Vec<u8>,
}

/// Converts a picture (`pixels`, `w` by `h`) to a rule with banks. Each bank's colours are found from a group of the
/// picture's tiles (the tiles first grouped by their colour, k-means), each tile then goes to the bank that serves
/// it best, and the banks are found again from their tiles, a few times over. Last, each tile is dithered within its
/// bank's colours. `keep` marks the palette entries that mustn't change (locked, or wanted elsewhere); the backdrop
/// is kept too, and with a background every bank's see-through place is given the backdrop's colour.
pub fn convert(pixels: &[[f32; 3]], (w, h): (usize, usize), rule: &CellRule, palette: &Palette, backdrop: u8, keep: &[bool], dither: Dither, strength: f32) -> Banked {
    let Some((count, size)) = rule.banks else {
        return Banked { palette: palette.clone(), indices: quantise::choose(pixels, w, h, &palette.colours, dither, strength) };
    };
    let count = count.min(palette.len() / size.max(1)).max(1);
    let backdrop_of = rule.background.then_some(backdrop);
    let kept = |i: usize| keep.get(i).copied().unwrap_or(false) || palette.is_locked(i as u8) || (rule.background && i == usize::from(backdrop));
    let snap = |c: [f32; 3]| palette.snapped(c.map(|v| v.round().clamp(0.0, 255.0) as u8));
    let labs: Vec<[f32; 3]> = pixels.iter().map(|p| quantise::oklab(p.map(|v| v.clamp(0.0, 255.0)))).collect();
    // The tiles, each as the places of its pixels.
    let (cw, ch) = (rule.width.max(1), rule.height.max(1));
    let mut tiles: Vec<Vec<usize>> = Vec::new();
    for ty in (0..h).step_by(ch) {
        for tx in (0..w).step_by(cw) {
            tiles.push((ty..(ty + ch).min(h)).flat_map(|y| (tx..(tx + cw).min(w)).map(move |x| y * w + x)).collect());
        }
    }
    let mean = |t: &[usize]| {
        let mut m = [0.0f32; 3];
        for &i in t {
            for k in 0..3 {
                m[k] += labs[i][k] / t.len() as f32;
            }
        }
        m
    };
    let means: Vec<[f32; 3]> = tiles.iter().map(|t| mean(t)).collect();
    let mut group = first_groups(&means, count);
    // Each bank's colours, as palette entries would hold them, starting from the palette's own.
    let mut colours: Vec<Vec<Rgb>> = (0..count).map(|b| (0..size).map(|k| palette.get((b * size + k) as u8)).collect()).collect();
    let pool_ok = !palette.pool.is_empty() && palette.pool.len() <= 64;
    for _round in 0..4 {
        for (b, bank) in colours.iter_mut().enumerate() {
            let chosen: Vec<[f32; 3]> = tiles.iter().zip(&group).filter(|(_, g)| **g == b).flat_map(|(t, _)| t.iter().map(|&i| pixels[i])).collect();
            if chosen.is_empty() {
                continue;
            }
            let slots: Vec<Option<Rgb>> = (0..size)
                .map(|k| {
                    let i = b * size + k;
                    if rule.background && k == 0 {
                        Some(palette.get(backdrop))
                    } else {
                        kept(i).then(|| palette.get(i as u8))
                    }
                })
                .collect();
            let mut found = quantise::find_palette(&chosen, &slots, &snap, None);
            if pool_ok {
                let free: Vec<usize> = (0..size).filter(|&k| slots[k].is_none()).collect();
                quantise::choose_from_pool(&chosen, &mut found, &free, &palette.pool);
            }
            *bank = found;
        }
        // Each tile to the bank that shows it best: the least distance from its pixels to their nearest colours.
        let bank_labs: Vec<Vec<[f32; 3]>> = colours
            .iter()
            .map(|c| allowed_places(rule, size).map(|k| quantise::oklab(quantise::as_f32(c[k]))).chain(backdrop_of.map(|i| quantise::oklab(quantise::as_f32(palette.get(i))))).collect())
            .collect();
        let mut moved = false;
        for (t, g) in tiles.iter().zip(group.iter_mut()) {
            let cost = |b: usize| t.iter().map(|&i| quantise::nearest(&bank_labs[b], labs[i]).1).sum::<f32>();
            let best = (0..count).min_by(|&a, &b| cost(a).total_cmp(&cost(b))).unwrap_or(0);
            moved |= best != *g;
            *g = best;
        }
        if !moved {
            break;
        }
    }
    let mut out = palette.clone();
    for (b, bank) in colours.iter().enumerate() {
        for (k, &c) in bank.iter().enumerate() {
            let i = b * size + k;
            if i == usize::from(backdrop) && rule.background {
                continue;
            }
            if rule.background && k == 0 {
                out.set(i as u8, palette.get(backdrop));
            } else if !kept(i) {
                out.set(i as u8, c);
            }
        }
    }
    // Each tile dithered within its bank.
    let mut indices = vec![backdrop; w * h];
    for (t, &b) in tiles.iter().zip(&group) {
        let Some(&first) = t.first() else { continue };
        let (x0, y0) = (first % w, first / w);
        let (tw, th) = ((x0 + cw).min(w) - x0, (y0 + ch).min(h) - y0);
        let places = allowed(rule, b, backdrop_of);
        let shades: Vec<Rgb> = places.iter().map(|&i| out.get(i)).collect();
        let block: Vec<[f32; 3]> = t.iter().map(|&i| pixels[i]).collect();
        let chosen = quantise::choose(&block, tw, th, &shades, dither, strength);
        for (&i, &c) in t.iter().zip(&chosen) {
            indices[i] = places[usize::from(c)];
        }
    }
    Banked { palette: out, indices }
}

/// The places in a bank a tile can show (after the see-through place, with a background).
fn allowed_places(rule: &CellRule, size: usize) -> std::ops::Range<usize> {
    if rule.background { 1..size } else { 0..size }
}

/// The tiles shared out among `count` groups by their average colour: k-means, started from tiles far apart.
fn first_groups(means: &[[f32; 3]], count: usize) -> Vec<usize> {
    if means.is_empty() {
        return Vec::new();
    }
    // The first centre is the tile nearest the picture's average; each next one the tile farthest from those taken.
    let n = means.len() as f32;
    let average = means.iter().fold([0.0f32; 3], |a, m| [a[0] + m[0] / n, a[1] + m[1] / n, a[2] + m[2] / n]);
    let mut centres = vec![means[quantise::nearest(means, average).0]];
    while centres.len() < count {
        let far = (0..means.len()).max_by(|&a, &b| quantise::nearest(&centres, means[a]).1.total_cmp(&quantise::nearest(&centres, means[b]).1)).unwrap_or(0);
        if quantise::nearest(&centres, means[far]).1 <= 0.0 {
            break;
        }
        centres.push(means[far]);
    }
    let mut group = vec![0; means.len()];
    for _ in 0..12 {
        for (g, m) in group.iter_mut().zip(means) {
            *g = quantise::nearest(&centres, *m).0;
        }
        let mut sums = vec![([0.0f32; 3], 0usize); centres.len()];
        for (&g, m) in group.iter().zip(means) {
            for k in 0..3 {
                sums[g].0[k] += m[k];
            }
            sums[g].1 += 1;
        }
        for (c, (s, k)) in centres.iter_mut().zip(sums) {
            if k > 0 {
                *c = s.map(|v| v / k as f32);
            }
        }
    }
    group
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paint::format::{Format, Kind, enforce, preset};
    use crate::paint::page::Rect;

    /// A picture of the preset's size, all `start`, with `paint` set by a stroke; what `enforce` makes of it.
    fn stroke(id: &str, clash: Clash, start: &[((usize, usize), u8)], paint: &[((usize, usize), u8)]) -> (Format, Vec<u8>) {
        let f = preset(id).unwrap();
        let p = f.new_palette();
        let mut before = vec![0u8; f.width * f.height];
        for &((x, y), c) in start {
            before[y * f.width + x] = c;
        }
        let mut after = before.clone();
        for &((x, y), c) in paint {
            after[y * f.width + x] = c;
        }
        enforce(&f.cells.unwrap(), clash, &p, 0, (f.width, f.height), &before, &mut after, Rect::new(0, 0, f.width as i32, f.height as i32));
        (f, after)
    }

    /// The colours of the cell at (cx, cy).
    fn cell(f: &Format, pixels: &[u8], cx: usize, cy: usize) -> Vec<u8> {
        let r = f.cells.unwrap();
        let mut v: Vec<u8> = (cy * r.height..(cy + 1) * r.height).flat_map(|y| (cx * r.width..(cx + 1) * r.width).map(move |x| (x, y))).map(|(x, y)| pixels[y * f.width + x]).collect();
        v.sort_unstable();
        v.dedup();
        v
    }

    fn row(y: usize, xs: std::ops::Range<usize>, c: u8) -> Vec<((usize, usize), u8)> {
        xs.map(|x| ((x, y), c)).collect()
    }

    #[test]
    fn a_tile_with_colours_from_two_banks_is_put_into_one() {
        // A Mega Drive tile in bank 0 (colours 1 and 2), and a stroke of 33 (bank 2): Recolour lets the stroke's bank win.
        let start = [row(0, 0..8, 1), row(1, 0..8, 2)].concat();
        let (f, out) = stroke("mega-drive-320", Clash::Recolour, &start, &row(4, 0..3, 33));
        let colours = cell(&f, &out, 0, 0);
        assert!(colours.iter().all(|&c| c == 0 || bank_of(&f.cells.unwrap(), c) == Some(2)), "{colours:?}");
        assert_eq!(out[4 * 320], 33);
        // Converting (everything changed at once), the bank most of the pixels are in wins.
        let paint = [row(0, 0..8, 1), row(1, 0..8, 2), row(2, 0..3, 17)].concat();
        let (f, out) = stroke("mega-drive-320", Clash::Recolour, &[], &paint);
        let colours = cell(&f, &out, 0, 0);
        assert!(colours.iter().all(|&c| c < 16), "{colours:?}");
        // The tile beside it is left alone.
        assert_eq!(cell(&f, &out, 1, 0), vec![0]);
    }

    #[test]
    fn lock_keeps_the_bank_and_nearest_paints_within_it() {
        let start = [row(0, 0..8, 17), row(1, 0..8, 18)].concat();
        let (f, out) = stroke("mega-drive-320", Clash::Lock, &start, &row(4, 0..3, 33));
        assert_eq!(&out[4 * 320..4 * 320 + 3], &[0, 0, 0], "the stroke's pixels are put back");
        assert_eq!(out[0], 17);
        let (_, out) = stroke("mega-drive-320", Clash::Nearest, &start, &row(4, 0..3, 33));
        let rule = f.cells.unwrap();
        assert!(out[4 * 320..4 * 320 + 3].iter().all(|&c| c == 0 || bank_of(&rule, c) == Some(1)), "{:?}", &out[4 * 320..4 * 320 + 3]);
        // With room in the bank, Lock lets a colour of the bank in.
        let (_, out) = stroke("mega-drive-320", Clash::Lock, &start, &row(4, 0..3, 20));
        assert_eq!(out[4 * 320], 20);
    }

    #[test]
    fn the_nes_shares_its_backdrop_across_the_banks() {
        let f = preset("nes").unwrap();
        let rule = f.cells.unwrap();
        assert_eq!((rule.width, rule.height, rule.max, rule.banks, rule.background), (16, 16, 3, Some((4, 4)), true));
        assert!(!rule.keeps_bits(), "banks aren't kept as INK and PAPER");
        // Bank 2 is 9, 10 and 11, and the backdrop (0) in any cell.
        assert_eq!(allowed(&rule, 2, Some(0)), vec![0, 9, 10, 11]);
        assert!(valid(&rule, Some(0), &[0, 9, 10, 11]));
        // A bank's own first place (8), or another's (4), shows the backdrop: it becomes 0, and the cell stays in bank 2.
        let start = [row(0, 0..16, 9), row(1, 0..16, 10)].concat();
        let (f, out) = stroke("nes", Clash::Recolour, &start, &[((0, 5), 8), ((1, 5), 4)]);
        assert_eq!((out[5 * 256], out[5 * 256 + 1]), (0, 0));
        assert_eq!(cell(&f, &out, 0, 0), vec![0, 9, 10]);
        // Its colours come from the 2C02's 64.
        assert_eq!((f.width, f.height, f.colours(), f.pool.len()), (256, 240, 16, 64));
        let mut distinct = f.pool.clone();
        distinct.sort_unstable();
        distinct.dedup();
        assert_eq!(distinct.len(), 55, "the library's set: 54 and a second white");
        assert!(f.new_palette().colours.iter().all(|c| f.pool.contains(c)));
        let sprites = preset("nes-sprites").unwrap();
        let r = sprites.cells.unwrap();
        assert_eq!((r.width, r.banks, sprites.transparent, sprites.size_fixed), (8, Some((4, 4)), Some(0), false));
    }

    #[test]
    fn the_game_boy_colours_first_place_is_a_colour_of_its_own() {
        let f = preset("gbc").unwrap();
        let rule = f.cells.unwrap();
        assert_eq!((rule.max, rule.banks, rule.background), (4, Some((8, 4)), false));
        assert_eq!(allowed(&rule, 1, None), vec![4, 5, 6, 7]);
        // A tile of 4 and 5 (bank 1) is legal: 4 is bank 1's own, not see-through.
        let full: Vec<((usize, usize), u8)> = (0..8).flat_map(|y| row(y, 0..8, if y < 4 { 4 } else { 5 })).collect();
        let (f, out) = stroke("gbc", Clash::Recolour, &full, &row(6, 0..8, 4));
        assert_eq!(cell(&f, &out, 0, 0), vec![4, 5]);
        assert_eq!(out[6 * 160], 4);
        // Colour 0 is bank 0's: in a bank-1 tile (Nearest) it becomes one of 4 to 7.
        let (f, out) = stroke("gbc", Clash::Nearest, &full, &[((0, 0), 0), ((1, 0), 0)]);
        assert!(cell(&f, &out, 0, 0).iter().all(|c| (4..8).contains(c)), "{:?}", cell(&f, &out, 0, 0));
    }

    #[test]
    fn arcade_sixteen_colour_tiles_are_held_to_one_bank() {
        let f = preset("arcade-16-320x224").unwrap();
        assert_eq!(f.cells.unwrap().banks, Some((16, 16)));
        // Colours of bank 1 (17 to 20) mostly, and two of bank 3: one bank is left.
        let paint = [row(0, 0..16, 17), row(1, 0..16, 18), row(2, 0..16, 20), row(3, 0..2, 49)].concat();
        let (f, out) = stroke("arcade-16-320x224", Clash::Recolour, &[], &paint);
        let colours: Vec<u8> = cell(&f, &out, 0, 0).into_iter().filter(|&c| c != 0).collect();
        assert!(colours.iter().all(|&c| (17..32).contains(&c)), "{colours:?}");
    }

    #[test]
    fn each_console_preset_has_its_size_colours_and_banks() {
        let check = |id: &str, size: (usize, usize), colours: usize, depth: u8, banks: Option<(usize, usize)>, see_through: bool| {
            let f = preset(id).unwrap_or_else(|| panic!("{id}"));
            assert_eq!((f.width, f.height, f.colours(), f.depth, f.kind), (size.0, size.1, colours, depth, Kind::Indexed), "{id}");
            assert_eq!(f.cells.and_then(|r| r.banks), banks, "{id}");
            if let Some(r) = f.cells {
                assert_eq!(r.background, see_through, "{id}");
                assert_eq!(r.max, r.banks.unwrap().1 - usize::from(see_through), "{id}");
                assert!(!r.keeps_bits(), "{id}");
            }
            assert_eq!(f.new_palette().len(), colours, "{id}");
        };
        check("nes", (256, 240), 16, 8, Some((4, 4)), true);
        check("gb", (160, 144), 4, 8, None, false);
        check("gbc", (160, 144), 32, 5, Some((8, 4)), false);
        check("gbc-sprites", (128, 128), 32, 5, Some((8, 4)), true);
        check("sms", (256, 192), 32, 2, Some((2, 16)), false);
        check("game-gear", (160, 144), 32, 4, Some((2, 16)), false);
        check("mega-drive-320", (320, 224), 64, 3, Some((4, 16)), true);
        check("mega-drive-256", (256, 224), 64, 3, Some((4, 16)), true);
        check("snes-mode1", (256, 224), 128, 5, Some((8, 16)), true);
        check("snes-mode7", (256, 224), 256, 5, None, false);
        check("arcade-16-384x224", (384, 224), 256, 4, Some((16, 16)), true);
        // The Game Boy: four greens, lightest first, fixed, two bitplanes.
        let gb = preset("gb").unwrap();
        assert!(gb.fixed && gb.planes == 2);
        assert_eq!((gb.palette[0], gb.palette[3]), ([155, 188, 15], [15, 56, 15]));
        // Levels: the Master System's two bits a colour, the Game Gear's four, the Mega Drive's three.
        assert_eq!(preset("sms").unwrap().new_palette().snapped([100, 200, 30]), [85, 170, 0]);
        assert!(preset("mega-drive-320").unwrap().new_palette().colours.iter().flatten().all(|&v| [0, 36, 73, 109, 146, 182, 219, 255].contains(&v)));
        assert!(preset("mega-drive-320").unwrap().aspect < 1.0 && preset("mega-drive-256").unwrap().aspect > 1.0);
        let groups = Format::groups();
        assert!(groups.contains(&"Nintendo") && groups.contains(&"Sega") && groups.contains(&"Arcade"));
    }

    #[test]
    fn the_palette_is_shown_a_bank_to_a_row() {
        assert_eq!(sections(4, 4, 16), vec![vec![0, 1, 2, 3], vec![4, 5, 6, 7], vec![8, 9, 10, 11], vec![12, 13, 14, 15]]);
        assert_eq!(sections(2, 2, 6).len(), 3, "places after the banks are a row of their own");
    }

    /// A picture of four areas of different colour: reds, greens, blues and greys, with gradients in each.
    fn quarters(w: usize, h: usize) -> Vec<[f32; 3]> {
        (0..w * h)
            .map(|i| {
                let (x, y) = (i % w, i / w);
                let t = (x % (w / 2)) as f32 / (w / 2) as f32 * 200.0 + 30.0;
                match (x < w / 2, y < h / 2) {
                    (true, true) => [t, 20.0, 30.0],
                    (false, true) => [20.0, t, 40.0],
                    (true, false) => [30.0, 40.0, t],
                    (false, false) => [t, t, t],
                }
            })
            .collect()
    }

    #[test]
    fn converting_finds_a_bank_for_each_kind_of_tile() {
        let f = preset("mega-drive-320").unwrap();
        let rule = f.cells.unwrap();
        let palette = f.new_palette();
        let (w, h) = (f.width, f.height);
        let pixels = quarters(w, h);
        let made = convert(&pixels, (w, h), &rule, &palette, 0, &[], Dither::FloydSteinberg, 0.8);
        // Every tile is in one bank.
        for cy in 0..h / 8 {
            for cx in 0..w / 8 {
                let tile: Vec<u8> = (cy * 8..cy * 8 + 8).flat_map(|y| (cx * 8..cx * 8 + 8).map(move |x| (x, y))).map(|(x, y)| made.indices[y * w + x]).collect();
                assert!(valid(&rule, Some(0), &tile), "tile {cx},{cy}");
            }
        }
        // The four areas each get a bank, so the picture looks like itself: each pixel near what was asked.
        let shown = &made.indices;
        let tile_bank = |x: usize, y: usize| {
            let tile: Vec<u8> = (y / 8 * 8..y / 8 * 8 + 8).flat_map(|ty| (x / 8 * 8..x / 8 * 8 + 8).map(move |tx| shown[ty * w + tx])).collect();
            cell_bank(&rule, Some(0), &tile)
        };
        let banks: std::collections::BTreeSet<usize> = [(120, 50), (280, 50), (120, 170), (280, 170)].iter().filter_map(|&(x, y)| tile_bank(x, y)).collect();
        assert_eq!(banks.len(), 4, "{banks:?}");
        let error: f32 = pixels.iter().zip(&made.indices).map(|(p, &i)| quantise::distance(quantise::oklab(*p), quantise::oklab(quantise::as_f32(made.palette.get(i)))).sqrt()).sum::<f32>() / pixels.len() as f32;
        assert!(error < 0.06, "average error {error}");
        // The see-through places show the backdrop's colour; the palette keeps to the machine's levels.
        for b in 0..4u8 {
            assert_eq!(made.palette.get(b * 16), made.palette.get(0));
        }
        assert!(made.palette.colours.iter().flatten().all(|&v| [0, 36, 73, 109, 146, 182, 219, 255].contains(&v)));
    }
}
