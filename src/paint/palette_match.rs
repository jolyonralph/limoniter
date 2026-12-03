//! Fitting the colours of a palette file to a picture's machine, whatever the mode: a palette with levels has each
//! colour snapped to them (and two that land together pulled apart), one with too few places gets the colours that
//! best cover the file, a machine that picks from a list gets distinct colours of it, palette banks are filled in
//! order with their see-through places left alone, HAM has its base colours changed and is encoded again, and a true
//! colour picture takes the colours as swatches. A fixed palette can't change: the plan then says which of the
//! machine's colours each file colour is nearest to.

use super::banks;
use super::format::{self, Clash};
use super::page::{Page, Rect, Surface};
use super::palette::{Palette, Rgb};
use crate::i18n::tr;
use crate::quantise::{as_f32, choose_from_pool, find_palette, nearest, oklab};

/// How the machine takes the colours.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// Free colours of so many levels (Amiga, ST, VGA, the Next).
    Levels,
    /// Colours picked from a list (EGA, CGA's 16, the BBC, the CPC).
    Pool,
    /// Palette banks (consoles, arcade boards).
    Banks,
    /// HAM: the base palette, then the picture is encoded again.
    Ham,
    /// True colour: the colours are the swatches.
    TrueColour,
    /// The machine fixes its colours.
    Fixed,
}

/// A colour of the file and what it becomes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pair {
    pub file: Rgb,
    pub becomes: Rgb,
    /// The palette place it goes into (for a fixed palette, the machine colour's place).
    pub place: Option<u8>,
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub way: Way,
    /// The palette the picture would have.
    pub palette: Palette,
    pub pairs: Vec<Pair>,
    /// Why nothing can be done, in words for the person.
    pub refused: Option<String>,
    /// The file has more colours than the machine has places, so some were merged.
    pub merged: bool,
    /// How many places were given a colour.
    pub set: usize,
    /// Palette banks as (how many, places a bank takes from the file), where the way is Banks.
    pub banks: Option<(usize, usize)>,
}

fn refusal(page: &Page, way: Way, why: String, pairs: Vec<Pair>) -> Plan {
    Plan { way, palette: page.palette.clone(), pairs, refused: Some(why), merged: false, set: 0, banks: None }
}

/// The places of the palette that are free to take a colour, in groups: one, or one for each bank.
fn groups(page: &Page, bank: Option<usize>) -> (Way, Vec<Vec<u8>>, Option<(usize, usize)>) {
    let p = &page.palette;
    let free = |i: usize| i < 256 && i < p.len() && !p.is_locked(i as u8) && p.transparent != Some(i as u8);
    if let Some(rule) = page.format.cells.filter(|r| r.banks.is_some()) {
        let (count, size) = rule.banks.unwrap_or((1, 1));
        let first = usize::from(rule.background);
        let make = |b: usize| -> Vec<u8> { (b * size + first..b * size + size).filter(|&i| free(i)).map(|i| i as u8).collect() };
        let chosen: Vec<Vec<u8>> = match bank {
            Some(b) if b < count => vec![make(b)],
            _ => (0..count).map(make).collect(),
        };
        return (Way::Banks, chosen, Some((count, size - first)));
    }
    let base = if p.half_bright { p.len() / 2 } else { p.len() };
    let way = if !p.pool.is_empty() { Way::Pool } else { Way::Levels };
    (way, vec![(0..base).filter(|&i| free(i)).map(|i| i as u8).collect()], None)
}

fn rounded(c: [f32; 3]) -> Rgb {
    c.map(|v| v.round().clamp(0.0, 255.0) as u8)
}

/// `n` colours that cover the file's as well as `n` can: median cut and k-means in Oklab, as pictures are reduced.
fn covering(palette: &Palette, file: &[Rgb], n: usize) -> Vec<Rgb> {
    let pixels: Vec<[f32; 3]> = file.iter().map(|&c| as_f32(c)).collect();
    find_palette(&pixels, &vec![None; n], &|c| palette.snapped(rounded(c)), None)
}

/// The colour of the machine's levels nearest `want` that isn't in `used`: searched outwards ring by ring from the
/// colour's own levels.
fn nearest_unused(depth: u8, want: Rgb, used: &[Rgb]) -> Option<Rgb> {
    let max: i32 = if (1..8).contains(&depth) { (1 << depth) - 1 } else { 255 };
    let level = |v: u8| (i32::from(v) * max + 127) / 255;
    let colour = |l: i32| ((l * 255 + max / 2) / max) as u8;
    let at = want.map(level);
    let target = oklab(as_f32(want));
    for r in 1..=max {
        let mut best: Option<(f32, Rgb)> = None;
        for dr in -r..=r {
            for dg in -r..=r {
                for db in -r..=r {
                    if dr.abs().max(dg.abs()).max(db.abs()) != r {
                        continue;
                    }
                    let l = [at[0] + dr, at[1] + dg, at[2] + db];
                    if l.iter().any(|&v| !(0..=max).contains(&v)) {
                        continue;
                    }
                    let c = [colour(l[0]), colour(l[1]), colour(l[2])];
                    if used.contains(&c) {
                        continue;
                    }
                    let d = crate::quantise::distance(oklab(as_f32(c)), target);
                    if best.is_none_or(|(b, _)| d < b) {
                        best = Some((d, c));
                    }
                }
            }
        }
        if let Some((_, c)) = best {
            return Some(c);
        }
    }
    None
}

/// The colours for `n` places from these colours of the file: each as the machine keeps it, each different. With more
/// colours than places, the ones that cover the file best.
fn fit(palette: &Palette, file: &[Rgb], n: usize) -> Vec<Rgb> {
    if n == 0 || file.is_empty() {
        return Vec::new();
    }
    let mut wanted = if file.len() > n { covering(palette, file, n) } else { file.to_vec() };
    let reduced = file.len() > n;
    let mut chosen: Vec<Rgb> = wanted.iter().map(|&c| palette.snapped(c)).collect();
    if !palette.pool.is_empty() {
        let mut distinct: Vec<Rgb> = Vec::new();
        for &c in &palette.pool {
            if !distinct.contains(&c) {
                distinct.push(c);
            }
        }
        chosen.truncate(distinct.len());
        let mut again = false;
        for i in 0..chosen.len() {
            if chosen[..i].contains(&chosen[i]) {
                again = true;
            }
        }
        if again || reduced {
            let samples: Vec<[f32; 3]> = file.iter().map(|&c| as_f32(c)).collect();
            let free: Vec<usize> = (0..chosen.len()).collect();
            choose_from_pool(&samples, &mut chosen, &free, &palette.pool);
        }
        return chosen;
    }
    wanted.truncate(chosen.len());
    for i in 0..chosen.len() {
        if chosen[..i].contains(&chosen[i])
            && let Some(c) = nearest_unused(palette.depth, wanted[i], &chosen[..i])
        {
            chosen[i] = c;
        }
    }
    chosen
}

/// What a plan for this picture and file would do. `bank` is the one palette bank the file goes into, if it is
/// chosen (otherwise the banks are filled in order).
pub fn plan(page: &Page, file: &[Rgb], bank: Option<usize>) -> Plan {
    if file.is_empty() {
        return refusal(page, Way::Levels, tr("There are no colours in the file.").to_string(), Vec::new());
    }
    let kind = page.format.kind;
    if kind == format::Kind::TrueColour {
        let n = file.len().min(256);
        let mut after = page.palette.clone();
        after.colours = file[..n].iter().map(|&c| super::palette::snap(after.depth, c)).collect();
        after.locked = vec![false; n];
        after.pool.clear();
        after.ranges.clear();
        let pairs = (0..file.len()).map(|i| Pair { file: file[i], becomes: after.colours[i.min(n - 1)], place: (i < n).then_some(i as u8) }).collect();
        return Plan { way: Way::TrueColour, palette: after, pairs, refused: None, merged: file.len() > n, set: n, banks: None };
    }
    if page.format.fixed {
        let labs: Vec<[f32; 3]> = page.palette.colours.iter().map(|&c| oklab(as_f32(c))).collect();
        let pairs = file
            .iter()
            .map(|&c| {
                let i = nearest(&labs, oklab(as_f32(c))).0;
                Pair { file: c, becomes: page.palette.colours[i], place: Some(i as u8) }
            })
            .collect();
        return refusal(page, Way::Fixed, tr("This machine fixes its colours, so they can't be changed. Here is the machine colour each of the file's comes nearest to.").to_string(), pairs);
    }
    if page.is_ham() && page.ham_values_mode() {
        return refusal(page, Way::Ham, tr("Leave the HAM values view first: the base colours can't be changed there.").to_string(), Vec::new());
    }
    let (mut way, targets, banked) = groups(page, bank);
    if page.is_ham() {
        way = Way::Ham;
    }
    let total: usize = targets.iter().map(Vec::len).sum();
    if total == 0 {
        return refusal(page, way, tr("The palette has no free places for colours.").to_string(), Vec::new());
    }
    let mut after = page.palette.clone();
    let mut assigned: Vec<(u8, Rgb)> = Vec::new();
    let merged = file.len() > total;
    // With more colours than places, the file is first brought down to the places, so every bank gets its share.
    let source: Vec<Rgb> = if merged && targets.len() > 1 { covering(&page.palette, file, total) } else { file.to_vec() };
    let mut at = 0;
    for places in &targets {
        let left = source.len() - at.min(source.len());
        let take = if targets.len() == 1 { left } else { places.len().min(left) };
        if take == 0 {
            break;
        }
        let chunk = &source[at..at + take];
        at += take;
        let colours = fit(&page.palette, chunk, places.len());
        for (&place, &c) in places.iter().zip(&colours) {
            if after.set(place, c) {
                assigned.push((place, after.colours[usize::from(place)]));
            }
        }
    }
    let pairs = if merged || assigned.len() != file.len() {
        let labs: Vec<[f32; 3]> = assigned.iter().map(|&(_, c)| oklab(as_f32(c))).collect();
        file.iter()
            .map(|&c| {
                let (place, becomes) = assigned[nearest(&labs, oklab(as_f32(c))).0];
                Pair { file: c, becomes, place: Some(place) }
            })
            .collect()
    } else {
        file.iter().zip(&assigned).map(|(&c, &(place, becomes))| Pair { file: c, becomes, place: Some(place) }).collect()
    };
    Plan { way, palette: after, pairs, refused: None, merged, set: assigned.len(), banks: banked }
}

/// Where each old index goes when the picture is remapped: itself if its colour is unchanged, else the nearest of the
/// new colours (within its own bank, for a machine with banks, so its tiles stay legal).
fn index_map(page: &Page, after: &Palette) -> Vec<u8> {
    let rule = page.format.cells.filter(|r| r.banks.is_some());
    (0..page.palette.len().min(256))
        .map(|i| {
            let old = page.palette.colours[i];
            if after.colours.get(i) == Some(&old) || page.palette.transparent == Some(i as u8) {
                return i as u8;
            }
            if let Some(rule) = rule
                && let (Some((_, size)), Some(b)) = (rule.banks, banks::bank_of(&rule, i as u8))
            {
                let among: Vec<u8> = (b * size..b * size + size).filter(|&k| k < after.len()).map(|k| k as u8).collect();
                if !among.is_empty() {
                    return after.nearest_of(old, &among);
                }
            }
            after.nearest(old)
        })
        .collect()
}

/// Puts the plan's palette into the picture as one undo step. `remap`: the pixels become the nearest of the new
/// colours so the picture looks as it did (and a machine's cell rules are kept); otherwise they keep their indexes.
/// HAM is always encoded again. False when nothing changed.
pub fn apply(page: &mut Page, plan: &Plan, remap: bool) -> bool {
    let name = tr("Load palette file").to_string();
    if plan.refused.is_some() || plan.way == Way::Fixed {
        return false;
    }
    match plan.way {
        Way::Ham => return page.ham_reencode(Some(plan.palette.colours.clone()), &super::ham_encode::Options::best()),
        Way::TrueColour => return page.edit_palette(&name, |p| *p = plan.palette.clone()),
        _ => {}
    }
    if plan.palette == page.palette {
        return false;
    }
    if !(remap && page.is_indexed()) {
        return page.edit_palette(&name, |p| *p = plan.palette.clone());
    }
    let map = index_map(page, &plan.palette);
    let rule = page.format.cells;
    let (w, h) = (page.width, page.height);
    let surfaces: Vec<(usize, Surface)> = page
        .layers
        .iter()
        .enumerate()
        .filter_map(|(at, l)| match &l.surface {
            Surface::Indexed(v) => {
                let mut after: Vec<u8> = v.iter().map(|&p| map.get(usize::from(p)).copied().unwrap_or(p)).collect();
                if let Some(rule) = rule
                    && l.width == w
                    && l.height == h
                    && l.props.offset == (0, 0)
                {
                    format::enforce(&rule, Clash::Recolour, &plan.palette, page.background, (w, h), v, &mut after, Rect::new(0, 0, w as i32, h as i32));
                }
                Some((at, Surface::Indexed(after)))
            }
            Surface::Rgb(_) => None,
        })
        .collect();
    page.reduce_to(&name, plan.palette.clone(), surfaces);
    true
}
