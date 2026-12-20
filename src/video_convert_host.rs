//! Converting videos between MP4 and WebM in the window: the box of choices with the files to convert, and how far
//! each conversion has got. One press on a video's preview, or in its file's menu, does it with the usual choices. The
//! work is `video_convert`'s; it goes on when the box or the tab is closed.

use super::*;
use crate::clip_bar;
use crate::ffmpeg::{self, Info};
use crate::i18n::{tf, tr};
use crate::picture_resize::size_text;
use crate::video_convert::{Choices, Job, Quality, Queue, SIDES, State, To};
use std::sync::mpsc::Receiver;

/// A file chosen, and what FFmpeg says of it once it has been asked.
struct Chosen {
    path: PathBuf,
    asked: Receiver<Result<Info, String>>,
    answer: Option<Result<Info, String>>,
}

impl Chosen {
    fn new(path: PathBuf, ctx: &Context) -> Chosen {
        let (send, asked) = std::sync::mpsc::channel();
        let (file, ctx) = (path.clone(), ctx.clone());
        std::thread::spawn(move || {
            // One at a time, as a folder can hold many.
            static ASKING: std::sync::Mutex<()> = std::sync::Mutex::new(());
            let _turn = ASKING.lock();
            let answer = match ffmpeg::find() {
                Some(tools) => ffmpeg::probe(&tools, &file),
                None => Err(tr("FFmpeg isn't installed.").to_string()),
            };
            let _ = send.send(answer);
            ctx.request_repaint();
        });
        Chosen { path, asked, answer: None }
    }

    fn info(&self) -> Option<&Info> {
        self.answer.as_ref()?.as_ref().ok()
    }
}

/// The most videos taken from a folder at once.
const MOST_FILES: usize = 200;

#[derive(Default)]
pub(super) struct Converting {
    pub(super) queue: Queue,
    open: bool,
    files: Vec<Chosen>,
    choices: Option<Choices>,
    /// The part kept when one file is chosen, in seconds.
    clip: Option<(f64, f64)>,
    /// Where it is in the file, with no preview to say.
    at: f64,
    /// Choices to make when the files are read, for a picture of the box.
    pub(super) step: Option<String>,
}

impl Converting {
    fn choices(&mut self) -> &mut Choices {
        self.choices.get_or_insert_with(|| Choices::quick(To::WebM))
    }

    pub(super) fn busy(&self) -> bool {
        self.step.is_some() || (self.open && self.files.iter().any(|f| f.answer.is_none()))
    }
}

/// What was pressed on a job's line.
enum JobAct {
    Open(PathBuf),
    Reveal(PathBuf),
}

impl Limoniter {
    /// The video in front, as a file.
    pub(super) fn video_in_front(&self) -> Option<PathBuf> {
        if self.no_file() {
            return None;
        }
        self.docs[self.active].path.clone().filter(|p| ffmpeg::is_video_name(&p.to_string_lossy()))
    }

    /// The window's own context, to wake it when a thread has something to show.
    pub(super) fn window_ctx(&self) -> Context {
        self.waker.clone().unwrap_or_default()
    }

    /// Every video in a folder, and in those inside it, in the box.
    pub(super) fn convert_videos_in(&mut self, folder: &Path, ctx: &Context) {
        let mut files = Vec::new();
        let mut folders = vec![folder.to_path_buf()];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
                // A link isn't followed, as it can lead back to where it is.
                match entry.file_type() {
                    Ok(kind) if kind.is_dir() => folders.push(entry.path()),
                    Ok(kind) if kind.is_file() && ffmpeg::is_video_name(&entry.file_name().to_string_lossy()) => files.push(entry.path()),
                    _ => {}
                }
            }
            if files.len() > MOST_FILES {
                break;
            }
        }
        if files.is_empty() {
            self.message("Convert videos", tf!("There are no videos in {}.", folder.display()));
            return;
        }
        files.sort();
        files.truncate(MOST_FILES);
        self.open_convert_videos(files, ctx);
    }

    /// The box, with these files in it, or the one in front.
    pub(super) fn open_convert_videos(&mut self, files: Vec<PathBuf>, ctx: &Context) {
        let files = if files.is_empty() { self.video_in_front().into_iter().collect() } else { files };
        self.converting.open = true;
        if let Some(first) = files.first() {
            self.converting.choices().to = To::others(first)[0];
            self.converting.clip = None;
            self.converting.files = files.into_iter().map(|f| Chosen::new(f, ctx)).collect();
        }
    }

    /// One press: this file, with the usual choices. Without FFmpeg the box opens and says so.
    pub(super) fn convert_video_now(&mut self, path: &Path, to: To, show: bool, ctx: &Context) {
        match ffmpeg::find() {
            Some(tools) => {
                self.converting.queue.add(&tools, path, &Choices::quick(to), ctx);
                self.converting.open |= show;
            }
            None => self.open_convert_videos(vec![path.to_path_buf()], ctx),
        }
    }

    /// The lines on a video's preview: converting it at a press, the box, and how its conversions are going.
    pub(super) fn convert_on_preview(&mut self, ui: &mut Ui, path: &Path) {
        let mut now = None;
        let (mut choose, mut gif) = (false, false);
        ui.horizontal_wrapped(|ui| {
            for &to in To::others(path) {
                let label = if to == To::WebM { tr("Convert to WebM") } else { tr("Convert to MP4") };
                if ui.button(label).on_hover_text(tr("Made beside this one under a name of its own, in good quality")).clicked() {
                    now = Some(to);
                }
            }
            choose = ui.button(tr("Convert\u{2026}")).on_hover_text(tr("Choose the quality, the size, the part to keep, and whether it has its sound")).clicked();
            gif = ui.button(tr("Make a GIF\u{2026}")).on_hover_text(tr("Make a GIF from a part of this video")).clicked();
        });
        if let Some(to) = now {
            self.convert_video_now(path, to, false, ui.ctx());
        }
        if choose {
            self.open_convert_videos(vec![path.to_path_buf()], ui.ctx());
        }
        if gif {
            self.pending_command = Some(Command::Assets(assets_host::Action::GifFromVideo));
        }
        let jobs: Vec<_> = self.converting.queue.jobs().into_iter().filter(|j| j.source == path).collect();
        let act = jobs_ui(ui, &jobs);
        self.job_act(act);
    }

    fn job_act(&mut self, act: Option<JobAct>) {
        match act {
            Some(JobAct::Open(path)) => {
                self.open_path(&path);
            }
            Some(JobAct::Reveal(path)) => {
                if let Err(why) = crate::platform::reveal(&path) {
                    self.message("Show in the file manager", why);
                }
            }
            None => {}
        }
    }

    pub(super) fn convert_window(&mut self, ctx: &Context) {
        if !self.converting.open {
            return;
        }
        if ffmpeg::find().is_none() {
            self.converting.open = self.ffmpeg_missing_window(ctx, tr("Convert videos"));
            return;
        }
        let front = self.video_in_front();
        let playing = self.converting.files.first().filter(|_| self.converting.files.len() == 1).and_then(|f| self.videos.place_of(&f.path));
        let c = &mut self.converting;
        for file in &mut c.files {
            if file.answer.is_none() {
                file.answer = match file.asked.try_recv() {
                    Ok(answer) => Some(answer),
                    Err(std::sync::mpsc::TryRecvError::Empty) => None,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(Err(tr("FFmpeg's answer couldn't be read.").to_string())),
                };
            }
        }
        if c.files.iter().all(|f| f.answer.is_some()) {
            for part in c.step.take().unwrap_or_default().split('/').filter(|p| !p.is_empty()) {
                let choices = c.choices();
                match part {
                    "mp4" => choices.to = To::Mp4,
                    "webm" => choices.to = To::WebM,
                    "av1" => choices.av1 = true,
                    "720" => choices.side = Some(720),
                    "clip" => c.clip = c.files.first().and_then(|f| f.info()).map(|i| (i.seconds * 0.25, i.seconds * 0.75)),
                    _ => {}
                }
            }
        }
        let tools = ffmpeg::find();
        let able = tools.as_ref().map(ffmpeg::abilities);
        let jobs = c.queue.jobs();
        let mut open = true;
        let (mut add, mut take_front, mut start, mut close, mut clear, mut folder) = (false, false, false, false, false, false);
        let (mut act, mut go) = (None, None);
        crate::fit::Dialog::new(tr("Convert videos")).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show_with_buttons(ctx, |ui, part| match part {
            crate::fit::Part::Body => {
                ui.set_width(520.0);
                let gone = files_ui(ui, &c.files);
                if let Some(n) = gone {
                    c.files.remove(n);
                    c.clip = None;
                }
                ui.horizontal(|ui| {
                    add = ui.button(tr("Choose videos\u{2026}")).clicked();
                    take_front = front.is_some() && ui.button(tr("Use the one in front")).clicked();
                });
                ui.separator();
                go = convert_choices_ui(ui, c, able.as_ref(), playing, &mut folder);
                if !jobs.is_empty() {
                    ui.separator();
                    egui::ScrollArea::vertical().id_salt("conversions").max_height(170.0).show(ui, |ui| act = jobs_ui(ui, &jobs));
                }
            }
            crate::fit::Part::Buttons => {
                ui.horizontal(|ui| {
                    let ready = tools.is_some() && c.files.iter().any(|f| f.info().is_some()) && c.files.iter().all(|f| f.answer.is_some());
                    let words = if c.files.len() > 1 { tf!("Convert all {}", c.files.len()) } else { tr("Convert").to_string() };
                    start = ui.add_enabled(ready, egui::Button::new(words)).clicked();
                    if jobs.iter().any(|j| !j.unfinished()) {
                        clear = ui.button(tr("Clear the finished ones")).on_hover_text(tr("Takes them off this list. The files stay")).clicked();
                    }
                    close = ui.button(tr("Close")).on_hover_text(tr("Conversions at work go on")).clicked();
                });
            }
        });
        if let Some(to) = go {
            self.converting.at = to;
            if let Some(path) = self.converting.files.first().map(|f| f.path.clone()) {
                self.videos.show_at(&path, to, ctx);
            }
        }
        if add
            && let Some(files) = crate::sys_dialogs::file_dialog().set_title(tr("Choose videos")).add_filter(tr("Videos"), &ffmpeg::ENDINGS).add_filter(tr("All files"), &["*"]).pick_files()
        {
            self.add_videos(files, ctx);
        }
        if take_front {
            self.add_videos(front.into_iter().collect(), ctx);
        }
        if folder {
            let chosen = crate::sys_dialogs::file_dialog().set_title(tr("Folder for the results")).pick_folder();
            let choices = self.converting.choices();
            choices.folder = chosen.or(choices.folder.take());
        }
        if let (true, Some(tools)) = (start, tools) {
            let c = &mut self.converting;
            let mut choices = c.choices().clone();
            (choices.start, choices.end) = c.clip.filter(|_| c.files.len() == 1).map_or((None, None), |(a, b)| (Some(a), Some(b)));
            for file in c.files.iter().filter(|f| f.info().is_some()) {
                c.queue.add(&tools, &file.path, &choices, ctx);
            }
        }
        if clear {
            self.converting.queue.clear();
        }
        self.job_act(act);
        if !open || close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.converting.open = false;
        }
    }

    fn add_videos(&mut self, files: Vec<PathBuf>, ctx: &Context) {
        let c = &mut self.converting;
        c.clip = None;
        if let (true, Some(first)) = (c.files.is_empty(), files.first()) {
            c.choices().to = To::others(first)[0];
        }
        for file in files {
            if !c.files.iter().any(|f| f.path == file) {
                c.files.push(Chosen::new(file, ctx));
            }
        }
    }

    /// The box at a setting, for a picture of it.
    pub(super) fn convert_screenshot_step(&mut self, value: &str, ctx: &Context) {
        self.open_convert_videos(Vec::new(), ctx);
        self.converting.step = Some(value.to_string());
    }
}

/// The files chosen and what each is. Returns one taken off the list.
fn files_ui(ui: &mut Ui, files: &[Chosen]) -> Option<usize> {
    let mut gone = None;
    if files.is_empty() {
        ui.label(tr("Choose the videos to convert: MP4, WebM, QuickTime or Matroska."));
    }
    egui::ScrollArea::vertical().id_salt("videos-chosen").max_height(130.0).show(ui, |ui| {
        for (n, file) in files.iter().enumerate() {
            ui.horizontal(|ui| {
                if crate::access::called(ui.small_button("\u{2715}"), "Take it off the list").on_hover_text(tr("Take it off the list")).clicked() {
                    gone = Some(n);
                }
                ui.add(egui::Label::new(file.path.file_name().unwrap_or_default().to_string_lossy()).truncate()).on_hover_text(file.path.display().to_string());
                match &file.answer {
                    None => {
                        ui.spinner();
                    }
                    Some(Ok(info)) => {
                        let size = info.picture.as_ref().map_or_else(String::new, |p| format!("{} \u{D7} {}, {}, ", p.shown_size().0, p.shown_size().1, ffmpeg::codec_name(&p.codec)));
                        ui.label(RichText::new(format!("{size}{}, {}", ffmpeg::time_text(info.seconds), size_text(info.bytes as usize))).color(theme::text_dim()));
                    }
                    Some(Err(why)) => {
                        ui.colored_label(ui.visuals().warn_fg_color, why);
                    }
                }
            });
        }
    });
    gone
}

/// Returns a place in the one video chosen that's to be seen.
fn convert_choices_ui(ui: &mut Ui, c: &mut Converting, able: Option<&Arc<ffmpeg::Abilities>>, playing: Option<f64>, folder: &mut bool) -> Option<f64> {
    c.choices();
    let one = if let [only] = c.files.as_slice() { only.info().map(|i| (i.seconds, i.picture.as_ref().map_or(0.0, |p| 1.0 / p.rate.max(1.0)))) } else { None };
    let several = c.files.len() > 1;
    let Some(choices) = &mut c.choices else { return None };
    egui::Grid::new("convert-choices").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
        ui.label(tr("Convert to"));
        ui.horizontal(|ui| {
            ui.radio_value(&mut choices.to, To::WebM, To::WebM.name()).on_hover_text(tr("VP9 and Opus: smaller, and plays in every web browser"));
            ui.radio_value(&mut choices.to, To::Mp4, To::Mp4.name()).on_hover_text(tr("H.264 and AAC: plays nearly everywhere, televisions and older phones too"));
            if choices.to == To::WebM {
                let has = able.is_some_and(|a| ["libsvtav1", "libaom-av1", "librav1e"].iter().any(|e| a.encoders.contains(*e)));
                ui.add_enabled(has, egui::Checkbox::new(&mut choices.av1, "AV1")).on_hover_text(tr("Smaller again than VP9, but much slower to make, and older devices can't play it")).on_disabled_hover_text(tr("This FFmpeg can't make AV1"));
            }
        });
        ui.end_row();
        ui.label(tr("Quality"));
        ui.horizontal(|ui| {
            for quality in Quality::ALL {
                ui.radio_value(&mut choices.quality, quality, tr(quality.label())).on_hover_text(tr(quality.note()));
            }
        });
        ui.end_row();
        ui.label(tr("Size"));
        let name = |side: Option<usize>| side.map_or_else(|| tr("As it is").to_string(), |s| tf!("No more than {s}p"));
        egui::ComboBox::from_id_salt("convert-size").width(150.0).selected_text(name(choices.side)).show_ui(ui, |ui| {
            for side in [None].into_iter().chain(SIDES.map(Some)) {
                ui.selectable_value(&mut choices.side, side, name(side));
            }
        }).response.on_hover_text(tr("The shorter side's most pixels. A video is never made larger"));
        ui.end_row();
        ui.label(tr("Sound"));
        ui.checkbox(&mut choices.sound, tr("Keep its sound"));
        ui.end_row();
        ui.label(tr("Goes in"));
        ui.horizontal(|ui| {
            match &choices.folder {
                Some(folder) => ui.add(egui::Label::new(folder.display().to_string()).truncate()),
                None => ui.label(tr("Beside the original")),
            };
            *folder = ui.button(tr("Choose a folder\u{2026}")).clicked();
            if choices.folder.is_some() && ui.button(tr("Beside the original")).clicked() {
                choices.folder = None;
            }
        });
        ui.end_row();
    });
    let mut go = None;
    if let Some((end, lasts)) = one.filter(|(s, _)| *s > 0.0) {
        ui.add_space(4.0);
        let words = |t: f64| ffmpeg::time_text(t);
        let scale = clip_bar::Scale { end, step: 0.01, lasts, words: &words, read: &ffmpeg::read_time, all: "All of it" };
        let mut clip = c.clip.unwrap_or((0.0, end));
        let at = playing.unwrap_or(c.at);
        go = clip_bar::line(ui, &scale, &mut clip, at);
        go = clip_bar::choices(ui, &scale, &mut clip, at).or(go);
        c.clip = Some(clip).filter(|(a, b)| *a > 0.005 || *b < end - 0.011);
        if c.clip.is_some() {
            ui.label(RichText::new(tf!("The part kept: {} of {}", ffmpeg::time_text(clip.1 - clip.0), ffmpeg::time_text(end))).color(theme::text_dim()).size(12.5));
        }
    } else if several {
        ui.label(RichText::new(tr("Each is converted whole. To keep a part of one, choose it alone.")).color(theme::text_dim()).size(12.5));
    }
    go
}

/// Seconds that are left, roughly, in words.
fn left_text(seconds: f64) -> String {
    if seconds < 5.0 {
        tr("a few seconds left").to_string()
    } else if seconds < 60.0 {
        tf!("about {} seconds left", seconds.round() as u64)
    } else if seconds < 90.0 {
        tr("about a minute left").to_string()
    } else { tf!("about {} minutes left", (seconds / 60.0).round() as u64) }
}

/// How each conversion is going, with Cancel, and what to do with the finished ones.
fn jobs_ui(ui: &mut Ui, jobs: &[Arc<Job>]) -> Option<JobAct> {
    let mut act = None;
    for job in jobs {
        let name = job.source.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let to = job.choices.to.name();
        match job.state() {
            State::Waiting | State::Working(..) => {
                ui.horizontal_wrapped(|ui| {
                    ui.label(tf!("{name} to {to}", name = name, to = to));
                    if let State::Working(share, left) = job.state() {
                        ui.add(egui::ProgressBar::new(share as f32).desired_width(140.0).show_percentage());
                        if let Some(left) = left {
                            ui.label(RichText::new(left_text(left)).color(theme::text_dim()));
                        }
                    } else {
                        ui.label(RichText::new(tr("waiting its turn")).color(theme::text_dim()));
                    }
                    if ui.button(tr("Cancel")).on_hover_text(tr("Stop, and leave nothing behind")).clicked() {
                        job.cancel();
                    }
                });
                ui.ctx().request_repaint_after(Duration::from_millis(250));
            }
            State::Done(made) => {
                ui.horizontal_wrapped(|ui| {
                    let new = made.path.file_name().unwrap_or_default().to_string_lossy();
                    ui.label(tf!("{new}: {}, from {}", size_text(made.bytes as usize), size_text(job.bytes as usize)));
                    if ui.button(tr("Open")).clicked() {
                        act = Some(JobAct::Open(made.path.clone()));
                    }
                    if ui.button(tr("Show in its folder")).clicked() {
                        act = Some(JobAct::Reveal(made.path.clone()));
                    }
                });
                ui.add(egui::Label::new(RichText::new(&made.words).color(theme::text_dim()).size(12.5)).wrap());
            }
            State::Failed(why) => {
                ui.add(egui::Label::new(RichText::new(tf!("{name} wasn't converted. {why}")).color(ui.visuals().warn_fg_color)).wrap());
            }
            State::Cancelled => {
                ui.label(RichText::new(tf!("{name}: cancelled, and nothing was left behind.")).color(theme::text_dim()));
            }
        }
    }
    act
}

#[cfg(test)]
#[path = "video_convert_host_tests.rs"]
mod tests;
