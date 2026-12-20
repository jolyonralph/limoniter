//! A GIF cropped and resized with its animation intact: the same frames, times and number of rounds, and its
//! see-through parts. The window is `gif_host`.
//!
//! When nothing is scaled, each frame is cut out of the old one with its own colour numbers and tables, so no colour
//! is lost. Scaled frames are put together, scaled, and written as what changed since the frame before: a pixel
//! whose colour hasn't changed is never written again, so nothing flickers that stood still before, and the file
//! stays small. Scaling mixes colours, so those that don't fit one table for all are given the nearest, always the
//! same for the same colour, and never dithered (the dots of a dither crawl from frame to frame).

use crate::gif::{Area, Composer, Disposal, Gif, MOST_PIXELS, join, played};
use crate::gif_tables::{Rule, settle};
use crate::gif_write::{Frame, Writer};
use crate::i18n::tr;
use crate::moving::Moving;
use crate::quantise::{as_f32, distance, find_palette, nearest, oklab};
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

/// What happens when the picture isn't the shape wanted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum How {
    /// Scaled until it covers, and the rest cut off.
    #[default]
    Fill,
    /// Not scaled: cut to the size.
    Crop,
    /// All of it, as large as fits, with space round it.
    Fit,
    Stretch,
}

impl How {
    pub const ALL: [How; 4] = [How::Fill, How::Crop, How::Fit, How::Stretch];

    pub fn label(self) -> &'static str {
        match self {
            How::Fill => "Fill and crop",
            How::Crop => "Crop only",
            How::Fit => "Fit inside",
            How::Stretch => "Stretch",
        }
    }

    pub fn note(self) -> &'static str {
        match self {
            How::Fill => "Scaled until it fills the size, and what's left over is cut off",
            How::Crop => "Not scaled, so no colour is lost: cut to the size",
            How::Fit => "All of it, as large as fits, with space round it",
            How::Stretch => "Made exactly the size, whatever that does to its shape",
        }
    }
}

/// Everything asked for.
#[derive(Clone, Debug, PartialEq)]
pub struct Wanted {
    pub width: usize,
    pub height: usize,
    pub how: How,
    /// Which part is kept, or where it goes: 0 is the left or top, 1 the right or bottom.
    pub at: [f64; 2],
    /// Pixels kept sharp rather than smoothed when scaled.
    pub sharp: bool,
    /// The colour of space the picture doesn't reach; None leaves it see-through.
    pub spare: Option<[u8; 3]>,
    /// Frames that come out the same as the one before are joined to it.
    pub join: bool,
    /// The first and last of the frames kept, both included, counted from 0; None keeps them all.
    pub clip: Option<(usize, usize)>,
    /// One palette for every frame, even where a frame would be nearer with its own: some small devices show no other.
    pub one_palette: bool,
}

/// The longest side made.
pub const MOST_SIDE: usize = 16_384;

/// How far a job has got, in thousandths, and whether it's to stop.
#[derive(Default)]
pub struct Progress {
    pub done: AtomicU32,
    pub stop: AtomicBool,
    /// A frame had more colours than a GIF's frame can hold, so the nearest were used.
    pub fewer: AtomicBool,
    /// How many bytes there are so far, for a GIF that grows as it's made.
    pub bytes: AtomicU64,
}

impl Progress {
    /// Notes how far it is; an error when it's been told to stop.
    pub fn at(&self, done: usize, of: usize) -> Result<(), String> {
        self.done.store((done * 1000 / of.max(1)) as u32, Ordering::Relaxed);
        if self.stop.load(Ordering::Relaxed) { Err(tr("Cancelled.").to_string()) } else { Ok(()) }
    }
}

/// Where the whole picture goes on the new one, in the new one's pixels: what's outside is cut off.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

pub fn place((w, h): (usize, usize), wanted: &Wanted) -> Place {
    let (w, h, tw, th) = (w as f64, h as f64, wanted.width as f64, wanted.height as f64);
    let (width, height) = match wanted.how {
        How::Stretch => (tw, th),
        How::Crop => (w, h),
        // The side that fits exactly is given as it is, as multiplying back can miss by a hair.
        How::Fill if tw * h >= th * w => (tw, h * tw / w),
        How::Fill => (w * th / h, th),
        How::Fit if tw * h <= th * w => (tw, (h * tw / w).round().max(1.0)),
        How::Fit => ((w * th / h).round().max(1.0), th),
    };
    let mut left = (tw - width) * wanted.at[0];
    let mut top = (th - height) * wanted.at[1];
    // Whole pixels, except in a picture that's scaled and cut, whose pixels are all new ones.
    if wanted.how != How::Fill || (width, height) == (w, h) {
        // The least off a whole number is rounding: a place dragged to comes back as itself.
        let whole = |v: f64| if v < 0.0 { -(-v + 1e-6).floor() } else { (v + 1e-6).floor() };
        (left, top) = (whole(left), whole(top));
    }
    Place { left, top, width, height }
}

/// The largest size of this shape that fits in the picture.
pub fn largest((w, h): (usize, usize), (across, down): (f64, f64)) -> (usize, usize) {
    let (wf, hf) = (w as f64, h as f64);
    if wf * down <= hf * across { (w, ((wf * down / across).round() as usize).max(1)) } else { (((hf * across / down).round() as usize).max(1), h) }
}

/// A shape as it's typed: "16:9", "16/9", "16 x 9" or "1.85".
pub fn ratio(text: &str) -> Option<(f64, f64)> {
    let parts: Vec<&str> = text.split([':', '/', 'x', 'X', '\u{D7}']).map(str::trim).collect();
    let number = |s: &str| s.replace(',', ".").parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0);
    let (a, b) = match parts[..] {
        [a, b] => (number(a)?, number(b)?),
        [a] => (number(a)?, 1.0),
        _ => return None,
    };
    (0.001..=1000.0).contains(&(a / b)).then_some((a, b))
}

/// Whether a picture is small pixel art, which looks best with its pixels kept sharp: small, with few colours.
pub fn is_pixel_art(width: usize, height: usize, rgba: &[u8]) -> bool {
    if width > 320 || height > 320 {
        return false;
    }
    let mut seen = std::collections::HashSet::new();
    rgba.as_chunks::<4>().0.iter().all(|p| {
        seen.insert(*p);
        seen.len() <= 64
    })
}

/// The frames kept, first and last, whatever was asked for.
fn kept(gif: &Gif, wanted: &Wanted) -> (usize, usize) {
    let end = gif.frames.len() - 1;
    wanted.clip.map_or((0, end), |(first, last)| (first.min(end), last.clamp(first.min(end), end)))
}

/// The comments and the like that go with the frames kept: those within the clip, and those about the whole file.
fn kept_extras<'a>(gif: &'a Gif, (first, last): (usize, usize)) -> impl Iterator<Item = &'a crate::gif::Extra> + use<'a> {
    let count = gif.frames.len();
    gif.extras.iter().filter(move |e| e.before == 0 || e.before >= count || (first + 1..=last).contains(&e.before))
}

/// The GIF made as asked.
pub fn make(gif: &Gif, wanted: &Wanted, progress: &Progress) -> Result<Vec<u8>, String> {
    let (tw, th) = (wanted.width, wanted.height);
    if tw == 0 || th == 0 || tw > MOST_SIDE || th > MOST_SIDE || tw * th > MOST_PIXELS {
        return Err(crate::i18n::tf!("A GIF of {tw} by {th} pixels can't be made here."));
    }
    let place = place((gif.width, gif.height), wanted);
    if (place.width, place.height) == (gif.width as f64, gif.height as f64) {
        let (left, top) = (place.left as i64, place.top as i64);
        let covered = left <= 0 && top <= 0 && left + gif.width as i64 >= tw as i64 && top + gif.height as i64 >= th as i64;
        if (covered || wanted.spare.is_none())
            && let Some(bytes) = cut(gif, (left, top), wanted, progress)?
        {
            let (first, last) = kept(gif, wanted);
            let rule = if wanted.one_palette {
                Rule::One
            } else if gif.table.is_some() && gif.frames[first..=last].iter().all(|f| f.table.is_none()) {
                Rule::Nearest
            } else {
                Rule::AsNeeded
            };
            if let Some(bytes) = settle(bytes, rule) {
                return Ok(bytes);
            }
            progress.fewer.store(true, Ordering::Relaxed);
        }
        // The pixels are the same size, so nothing is mixed.
        return redraw(gif, place, &Wanted { sharp: true, ..wanted.clone() }, progress);
    }
    redraw(gif, place, wanted, progress)
}

/// A frame that shows nothing new, for one that still has to take its time.
fn empty(delay: u16, waits: bool) -> Frame<'static> {
    Frame { x: 0, y: 0, width: 1, height: 1, delay, disposal: Disposal::Keep, waits, transparent: Some(0), table: Some(Cow::Borrowed(&[[0; 3], [0; 3]])), indexes: Cow::Borrowed(&[0]) }
}

/// Two frames' times put together, if the file can say it.
fn longer(a: u16, b: u16) -> Option<u16> {
    u16::try_from(played(a) + played(b)).ok()
}

/// A whole picture as a frame, with the colours it has: the nearest, if there are more than a frame can hold.
fn whole(pixels: &[[u8; 4]], (width, height): (usize, usize), progress: &Progress) -> Frame<'static> {
    let colours: std::collections::HashSet<[u8; 3]> = pixels.iter().filter(|p| p[3] != 0).map(|p| [p[0], p[1], p[2]]).collect();
    let see_through = pixels.iter().any(|p| p[3] == 0);
    let mut palette = if colours.len() + usize::from(see_through) <= 256 {
        Palette::new(colours.into_iter().collect())
    } else {
        progress.fewer.store(true, Ordering::Relaxed);
        let every = pixels.len().div_ceil(MOST_LOOKED_AT).max(1);
        Palette::find(&pixels.iter().step_by(every).filter(|p| p[3] != 0).map(|p| as_f32([p[0], p[1], p[2]])).collect::<Vec<_>>())
    };
    let clear = palette.clear();
    let indexes: Vec<u8> = pixels.iter().map(|p| if p[3] == 0 { clear.unwrap_or(0) } else { palette.place([p[0], p[1], p[2]]) }).collect();
    Frame { x: 0, y: 0, width, height, delay: 0, disposal: Disposal::Keep, waits: false, transparent: clear, table: Some(Cow::Owned(palette.table())), indexes: indexes.into() }
}

/// How a clip that starts part of the way through begins.
enum Begins {
    /// With the frame as the file has it: it's the whole picture by itself.
    AsItIs,
    /// With the picture as it stands at that point, and this done with it before the next frame.
    Whole(Vec<[u8; 4]>, Disposal),
    /// The next frames are drawn on something no one frame can leave behind.
    Cannot,
}

/// How the clip from `first` to `last` can begin, for the part of the screen kept.
fn begins(gif: &Gif, (first, last): (usize, usize), keep: [usize; 4]) -> Begins {
    let [left, top, right, bottom] = [keep[0], keep[1], keep[2].max(keep[0]), keep[3].max(keep[1])];
    let part = |canvas: &[u8]| -> Vec<[u8; 4]> { (top..bottom).flat_map(|y| canvas[(y * gif.width + left) * 4..(y * gif.width + right) * 4].as_chunks::<4>().0.iter().copied()).collect() };
    let blank = |pixels: &[[u8; 4]]| pixels.iter().all(|p| p[3] == 0);
    let frame = &gif.frames[first];
    if first == 0 {
        return Begins::AsItIs;
    }
    let mut composer = Composer::new(gif.clone());
    composer.draw(first - 1);
    let bare = blank(&part(&composer.after()));
    let covers = frame.x <= left && frame.y <= top && frame.x + frame.width >= right && frame.y + frame.height >= bottom;
    let solid = || gif.indexes(frame).0.iter().all(|i| i.is_some() && *i != frame.transparent);
    if bare || (frame.disposal != Disposal::Previous && covers && solid()) {
        return Begins::AsItIs;
    }
    let shown = part(composer.draw(first));
    let after = part(&composer.after());
    if first == last || after == shown {
        Begins::Whole(shown, Disposal::Keep)
    } else if blank(&after) {
        Begins::Whole(shown, Disposal::Background)
    } else {
        Begins::Cannot
    }
}

/// Each frame cut out of the old one, its colour numbers and tables as they were. None if a frame can't be: one with
/// pixels missing and no colour number spare to mark them with, or a clip that can't begin so.
fn cut(gif: &Gif, (left, top): (i64, i64), wanted: &Wanted, progress: &Progress) -> Result<Option<Vec<u8>>, String> {
    let (tw, th) = (wanted.width as i64, wanted.height as i64);
    // What's kept of the old screen.
    let keep = [(-left).max(0), (-top).max(0), (tw - left).min(gif.width as i64), (th - top).min(gif.height as i64)].map(|v| v.max(0) as usize);
    let (first, last) = kept(gif, wanted);
    let count = last + 1 - first;
    let begins = begins(gif, (first, last), keep);
    if matches!(begins, Begins::Cannot) {
        return Ok(None);
    }
    // Which frames come out just as the one before, and leave the screen just as it does.
    let mut same = vec![false; count];
    if wanted.join {
        let part = |canvas: &[u8]| -> Vec<u8> { (keep[1]..keep[3]).flat_map(|y| canvas[(y * gif.width + keep[0]) * 4..(y * gif.width + keep[2].max(keep[0])) * 4].iter().copied()).collect() };
        let mut composer = Composer::new(gif.clone());
        let mut before = None;
        for (n, same) in same.iter_mut().enumerate() {
            progress.at(n, count * 2)?;
            let shown = part(composer.draw(first + n));
            let now = (shown, part(&composer.after()));
            if before.as_ref() == Some(&now) {
                *same = true;
            } else {
                before = Some(now);
            }
        }
    }
    let table = gif.table.as_deref().filter(|_| gif.frames[first..=last].iter().any(|f| f.table.is_none()));
    let mut out = Writer::new(wanted.width, wanted.height, table, gif.background, gif.aspect, gif.loops);
    let mut extras = kept_extras(gif, (first, last)).peekable();
    let mut waiting: Option<Frame<'_>> = None;
    for (n, frame) in gif.frames.iter().enumerate().take(last + 1).skip(first) {
        progress.at(count + n - first, count * 2)?;
        if same[n - first]
            && let Some(w) = &mut waiting
            && let Some(delay) = longer(w.delay, frame.delay)
        {
            w.delay = delay;
            continue;
        }
        if let Some(w) = waiting.take() {
            out.frame(&w);
        }
        while let Some(extra) = extras.next_if(|e| e.before <= n) {
            out.block(&gif.bytes[extra.at.clone()]);
        }
        if n == first
            && let Begins::Whole(pixels, disposal) = &begins
        {
            let size = (keep[2].saturating_sub(keep[0]), keep[3].saturating_sub(keep[1]));
            if size.0 > 0 && size.1 > 0 {
                let place = ((keep[0] as i64 + left) as usize, (keep[1] as i64 + top) as usize);
                waiting = Some(Frame { x: place.0, y: place.1, delay: frame.delay, waits: frame.waits, disposal: *disposal, ..whole(pixels, size, progress) });
                continue;
            }
        }
        let area = [frame.x.max(keep[0]), frame.y.max(keep[1]), (frame.x + frame.width).min(keep[2]), (frame.y + frame.height).min(keep[3])];
        if area[0] >= area[2] || area[1] >= area[3] {
            waiting = Some(empty(frame.delay, frame.waits));
            continue;
        }
        let (all, _) = gif.indexes(frame);
        let rows = (area[1]..area[3]).flat_map(|y| &all[(y - frame.y) * frame.width + area[0] - frame.x..][..area[2] - area[0]]);
        let mut transparent = frame.transparent;
        let missing = rows.clone().any(Option::is_none);
        if transparent.is_none() && (missing || n == first || frame.disposal == Disposal::Background) {
            // Pixels the file hasn't got are left see-through, with a colour number nothing uses. It's given for a
            // first frame and one that's cleared away too, as some programs show the background colour round and
            // behind a frame with none, where browsers show nothing.
            let mut used = [false; 256];
            rows.clone().flatten().for_each(|i| used[usize::from(*i)] = true);
            transparent = used.iter().position(|u| !u).map(|n| n as u8);
            if missing && transparent.is_none() {
                return Ok(None);
            }
        }
        let indexes: Vec<u8> = rows.map(|i| i.unwrap_or_else(|| transparent.unwrap_or(0))).collect();
        waiting = Some(Frame {
            x: (area[0] as i64 + left) as usize,
            y: (area[1] as i64 + top) as usize,
            width: area[2] - area[0],
            height: area[3] - area[1],
            delay: frame.delay,
            // Nothing said means the same as keeping it, and some programs take it for what the last frame said.
            disposal: if frame.disposal == Disposal::Unspecified { Disposal::Keep } else { frame.disposal },
            waits: frame.waits,
            transparent,
            // A frame with no colours anywhere is drawn black, as it was.
            table: frame.table.as_deref().or(gif.table.is_none().then_some(&[[0; 3], [0; 3]][..])).map(Cow::Borrowed),
            indexes: indexes.into(),
        });
    }
    if let Some(w) = waiting {
        out.frame(&w);
    }
    for extra in extras {
        out.block(&gif.bytes[extra.at.clone()]);
    }
    Ok(Some(out.finish()))
}

/// For each new pixel along a side, the first old pixel it takes from and how much of each; None past the picture.
type Taps = Vec<Option<(usize, Vec<f32>)>>;

/// Catmull and Rom's curve: sharp without much of a halo, and what's all one colour stays it.
fn curve(x: f64) -> f64 {
    let x = x.abs();
    if x < 1.0 {
        (1.5 * x - 2.5) * x * x + 1.0
    } else if x < 2.0 {
        ((-0.5 * x + 2.5) * x - 4.0) * x + 2.0
    } else {
        0.0
    }
}

fn taps(from: usize, to: usize, offset: f64, length: f64, sharp: bool) -> Taps {
    let step = from as f64 / length;
    let stretch = step.max(1.0);
    (0..to)
        .map(|n| {
            let centre = (n as f64 + 0.5 - offset) * step;
            if centre < 0.0 || centre >= from as f64 {
                return None;
            }
            let nearest = (centre as usize).min(from - 1);
            if sharp {
                return Some((nearest, vec![1.0]));
            }
            let first = (centre - 2.0 * stretch).floor().max(0.0) as usize;
            let last = ((centre + 2.0 * stretch).ceil() as usize).min(from);
            let weights: Vec<f64> = (first..last).map(|at| curve((at as f64 + 0.5 - centre) / stretch)).collect();
            let total: f64 = weights.iter().sum();
            Some(if total.abs() < 1e-6 { (nearest, vec![1.0]) } else { (first, weights.iter().map(|w| (w / total) as f32).collect()) })
        })
        .collect()
}

/// Where in `taps` anything is taken from `from..to`: the first and the one past the last.
fn touched(taps: &Taps, from: usize, to: usize) -> (usize, usize) {
    let takes = |t: &Option<(usize, Vec<f32>)>| t.as_ref().is_some_and(|(first, w)| *first < to && first + w.len() > from);
    match (taps.iter().position(takes), taps.iter().rposition(takes)) {
        (Some(a), Some(b)) => (a, b + 1),
        _ => (0, 0),
    }
}

/// The new picture, kept up as the old one changes: only what's touched is worked out again.
struct Scaler {
    width: usize,
    across: Taps,
    down: Taps,
    sharp: bool,
    /// Each pixel wanted: red, green, blue, and 255 or 0 for solid or see-through.
    out: Vec<[u8; 4]>,
}

impl Scaler {
    fn new((w, h): (usize, usize), place: Place, wanted: &Wanted) -> Scaler {
        let across = taps(w, wanted.width, place.left, place.width, wanted.sharp);
        let down = taps(h, wanted.height, place.top, place.height, wanted.sharp);
        let spare = wanted.spare.map_or([0; 4], |[r, g, b]| [r, g, b, 255]);
        let out = (0..wanted.width * wanted.height).map(|n| if across[n % wanted.width].is_some() && down[n / wanted.width].is_some() { [0; 4] } else { spare }).collect();
        Scaler { width: wanted.width, across, down, sharp: wanted.sharp, out }
    }

    /// Takes in what changed on the old picture, and gives where the new one may have.
    fn update(&mut self, canvas: &[u8], width: usize, changed: Area) -> Area {
        let (left, right) = touched(&self.across, changed[0], changed[2]);
        let (top, bottom) = touched(&self.down, changed[1], changed[3]);
        if left >= right || top >= bottom {
            return [0; 4];
        }
        let canvas = canvas.as_chunks::<4>().0;
        if self.sharp {
            for y in top..bottom {
                let Some((from, _)) = self.down[y] else { continue };
                for x in left..right {
                    if let Some((at, _)) = self.across[x] {
                        self.out[y * self.width + x] = canvas[from * width + at];
                    }
                }
            }
            return [left, top, right, bottom];
        }
        // Across first, for the rows needed; colours weighed by how solid they are, so see-through ones don't show.
        let rows = self.down[top..bottom].iter().flatten();
        let first = rows.clone().map(|(first, _)| *first).min().unwrap_or(0);
        let last = rows.map(|(first, w)| first + w.len()).max().unwrap_or(0);
        let wide = right - left;
        let mut middle = vec![[0f32; 4]; wide * (last - first)];
        for y in first..last {
            let row = &canvas[y * width..][..width];
            for x in 0..wide {
                let Some((at, weights)) = &self.across[left + x] else { continue };
                let mut sum = [0f32; 4];
                for (p, w) in row[*at..].iter().zip(weights) {
                    if p[3] != 0 {
                        for c in 0..3 {
                            sum[c] += f32::from(p[c]) * w;
                        }
                        sum[3] += w;
                    }
                }
                middle[(y - first) * wide + x] = sum;
            }
        }
        for y in top..bottom {
            let Some((at, weights)) = &self.down[y] else { continue };
            for x in 0..wide {
                if self.across[left + x].is_none() {
                    continue;
                }
                let mut sum = [0f32; 4];
                for (n, w) in weights.iter().enumerate() {
                    let p = middle[(at - first + n) * wide + x];
                    for c in 0..4 {
                        sum[c] += p[c] * w;
                    }
                }
                // GIF has no half see-through: a hard edge where it's half solid.
                let colour = |v: f32| (v / sum[3]).round().clamp(0.0, 255.0) as u8;
                self.out[y * self.width + left + x] = if sum[3] >= 0.5 { [colour(sum[0]), colour(sum[1]), colour(sum[2]), 255] } else { [0; 4] };
            }
        }
        [left, top, right, bottom]
    }
}

/// Colours to draw with, at most 256.
struct Palette {
    colours: Vec<[u8; 3]>,
    exact: HashMap<[u8; 3], u8>,
    labs: Vec<[f32; 3]>,
    /// The nearest for colours that aren't in it, by their top six bits.
    near: HashMap<u32, u8>,
}

impl Palette {
    fn new(mut colours: Vec<[u8; 3]>) -> Palette {
        colours.sort_unstable();
        colours.dedup();
        if colours.is_empty() {
            colours.push([0; 3]);
        }
        let exact = colours.iter().enumerate().map(|(n, c)| (*c, n as u8)).collect();
        let labs = colours.iter().map(|c| oklab(as_f32(*c))).collect();
        Palette { colours, exact, labs, near: HashMap::new() }
    }

    /// The best colours for these.
    fn find(pixels: &[[f32; 3]]) -> Palette {
        Palette::new(find_palette(pixels, &[None; 255], &|c| c.map(|v| v.round().clamp(0.0, 255.0) as u8), None))
    }

    /// The same colour always gets the same place, whatever came before it.
    fn place(&mut self, colour: [u8; 3]) -> u8 {
        if let Some(n) = self.exact.get(&colour) {
            return *n;
        }
        let [r, g, b] = colour.map(|v| u32::from(v >> 2));
        let labs = &self.labs;
        *self.near.entry(r << 12 | g << 6 | b).or_insert_with(|| nearest(labs, oklab([r, g, b].map(|v| (v * 4) as f32 + 1.5))).0 as u8)
    }

    /// The number after the last colour, for see-through, if there's one left.
    fn clear(&self) -> Option<u8> {
        u8::try_from(self.colours.len()).ok()
    }

    /// The table as it's written, with a place for see-through.
    fn table(&self) -> Vec<[u8; 3]> {
        let mut table = self.colours.clone();
        if table.len() < 256 {
            table.push([0; 3]);
        }
        table
    }
}

/// A frame worked out and not yet written: how it has to go depends on the next.
struct Pending {
    /// The screen it's drawn on, and the screen with it on.
    base: Vec<[u8; 4]>,
    now: Vec<[u8; 4]>,
    area: Area,
    delay: u16,
    waits: bool,
    disposal: Disposal,
    /// Its own colours, if not the ones for all.
    own: Option<Palette>,
}

impl Pending {
    fn write(&self, out: &mut Writer, width: usize, shared: Option<&Palette>) {
        let Some(palette) = self.own.as_ref().or(shared) else { return };
        let area = self.area;
        if area == [0; 4] {
            out.frame(&Frame { disposal: self.disposal, ..empty(self.delay, self.waits) });
            return;
        }
        let pixels = || (area[1]..area[3]).flat_map(|y| y * width + area[0]..y * width + area[2]);
        // The pixels that are as they were can be see-through, or drawn again; whichever packs smaller.
        let (mut sparse, mut solid) = (palette.clear().map(|_| Vec::new()), Some(Vec::new()));
        for at in pixels() {
            let (was, now) = (self.base[at], self.now[at]);
            let place = if now[3] == 0 { None } else { palette.exact.get(&[now[0], now[1], now[2]]).copied() };
            if let (Some(list), Some(clear)) = (&mut sparse, palette.clear()) {
                list.push(if was == now { clear } else { place.unwrap_or(clear) });
            }
            match place.or(palette.clear().filter(|_| now[3] == 0)) {
                Some(place) => {
                    if let Some(list) = &mut solid {
                        list.push(place);
                    }
                }
                None => solid = None,
            }
        }
        let bits = 8;
        let indexes = match (sparse, solid) {
            (Some(a), Some(b)) => {
                if a == b || crate::gif_write::pack(&a, bits).len() <= crate::gif_write::pack(&b, bits).len() { a } else { b }
            }
            (Some(one), None) | (None, Some(one)) => one,
            (None, None) => return,
        };
        // Said even when it isn't used: some programs clear a frame away to the background colour without it.
        let transparent = palette.clear();
        let table = self.own.as_ref().map(|p| Cow::Owned(p.table()));
        out.frame(&Frame { x: area[0], y: area[1], width: area[2] - area[0], height: area[3] - area[1], delay: self.delay, disposal: self.disposal, waits: self.waits, transparent, table, indexes: indexes.into() });
    }
}

/// How far off (in Oklab, where 2 can just be seen) a frame's colours may be on average before it has its own.
const NEAR_ENOUGH: f32 = 2.0;

/// How many pixels are looked at to choose colours.
const MOST_LOOKED_AT: usize = 400_000;

/// Every frame put together, scaled, and written as what changed.
fn redraw(gif: &Gif, place: Place, wanted: &Wanted, progress: &Progress) -> Result<Vec<u8>, String> {
    let (first, last) = kept(gif, wanted);
    let count = last + 1 - first;
    let width = wanted.width;
    let size = width * wanted.height;
    let whole = [0, 0, width, wanted.height];
    // Once through to see what colours there are.
    let mut composer = Composer::new(gif.clone());
    let mut scaler = Scaler::new((gif.width, gif.height), place, wanted);
    let mut colours = std::collections::HashSet::new();
    let mut looked = Vec::new();
    let every = (size * count).div_ceil(MOST_LOOKED_AT).max(1);
    let mut see_through = false;
    for n in 0..count {
        progress.at(n, count * 2)?;
        composer.draw(first + n);
        // A clip begins with all of the picture as it stands there.
        let changed = scaler.update(composer.canvas(), gif.width, if n == 0 { [0, 0, gif.width, gif.height] } else { composer.changed });
        let look = if n == 0 { whole } else { changed };
        for p in (look[1]..look[3]).flat_map(|y| &scaler.out[y * width + look[0]..y * width + look[2]]) {
            if p[3] == 0 {
                see_through = true;
            } else if colours.len() <= 256 {
                colours.insert([p[0], p[1], p[2]]);
            }
        }
        looked.extend(scaler.out.iter().skip(n * 7 % every).step_by(every).filter(|p| p[3] != 0).map(|p| as_f32([p[0], p[1], p[2]])));
    }
    let all_fit = colours.len() <= 255 || (colours.len() == 256 && !see_through);
    let mut shared = if all_fit {
        Some(Palette::new(colours.into_iter().collect()))
    } else if wanted.sharp && !wanted.one_palette {
        // Nothing is mixed, so each frame's own colours are kept exactly.
        None
    } else {
        Some(Palette::find(&looked))
    };
    drop(looked);

    let table = shared.as_ref().map(Palette::table);
    let mut out = Writer::new(width, wanted.height, table.as_deref(), 0, 0, gif.loops);
    let mut extras = kept_extras(gif, (first, last)).peekable();
    let mut composer = Composer::new(gif.clone());
    let mut scaler = Scaler::new((gif.width, gif.height), place, wanted);
    // The picture wanted when each pixel was last drawn, to tell what has changed.
    let mut truth = vec![[0u8; 4]; size];
    let mut pending: Option<Pending> = None;
    for (n, frame) in gif.frames.iter().enumerate().take(last + 1).skip(first) {
        progress.at(count + n - first, count * 2)?;
        composer.draw(n);
        let changed = scaler.update(composer.canvas(), gif.width, if n == first { [0, 0, gif.width, gif.height] } else { composer.changed });
        let changed = if n == first { whole } else { changed };
        let within = |area: Area| (area[1]..area[3]).flat_map(move |y| y * width + area[0]..y * width + area[2]);
        let mut base = pending.as_ref().map_or_else(|| vec![[0; 4]; size], |p| p.now.clone());
        // Where something solid has to become see-through, the frame before has to clear it away as it goes.
        let mut look = changed;
        let mut gone = [0; 4];
        for at in within(changed) {
            if base[at][3] != 0 && scaler.out[at][3] == 0 {
                let (x, y) = (at % width, at / width);
                gone = join(gone, [x, y, x + 1, y + 1]);
            }
        }
        if gone != [0; 4]
            && let Some(p) = &mut pending
        {
            p.area = join(p.area, gone);
            p.disposal = Disposal::Background;
            for at in within(p.area) {
                base[at] = [0; 4];
                truth[at] = [0; 4];
            }
            look = join(look, p.area);
        }
        // What has to be drawn, and the colours for it.
        let drawn: Vec<usize> = within(look).filter(|&at| scaler.out[at][3] != 0 && truth[at] != scaler.out[at]).collect();
        let mut own = if all_fit || wanted.one_palette { None } else { own_colours(&drawn, &scaler.out, width, shared.as_mut(), wanted.sharp, see_through) };
        let mut now = base.clone();
        let mut area = [0; 4];
        if let Some(palette) = own.as_mut().or(shared.as_mut()) {
            for at in drawn {
                let [r, g, b, _] = scaler.out[at];
                truth[at] = scaler.out[at];
                let place = palette.place([r, g, b]);
                let nearest = palette.colours[usize::from(place)];
                if wanted.sharp && nearest != [r, g, b] {
                    progress.fewer.store(true, Ordering::Relaxed);
                }
                let [r, g, b] = nearest;
                now[at] = [r, g, b, 255];
                if now[at] != base[at] {
                    let (x, y) = (at % width, at / width);
                    area = join(area, [x, y, x + 1, y + 1]);
                }
            }
        }
        if n == first {
            // Some programs expect the first frame to be the whole picture.
            area = whole;
        }
        if area == [0; 4]
            && wanted.join
            && let Some(p) = &mut pending
            && p.now == now
            && let Some(delay) = longer(p.delay, frame.delay)
        {
            p.delay = delay;
            continue;
        }
        if let Some(p) = pending.take() {
            p.write(&mut out, width, shared.as_ref());
        }
        while let Some(extra) = extras.next_if(|e| e.before <= n) {
            out.block(&gif.bytes[extra.at.clone()]);
        }
        if own.is_none() && shared.is_none() {
            own = Some(Palette::new(Vec::new()));
        }
        pending = Some(Pending { base, now, area, delay: frame.delay, waits: frame.waits, disposal: Disposal::Keep, own });
    }
    if let Some(p) = pending {
        p.write(&mut out, width, shared.as_ref());
    }
    for extra in extras {
        out.block(&gif.bytes[extra.at.clone()]);
    }
    let made = out.finish();
    // With one palette drawn from, they always fit it.
    let rule = if wanted.one_palette { Rule::One } else { Rule::AsNeeded };
    Ok(settle(made, rule).unwrap_or_default())
}

/// Colours of a frame's own, when the ones for all are too far off for what it draws.
fn own_colours(drawn: &[usize], out: &[[u8; 4]], width: usize, shared: Option<&mut Palette>, exact: bool, see_through: bool) -> Option<Palette> {
    if drawn.is_empty() {
        return None;
    }
    let mut counts: HashMap<[u8; 3], u32> = HashMap::new();
    for &at in drawn {
        let [r, g, b, _] = out[at];
        *counts.entry([r, g, b]).or_default() += 1;
    }
    if !exact && let Some(shared) = shared {
        let mut off = 0.0;
        for (c, n) in &counts {
            let place = shared.place(*c);
            off += distance(oklab(as_f32(*c)), shared.labs[usize::from(place)]).sqrt() * *n as f32;
        }
        off /= drawn.len() as f32;
        // Its own table takes as many bytes as a small frame itself, so a small one has to need it more.
        if off <= NEAR_ENOUGH * (1.0 + 1500.0 / drawn.len() as f32) {
            return None;
        }
    }
    // All 256 can be colours only when nothing in the frame's rectangle has to be left as it was.
    let full = || {
        let area = drawn.iter().fold([0; 4], |area, at| join(area, [at % width, at / width, at % width + 1, at / width + 1]));
        !see_through && drawn.len() == (area[2] - area[0]) * (area[3] - area[1])
    };
    if counts.len() <= 255 || (counts.len() == 256 && full()) {
        return Some(Palette::new(counts.into_keys().collect()));
    }
    let every = drawn.len().div_ceil(MOST_LOOKED_AT / 4).max(1);
    let pixels: Vec<[f32; 3]> = drawn.iter().step_by(every).map(|&at| as_f32([out[at][0], out[at][1], out[at][2]])).collect();
    Some(Palette::find(&pixels))
}

#[cfg(test)]
#[path = "gif_fit_tests.rs"]
mod tests;
