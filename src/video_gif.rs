//! A GIF made from a part of a video: the frames come from the person's own FFmpeg (`ffmpeg`) at the size and rate
//! wanted, cropped and placed as the GIF tool does it (`gif_fit`), and become 256 colours and a GIF here.
//!
//! The colours are found in Oklab, for the whole GIF at once or for each frame. A pixel is drawn again only when it has
//! changed by more than can be seen, so what stands still neither flickers nor takes up room; and the fine dither is
//! the same dots in the same places all the way through, for the same reason.

use crate::ffmpeg;
use crate::gif::{Area, Disposal, join};
use crate::gif_fit::{MOST_SIDE, Progress, Wanted, place};
use crate::gif_tables::{Rule, settle};
use crate::gif_write::{Frame, Writer, pack};
use crate::i18n::{tf, tr};
use crate::quantise::{as_f32, blue_noise, find_palette, nearest, oklab};
use crate::video_play::{Guard, Video, listen};
use std::borrow::Cow;
use std::ffi::OsString;
use std::io::Read;
use std::sync::atomic::Ordering;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dither {
    None,
    /// Blue noise: fine dots that stay where they are.
    Fine,
    /// Floyd and Steinberg's: what each pixel is off by is passed on to those beside it.
    Spread,
}

impl Dither {
    pub const ALL: [Dither; 3] = [Dither::Fine, Dither::Spread, Dither::None];

    pub fn label(self) -> &'static str {
        match self {
            Dither::None => "None",
            Dither::Fine => "Fine dots",
            Dither::Spread => "Floyd-Steinberg",
        }
    }

    pub fn note(self) -> &'static str {
        match self {
            Dither::None => "The smallest file, with bands where colours change slowly",
            Dither::Fine => "Dots that stand still as it plays",
            Dither::Spread => "The truest colours, but its dots crawl where the picture moves, and the file is larger",
        }
    }
}

/// The rates offered, in frames a second. No GIF is shown faster than 50.
pub const RATES: [f64; 9] = [5.0, 8.0, 10.0, 12.0, 15.0, 20.0, 25.0, 30.0, 50.0];

#[derive(Clone, Debug, PartialEq)]
pub struct Choices {
    /// The part of the video, in seconds.
    pub start: f64,
    pub end: f64,
    pub rate: f64,
    /// Each frame has colours of its own, rather than one set for them all.
    pub own_colours: bool,
    pub dither: Dither,
    /// As the file has it: None plays once, 0 goes round for ever, another number is how many more times it plays.
    pub loops: Option<u16>,
}

impl Choices {
    pub fn frames(&self) -> usize {
        ((self.end - self.start) * self.rate).round().max(1.0) as usize
    }
}

/// About how many bytes it will come to, before anything has been made: a moving picture takes near half a byte a pixel.
pub fn guess(wanted: &Wanted, choices: &Choices) -> u64 {
    let each = match choices.dither {
        Dither::None => 0.2,
        Dither::Fine => 0.4,
        Dither::Spread => 0.45,
    };
    ((wanted.width * wanted.height * choices.frames()) as f64 * each) as u64
}

/// Larger than this, it's said to be huge and isn't made until asked for.
pub const HUGE: u64 = 25 << 20;

/// The largest made.
const MOST: usize = 1 << 30;

/// Where the part of the picture that shows goes on the GIF, and what it's scaled to first.
struct Geometry {
    scaled: (usize, usize),
    /// The part of the scaled picture taken: left, top, width, height.
    taken: [usize; 4],
    at: (usize, usize),
}

fn geometry(size: (usize, usize), wanted: &Wanted) -> Result<Geometry, String> {
    let p = place(size, wanted);
    let scaled = ((p.width.round() as usize).max(1), (p.height.round() as usize).max(1));
    if wanted.width == 0 || wanted.height == 0 || wanted.width.max(wanted.height) > MOST_SIDE || scaled.0.max(scaled.1) > MOST_SIDE {
        return Err(tf!("A GIF of {} by {} pixels can't be made here.", wanted.width, wanted.height));
    }
    let axis = |from: f64, length: usize, room: usize| {
        let from = from.round() as i64;
        let (skip, at) = ((-from).max(0) as usize, from.max(0) as usize);
        let skip = skip.min(length - 1);
        let at = at.min(room - 1);
        (skip, at, (length - skip).min(room - at))
    };
    let ((x, left, w), (y, top, h)) = (axis(p.left, scaled.0, wanted.width), axis(p.top, scaled.1, wanted.height));
    Ok(Geometry { scaled, taken: [x, y, w, h], at: (left, top) })
}

fn arguments(video: &Video, geometry: &Geometry, wanted: &Wanted, choices: &Choices, rate: f64) -> Vec<OsString> {
    let Some(picture) = &video.info.picture else { return Vec::new() };
    let mut args: Vec<OsString> = ["-loglevel", "level+error", "-nostats"].map(OsString::from).to_vec();
    args.extend(ffmpeg::decoder_for(picture, &ffmpeg::abilities(&video.tools)));
    // Begun a little early, as the first frame wanted is the one already on the screen at the start.
    let lead = (ffmpeg::held(&video.tools, &video.path, &video.info, choices.start) + 0.05).max(1.0).min(choices.start);
    if choices.start > lead {
        args.extend(["-ss".into(), ffmpeg::seconds(choices.start - lead).into()]);
    }
    args.extend(["-t".into(), ffmpeg::seconds(choices.end - choices.start + lead).into()]);
    args.extend(ffmpeg::input(&video.path));
    let mut filters = vec![format!("fps=fps={rate}:start_time={lead:.6}")];
    let sized = (geometry.scaled != picture.shown_size() || picture.pixel.0 != picture.pixel.1).then_some(geometry.scaled);
    filters.extend(ffmpeg::picture_filters(picture, sized, if wanted.sharp { "neighbor" } else { "lanczos" }));
    let [x, y, w, h] = geometry.taken;
    filters.extend(["format=rgba".into(), format!("crop={w}:{h}:{x}:{y}")]);
    args.extend(["-map".into(), format!("0:{}", picture.index).into(), "-an".into(), "-sn".into(), "-dn".into(), "-vf".into(), filters.join(",").into()]);
    args.extend(["-f", "rawvideo", "-pix_fmt", "rgba", "pipe:1"].map(OsString::from));
    args
}

/// Gives each frame, as large as the GIF, to `each`; at most `most` of them. Returns how many there were.
fn frames(video: &Video, wanted: &Wanted, choices: &Choices, rate: f64, most: usize, guard: &Guard, each: &mut dyn FnMut(usize, &[[u8; 4]]) -> Result<(), String>) -> Result<usize, String> {
    let picture = video.info.picture.as_ref().ok_or_else(|| tr("There's no picture in this file.").to_string())?;
    let geometry = geometry(picture.shown_size(), wanted)?;
    let mut command = ffmpeg::command(&video.tools);
    command.args(arguments(video, &geometry, wanted, choices, rate));
    if let Some(hdr) = picture.hdr {
        command.current_dir(ffmpeg::hdr_table(hdr)?.0);
    }
    let cancelled = || tr("Cancelled.").to_string();
    let (mut out, said) = guard.start(&mut command)?.ok_or_else(cancelled)?;
    let listener = listen(said, std::sync::mpsc::channel().0);
    let ([_, _, w, h], (left, top)) = (geometry.taken, geometry.at);
    let mut bytes = vec![0u8; w * h * 4];
    let spare = wanted.spare.map_or([0; 4], |[r, g, b]| [r, g, b, 255]);
    let mut whole = vec![spare; wanted.width * wanted.height];
    let mut count = 0;
    while count < most && out.read_exact(&mut bytes).is_ok() {
        for (y, row) in bytes.as_chunks::<4>().0.chunks(w).enumerate() {
            let to = &mut whole[(top + y) * wanted.width + left..][..w];
            for (to, from) in to.iter_mut().zip(row) {
                // A GIF's pixel is there or it isn't; FFmpeg's colours aren't mixed with how solid they are.
                *to = if from[3] >= 128 { [from[0], from[1], from[2], 255] } else { spare };
            }
        }
        each(count, &whole)?;
        count += 1;
    }
    if guard.stopped() {
        return Err(cancelled());
    }
    if count == 0 {
        drop(out);
        return Err(ffmpeg::why(&listener.join().unwrap_or_default(), &video.path));
    }
    Ok(count)
}

/// How many pixels are looked at to choose the colours for all the frames, and for one.
const LOOKED_AT: (usize, usize) = (300_000, 12_000);

/// The colours drawn with: up to 255, and a place after them for what isn't drawn.
struct Colours {
    list: Vec<[u8; 3]>,
    labs: Vec<[f32; 3]>,
    /// The nearest to each colour by its top seven bits, filled in as they're met; 256 isn't known yet.
    near: Vec<u16>,
    /// How strong the dither is: about how far apart two neighbouring colours are.
    spread: f32,
}

impl Colours {
    fn find(pixels: &[[f32; 3]]) -> Colours {
        let whole = |c: [f32; 3]| c.map(|v| v.round().clamp(0.0, 255.0) as u8);
        // Few enough are used just as they are; looking for the best would bring close ones together.
        let mut all = std::collections::HashSet::new();
        for pixel in pixels {
            all.insert(whole(*pixel));
            if all.len() > 255 {
                break;
            }
        }
        let mut list = if all.len() <= 255 { all.into_iter().collect() } else { find_palette(pixels, &[None; 255], &whole, None) };
        list.sort_unstable();
        list.dedup();
        let labs = list.iter().map(|c| oklab(as_f32(*c))).collect();
        let mut gaps: Vec<f32> = list.iter().enumerate().map(|(n, a)| list.iter().enumerate().filter(|(m, _)| *m != n).map(|(_, b)| (0..3).map(|c| (f32::from(a[c]) - f32::from(b[c])).powi(2)).sum::<f32>()).fold(f32::MAX, f32::min).sqrt()).collect();
        gaps.sort_by(f32::total_cmp);
        let spread = gaps.get(gaps.len() / 2).copied().unwrap_or(0.0).min(48.0);
        Colours { list, labs, near: vec![256; 1 << 21], spread }
    }

    fn nearest(&mut self, rgb: [f32; 3]) -> u8 {
        let [r, g, b] = rgb.map(|v| v.clamp(0.0, 255.0) as usize >> 1);
        let place = &mut self.near[r << 14 | g << 7 | b];
        if *place == 256 {
            *place = nearest(&self.labs, oklab([r, g, b].map(|v| (v * 2) as f32 + 0.5))).0 as u16;
        }
        *place as u8
    }

    fn table(&self) -> Vec<[u8; 3]> {
        let mut table = self.list.clone();
        table.push([0; 3]);
        table
    }

    /// The place of each pixel that's to be drawn, in `area`; `clear` for the rest.
    fn places(&mut self, pixels: &[[u8; 4]], width: usize, area: Area, drawn: &[bool], dither: Dither) -> Vec<u8> {
        let clear = self.list.len() as u8;
        let wide = area[2] - area[0];
        let mut out = Vec::with_capacity(wide * (area[3] - area[1]));
        let noise = blue_noise();
        // What's passed on to this row and the next, with a place at each end for what falls off.
        let (mut this, mut next) = (vec![[0f32; 3]; wide + 2], vec![[0f32; 3]; wide + 2]);
        for y in area[1]..area[3] {
            for x in 0..wide {
                let at = y * width + area[0] + x;
                if !drawn[at] {
                    out.push(clear);
                    continue;
                }
                let colour = [pixels[at][0], pixels[at][1], pixels[at][2]].map(f32::from);
                let place = match dither {
                    Dither::None => self.nearest(colour),
                    Dither::Fine => {
                        let by = (noise[(y % 64) * 64 + (area[0] + x) % 64] - 0.5) * self.spread;
                        self.nearest(colour.map(|v| v + by))
                    }
                    Dither::Spread => {
                        let mut wanted = colour;
                        (0..3).for_each(|c| wanted[c] = (colour[c] + this[x + 1][c]).clamp(0.0, 255.0));
                        let place = self.nearest(wanted);
                        let got = self.list[usize::from(place)];
                        for c in 0..3 {
                            let off = wanted[c] - f32::from(got[c]);
                            this[x + 2][c] += off * 7.0 / 16.0;
                            next[x][c] += off * 3.0 / 16.0;
                            next[x + 1][c] += off * 5.0 / 16.0;
                            next[x + 2][c] += off / 16.0;
                        }
                        place
                    }
                };
                out.push(place);
            }
            std::mem::swap(&mut this, &mut next);
            next.fill([0.0; 3]);
        }
        out
    }
}

/// How much a colour can change and still be left as it was drawn. Video is never quite still.
const STILL: u8 = 3;

/// A frame worked out and waiting for its time: it lasts until the next that's different.
struct Waiting {
    area: Area,
    places: Vec<u8>,
    clear: u8,
    table: Option<Vec<[u8; 3]>>,
    since: usize,
}

pub fn make(video: &Video, wanted: &Wanted, choices: &Choices, progress: &Progress, guard: &Guard) -> Result<Vec<u8>, String> {
    let (width, height, count) = (wanted.width, wanted.height, choices.frames());
    let size = width * height;
    let see_through = video.info.picture.as_ref().is_some_and(|p| p.see_through);
    // With colours for all, the first half of the work is looking at them.
    let parts = if choices.own_colours { 1 } else { 2 };
    let mut shared = None;
    if !choices.own_colours {
        // No more than a hundred frames, spread along it.
        let rate = choices.rate.min(100.0 / (choices.end - choices.start).max(0.01));
        let some = ((choices.end - choices.start) * rate).round().max(1.0) as usize;
        let every = (size * some).div_ceil(LOOKED_AT.0).max(1);
        let mut looked = Vec::new();
        frames(video, wanted, choices, rate, some, guard, &mut |n, pixels| {
            progress.at(n, some * 2)?;
            looked.extend(pixels.iter().skip(n * 7 % every).step_by(every).filter(|p| p[3] != 0).map(|p| as_f32([p[0], p[1], p[2]])));
            Ok(())
        })?;
        shared = Some(Colours::find(if looked.is_empty() { &[[0.0; 3]] } else { &looked }));
    }
    let table = shared.as_ref().map(Colours::table);
    let mut out = Writer::new(width, height, table.as_deref(), 0, 0, choices.loops);
    let disposal = if see_through { Disposal::Background } else { Disposal::Keep };
    let time = |n: usize| (n as f64 * 100.0 / choices.rate).round() as usize;
    let write = |out: &mut Writer, w: &Waiting, until: usize| {
        let mut left = time(until) - time(w.since);
        // A longer time than a frame can say is said by more of them.
        loop {
            let delay = left.min(usize::from(u16::MAX)) as u16;
            let [x, y, right, bottom] = w.area;
            out.frame(&Frame { x, y, width: right - x, height: bottom - y, delay, disposal, waits: false, transparent: Some(w.clear), table: w.table.as_deref().map(Cow::Borrowed), indexes: Cow::Borrowed(&w.places) });
            left -= usize::from(delay);
            if left < 2 {
                break;
            }
        }
    };
    // Each pixel as it was when it was last drawn.
    let mut truth = vec![[0u8; 4]; size];
    let mut waiting: Option<Waiting> = None;
    let mut drawn = vec![false; size];
    frames(video, wanted, choices, choices.rate, count, guard, &mut |n, pixels| {
        progress.at(count * (parts - 1) + n, count * parts)?;
        let mut area: Area = [0; 4];
        let mut same = true;
        for (at, (now, was)) in pixels.iter().zip(&truth).enumerate() {
            let changed = now[3] != was[3] || (0..3).any(|c| now[c].abs_diff(was[c]) > STILL);
            same &= !changed;
            // A see-through picture is cleared away after each frame, so all of it is drawn each time.
            drawn[at] = if see_through { now[3] != 0 } else { changed };
            if drawn[at] {
                area = join(area, [at % width, at / width, at % width + 1, at / width + 1]);
            }
        }
        if same && waiting.is_some() {
            return Ok(());
        }
        if let Some(w) = waiting.take() {
            write(&mut out, &w, n);
        }
        if n == 0 {
            // Some programs expect the first frame to be the whole picture.
            area = [0, 0, width, height];
        } else if area == [0; 4] {
            area = [0, 0, 1, 1];
        }
        let mut own = None;
        if choices.own_colours {
            let total = drawn.iter().filter(|d| **d).count();
            let every = total.div_ceil(LOOKED_AT.1).max(1);
            let looked: Vec<[f32; 3]> = pixels.iter().zip(&drawn).filter(|(_, d)| **d).step_by(every).map(|(p, _)| as_f32([p[0], p[1], p[2]])).collect();
            own = Some(Colours::find(if looked.is_empty() { &[[0.0; 3]] } else { &looked }));
        }
        let Some(colours) = own.as_mut().or(shared.as_mut()) else { return Ok(()) };
        let mut places = colours.places(pixels, width, area, &drawn, choices.dither);
        let clear = colours.list.len() as u8;
        if !see_through && n > 0 {
            // What hasn't changed can be left out or drawn again; whichever packs smaller. Drawn again it has to come out as it
            // was, which only the same colours and dots give.
            let all = vec![true; size];
            if shared_steady(choices) && let Some(colours) = shared.as_mut() {
                let solid = colours.places(&truth_with(&truth, pixels, &drawn), width, area, &all, choices.dither);
                if pack(&solid, 8).len() < pack(&places, 8).len() {
                    places = solid;
                }
            }
        }
        for (at, now) in pixels.iter().enumerate() {
            if drawn[at] || see_through {
                truth[at] = *now;
            }
        }
        waiting = Some(Waiting { area, places, clear, table: own.map(|c| c.table()), since: n });
        progress.bytes.store(out.len() as u64, Ordering::Relaxed);
        if out.len() > MOST {
            return Err(tr("It has grown past 1 GB, so it was stopped. Make it smaller, shorter or slower.").to_string());
        }
        Ok(())
    })?;
    if let Some(w) = waiting {
        // A last frame that stays on the screen has no more frames after it, so it's given what's left of the time.
        write(&mut out, &w, count);
    }
    // Frames with colours of their own give them up when the ones for all would do.
    let made = out.finish();
    Ok(settle(made, Rule::AsNeeded).unwrap_or_default())
}

/// Whether the same colour in the same place always comes out the same.
fn shared_steady(choices: &Choices) -> bool {
    !choices.own_colours && choices.dither != Dither::Spread
}

/// The picture as it stands once this frame is drawn: what's drawn as it is now, the rest as it was drawn.
fn truth_with(truth: &[[u8; 4]], pixels: &[[u8; 4]], drawn: &[bool]) -> Vec<[u8; 4]> {
    truth.iter().zip(pixels).zip(drawn).map(|((was, now), drawn)| if *drawn { *now } else { *was }).collect()
}

#[cfg(test)]
#[path = "video_gif_tests.rs"]
mod tests;
