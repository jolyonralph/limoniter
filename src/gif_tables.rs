//! The colour tables of a GIF that has just been made, put in order. A frame can have a table of its own, but some
//! small devices take no notice of it, or go on using the last one they met, and then every frame after it is in the
//! wrong colours. So a frame keeps one only when it has colours the table for all can't hold: when all there are fit in
//! 256 places there's one table, and a frame whose colours are in the table for all is renumbered to it.

use crate::gif::{Gif, read};
use crate::gif_write::{Frame, Writer};
use crate::quantise::{as_f32, distance, oklab};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

type Colour = [u8; 3];

/// What to do with colours that don't fit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    /// A frame that needs a table of its own keeps it.
    AsNeeded,
    /// The nearest in the table for all, for a GIF that had no other.
    Nearest,
    /// One table, with the same number for see-through in every frame, or nothing at all.
    One,
}

/// A frame's pixels as colours, None where it's see-through.
fn pixels(gif: &Gif, frame: &crate::gif::Frame) -> Vec<Option<Colour>> {
    let colours = gif.colours(frame);
    // A place past the end of a table is black.
    gif.indexes(frame).0.into_iter().map(|i| i.filter(|i| Some(*i) != frame.transparent).map(|i| colours.get(usize::from(i)).copied().unwrap_or_default())).collect()
}

/// A frame renumbered to a table. `clear` is the number for see-through if the frame doesn't use it for a colour; None
/// when it can't be done without changing a colour.
fn renumber(drawn: &[Option<Colour>], places: &HashMap<Colour, u8>, size: usize, clear: Option<u8>, wants_clear: bool) -> Option<(Vec<u8>, Option<u8>)> {
    let mut used = [false; 256];
    for colour in drawn.iter().flatten() {
        used[usize::from(*places.get(colour)?)] = true;
    }
    let clear = clear.filter(|c| !used[usize::from(*c)]).or_else(|| used[..size].iter().position(|u| !u).map(|n| n as u8)).filter(|_| wants_clear);
    let indexes = drawn.iter().map(|c| c.map_or(clear, |c| places.get(&c).copied())).collect::<Option<Vec<u8>>>()?;
    Some((indexes, clear))
}

/// The same with the nearest colours, and for see-through the number of the colour that's missed least.
fn renumber_nearest(drawn: &[Option<Colour>], table: &[Colour]) -> (Vec<u8>, Option<u8>) {
    let mut counts = vec![0usize; table.len()];
    let place = |colour: Colour, not: Option<usize>| {
        let lab = oklab(as_f32(colour));
        let far = |n: &usize| if table[*n] == colour { 0.0 } else { distance(oklab(as_f32(table[*n])), lab) };
        (0..table.len()).filter(|n| Some(*n) != not).min_by(|a, b| far(a).total_cmp(&far(b))).unwrap_or(0)
    };
    let mut near: HashMap<Colour, usize> = HashMap::new();
    for colour in drawn.iter().flatten() {
        counts[*near.entry(*colour).or_insert_with(|| place(*colour, None))] += 1;
    }
    let clear = (0..table.len()).min_by_key(|n| counts[*n]);
    for (colour, n) in &mut near {
        if Some(*n) == clear {
            *n = place(*colour, clear);
        }
    }
    (drawn.iter().map(|c| c.map_or(clear, |c| near.get(&c).copied()).unwrap_or(0) as u8).collect(), clear.map(|c| c as u8))
}

/// The GIF with its tables in order, each frame showing just what it did. None when one table was asked for and the
/// colours don't fit it.
pub fn settle(made: Vec<u8>, rule: Rule) -> Option<Vec<u8>> {
    let Ok(gif) = read(made.clone()) else { return Some(made) };
    if rule != Rule::One && gif.frames.iter().all(|f| f.table.is_none()) {
        return Some(made);
    }
    let mut colours: HashSet<Colour> = HashSet::new();
    let mut see_through = false;
    for frame in &gif.frames {
        for pixel in pixels(&gif, frame) {
            match pixel {
                // One past 256 is as good as any number more.
                Some(colour) => {
                    if colours.len() <= 256 {
                        colours.insert(colour);
                    }
                }
                None => see_through = true,
            }
        }
    }
    let fit = colours.len() + usize::from(see_through) <= 256;
    if !fit && rule == Rule::One {
        return None;
    }
    // The table there is stays as it is when it has all the colours; one that's asked for, or is needed, holds only
    // those, with see-through last, so the background's number, 0, is a colour.
    let has_all = gif.table.as_ref().is_some_and(|t| colours.iter().all(|c| t.contains(c)));
    let (mut table, background, fresh) = if fit && (rule == Rule::One || !has_all) {
        let mut table: Vec<Colour> = colours.iter().copied().collect();
        table.sort_unstable();
        if table.is_empty() {
            table.push([0; 3]);
        }
        if table.len() < 256 && gif.frames.iter().any(|f| f.transparent.is_some()) {
            table.push([0; 3]);
        }
        (table, 0, true)
    } else {
        match gif.table.clone() {
            Some(table) => (table, gif.background, false),
            None => return Some(made),
        }
    };
    let mut places: HashMap<Colour, u8> = HashMap::new();
    for (n, colour) in table.iter().enumerate() {
        // See-through's place, at the end, isn't a colour.
        if !fresh || colours.contains(colour) {
            places.entry(*colour).or_insert(n as u8);
        }
    }
    let taken: HashSet<u8> = colours.iter().filter_map(|c| places.get(c).copied()).collect();
    let mut clear = (0..table.len()).rev().map(|n| n as u8).find(|n| !taken.contains(n));
    if clear.is_none() && !fresh && table.len() < 256 && gif.frames.iter().any(|f| f.table.is_some() && f.transparent.is_some()) {
        // Every number is a colour that's drawn, so the table grows to have one for see-through.
        clear = Some(table.len() as u8);
        table.push([0; 3]);
    }

    let mut out = Writer::new(gif.width, gif.height, Some(&table), background, gif.aspect, gif.loops);
    let mut extras = gif.extras.iter().peekable();
    for (n, frame) in gif.frames.iter().enumerate() {
        while let Some(extra) = extras.next_if(|e| e.before <= n) {
            out.block(&gif.bytes[extra.at.clone()]);
        }
        let mut new = Frame {
            x: frame.x,
            y: frame.y,
            width: frame.width,
            height: frame.height,
            delay: frame.delay,
            disposal: frame.disposal,
            waits: frame.waits,
            transparent: frame.transparent,
            table: None,
            indexes: Cow::Borrowed(&[]),
        };
        let as_it_is = || gif.indexes(frame).0.into_iter().map(|i| i.unwrap_or_default()).collect::<Vec<u8>>();
        if !fresh && frame.table.is_none() {
            new.indexes = as_it_is().into();
        } else {
            let drawn = pixels(&gif, frame);
            let wants_clear = if rule == Rule::One { clear.is_some() } else { frame.transparent.is_some() };
            if let Some((indexes, clear)) = renumber(&drawn, &places, table.len(), clear, wants_clear) {
                (new.indexes, new.transparent) = (indexes.into(), clear);
            } else if rule == Rule::Nearest {
                let (indexes, clear) = renumber_nearest(&drawn, &table);
                (new.indexes, new.transparent) = (indexes.into(), clear);
            } else {
                (new.indexes, new.table) = (as_it_is().into(), frame.table.as_deref().map(Cow::Borrowed));
            }
        }
        out.frame(&new);
    }
    for extra in extras {
        out.block(&gif.bytes[extra.at.clone()]);
    }
    Some(out.finish())
}

#[cfg(test)]
#[path = "gif_tables_tests.rs"]
mod tests;
