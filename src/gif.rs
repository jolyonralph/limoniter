//! GIFs read whole: every frame with its place, delay, disposal, colours and see-through colour, the loop count, and
//! the comments and application blocks kept as they are. A file that's damaged or cut short gives what it has, and
//! says what's wrong with it.
//!
//! Nothing is unpacked while reading: a frame's pixels are unpacked when they're wanted, and [`Composer`] puts the
//! frames together one at a time as a browser does, so a long animation never has all its frames in memory at once.

use crate::i18n::{tf, tr};
use crate::moving::Moving;
use std::ops::Range;
use std::sync::Arc;

/// The most pixels a GIF's screen, or one frame, may have to be shown (40 million, 160 MB as the window needs it).
pub const MOST_PIXELS: usize = 40_000_000;

/// How much memory may go on remembering the animation at places along it, so that going back is quick.
const MOST_REMEMBERED: usize = 64 << 20;

/// What becomes of a frame when its time is up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Disposal {
    /// Nothing is said: it stays, as for `Keep`.
    #[default]
    Unspecified,
    /// It stays, and the next is drawn over it.
    Keep,
    /// Its rectangle is cleared. (The standard says to the background colour; every browser clears it to see-through.)
    Background,
    /// What was there before it comes back.
    Previous,
}

impl Disposal {
    fn from_bits(bits: u8) -> Disposal {
        match bits & 7 {
            1 => Disposal::Keep,
            2 => Disposal::Background,
            // Some old programs wrote 4 when they meant 3, and browsers take it so.
            3 | 4 => Disposal::Previous,
            _ => Disposal::Unspecified,
        }
    }

    pub fn bits(self) -> u8 {
        match self {
            Disposal::Unspecified => 0,
            Disposal::Keep => 1,
            Disposal::Background => 2,
            Disposal::Previous => 3,
        }
    }
}

/// One frame as the file has it.
#[derive(Clone, Debug)]
pub struct Frame {
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
    /// Hundredths of a second, as written in the file; see [`Frame::played`].
    pub delay: u16,
    pub disposal: Disposal,
    /// The file asks for a key press before going on. Browsers take no notice, and nor does Limoniter; it's kept.
    pub waits: bool,
    pub transparent: Option<u8>,
    /// Its own colour table, if it has one.
    pub table: Option<Vec<[u8; 3]>>,
    pub interlaced: bool,
    /// Where the packed pixels start (at the byte giving the LZW code size).
    data: usize,
}

/// How long a frame is shown, in hundredths of a second. Browsers take 0 and 1 to mean 10, as so many files that say
/// them were made when programs couldn't play that fast.
pub fn played(delay: u16) -> u32 {
    if delay <= 1 { 10 } else { u32::from(delay) }
}

/// A comment or application block, kept as its bytes.
#[derive(Clone, Debug)]
pub struct Extra {
    /// It comes before this frame.
    pub before: usize,
    pub at: Range<usize>,
}

#[derive(Clone, Debug)]
pub struct Gif {
    pub bytes: Arc<[u8]>,
    pub width: usize,
    pub height: usize,
    /// The colour table for frames with none of their own.
    pub table: Option<Vec<[u8; 3]>>,
    pub background: u8,
    /// The pixel shape byte, kept as it is (browsers show square pixels whatever it says).
    pub aspect: u8,
    /// None plays once; 0 goes round for ever; any other number is how many more times it plays after the first.
    pub loops: Option<u16>,
    pub extras: Vec<Extra>,
    pub frames: Vec<Frame>,
    /// What's wrong with the file, if anything is.
    pub trouble: Option<String>,
}

fn word(bytes: &[u8], at: usize) -> Option<usize> {
    Some(usize::from(*bytes.get(at)?) | usize::from(*bytes.get(at + 1)?) << 8)
}

/// The colours of a table of `1 << (size + 1)` entries at `at`, and where the table ends.
fn table(bytes: &[u8], at: usize, size: u8) -> Option<(Vec<[u8; 3]>, usize)> {
    let count = 1usize << (usize::from(size & 7) + 1);
    let end = at + count * 3;
    Some((bytes.get(at..end)?.as_chunks::<3>().0.to_vec(), end))
}

/// Where the data sub-blocks that start at `at` end; None if the file does first.
fn blocks_end(bytes: &[u8], mut at: usize) -> Option<usize> {
    loop {
        let length = usize::from(*bytes.get(at)?);
        at += 1 + length;
        if length == 0 {
            return Some(at);
        }
    }
}

/// The data sub-blocks that start at `at`, joined: all there is of them, if the file is cut short.
fn blocks(bytes: &[u8], mut at: usize) -> Vec<u8> {
    let mut data = Vec::new();
    while let Some(&length) = bytes.get(at) {
        let from = at + 1;
        at = from + usize::from(length);
        if length == 0 {
            break;
        }
        data.extend_from_slice(&bytes[from..at.min(bytes.len())]);
    }
    data
}

/// Unpacks LZW data into at most `wanted` colour indexes, and whether they were all there: data that ends early or
/// goes wrong gives what came before.
fn lzw(data: &[u8], min_size: u8, wanted: usize) -> (Vec<u8>, bool) {
    if !(1..=11).contains(&min_size) {
        return (Vec::new(), false);
    }
    let (clear, end) = (1usize << min_size, (1usize << min_size) + 1);
    // Each table entry is a code's earlier part and its last colour.
    let mut prefix = vec![0u16; 4096];
    let mut suffix = vec![0u8; 4096];
    for (i, colour) in suffix.iter_mut().enumerate().take(clear) {
        *colour = i as u8;
    }
    // Room only for what the data could plausibly hold, as a damaged file can claim any size.
    let mut out = Vec::with_capacity(wanted.min(data.len().saturating_mul(64)));
    let (mut next, mut width) = (end + 1, usize::from(min_size) + 1);
    let mut previous: Option<usize> = None;
    let (mut bits, mut have, mut at) = (0u32, 0usize, 0usize);
    let mut stack = Vec::new();
    while out.len() < wanted {
        while have < width {
            let Some(&byte) = data.get(at) else { return (out, false) };
            bits |= u32::from(byte) << have;
            have += 8;
            at += 1;
        }
        let code = (bits as usize) & ((1 << width) - 1);
        bits >>= width;
        have -= width;
        if code == clear {
            (next, width, previous) = (end + 1, usize::from(min_size) + 1, None);
            continue;
        }
        if code == end {
            break;
        }
        let Some(before) = previous else {
            if code >= clear {
                return (out, false);
            }
            out.push(code as u8);
            previous = Some(code);
            continue;
        };
        // A code not in the table yet is the last one's text and its own first colour.
        let mut walk = if code < next {
            code
        } else if code == next {
            before
        } else {
            return (out, false);
        };
        stack.clear();
        while walk >= clear {
            stack.push(suffix[walk]);
            walk = usize::from(prefix[walk]);
        }
        let head = walk as u8;
        stack.push(head);
        out.extend(stack.iter().rev());
        if code == next {
            out.push(head);
        }
        if next < 4096 {
            prefix[next] = before as u16;
            suffix[next] = head;
            next += 1;
            if next == (1 << width) && width < 12 {
                width += 1;
            }
        }
        previous = Some(code);
    }
    out.truncate(wanted);
    let whole = out.len() == wanted;
    (out, whole)
}

/// Whether the bytes start as a GIF does.
pub fn looks_like(bytes: &[u8]) -> bool {
    bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")
}

/// Reads a GIF. It's only refused when there isn't a frame to show.
pub fn read(bytes: impl Into<Arc<[u8]>>) -> Result<Gif, String> {
    let bytes: Arc<[u8]> = bytes.into();
    let bad = || tr("This GIF couldn't be read.").to_string();
    if !looks_like(&bytes) {
        return Err(bad());
    }
    let (width, height) = (word(&bytes, 6).ok_or_else(bad)?, word(&bytes, 8).ok_or_else(bad)?);
    let packed = *bytes.get(10).ok_or_else(bad)?;
    let mut gif = Gif {
        width,
        height,
        table: None,
        background: bytes.get(11).copied().unwrap_or(0),
        aspect: bytes.get(12).copied().unwrap_or(0),
        loops: None,
        extras: Vec::new(),
        frames: Vec::new(),
        trouble: None,
        bytes: bytes.clone(),
    };
    let mut at = 13;
    if packed & 0x80 != 0 {
        let (colours, end) = table(&bytes, at, packed).ok_or_else(bad)?;
        (gif.table, at) = (Some(colours), end);
    }
    let whole = read_blocks(&mut gif, &bytes, at);
    if gif.frames.is_empty() {
        return Err(bad());
    }
    if let Err(why) = whole {
        gif.trouble = Some(why);
    }
    // A first frame bigger than the screen makes the screen that big, as browsers have always done.
    let first = &gif.frames[0];
    if first.width > gif.width || first.height > gif.height {
        (gif.width, gif.height) = (gif.width.max(first.x + first.width), gif.height.max(first.y + first.height));
    }
    let (width, height) = (gif.width, gif.height);
    if width == 0 || height == 0 {
        return Err(bad());
    }
    if width * height > MOST_PIXELS || gif.frames.iter().any(|f| f.width * f.height > MOST_PIXELS) {
        return Err(tf!("At {width} by {height} pixels, it's too large to show."));
    }
    Ok(gif)
}

/// Everything after the screen and its colours; the error says where it went wrong, and what came before is kept.
fn read_blocks(gif: &mut Gif, bytes: &[u8], mut at: usize) -> Result<(), String> {
    let short = || tr("The file is cut short: this is what there is of it.").to_string();
    let mut control: Option<[u8; 4]> = None;
    loop {
        match *bytes.get(at).ok_or_else(short)? {
            0x3B => return Ok(()),
            // A stray end of block, which some old programs left between frames.
            0 => at += 1,
            0x21 => {
                let label = *bytes.get(at + 1).ok_or_else(short)?;
                let end = blocks_end(bytes, at + 2).ok_or_else(short)?;
                match label {
                    0xF9 if bytes[at + 2] >= 4 => control = bytes[at + 3..].first_chunk().copied(),
                    0xFF if matches!(bytes.get(at + 3..at + 14), Some(b"NETSCAPE2.0" | b"ANIMEXTS1.0")) => {
                        let data = blocks(bytes, at + 14);
                        if let [1, low, high, ..] = data[..] {
                            gif.loops = Some(u16::from_le_bytes([low, high]));
                        }
                    }
                    0xFE | 0xFF => gif.extras.push(Extra { before: gif.frames.len(), at: at..end }),
                    _ => {}
                }
                at = end;
            }
            0x2C => {
                let side = |n: usize| word(bytes, at + n).ok_or_else(short);
                let (x, y, width, height) = (side(1)?, side(3)?, side(5)?, side(7)?);
                let local = *bytes.get(at + 9).ok_or_else(short)?;
                let mut data = at + 10;
                let mut own = None;
                if local & 0x80 != 0 {
                    let (colours, end) = table(bytes, data, local).ok_or_else(short)?;
                    (own, data) = (Some(colours), end);
                }
                bytes.get(data + 1).ok_or_else(short)?;
                let [flags, low, high, see_through] = control.take().unwrap_or_default();
                gif.frames.push(Frame {
                    x,
                    y,
                    width,
                    height,
                    delay: u16::from_le_bytes([low, high]),
                    disposal: Disposal::from_bits(flags >> 2),
                    waits: flags & 2 != 0,
                    transparent: (flags & 1 != 0).then_some(see_through),
                    table: own,
                    interlaced: local & 0x40 != 0,
                    data,
                });
                at = blocks_end(bytes, data + 1).ok_or_else(short)?;
            }
            _ => return Err(tf!("The file is damaged after frame {}: what came before is shown.", gif.frames.len())),
        }
    }
}

impl Gif {
    /// A frame's colour table: its own, or the one for all.
    pub fn colours<'a>(&'a self, frame: &'a Frame) -> &'a [[u8; 3]] {
        frame.table.as_deref().or(self.table.as_deref()).unwrap_or_default()
    }

    /// A frame's pixels as places in its colour table, row by row from the top, and whether they were all there:
    /// rows that aren't are left out (the list is shorter), except in an interlaced frame, where None marks them.
    pub fn indexes(&self, frame: &Frame) -> (Vec<Option<u8>>, bool) {
        let (w, h) = (frame.width, frame.height);
        let data = blocks(&self.bytes, frame.data + 1);
        let (packed, whole) = lzw(&data, self.bytes[frame.data], w * h);
        let mut out = vec![None; w * h];
        if w == 0 || h == 0 {
            return (out, true);
        }
        // Interlaced rows come in four passes.
        let order: Vec<usize> = if frame.interlaced { [(0, 8), (4, 8), (2, 4), (1, 2)].into_iter().flat_map(|(first, step)| (first..h).step_by(step)).collect() } else { (0..h).collect() };
        for (row, &y) in packed.chunks(w).zip(&order) {
            for (to, &from) in out[y * w..].iter_mut().zip(row) {
                *to = Some(from);
            }
        }
        (out, whole)
    }

    /// The whole animation's length once through, in hundredths of a second.
    pub fn length(&self) -> u32 {
        self.frames.iter().map(|f| played(f.delay)).sum()
    }

    /// Whether it moves.
    pub fn moves(&self) -> bool {
        self.frames.len() > 1
    }

    /// The comments, as text.
    #[cfg(test)]
    pub fn comments(&self) -> Vec<String> {
        self.extras.iter().filter(|e| self.bytes[e.at.start + 1] == 0xFE).map(|e| String::from_utf8_lossy(&blocks(&self.bytes, e.at.start + 2)).into_owned()).collect()
    }
}

/// The first frame put on its screen: what's shown where a GIF stands still.
pub fn first_frame(bytes: &[u8]) -> Result<(Gif, Vec<u8>), String> {
    let mut composer = Composer::new(read(bytes)?);
    composer.draw(0);
    composer.gif.trouble = composer.trouble();
    Ok((composer.gif, composer.canvas))
}

/// Whether the bytes are a GIF of more than one frame.
pub fn is_moving(bytes: &[u8]) -> bool {
    looks_like(bytes) && read(bytes).is_ok_and(|gif| gif.moves())
}

/// Whether two GIFs look the same all the way through: the same size, pictures, times and number of rounds. None
/// when either can't be read.
pub fn same(a: &[u8], b: &[u8]) -> Option<bool> {
    let (a, b) = (read(a).ok()?, read(b).ok()?);
    if (a.width, a.height, a.loops, a.frames.len()) != (b.width, b.height, b.loops, b.frames.len()) || a.frames.iter().zip(&b.frames).any(|(a, b)| played(a.delay) != played(b.delay)) {
        return Some(false);
    }
    let count = a.frames.len();
    let (mut a, mut b) = (Composer::new(a), Composer::new(b));
    Some((0..count).all(|n| a.draw(n) == b.draw(n)))
}

/// A rectangle of the screen: left, top, right, bottom (the last two just past it).
pub type Area = [usize; 4];

/// The smallest rectangle with both in it; an empty one adds nothing.
pub fn join(a: Area, b: Area) -> Area {
    let empty = |r: Area| r[0] >= r[2] || r[1] >= r[3];
    match (empty(a), empty(b)) {
        (true, true) => [0; 4],
        (true, false) => b,
        (false, true) => a,
        _ => [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])],
    }
}

/// What has to be undone before the next frame is drawn.
#[derive(Clone, Default)]
enum Undo {
    #[default]
    Nothing,
    Clear(Area),
    PutBack(Area, Vec<u8>),
}

/// The animation put together frame by frame, as a browser does it.
pub struct Composer {
    pub gif: Gif,
    canvas: Vec<u8>,
    /// The frame on the canvas, and what's to be done when it goes.
    shown: Option<usize>,
    undo: Undo,
    /// How it stood at some of the frames, to go back to without starting again.
    remembered: Vec<(usize, Vec<u8>, Undo)>,
    /// A frame is remembered every this many.
    every: usize,
    /// The first frame found with pixels missing.
    damaged: Option<usize>,
    /// Where the canvas may have changed since the frame before: what was taken away and what was drawn.
    pub changed: Area,
}

impl Composer {
    pub fn new(gif: Gif) -> Composer {
        let size = gif.width * gif.height * 4;
        let room = (MOST_REMEMBERED / size.max(1)).max(1);
        let every = gif.frames.len().div_ceil(room).max(8);
        Composer { canvas: vec![0; size], shown: None, undo: Undo::Nothing, remembered: Vec::new(), every, damaged: None, changed: [0; 4], gif }
    }

    fn rows(&self, [left, top, right, bottom]: Area) -> impl Iterator<Item = Range<usize>> + use<> {
        let width = self.gif.width;
        (top..bottom).map(move |y| (y * width + left) * 4..(y * width + right) * 4)
    }

    pub fn canvas(&self) -> &[u8] {
        &self.canvas
    }

    /// The canvas with the frame that's shown taken away again, as its disposal says: how the next one finds it.
    pub fn after(&self) -> Vec<u8> {
        let mut canvas = self.canvas.clone();
        self.dispose(&self.undo, &mut canvas);
        canvas
    }

    fn dispose(&self, undo: &Undo, canvas: &mut [u8]) {
        match undo {
            Undo::Nothing => {}
            Undo::Clear(area) => {
                for row in self.rows(*area) {
                    canvas[row].fill(0);
                }
            }
            Undo::PutBack(area, saved) => {
                let mut from = &saved[..];
                for row in self.rows(*area) {
                    let (now, rest) = from.split_at(row.len());
                    canvas[row].copy_from_slice(now);
                    from = rest;
                }
            }
        }
    }

    /// Draws the frame after the one that's shown.
    fn step(&mut self) {
        let gone = match &self.undo {
            Undo::Nothing => [0; 4],
            Undo::Clear(area) | Undo::PutBack(area, _) => *area,
        };
        let (undo, mut canvas) = (std::mem::take(&mut self.undo), std::mem::take(&mut self.canvas));
        self.dispose(&undo, &mut canvas);
        self.canvas = canvas;
        let n = self.shown.map_or(0, |n| n + 1);
        let (width, height) = (self.gif.width, self.gif.height);
        let frame = &self.gif.frames[n];
        let area = [frame.x.min(width), frame.y.min(height), (frame.x + frame.width).min(width), (frame.y + frame.height).min(height)];
        self.changed = join(gone, area);
        self.undo = match frame.disposal {
            Disposal::Unspecified | Disposal::Keep => Undo::Nothing,
            Disposal::Background => Undo::Clear(area),
            Disposal::Previous => {
                let mut saved = Vec::with_capacity((area[2] - area[0]) * (area[3] - area[1]) * 4);
                for row in self.rows(area) {
                    saved.extend_from_slice(&self.canvas[row]);
                }
                Undo::PutBack(area, saved)
            }
        };
        let (indexes, whole) = self.gif.indexes(frame);
        if !whole && self.damaged.is_none() {
            self.damaged = Some(n);
        }
        let colours = self.gif.colours(frame);
        for y in area[1]..area[3] {
            let from = &indexes[(y - frame.y) * frame.width..][..area[2] - area[0]];
            let to = &mut self.canvas[(y * width + area[0]) * 4..(y * width + area[2]) * 4];
            for (pixel, index) in to.as_chunks_mut::<4>().0.iter_mut().zip(from) {
                let Some(index) = index.filter(|i| Some(*i) != frame.transparent) else { continue };
                // A place past the end of the table is black.
                let [r, g, b] = colours.get(usize::from(index)).copied().unwrap_or_default();
                *pixel = [r, g, b, 255];
            }
        }
        self.shown = Some(n);
        if n.is_multiple_of(self.every) && n > 0 && self.remembered.last().is_none_or(|(last, ..)| *last < n) {
            self.remembered.push((n, self.canvas.clone(), self.undo.clone()));
        }
    }
}

impl Moving for Composer {
    fn size(&self) -> (usize, usize) {
        (self.gif.width, self.gif.height)
    }

    fn times(&self) -> Vec<u32> {
        self.gif.frames.iter().map(|f| played(f.delay) * 10).collect()
    }

    fn rounds(&self) -> Option<u32> {
        match self.gif.loops {
            None => Some(1),
            Some(0) => None,
            Some(more) => Some(u32::from(more) + 1),
        }
    }

    fn trouble(&self) -> Option<String> {
        self.gif.trouble.clone().or_else(|| self.damaged.map(|n| tf!("Frame {} is damaged: part of it is missing.", n + 1)))
    }

    fn draw(&mut self, frame: usize) -> &[u8] {
        let frame = frame.min(self.gif.frames.len() - 1);
        if self.shown.is_none_or(|shown| shown > frame) || self.shown.is_some_and(|shown| frame - shown > self.every) {
            match self.remembered.iter().rev().find(|(n, ..)| *n <= frame) {
                // What's shown is nearer than anything remembered.
                Some((n, ..)) if self.shown.is_some_and(|shown| shown <= frame && shown >= *n) => {}
                Some((n, canvas, undo)) => {
                    self.canvas.copy_from_slice(canvas);
                    (self.shown, self.undo) = (Some(*n), undo.clone());
                }
                None if self.shown.is_some_and(|shown| shown <= frame) => {}
                None => {
                    self.canvas.fill(0);
                    (self.shown, self.undo) = (None, Undo::Nothing);
                }
            }
        }
        while self.shown != Some(frame) {
            self.step();
        }
        &self.canvas
    }
}

#[cfg(test)]
#[path = "gif_tests.rs"]
mod tests;
