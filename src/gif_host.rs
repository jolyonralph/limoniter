//! Crop, resize and trim a GIF (Tools, Pictures and colour, and the button on a GIF's preview): the size or shape
//! wanted, how the picture is made to fit it, and which part is kept, shown moving with what's cut off dimmed; and the
//! clip of it that's kept, from one frame to another. The work is
//! `gif_fit`'s, done on a thread of its own as the choices change, so the size in bytes is there to see before saving.
//!
//! Make a GIF from a video is the same box with the video playing in it, its clip in seconds, and how many frames a
//! second, how often it plays and how its colours are chosen besides (`video_gif`).

use super::*;
use crate::clip_bar;
use crate::ffmpeg;
use crate::gif::Gif;
use crate::gif_fit::{self as gf, How, Progress, Wanted};
use crate::i18n::{tf, tr};
use crate::moving::{Player, chequers};
use crate::picture_resize::size_text;
use crate::video_gif::{self, Dither};
use crate::video_play::{Guard, Opening};
use egui::{Color32, Rect, pos2, vec2};
use std::sync::atomic::Ordering;
use std::sync::mpsc::Receiver;

/// The shape the size keeps to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Shape {
    /// Any width and height.
    Free,
    /// The picture's own.
    Own,
    Ratio(f64, f64),
    /// What's typed beside it.
    Typed,
}

const RATIOS: [(f64, f64); 5] = [(1.0, 1.0), (4.0, 3.0), (3.0, 2.0), (16.0, 9.0), (9.0, 16.0)];

impl Shape {
    fn label(self) -> String {
        match self {
            Shape::Free => tr("Any").to_string(),
            Shape::Own => tr("The picture's own").to_string(),
            Shape::Ratio(a, b) => format!("{a}:{b}"),
            Shape::Typed => tr("Typed").to_string(),
        }
    }
}

/// The nine places, by row, with their names.
const PLACES: [[&str; 3]; 3] = [["Top left", "Top", "Top right"], ["Left", "Middle", "Right"], ["Bottom left", "Bottom", "Bottom right"]];

/// All that's chosen: the size and place, and for a video what becomes of its time and colours.
#[derive(Clone, Debug, PartialEq)]
struct Order {
    wanted: Wanted,
    video: Option<video_gif::Choices>,
}

/// The thread at work on one set of choices.
struct Job {
    order: Order,
    /// Stops the FFmpeg that reads a video.
    guard: Arc<Guard>,
    progress: Arc<Progress>,
    result: Receiver<Result<Vec<u8>, String>>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.progress.stop.store(true, Ordering::Relaxed);
        self.guard.end();
    }
}

/// What the new GIF is made of.
enum Of {
    Gif { gif: Gif, player: Box<Player> },
    Video { player: Box<crate::video_play::Player>, choices: video_gif::Choices },
}

/// The GIF being cropped, or the video.
struct Source {
    name: String,
    path: Option<PathBuf>,
    /// Its width and height.
    size: (usize, usize),
    of: Of,
}

pub(super) struct GifBox {
    source: Option<Source>,
    /// Why there's nothing to crop, if a file was tried.
    problem: String,
    pub(super) wanted: Wanted,
    pub(super) shape: Shape,
    typed: String,
    colour: [u8; 3],
    job: Option<Job>,
    made: Option<(Order, Result<Vec<u8>, String>)>,
    /// Some of the frames made had more colours than fit, so the nearest were used.
    fewer: bool,
    /// Choices whose work was cancelled, so it isn't started again by itself.
    cancelled: Option<Order>,
    /// Choices that make a huge GIF, which was asked for all the same.
    anyway: Option<Order>,
    /// The choices as last seen, and when they changed: the work waits for a pause in the changes.
    seen: (Order, f64),
    /// The box is for a video, whether or not there's one in it yet.
    video: bool,
    /// A video being read, and where in it to start.
    opening: Option<(PathBuf, Opening, f64)>,
    /// Saving over the original waits for an answer.
    over: Option<PathBuf>,
    said: String,
    /// The GIF in front is to be taken in when the box is next drawn, and then these choices made for a picture of it.
    take_front: bool,
    step: Option<String>,
}

/// How long the choices have to stay the same before the work starts, in seconds.
const PAUSE: f64 = 0.3;

impl GifBox {
    fn new() -> GifBox {
        let wanted = Wanted { width: 80, height: 80, how: How::Fill, at: [0.5, 0.5], sharp: false, spare: None, join: false, clip: None, one_palette: false };
        GifBox { source: None, problem: String::new(), seen: (Order { wanted: wanted.clone(), video: None }, 0.0), wanted, anyway: None, video: false, opening: None, shape: Shape::Free, typed: "21:9".into(), colour: [255; 3], job: None, made: None, fewer: false, cancelled: None, over: None, said: String::new(), take_front: false, step: None }
    }

    /// Forgets the last picture and all that was made of it.
    fn clear(&mut self) {
        self.source = None;
        self.opening = None;
        self.anyway = None;
        self.job = None;
        self.made = None;
        self.cancelled = None;
        self.over = None;
        self.said.clear();
        self.problem.clear();
        self.wanted.clip = None;
    }

    /// Starts reading a video, to make a GIF of a part of it from this time on.
    fn open_video(&mut self, ctx: &Context, tools: ffmpeg::Tools, path: PathBuf, at: f64) {
        self.clear();
        self.video = true;
        let opening = Opening::start(tools, &path, ctx);
        self.opening = Some((path, opening, at));
    }

    /// Takes in a video that has been read, with choices that suit it.
    fn take_video(&mut self) {
        let Some((path, mut opening, at)) = self.opening.take() else { return };
        opening.poll(at);
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        match opening {
            Opening::Asking(..) => self.opening = Some((path, opening, at)),
            Opening::Failed(why) => self.problem = format!("{name}: {why}"),
            Opening::Ready(mut player) => {
                let Some(picture) = player.video.info.picture.clone() else {
                    self.problem = tf!("{name} has no picture, only sound.");
                    return;
                };
                let (size, length) = (picture.shown_size(), player.length());
                player.silent = true;
                player.looping = true;
                // A short one whole, and five seconds of a longer one from where it was: a GIF soon grows large.
                let (start, end) = if length <= SHORT { (0.0, length) } else { let start = at.min(length - 1.0); (start, (start + 5.0).min(length)) };
                player.part = Some((start, end)).filter(|p| *p != (0.0, length));
                self.wanted.sharp = false;
                (self.wanted.width, self.wanted.height) = no_larger(size, USUAL_SIDE);
                (self.wanted.how, self.wanted.at, self.wanted.join, self.shape) = (How::Fill, [0.5; 2], false, Shape::Own);
                let rate = video_gif::RATES.into_iter().rfind(|r| *r <= picture.rate.clamp(5.0, 15.0) + 0.5).unwrap_or(10.0);
                let choices = video_gif::Choices { start, end, rate, own_colours: false, dither: Dither::Fine, loops: Some(0) };
                self.source = Some(Source { name, path: Some(path), size, of: Of::Video { player, choices } });
            }
        }
    }

    fn open(&mut self, ctx: &Context, name: String, path: Option<PathBuf>, bytes: Vec<u8>) {
        self.clear();
        self.video = false;
        match crate::gif::read(bytes) {
            Ok(gif) => {
                let small = gif.width <= 320 && gif.height <= 320;
                self.wanted.sharp = small && crate::gif::first_frame(&gif.bytes).is_ok_and(|(_, rgba)| gf::is_pixel_art(gif.width, gif.height, &rgba));
                (self.wanted.width, self.wanted.height) = (gif.width, gif.height);
                self.shape = Shape::Free;
                let mut player = Player::new(ctx, Box::new(crate::gif::Composer::new(gif.clone())));
                player.own_line = true;
                self.source = Some(Source { name, path, size: (gif.width, gif.height), of: Of::Gif { gif, player: Box::new(player) } });
            }
            Err(why) => {
                self.source = None;
                self.problem = format!("{name}: {why}");
            }
        }
    }

    /// The shape as a ratio, if the size keeps to one.
    fn ratio(&self) -> Option<(f64, f64)> {
        match self.shape {
            Shape::Free => None,
            Shape::Own => self.source.as_ref().map(|s| (s.size.0 as f64, s.size.1 as f64)),
            Shape::Ratio(a, b) => Some((a, b)),
            Shape::Typed => gf::ratio(&self.typed),
        }
    }

    /// The largest size of the shape chosen that the picture holds.
    pub(super) fn size_from_shape(&mut self) {
        if let (Some(ratio), Some(s)) = (self.ratio(), &self.source) {
            let largest = gf::largest(s.size, ratio);
            // A video's whole size makes a GIF of hundreds of megabytes, so it stays about as large as it was.
            let side = self.wanted.width.max(self.wanted.height);
            (self.wanted.width, self.wanted.height) = if matches!(s.of, Of::Video { .. }) { no_larger(largest, side) } else { largest };
        }
    }

    /// The result, if it's for the choices as they are.
    fn result(&self) -> Option<&Result<Vec<u8>, String>> {
        self.made.as_ref().filter(|(order, _)| order.wanted == self.wanted && order.video.as_ref() == self.video_choices()).map(|(_, made)| made)
    }

    fn video_choices(&self) -> Option<&video_gif::Choices> {
        match &self.source.as_ref()?.of {
            Of::Video { choices, .. } => Some(choices),
            Of::Gif { .. } => None,
        }
    }

    fn order(&self) -> Order {
        Order { wanted: self.wanted.clone(), video: self.video_choices().cloned() }
    }

    fn start(&mut self, ctx: &Context) {
        let Some(source) = &self.source else { return };
        let (order, progress, guard) = (self.order(), Arc::new(Progress::default()), Guard::new());
        let (send, result) = std::sync::mpsc::channel();
        self.job = Some(Job { order: order.clone(), guard: guard.clone(), progress: progress.clone(), result });
        self.cancelled = None;
        let ctx = ctx.clone();
        match &source.of {
            Of::Gif { gif, .. } => {
                let gif = gif.clone();
                std::thread::spawn(move || {
                    let _ = send.send(gf::make(&gif, &order.wanted, &progress));
                    ctx.request_repaint();
                });
            }
            Of::Video { player, choices } => {
                let (video, choices) = (player.video.clone(), choices.clone());
                std::thread::spawn(move || {
                    let _ = send.send(video_gif::make(&video, &order.wanted, &choices, &progress, &guard));
                    ctx.request_repaint();
                });
            }
        }
    }

    /// Takes in finished work, and starts it when the choices have settled.
    fn work(&mut self, ctx: &Context) {
        if let Some(job) = &self.job {
            match job.result.try_recv() {
                Ok(made) => {
                    self.fewer = job.progress.fewer.load(Ordering::Relaxed);
                    self.made = Some((job.order.clone(), made));
                    self.job = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.made = Some((job.order.clone(), Err(tr("It couldn't be made.").to_string())));
                    self.job = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        let order = self.order();
        if self.job.as_ref().is_some_and(|job| job.order != order) {
            self.job = None;
        }
        let now = ctx.input(|i| i.time);
        if self.seen.0 != order {
            self.seen = (order.clone(), now);
            self.over = None;
            // One that'll be huge, and take long to make, is only made when asked for.
            if order.video.as_ref().is_some_and(|c| video_gif::guess(&order.wanted, c) > video_gif::HUGE) && self.anyway.as_ref() != Some(&order) {
                self.cancelled = Some(order.clone());
            }
        }
        if self.source.is_some() && self.job.is_none() && self.result().is_none() && self.cancelled.as_ref() != Some(&order) {
            let left = self.seen.1 + if order.video.is_some() { PAUSE * 2.0 } else { PAUSE } - now;
            if left <= 0.0 { self.start(ctx) } else { ctx.request_repaint_after(Duration::from_secs_f64(left)) }
        }
        if self.job.is_some() {
            // The bar moves ten times a second.
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    /// Choices written down, for a picture of the box: "80x80", "top", "fit", "crop", "stretch", "white", "one" (palette), a shape such
    /// as "16:9", or the frames kept, "3-9", with "/" between them.
    pub(super) fn choose(&mut self, choices: &str) {
        for part in choices.split('/') {
            let place = (0..9).map(|n| (n / 3, n % 3)).find(|&(row, col)| PLACES[row][col].eq_ignore_ascii_case(part));
            match part {
                "fit" => self.wanted.how = How::Fit,
                "crop" => self.wanted.how = How::Crop,
                "stretch" => self.wanted.how = How::Stretch,
                "one" => self.wanted.one_palette = true,
                "white" => (self.wanted.spare, self.colour) = (Some([255; 3]), [255; 3]),
                _ if place.is_some() => {
                    let (row, col) = place.unwrap_or_default();
                    self.wanted.at = [col as f64 / 2.0, row as f64 / 2.0];
                }
                _ => {
                    if let Some((first, last)) = part.split_once('-').and_then(|(a, b)| Some((a.parse::<usize>().ok()?, b.parse::<usize>().ok()?))) {
                        self.set_clip((first.saturating_sub(1), last.saturating_sub(1)));
                    } else if let Some((w, h)) = part.split_once('x') {
                        (self.wanted.width, self.wanted.height) = (w.parse().unwrap_or(80), h.parse().unwrap_or(80));
                    } else if let Some((w, h)) = gf::ratio(part) {
                        self.shape = Shape::Ratio(w, h);
                        self.size_from_shape();
                    }
                }
            }
        }
    }

    /// Keeps the frames from one to another, both included.
    pub(super) fn set_clip(&mut self, clip: (usize, usize)) {
        let Some(Source { of: Of::Gif { gif, player }, .. }) = &mut self.source else { return };
        let end = gif.frames.len() - 1;
        self.wanted.clip = Some((clip.0.min(end), clip.1.min(end))).filter(|c| *c != (0, end) && c.0 <= c.1);
        player.clip = self.wanted.clip;
    }

    /// The name the new GIF is given: the old one's, with the new size and the frames kept.
    fn new_name(&self) -> String {
        let stem = self.source.as_ref().and_then(|s| Path::new(&s.name).file_stem()).map_or_else(|| "picture".into(), |s| s.to_string_lossy().into_owned());
        if self.video_choices().is_some() {
            return stem + ".gif";
        }
        let mut name = stem;
        if self.source.as_ref().is_none_or(|s| self.wanted.clip.is_none() || s.size != (self.wanted.width, self.wanted.height)) {
            name += &format!("-{}x{}", self.wanted.width, self.wanted.height);
        }
        if let Some((first, last)) = self.wanted.clip {
            name += &format!("-frames-{}-{}", first + 1, last + 1);
        }
        name + ".gif"
    }
}

/// A video no longer than this becomes a GIF whole, to begin with: so many seconds.
const SHORT: f64 = 10.0;

/// The longer side a GIF from a video has to begin with.
const USUAL_SIDE: usize = 480;

/// A size brought down so that its longer side is no more than this.
fn no_larger((w, h): (usize, usize), side: usize) -> (usize, usize) {
    let scale = (side as f64 / w.max(h).max(1) as f64).min(1.0);
    let to = |v: usize| ((v as f64 * scale).round() as usize).max(1);
    (to(w), to(h))
}

/// What was clicked.
#[derive(Default)]
struct Asked {
    choose: bool,
    front: bool,
    save: bool,
    open: bool,
    over: Option<bool>,
    close: bool,
}

impl Limoniter {
    /// Opens the box on the GIF in front, if there is one.
    pub(super) fn open_gif_box(&mut self) {
        let b = self.gif_box.get_or_insert_with(|| Box::new(GifBox::new()));
        (b.take_front, b.video) = (true, false);
    }

    /// Opens the box to make a GIF from a video: the one in front, if it is one.
    pub(super) fn open_video_gif_box(&mut self) {
        let b = self.gif_box.get_or_insert_with(|| Box::new(GifBox::new()));
        (b.take_front, b.video) = (true, true);
    }

    /// Takes a video into the box, from where its preview has got to.
    fn video_into_box(&mut self, b: &mut GifBox, ctx: &Context, path: PathBuf) {
        self.videos.pause();
        let at = self.videos.place_of(&path).unwrap_or(0.0);
        if let Some(tools) = ffmpeg::find() {
            b.open_video(ctx, tools, path, at);
        }
    }

    /// Whether the box is still working on what it shows, for a picture of it to wait for.
    pub(super) fn gif_box_busy(&self) -> bool {
        self.gif_box.as_ref().is_some_and(|b| b.take_front || b.opening.is_some() || (b.source.is_some() && b.result().is_none() && b.cancelled.is_none()))
    }

    fn gif_in_front(&self) -> Option<(String, Option<PathBuf>, Vec<u8>)> {
        if self.no_file() || self.docs[self.active].picture != Some(crate::pictures::Format::Gif) {
            return None;
        }
        let doc = &self.docs[self.active];
        // A file opened out of an image is named for where it came from; its own name is the last part.
        let whole = doc.path_or_name().file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let name = whole.rsplit('\u{203A}').next().unwrap_or(&whole).trim().to_string();
        Some((name, doc.path.clone(), self.document_bytes()))
    }

    pub(super) fn gif_window(&mut self, ctx: &Context) {
        let Some(mut b) = self.gif_box.take() else { return };
        let title = if b.video { tr("Make a GIF from a video") } else { tr("Crop, resize and trim a GIF") };
        if b.video && ffmpeg::find().is_none() {
            if self.ffmpeg_missing_window(ctx, title) {
                self.gif_box = Some(b);
            }
            return;
        }
        if std::mem::take(&mut b.take_front) {
            if b.video {
                match self.video_in_front() {
                    Some(path) => self.video_into_box(&mut b, ctx, path),
                    // A GIF that was in it isn't a video.
                    None if b.video_choices().is_none() => b.clear(),
                    None => {}
                }
            } else if let Some((name, path, bytes)) = self.gif_in_front() {
                b.open(ctx, name, path, bytes);
            } else if b.video_choices().is_some() {
                b.clear();
            }
        }
        b.take_video();
        if b.opening.is_none()
            && let Some(step) = b.step.take()
        {
            b.choose(&step);
        }
        b.work(ctx);
        let in_front = if b.video { self.video_in_front().is_some() } else { !self.no_file() && self.docs[self.active].picture == Some(crate::pictures::Format::Gif) };
        let mut open = true;
        let mut asked = Asked::default();
        crate::fit::Dialog::new(title).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show_with_buttons(ctx, |ui, part| match part {
            crate::fit::Part::Body => box_ui(ui, &mut b, in_front, &mut asked),
            crate::fit::Part::Buttons => buttons_ui(ui, &b, &mut asked),
        });
        if asked.front && b.video {
            if let Some(path) = self.video_in_front() {
                self.video_into_box(&mut b, ctx, path);
            }
        } else if asked.front
            && let Some((name, path, bytes)) = self.gif_in_front()
        {
            b.open(ctx, name, path, bytes);
        }
        if asked.choose && b.video {
            if let Some(path) = crate::sys_dialogs::file_dialog().set_title(tr("Choose a video")).add_filter(tr("Videos"), &ffmpeg::ENDINGS).add_filter(tr("All files"), &["*"]).pick_file() {
                self.video_into_box(&mut b, ctx, path);
            }
        } else if asked.choose
            && let Some(path) = crate::sys_dialogs::file_dialog().set_title(tr("Choose a GIF")).add_filter(tr("GIF picture"), &["gif"]).add_filter(tr("All files"), &["*"]).pick_file()
        {
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            match std::fs::read(&path) {
                Ok(bytes) => b.open(ctx, name, Some(path), bytes),
                Err(e) => b.said = tf!("Couldn't open {}.\n\n{e}", path.display()),
            }
        }
        if asked.save {
            let mut picker = crate::sys_dialogs::file_dialog().set_title(tr("Save the new GIF")).set_file_name(b.new_name()).add_filter(tr("GIF picture"), &["gif"]);
            if let Some(folder) = b.source.as_ref().and_then(|s| s.path.as_deref()).and_then(Path::parent) {
                picker = picker.set_directory(folder);
            }
            if let Some(path) = picker.save_file() {
                save_gif(&mut b, path, false);
            }
        }
        match asked.over {
            Some(true) => {
                if let Some(path) = b.over.take() {
                    save_gif(&mut b, path, true);
                }
            }
            Some(false) => b.over = None,
            None => {}
        }
        if asked.open
            && let Some(Ok(bytes)) = b.result()
        {
            self.open_bytes_as_new(&b.new_name(), bytes.clone());
        }
        if open && !asked.close && !ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.gif_box = Some(b);
        }
    }

    /// The box at a setting, for a picture of it, as [`GifBox::choose`] takes it.
    pub(super) fn gif_screenshot_step(&mut self, value: &str, video: bool) {
        if video { self.open_video_gif_box() } else { self.open_gif_box() }
        if let Some(b) = &mut self.gif_box {
            b.step = Some(value.to_string());
        }
    }
}

/// Writes the new GIF; over the original only when that has been agreed to.
fn save_gif(b: &mut GifBox, path: PathBuf, agreed: bool) {
    let original = b.source.as_ref().and_then(|s| s.path.as_deref()).is_some_and(|p| same_path(p, &path));
    if original && !agreed {
        b.over = Some(path);
        return;
    }
    let Some(Ok(bytes)) = b.result() else { return };
    b.said = match codec::write_file(&path, bytes) {
        Ok(()) => tf!("Saved {}", path.display()),
        Err(e) => tf!("Couldn't save {}.\n\n{e}", path.display()),
    };
}

fn box_ui(ui: &mut Ui, b: &mut GifBox, in_front: bool, asked: &mut Asked) {
    ui.horizontal(|ui| {
        match &b.source {
            Some(Source { name, size, of: Of::Video { player, .. }, .. }) => {
                ui.label(tf!("{name}: {} \u{D7} {}, {}", size.0, size.1, ffmpeg::time_text(player.length())));
            }
            None if let Some((_, opening, _)) = &b.opening => {
                ui.spinner();
                ui.label(opening.waiting());
            }
            Some(s @ Source { of: Of::Gif { gif: g, .. }, .. }) => {
                ui.label(if g.moves() {
                    tf!("{}: {} \u{D7} {}, {} frames, {:.2} seconds", s.name, g.width, g.height, g.frames.len(), f64::from(g.length()) / 100.0)
                } else {
                    tf!("{}: {} \u{D7} {}, one frame", s.name, g.width, g.height)
                });
            }
            None if b.problem.is_empty() => {
                ui.label(if b.video { tr("Choose the video to make a GIF from.") } else { tr("Choose the GIF to crop, resize or trim.") });
            }
            None => {
                ui.colored_label(ui.visuals().warn_fg_color, &b.problem);
            }
        }
        asked.choose = ui.button(if b.video { tr("Choose a video\u{2026}") } else { tr("Choose a GIF\u{2026}") }).clicked();
        asked.front = in_front && ui.button(tr("Use the one in front")).clicked();
    });
    let trouble = b.source.as_ref().map(|s| match &s.of {
        Of::Gif { player, .. } => player.trouble.clone(),
        Of::Video { player, .. } => player.trouble.clone(),
    });
    let Some(trouble) = trouble else {
        return result_ui(ui, b, asked);
    };
    if let Some(trouble) = trouble {
        ui.colored_label(ui.visuals().warn_fg_color, trouble);
    }
    ui.add_space(4.0);
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(VIEW.x);
            view_ui(ui, b);
            match &mut b.source {
                Some(Source { of: Of::Gif { player, .. }, .. }) => player.controls(ui, false),
                Some(Source { of: Of::Video { player, .. }, .. }) => video_host::controls(player, ui, None),
                None => {}
            }
            clip_ui(ui, b);
            video_clip_ui(ui, b);
        });
        ui.add_space(14.0);
        ui.vertical(|ui| {
            ui.set_width(300.0);
            choices_ui(ui, b);
        });
    });
    ui.add_space(4.0);
    result_ui(ui, b, asked);
}

/// The room the moving picture has in the box.
const VIEW: egui::Vec2 = vec2(380.0, 300.0);

/// The picture as it moves, with the box that's kept drawn on it and the rest dimmed. Dragging moves the box.
fn view_ui(ui: &mut Ui, b: &mut GifBox) {
    let (room, response) = ui.allocate_exact_size(VIEW, egui::Sense::drag());
    let Some(source) = &mut b.source else { return };
    let size = source.size;
    let (tw, th) = (b.wanted.width as f64, b.wanted.height as f64);
    let place = gf::place(size, &b.wanted);
    // Everything there is to show, in the new picture's pixels: the box, and the picture where it goes on it.
    let (left, top) = (place.left.min(0.0), place.top.min(0.0));
    let (right, bottom) = ((place.left + place.width).max(tw), (place.top + place.height).max(th));
    let scale = (f64::from(room.width() - 4.0) / (right - left)).min(f64::from(room.height() - 4.0) / (bottom - top));
    let corner = room.center() - vec2(((right - left) * scale) as f32, ((bottom - top) * scale) as f32) / 2.0;
    let at = |x: f64, y: f64| pos2(corner.x + ((x - left) * scale) as f32, corner.y + ((y - top) * scale) as f32);
    let kept = Rect::from_min_max(at(0.0, 0.0), at(tw, th));
    let picture = Rect::from_min_max(at(place.left, place.top), at(place.left + place.width, place.top + place.height));
    if response.dragged() {
        let by = response.drag_delta();
        for (n, (by, spare)) in [(by.x, place.width - tw), (by.y, place.height - th)].into_iter().enumerate() {
            if spare.abs() > 1e-6 {
                b.wanted.at[n] = (b.wanted.at[n] + f64::from(by) / scale / spare.abs()).clamp(0.0, 1.0);
            }
        }
    }
    let response = if (place.width, place.height) == (tw, th) { response } else { response.on_hover_cursor(egui::CursorIcon::Move).on_hover_text(tr("Drag to choose the part that's kept")) };
    crate::access::called(response, "The part that's kept");
    let painter = ui.painter().with_clip_rect(room.intersect(ui.clip_rect()));
    chequers(&painter, kept);
    if let Some([r, g, b]) = b.wanted.spare {
        painter.rect_filled(kept, 0.0, Color32::from_rgb(r, g, b));
    }
    chequers(&painter, picture);
    match &mut source.of {
        Of::Gif { player, .. } => {
            player.set_smooth(!b.wanted.sharp && (place.width, place.height) != (size.0 as f64, size.1 as f64));
            player.paint(ui, picture);
        }
        Of::Video { player, .. } => player.paint(ui, picture),
    }
    let dim = Color32::from_black_alpha(165);
    let outside = [
        Rect::from_min_max(picture.min, pos2(picture.max.x, kept.min.y)),
        Rect::from_min_max(pos2(picture.min.x, kept.max.y), picture.max),
        Rect::from_min_max(pos2(picture.min.x, picture.min.y.max(kept.min.y)), pos2(kept.min.x, picture.max.y.min(kept.max.y))),
        Rect::from_min_max(pos2(kept.max.x, picture.min.y.max(kept.min.y)), pos2(picture.max.x, picture.max.y.min(kept.max.y))),
    ];
    for rect in outside {
        if rect.is_positive() {
            painter.rect_filled(rect, 0.0, dim);
        }
    }
    // Black round white, to be seen on any picture.
    painter.rect_stroke(kept, 0.0, egui::Stroke::new(2.0, Color32::BLACK), egui::StrokeKind::Outside);
    painter.rect_stroke(kept, 0.0, egui::Stroke::new(1.0, Color32::WHITE), egui::StrokeKind::Outside);
}

/// When a frame is first shown, in hundredths of a second from the start.
fn begins_at(gif: &Gif, frame: usize) -> u32 {
    gif.frames[..frame].iter().map(|f| crate::gif::played(f.delay)).sum()
}

/// A frame as it's typed: its number, or a time ("1.5 s" or "0:01.5") for the one shown then.
fn read_frame(gif: &Gif, text: &str) -> Option<usize> {
    let text = text.split('(').next()?.trim().replace(',', ".");
    let end = gif.frames.len() - 1;
    if text.contains(':') || text.ends_with('s') {
        let seconds = text.trim_end_matches('s').trim().split(':').try_fold(0.0, |sum, part| Some(sum * 60.0 + part.trim().parse::<f64>().ok()?))?;
        return Some((0..=end).rfind(|&n| f64::from(begins_at(gif, n)) <= seconds * 100.0 + 1e-6).unwrap_or(0));
    }
    Some((text.parse::<f64>().ok()? as usize).saturating_sub(1).min(end))
}

/// The clip that's kept: its ends on the line and as numbers, and how long it is.
fn clip_ui(ui: &mut Ui, b: &mut GifBox) {
    let Some(Source { of: Of::Gif { gif, player }, .. }) = &mut b.source else { return };
    if !gif.moves() {
        return;
    }
    let (gif, end) = (gif.clone(), gif.frames.len() - 1);
    let words = |n: f64| format!("{} ({:.2} s)", n as usize + 1, f64::from(begins_at(&gif, (n as usize).min(end))) / 100.0);
    let read = |text: &str| read_frame(&gif, text).map(|n| n as f64);
    let scale = clip_bar::Scale { end: end as f64, step: 1.0, lasts: 0.0, words: &words, read: &read, all: "All frames" };
    let (first, last) = b.wanted.clip.unwrap_or((0, end));
    let (mut clip, at) = ((first as f64, last as f64), player.frame as f64);
    let go = clip_bar::line(ui, &scale, &mut clip, at);
    let go = clip_bar::choices(ui, &scale, &mut clip, at).or(go);
    if let Some(to) = go {
        player.go_to(to as usize);
    }
    let (first, last) = (clip.0 as usize, clip.1 as usize);
    let seconds = f64::from(begins_at(&gif, last) + crate::gif::played(gif.frames[last].delay) - begins_at(&gif, first)) / 100.0;
    ui.label(RichText::new(tf!("The clip: {} of {} frames, {seconds:.2} seconds", last + 1 - first, end + 1)).color(crate::theme::text_dim()).size(12.5));
    b.set_clip((first, last));
}

/// The part of a video that's kept, by its times.
fn video_clip_ui(ui: &mut Ui, b: &mut GifBox) {
    let now = ui.input(|i| i.time);
    let Some(Source { of: Of::Video { player, choices }, .. }) = &mut b.source else { return };
    let end = player.length();
    let lasts = player.video.info.picture.as_ref().map_or(0.0, |p| 1.0 / p.rate.max(1.0));
    let words = |t: f64| ffmpeg::time_text(t);
    let scale = clip_bar::Scale { end, step: 0.01, lasts, words: &words, read: &ffmpeg::read_time, all: "All of it" };
    let (mut clip, at) = ((choices.start, choices.end), player.position(now));
    let go = clip_bar::line(ui, &scale, &mut clip, at);
    let go = clip_bar::choices(ui, &scale, &mut clip, at).or(go);
    if clip != (choices.start, choices.end) {
        // A part with no length shows one frame.
        (choices.start, choices.end) = (clip.0, clip.1.max(clip.0 + 0.01));
        player.part = Some(clip).filter(|c| *c != (0.0, end));
    }
    if let Some(to) = go {
        player.go_to(to, ui.ctx());
    }
    ui.label(RichText::new(tf!("The clip: {}, {} frames", ffmpeg::time_text(choices.end - choices.start), choices.frames())).color(crate::theme::text_dim()).size(12.5));
}

/// How many frames a second, how often it plays, and its colours.
fn video_choices_ui(ui: &mut Ui, c: &mut video_gif::Choices) {
    egui::Grid::new("gif-video").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
        ui.label(tr("Frames a second"));
        egui::ComboBox::from_id_salt("gif-rate").width(70.0).selected_text(c.rate.to_string()).show_ui(ui, |ui| {
            for rate in video_gif::RATES {
                ui.selectable_value(&mut c.rate, rate, rate.to_string());
            }
        }).response.on_hover_text(tr("Fewer make a smaller file, more a smoother one. No GIF is shown faster than 50"));
        ui.end_row();
        ui.label(tr("Plays"));
        let plays = |loops: Option<u16>| match loops {
            None => tr("Once").to_string(),
            Some(0) => tr("For ever").to_string(),
            Some(n) => tf!("{} times", u32::from(n) + 1),
        };
        egui::ComboBox::from_id_salt("gif-loops").width(110.0).selected_text(plays(c.loops)).show_ui(ui, |ui| {
            for loops in [Some(0), None, Some(1), Some(2), Some(4), Some(9)] {
                ui.selectable_value(&mut c.loops, loops, plays(loops));
            }
        });
        ui.end_row();
        ui.label(tr("Colours"));
        ui.horizontal(|ui| {
            ui.radio_value(&mut c.own_colours, false, tr("One set")).on_hover_text(tr("The same 256 for the whole GIF: smaller, steady as it plays, and right on simple devices that show a frame's own colours wrongly"));
            ui.radio_value(&mut c.own_colours, true, tr("Each frame's own")).on_hover_text(tr("Truer where the picture changes a lot, and a larger file"));
        });
        ui.end_row();
        ui.label(tr("Dither"));
        egui::ComboBox::from_id_salt("gif-dither").width(130.0).selected_text(tr(c.dither.label())).show_ui(ui, |ui| {
            for dither in Dither::ALL {
                ui.selectable_value(&mut c.dither, dither, tr(dither.label())).on_hover_text(tr(dither.note()));
            }
        }).response.on_hover_text(tr("Dots of two colours that look like one between them"));
        ui.end_row();
    });
}

fn choices_ui(ui: &mut Ui, b: &mut GifBox) {
    egui::Grid::new("gif-size").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
        ui.label(tr("Shape"));
        ui.horizontal(|ui| {
            let was = b.shape;
            egui::ComboBox::from_id_salt("gif-shape").selected_text(b.shape.label()).show_ui(ui, |ui| {
                let shapes = [Shape::Free, Shape::Own].into_iter().chain(RATIOS.map(|(a, b)| Shape::Ratio(a, b))).chain([Shape::Typed]);
                for shape in shapes {
                    ui.selectable_value(&mut b.shape, shape, shape.label());
                }
            });
            let mut changed = b.shape != was;
            if b.shape == Shape::Typed {
                let field = ui.add(egui::TextEdit::singleline(&mut b.typed).desired_width(60.0)).on_hover_text(tr("Across and down, such as 21:9, or a number such as 1.85"));
                changed |= crate::access::called(field, "Shape").changed();
                if gf::ratio(&b.typed).is_none() {
                    ui.colored_label(ui.visuals().warn_fg_color, tr("Such as 21:9"));
                }
            }
            if changed {
                b.size_from_shape();
            }
        });
        ui.end_row();
        ui.label(tr("Size"));
        ui.horizontal(|ui| {
            let ratio = b.ratio();
            let w = ui.add(egui::DragValue::new(&mut b.wanted.width).range(1..=gf::MOST_SIDE));
            let wide = crate::access::called(w, "Width").changed();
            ui.label("\u{D7}");
            let h = ui.add(egui::DragValue::new(&mut b.wanted.height).range(1..=gf::MOST_SIDE).suffix(" px"));
            let high = crate::access::called(h, "Height").changed();
            if let Some((across, down)) = ratio {
                let other = |v: usize, by: f64| ((v as f64 * by).round() as usize).clamp(1, gf::MOST_SIDE);
                if wide {
                    b.wanted.height = other(b.wanted.width, down / across);
                } else if high {
                    b.wanted.width = other(b.wanted.height, across / down);
                }
            }
        });
        ui.end_row();
    });
    ui.add_space(6.0);
    ui.strong(tr("How"));
    for how in How::ALL {
        ui.radio_value(&mut b.wanted.how, how, tr(how.label())).on_hover_text(tr(how.note()));
    }
    ui.add_space(6.0);
    let Some(size) = b.source.as_ref().map(|s| s.size) else { return };
    let place = gf::place(size, &b.wanted);
    let (tw, th) = (b.wanted.width as f64, b.wanted.height as f64);
    let spare = place.width < tw || place.height < th;
    ui.add_enabled_ui((place.width, place.height) != (tw, th), |ui| {
        ui.strong(if spare { tr("Where it goes") } else { tr("Which part is kept") });
        egui::Grid::new("gif-places").min_col_width(26.0).spacing([2.0, 2.0]).show(ui, |ui| {
            for (row, names) in PLACES.iter().enumerate() {
                for (col, name) in names.iter().enumerate() {
                    let at = [col as f64 / 2.0, row as f64 / 2.0];
                    let on = b.wanted.at == at;
                    let button = ui.add_sized([26.0, 22.0], egui::Button::selectable(on, if on { "\u{25A0}" } else { "\u{25A1}" }));
                    if crate::access::called(button, name).on_hover_text(tr(name)).clicked() {
                        b.wanted.at = at;
                    }
                }
                ui.end_row();
            }
        });
    });
    ui.add_space(6.0);
    if (place.width, place.height) != (size.0 as f64, size.1 as f64) {
        ui.horizontal(|ui| {
            ui.label(tr("Scaling"));
            ui.radio_value(&mut b.wanted.sharp, false, tr("Smooth"));
            ui.radio_value(&mut b.wanted.sharp, true, tr("Sharp pixels")).on_hover_text(tr("Best for pixel art: no colours are mixed"));
        });
    }
    if spare {
        ui.horizontal(|ui| {
            ui.label(tr("Space round it"));
            let mut coloured = b.wanted.spare.is_some();
            ui.radio_value(&mut coloured, false, tr("See-through"));
            ui.radio_value(&mut coloured, true, tr("Colour"));
            if coloured {
                crate::colour_edit::colour_button_rgb(ui, &mut b.colour);
            }
            b.wanted.spare = coloured.then_some(b.colour);
        });
    }
    if let Some(Source { of: Of::Video { choices, .. }, .. }) = &mut b.source {
        video_choices_ui(ui, choices);
        return;
    }
    ui.checkbox(&mut b.wanted.join, tr("Join frames that come out the same")).on_hover_text(tr("Fewer frames, with the same times in all"));
    ui.checkbox(&mut b.wanted.one_palette, tr("One palette for every frame (for simple devices)")).on_hover_text(tr("Some small screens and players show a frame's own colours wrongly. With this no frame has any, so colours may be less exact"));
}

/// The sizes in bytes, how far the work has got, and what came of saving.
fn result_ui(ui: &mut Ui, b: &mut GifBox, asked: &mut Asked) {
    if let Some(path) = &b.over {
        ui.horizontal(|ui| {
            ui.label(tf!("{} is the GIF this was made from. Save over it?", path.file_name().unwrap_or_default().to_string_lossy()));
            if ui.button(tr("Save over it")).clicked() {
                asked.over = Some(true);
            }
            if ui.button(tr("Keep it")).clicked() {
                asked.over = Some(false);
            }
        });
    }
    if !b.said.is_empty() {
        ui.label(&b.said);
    }
    if b.video_choices().is_some() {
        video_result_ui(ui, b);
    }
    if let Some(Source { of: Of::Gif { gif, .. }, .. }) = &b.source {
        let before = size_text(gif.bytes.len());
        ui.horizontal(|ui| {
            match b.result() {
                Some(Ok(bytes)) => {
                    ui.label(tf!("{before} before, {} after", size_text(bytes.len())));
                }
                Some(Err(why)) => {
                    ui.colored_label(ui.visuals().warn_fg_color, why);
                }
                None => {
                    ui.label(tf!("{before} before", before = before));
                }
            }
            if b.fewer && matches!(b.result(), Some(Ok(_))) {
                ui.label(RichText::new(tr("Nearest colours used")).color(crate::theme::text_dim())).on_hover_text(tr("A frame of it has more colours than the 256 a GIF's frame can hold, so the nearest to them are used there"));
            }
            let mut cancel = false;
            if let Some(job) = &b.job {
                let done = job.progress.done.load(Ordering::Relaxed) as f32 / 1000.0;
                ui.add(egui::ProgressBar::new(done).desired_width(160.0).show_percentage());
                cancel = ui.button(tr("Cancel")).on_hover_text(tr("Stop working out the new GIF")).clicked();
            }
            if cancel {
                b.cancelled = Some(b.order());
                b.job = None;
            }
            if b.cancelled.as_ref() == Some(&b.order()) && ui.button(tr("Make it")).clicked() {
                b.cancelled = None;
            }
        });
    }
}

/// How large a GIF from a video is, or will be, and how far it has got.
fn video_result_ui(ui: &mut Ui, b: &mut GifBox) {
    let order = b.order();
    let Some(choices) = &order.video else { return };
    let guess = video_gif::guess(&order.wanted, choices);
    let warn = ui.visuals().warn_fg_color;
    let (mut cancel, mut make) = (false, false);
    ui.horizontal_wrapped(|ui| {
        match b.result() {
            Some(Ok(bytes)) => {
                ui.label(tf!("The GIF: {}", size_text(bytes.len())));
                if bytes.len() as u64 > video_gif::HUGE {
                    ui.colored_label(warn, tr("That's huge for a GIF, and slow to load. A smaller size, fewer frames a second or a shorter clip helps."));
                }
            }
            Some(Err(why)) => {
                ui.colored_label(warn, why);
            }
            None if b.job.is_some() => {}
            None if guess > video_gif::HUGE => {
                ui.colored_label(warn, tf!("It'll be huge: about {}. A smaller size, fewer frames a second or a shorter clip helps.", size_text(guess as usize)));
            }
            None => {
                ui.label(tf!("It'll be about {}", size_text(guess as usize)));
            }
        }
        if let Some(job) = &b.job {
            ui.add(egui::ProgressBar::new(job.progress.done.load(Ordering::Relaxed) as f32 / 1000.0).desired_width(160.0).show_percentage());
            let bytes = job.progress.bytes.load(Ordering::Relaxed);
            if bytes > 0 {
                ui.label(tf!("{} so far", size_text(bytes as usize)));
            }
            cancel = ui.button(tr("Cancel")).on_hover_text(tr("Stop working out the new GIF")).clicked();
        } else {
            make = b.cancelled.as_ref() == Some(&order) && ui.button(tr("Make it")).clicked();
        }
    });
    if cancel {
        b.cancelled = Some(order);
        b.job = None;
    } else if make {
        b.cancelled = None;
        b.anyway = Some(order);
    }
}

fn buttons_ui(ui: &mut Ui, b: &GifBox, asked: &mut Asked) {
    ui.horizontal(|ui| {
        let ready = matches!(b.result(), Some(Ok(_)));
        asked.save = ui.add_enabled(ready, egui::Button::new(tr("Save the new GIF\u{2026}"))).clicked();
        asked.open = ui.add_enabled(ready, egui::Button::new(tr("Open in a new tab"))).clicked();
        asked.close = ui.button(tr("Close")).clicked();
    });
}

#[cfg(test)]
#[path = "gif_host_tests.rs"]
mod tests;
