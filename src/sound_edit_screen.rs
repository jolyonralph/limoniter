//! What a sound editor tab looks like and does with the mouse: the toolbar and menus, the waveform of each channel
//! with a time ruler, an overview to scroll by, a cursor, a selection, the loop of a tracker sample, drawing with a
//! pencil or a line, and the boxes (gain, fades, resampling, pitch, saving, recording and the rest). The sound and
//! what editing does to it are `sound_edit`; the window's side (files, playing, the tracker) is `sound_edit_host`.

use super::sound_edit_host::SoundCmd;
use super::theme;
use crate::audio_out::{self as ao, Channels, Coding, Dither, Format, Settings};
use crate::i18n::{tf, tr};
use crate::sound_fade_ui::{FadeBox, FadeKind};
use crate::sound_edit::{ChannelOp, Clip, LoopKind, Meta, Sound, Wave, clip_of};
use crate::sound_pitch::{self as pitch, Note};
use crate::sound_play::Playback;
use crate::sound_record::Recorder;
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Select,
    Pencil,
    Line,
}

/// The song and slot a tab's sound is a sample of.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Link {
    pub doc: u64,
    pub sample: usize,
    pub amiga: bool,
}

/// The library instrument a tab's sound was opened from, to put back into it: its own details (name, comment, note,
/// where it came from) without the sound.
#[derive(Clone, Debug)]
pub struct LibLink {
    pub root: std::path::PathBuf,
    pub rel: std::path::PathBuf,
    pub base: crate::instrument_library::Instrument,
}

/// Samples drawn from the mouse, a stroke at a time.
enum Drag {
    Select { anchor: usize },
    Scroll,
    LoopStart,
    LoopEnd,
    NewLoop { anchor: usize, before: Meta },
    SusStart,
    SusEnd,
    NewSus { anchor: usize },
    Pencil { channel: usize, last: Option<(usize, f32)>, original: std::collections::BTreeMap<usize, f32> },
    Line { channel: usize, from: (usize, f32), to: (usize, f32) },
}

/// The settings of Restore.
#[derive(Clone, Copy)]
pub struct RestoreBox {
    pub upsample: u32,
    pub dequantise: bool,
    pub denoise: f32,
    pub normalise: bool,
}

pub struct PitchBox {
    pub found: Option<pitch::Pitch>,
    pub semitones: f64,
    pub cents: f64,
    pub keep_length: bool,
    /// For a tracker sample: tune by the sample's tuning rather than by changing the sound.
    pub by_tuning: bool,
    /// The note Tune to a note aims at: its letter (0 is C), and its octave (none: the nearest to the pitch found).
    pub class: i32,
    pub octave: Option<i32>,
}

pub struct RecordBox {
    pub devices: Vec<String>,
    pub device: usize,
    pub stereo: bool,
    pub rate: f64,
    pub monitor: bool,
    pub recorder: Option<Recorder>,
    pub level: f32,
    pub seconds: f64,
    pub error: String,
    pub done: Option<Wave>,
}

impl RecordBox {
    /// Whether the input is being heard as it comes.
    pub fn monitoring(&self) -> bool {
        self.monitor && self.recorder.is_some()
    }

    /// Turns the monitor off (a newer sound has the speakers).
    pub fn stop_monitor(&mut self) {
        self.monitor = false;
        if let Some(r) = &self.recorder {
            r.set_monitor(false);
        }
    }
}

pub enum Dlg {
    Gain(f32),
    Normalise(f32),
    Fade(Box<crate::sound_fade_ui::FadeBox>),
    Silence(f64),
    MixPaste(f32),
    Resample(f64),
    Depth { bits: u8, dither: Dither },
    Restore(RestoreBox),
    Pitch(PitchBox),
    Autotune(Box<crate::sound_autotune_ui::AutotuneBox>),
    Length { percent: f64 },
    Save { settings: Box<Settings>, selection: bool },
    Record(Box<RecordBox>),
}

/// A playback of this file in another player, as the tab shows it.
#[derive(Clone, Debug)]
pub struct Follow {
    /// Where it is, in frames of this sound.
    pub frame: usize,
    pub sounding: bool,
    /// "Playing in LimAmp", already translated.
    pub says: String,
}

/// The whole of a tab.
pub struct SoundTab {
    pub sound: Sound,
    /// The file's format, rate and depth as it was read or last saved.
    pub settings: Settings,
    pub format_name: String,
    pub cursor: usize,
    pub sel: Option<(usize, usize)>,
    pub view_start: f64,
    /// Frames to a screen pixel (under 1 is zoomed in past single samples).
    pub spp: f64,
    pub tool: Tool,
    pub snap: bool,
    pub link: Option<Link>,
    /// The sample library's instrument this sound is open from.
    pub lib_link: Option<LibLink>,
    /// The tags (title, artist, album) the file this sound came from had.
    pub source_tags: Vec<(String, String)>,
    pub dialog: Option<Dlg>,
    pub said: String,
    /// What the menus, buttons and keys ask for; the window does them after the drawing.
    pub cmds: Vec<SoundCmd>,
    /// Settings to write the sound as, with whether just the selection (from the Save box).
    pub writes: Vec<(Settings, bool)>,
    pub playing: Option<Playback>,
    pub play_looped: bool,
    /// What's playing is the whole sound (or from the cursor to its end), and the revision of the sound it was made
    /// from: only that can be one playback with the same file in another player.
    pub play_whole: bool,
    pub play_revision: u64,
    /// Another player is playing this file: the line follows it, the buttons work it, and a click on the wave or the
    /// ruler moves it. Set by the window before each drawing.
    pub follow: Option<Follow>,
    /// A frame a click asked the followed playback to go to.
    pub seek_wanted: Option<usize>,
    canvas_w: f32,
    drag: Option<Drag>,
    peaks: Option<Peaks>,
    stats: Option<(u64, usize, usize, f32, f32)>,
    fit_wanted: bool,
    loop_before: Option<Meta>,
    /// The tags and pictures the sound carries, written into what is saved in any format, and as they were when the
    /// file was read or last saved.
    pub tags: crate::sound_tags::Tags,
    pub tags_was: crate::sound_tags::Tags,
    /// The Tags window, when it's open.
    pub tags_window: Option<crate::sound_tags_ui::TagsUi>,
    /// What the Tags window asked of the program (a picture in Paint).
    pub tag_acts: Vec<crate::sound_tags_ui::Act>,
}

/// The note (as MIDI's number) Tune to a note aims at, from a pitch found, its letter and its octave if chosen.
pub fn tune_target(found: f64, class: i32, octave: Option<i32>) -> i32 {
    match octave {
        Some(o) => (o + 1) * 12 + class.rem_euclid(12),
        None => pitch::nearest_of_class(found, class),
    }
}

/// A minimum and maximum for each block of 64 samples, to draw a long sound quickly.
struct Peaks {
    revision: u64,
    blocks: Vec<Vec<(f32, f32)>>,
}

#[path = "sound_fade_overlay.rs"]
mod fade_overlay;
#[path = "sound_autotune_overlay.rs"]
mod autotune_overlay;

const BLOCK: usize = 64;

/// The right-click menu on a selection (None is a separator): what to do with the stretch first, then the rest.
pub const SELECTION_MENU: [Option<SoundCmd>; 12] = [
    Some(SoundCmd::PlaySelection),
    Some(SoundCmd::ZoomSelection),
    Some(SoundCmd::FadeIn),
    Some(SoundCmd::FadeOut),
    Some(SoundCmd::FadeInOut),
    None,
    Some(SoundCmd::LibrarySave),
    Some(SoundCmd::Copy),
    Some(SoundCmd::Cut),
    Some(SoundCmd::Crop),
    Some(SoundCmd::NewFromSelection),
    Some(SoundCmd::SaveSelection),
];

fn build_peaks(sound: &Sound) -> Peaks {
    let blocks = sound.wave.chans.iter().map(|c| c.chunks(BLOCK).map(|b| b.iter().fold((f32::MAX, f32::MIN), |(lo, hi), &v| (lo.min(v), hi.max(v)))).collect()).collect();
    Peaks { revision: sound.revision, blocks }
}

impl SoundTab {
    pub fn new(wave: Wave, settings: Settings, format_name: String) -> SoundTab {
        SoundTab {
            sound: Sound::new(wave),
            settings,
            format_name,
            cursor: 0,
            sel: None,
            view_start: 0.0,
            spp: 1.0,
            tool: Tool::Select,
            snap: false,
            link: None,
            lib_link: None,
            source_tags: Vec::new(),
            dialog: None,
            said: String::new(),
            cmds: Vec::new(),
            writes: Vec::new(),
            playing: None,
            play_looped: false,
            play_whole: false,
            play_revision: 0,
            follow: None,
            seek_wanted: None,
            canvas_w: 800.0,
            drag: None,
            peaks: None,
            stats: None,
            fit_wanted: true,
            loop_before: None,
            tags: crate::sound_tags::Tags::empty(crate::sound_tags::Container::Flac),
            tags_was: crate::sound_tags::Tags::empty(crate::sound_tags::Container::Flac),
            tags_window: None,
            tag_acts: Vec::new(),
        }
    }

    /// The tags are not as they were when the file was read or last saved.
    pub fn tags_changed(&self) -> bool {
        self.tags != self.tags_was
    }

    /// The tags as read from a file, to be kept and written into whatever is saved.
    pub fn set_tags(&mut self, tags: crate::sound_tags::Tags) {
        self.tags_was = tags.clone();
        self.tags = tags;
    }

    pub fn len(&self) -> usize {
        self.sound.wave.len()
    }

    /// The selection, or the whole sound.
    pub fn range(&self) -> (usize, usize) {
        self.sel.unwrap_or((0, self.len()))
    }

    pub fn status_words(&self) -> String {
        let w = &self.sound.wave;
        let ch = if w.channels() == 1 { tr("mono") } else { tr("stereo") };
        let mut s = format!("{} \u{b7} {} Hz \u{b7} {} \u{b7} {}", self.format_name, w.rate.round(), ch, crate::sound::clock(w.seconds()));
        if let Some(l) = self.link {
            s = tf!("Sample {} of the song \u{b7} {} Hz", l.sample, w.rate.round());
        }
        if !self.said.is_empty() {
            s.push_str(" \u{b7} ");
            s.push_str(&self.said);
        }
        if let Some(f) = &self.follow {
            s = format!("{} \u{b7} {s}", f.says);
        }
        s
    }

    pub fn select(&mut self, a: usize, b: usize) {
        let n = self.len();
        let (a, b) = (a.min(b).min(n), a.max(b).min(n));
        self.sel = (b > a).then_some((a, b));
        self.cursor = a;
    }

    fn snapped(&self, f: usize) -> usize {
        if self.snap { self.sound.zero_crossing(f) } else { f }
    }

    // ---------- Zoom ----------

    pub fn zoom_fit(&mut self) {
        self.view_start = 0.0;
        self.spp = (self.len().max(1) as f64 / f64::from(self.canvas_w.max(50.0))).max(1.0 / 32.0);
    }

    pub fn zoom_by(&mut self, factor: f64, centre: f64) {
        let before = (centre - self.view_start) / self.spp;
        self.spp = (self.spp / factor).clamp(1.0 / 32.0, (self.len().max(1) as f64 / f64::from(self.canvas_w.max(50.0))).max(1.0 / 32.0));
        self.view_start = centre - before * self.spp;
        self.clamp_view();
    }

    /// The frame at the right edge of the view.
    pub fn view_end(&self) -> f64 {
        self.view_start + f64::from(self.canvas_w) * self.spp
    }

    /// Where zooming centres: the middle of the selection, else `fallback` (the pointer for the wheel, the cursor for
    /// the keys and buttons).
    fn zoom_centre(&self, fallback: f64) -> f64 {
        self.sel.map_or(fallback, |(a, b)| (a + b) as f64 / 2.0)
    }

    /// Zooms by `factor` about [`Self::zoom_centre`]: a centre on screen stays where it is, one off it is brought
    /// to the middle of the view.
    pub fn zoom_about_focus(&mut self, factor: f64, fallback: f64) {
        let centre = self.zoom_centre(fallback);
        let shown = centre >= self.view_start && centre <= self.view_end();
        self.zoom_by(factor, centre);
        if !shown {
            self.view_start = centre - f64::from(self.canvas_w) * self.spp / 2.0;
            self.clamp_view();
        }
    }

    pub fn zoom_selection(&mut self) {
        if let Some((a, b)) = self.sel {
            self.view_start = a as f64;
            self.spp = ((b - a) as f64 / f64::from(self.canvas_w.max(50.0))).max(1.0 / 32.0);
            self.zoom_by(1.0 / 1.05, (a + b) as f64 / 2.0);
        }
    }

    fn clamp_view(&mut self) {
        let width = f64::from(self.canvas_w) * self.spp;
        let top = (self.len() as f64 - width).max(0.0);
        self.view_start = self.view_start.clamp(0.0, top);
    }

    /// Scrolls so a frame is in view (for the play line).
    fn keep_in_view(&mut self, frame: usize) {
        let width = f64::from(self.canvas_w) * self.spp;
        if (frame as f64) < self.view_start || frame as f64 > self.view_start + width {
            self.view_start = frame as f64 - width * 0.1;
            self.clamp_view();
        }
    }

    // ---------- Playing ----------

    pub fn stop(&mut self) {
        self.playing = None;
    }

    /// Making sound: playing, and not held by another view's pause.
    pub fn is_playing(&self) -> bool {
        self.playing.as_ref().is_some_and(|p| !p.ended() && !p.paused())
    }

    /// Where the play line is, in frames: the other player's if the tab follows one, else its own.
    pub fn play_line(&self) -> Option<usize> {
        match &self.follow {
            Some(f) => Some(f.frame.min(self.len())),
            None => self.playing.as_ref().map(Playback::position),
        }
    }

    /// What plays for each way of playing: the stretch, and whether it loops.
    pub fn play_range(&self, cmd: SoundCmd) -> (usize, usize, bool) {
        let n = self.len();
        match cmd {
            SoundCmd::PlaySelection => {
                let (a, b) = self.range();
                (a, b, false)
            }
            SoundCmd::PlayLoop => {
                let (a, b) = self.range();
                (a, b, true)
            }
            SoundCmd::Play => (0, n, false),
            _ => (self.sel.map_or(self.cursor.min(n), |s| s.0), self.sel.map_or(n, |s| s.1), false),
        }
    }

    // ---------- Commands that stay in the tab ----------

    /// Does a command that's about the sound alone; false if it's for the window (files, playing, the tracker).
    pub fn run(&mut self, cmd: SoundCmd, clip: &mut Option<Clip>) -> bool {
        let (a, b) = self.range();
        let sel = self.sel;
        let n = self.len();
        match cmd {
            SoundCmd::Undo => {
                if let Some((x, y)) = self.sound.undo() {
                    self.after_undo(x, y);
                }
            }
            SoundCmd::Redo => {
                if let Some((x, y)) = self.sound.redo() {
                    self.after_undo(x, y);
                }
            }
            SoundCmd::Copy => {
                if let Some((x, y)) = sel {
                    *clip = Some(clip_of(&self.sound, x, y));
                    self.said = tf!("Copied {}.", crate::sound::clock(((y - x) as f64) / self.sound.wave.rate));
                }
            }
            SoundCmd::Cut => {
                if let Some((x, y)) = sel {
                    *clip = Some(clip_of(&self.sound, x, y));
                    self.sound.delete(x, y);
                    self.cursor = x;
                    self.sel = None;
                }
            }
            SoundCmd::Delete => {
                if let Some((x, y)) = sel {
                    self.sound.delete(x, y);
                    self.cursor = x;
                    self.sel = None;
                }
            }
            SoundCmd::Paste => {
                if let Some(c) = clip.as_ref().filter(|c| !c.is_empty()) {
                    // A selection is replaced by what's pasted.
                    let at = match sel {
                        Some((x, y)) => {
                            self.sound.delete(x, y);
                            x
                        }
                        None => self.cursor.min(n),
                    };
                    let end = self.sound.paste(at, c);
                    self.select(at, end);
                    self.cursor = end;
                }
            }
            SoundCmd::MixPaste => {
                if clip.as_ref().is_some_and(|c| !c.is_empty()) {
                    self.dialog = Some(Dlg::MixPaste(1.0));
                }
            }
            SoundCmd::Crop => {
                if let Some((x, y)) = sel {
                    self.sound.crop(x, y);
                    self.cursor = 0;
                    self.sel = None;
                    self.zoom_fit();
                }
            }
            SoundCmd::SelectAll => self.select(0, n),
            SoundCmd::SelectNone => self.sel = None,
            SoundCmd::Tags => self.tags_window = Some(crate::sound_tags_ui::TagsUi::default()),
            SoundCmd::InsertSilence => self.dialog = Some(Dlg::Silence(1.0)),
            SoundCmd::Gain => self.dialog = Some(Dlg::Gain(0.0)),
            SoundCmd::Normalise => self.dialog = Some(Dlg::Normalise(-1.0)),
            SoundCmd::FadeIn => self.open_fade(FadeKind::In),
            SoundCmd::FadeOut => self.open_fade(FadeKind::Out),
            SoundCmd::FadeInOut => self.open_fade(FadeKind::Both),
            SoundCmd::Reverse => self.sound.reverse(a, b),
            SoundCmd::Invert => self.sound.invert(a, b),
            SoundCmd::RemoveDc => self.sound.remove_dc(a, b),
            SoundCmd::Smooth => self.sound.smooth(a, b, 2),
            SoundCmd::Resample => self.dialog = Some(Dlg::Resample(self.sound.wave.rate)),
            SoundCmd::Depth => self.dialog = Some(Dlg::Depth { bits: 8, dither: Dither::Tpdf }),
            SoundCmd::ToMono => self.channels_to(ChannelOp::Mono),
            SoundCmd::LeftOnly => self.channels_to(ChannelOp::Left),
            SoundCmd::RightOnly => self.channels_to(ChannelOp::Right),
            SoundCmd::MonoToStereo => self.channels_to(ChannelOp::Stereo),
            SoundCmd::SwapChannels => self.channels_to(ChannelOp::Swap),
            SoundCmd::Restore8 => self.dialog = Some(Dlg::Restore(RestoreBox { upsample: 1, dequantise: true, denoise: 0.3, normalise: false })),
            SoundCmd::Pitch => self.open_pitch(),
            SoundCmd::Autotune => self.open_autotune(),
            SoundCmd::Length => self.dialog = Some(Dlg::Length { percent: 100.0 }),
            SoundCmd::ZoomIn => self.zoom_about_focus(2.0, self.cursor as f64),
            SoundCmd::ZoomOut => self.zoom_about_focus(0.5, self.cursor as f64),
            SoundCmd::ZoomFit => self.zoom_fit(),
            SoundCmd::ZoomSelection => self.zoom_selection(),
            SoundCmd::Snap => self.snap = !self.snap,
            SoundCmd::ToolSelect => self.tool = Tool::Select,
            SoundCmd::ToolPencil => self.tool = Tool::Pencil,
            SoundCmd::ToolLine => self.tool = Tool::Line,
            SoundCmd::SaveAs => self.dialog = Some(Dlg::Save { settings: Box::new(self.settings.clone()), selection: false }),
            SoundCmd::SaveSelection => self.dialog = Some(Dlg::Save { settings: Box::new(self.settings.clone()), selection: true }),
            SoundCmd::Record => self.open_record(),
            _ => return false,
        }
        true
    }

    fn after_undo(&mut self, x: usize, y: usize) {
        let n = self.len();
        self.cursor = x.min(n);
        self.sel = (y > x && y <= n).then_some((x, y));
    }

    fn channels_to(&mut self, op: ChannelOp) {
        self.sound.channels_to(op);
        self.said = tr("The channels are changed.").to_string();
    }

    pub fn open_record(&mut self) {
        // (A test never asks the system for its inputs.)
        let devices = if cfg!(test) { Vec::new() } else { crate::sound_record::input_names() };
        let rate = if self.link.is_some() { self.sound.wave.rate } else { 44_100.0 };
        self.dialog = Some(Dlg::Record(Box::new(RecordBox { devices, device: 0, stereo: self.sound.wave.channels() == 2, rate, monitor: false, recorder: None, level: 0.0, seconds: 0.0, error: String::new(), done: None })));
    }

    fn open_pitch(&mut self) {
        let (a, b) = self.range();
        let found = pitch::detect(&self.sound.wave.mixed(a, b), self.sound.wave.rate);
        self.dialog = Some(Dlg::Pitch(PitchBox { found, semitones: 0.0, cents: 0.0, keep_length: true, by_tuning: self.link.is_some(), class: found.map_or(0, |p| Note::of(p.hz).midi.rem_euclid(12)), octave: None }));
    }

    // ---------- Keys ----------

    /// One input event with the editor in front; whether it was used.
    pub fn key_event(&mut self, event: &egui::Event, cmds: &mut Vec<SoundCmd>) -> bool {
        use egui::{Event, Key};
        match event {
            Event::Copy => cmds.push(SoundCmd::Copy),
            Event::Cut => cmds.push(SoundCmd::Cut),
            Event::Paste(_) => cmds.push(SoundCmd::Paste),
            Event::Key { key, pressed: true, modifiers: m, .. } => {
                let (ctrl, shift, alt) = (m.command, m.shift, m.alt);
                let step = self.spp.round().max(1.0) as usize;
                match key {
                    Key::Space if shift => cmds.push(SoundCmd::PlayLoop),
                    Key::Space => cmds.push(SoundCmd::PlayToggle),
                    Key::Z if ctrl && shift => cmds.push(SoundCmd::Redo),
                    Key::Z if ctrl => cmds.push(SoundCmd::Undo),
                    Key::Y if ctrl => cmds.push(SoundCmd::Redo),
                    Key::A if ctrl => cmds.push(SoundCmd::SelectAll),
                    Key::V if ctrl && alt => cmds.push(SoundCmd::MixPaste),
                    Key::Delete | Key::Backspace => cmds.push(SoundCmd::Delete),
                    Key::Equals | Key::Plus if ctrl => cmds.push(SoundCmd::ZoomIn),
                    Key::Minus if ctrl => cmds.push(SoundCmd::ZoomOut),
                    Key::Escape => {
                        if self.playing.is_some() || self.follow.is_some() {
                            cmds.push(SoundCmd::Stop);
                        } else {
                            self.sel = None;
                        }
                    }
                    Key::Home => self.move_cursor(0, shift),
                    Key::End => self.move_cursor(self.len(), shift),
                    Key::ArrowLeft if !ctrl && !alt => self.move_cursor(self.cursor.saturating_sub(step), shift),
                    Key::ArrowRight if !ctrl && !alt => self.move_cursor((self.cursor + step).min(self.len()), shift),
                    _ => return false,
                }
            }
            _ => return false,
        }
        true
    }

    fn move_cursor(&mut self, to: usize, extend: bool) {
        let to = to.min(self.len());
        if extend {
            let anchor = self.sel.map_or(self.cursor, |(a, b)| if self.cursor == a { b } else { a });
            let (a, b) = (anchor.min(to), anchor.max(to));
            self.sel = (b > a).then_some((a, b));
        } else {
            self.sel = None;
        }
        self.cursor = to;
        self.keep_in_view(to);
    }

    // ---------- Drawing ----------

    pub fn draw(&mut self, ui: &mut Ui, input_on: bool) {
        // What's playing moves the line, and ends.
        if self.playing.as_ref().is_some_and(Playback::ended) {
            self.playing = None;
        }
        if let Some(at) = self.play_line() {
            self.keep_in_view(at);
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(30));
        }
        self.toolbar(ui);
        ui.add_space(2.0);
        self.info_line(ui);
        self.tracker_row(ui);
        let full = ui.available_rect_before_wrap();
        let bottom = 22.0;
        let overview_h = 14.0;
        let ruler_h = 18.0;
        let top = full.min.y;
        let overview = Rect::from_min_size(pos2(full.min.x + 4.0, top), vec2(full.width() - 8.0, overview_h));
        let ruler = Rect::from_min_size(pos2(full.min.x + 4.0, top + overview_h + 2.0), vec2(full.width() - 8.0, ruler_h));
        let waves = Rect::from_min_max(pos2(full.min.x + 4.0, ruler.max.y), pos2(full.max.x - 4.0, (full.max.y - bottom).max(ruler.max.y + 40.0)));
        ui.allocate_rect(full, Sense::hover());
        self.canvas_w = waves.width();
        if self.fit_wanted {
            self.fit_wanted = false;
            self.zoom_fit();
        }
        self.clamp_view();
        if self.peaks.as_ref().is_none_or(|p| p.revision != self.sound.revision) {
            self.peaks = Some(build_peaks(&self.sound));
        }
        self.overview(ui, overview, input_on);
        self.ruler(ui, ruler);
        self.waves(ui, waves, input_on);
        let text = if self.said.is_empty() {
            self.status_words()
        } else if let Some(f) = &self.follow {
            format!("{} \u{b7} {}", f.says, self.said)
        } else {
            self.said.clone()
        };
        ui.painter().text(pos2(full.min.x + 6.0, full.max.y - 4.0), Align2::LEFT_BOTTOM, text, FontId::proportional(12.5), theme::text_dim());
        self.dialogs(ui.ctx());
        self.tags_dialog(ui.ctx());
    }

    fn toolbar(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if let Some(f) = self.follow.clone() {
                // Another player has this file: Play and Pause work it, Stop ends it.
                if ui.button(if f.sounding { tr("Pause") } else { tr("Play") }).on_hover_text(tr("Pause or carry on the playback of this file (Space)")).clicked() {
                    self.cmds.push(SoundCmd::PlayToggle);
                }
                if ui.button(tr("Stop")).on_hover_text(tr("Stop the playback of this file")).clicked() {
                    self.cmds.push(SoundCmd::Stop);
                }
            } else {
                let playing = self.is_playing();
                if ui.button(if playing { tr("Stop") } else { tr("Play") }).on_hover_text(tr("Play (Space): the selection, or from the cursor on")).clicked() {
                    self.cmds.push(SoundCmd::PlayToggle);
                }
            }
            if ui.button(tr("Play all")).clicked() {
                self.cmds.push(SoundCmd::Play);
            }
            if ui.button(tr("Loop")).on_hover_text(tr("Play the selection, or all of it, round and round (Shift+Space)")).clicked() {
                self.cmds.push(SoundCmd::PlayLoop);
            }
            ui.separator();
            for (tool, label, tip) in [(Tool::Select, tr("Select"), tr("Click for the cursor, drag for a selection")), (Tool::Pencil, tr("Pencil"), tr("Draw sample values with the mouse (zoomed in close)")), (Tool::Line, tr("Line"), tr("Drag a straight line of sample values (zoomed in close)"))] {
                if ui.selectable_label(self.tool == tool, label).on_hover_text(tip).clicked() {
                    self.tool = tool;
                }
            }
            ui.separator();
            if ui.button("+").on_hover_text(tr("Zoom in (Ctrl+=)")).clicked() {
                self.cmds.push(SoundCmd::ZoomIn);
            }
            if ui.button("\u{2212}").on_hover_text(tr("Zoom out (Ctrl+-)")).clicked() {
                self.cmds.push(SoundCmd::ZoomOut);
            }
            if ui.button(tr("Fit")).on_hover_text(tr("Show the whole sound")).clicked() {
                self.cmds.push(SoundCmd::ZoomFit);
            }
            if ui.add_enabled(self.sel.is_some(), egui::Button::new(tr("Zoom to selection"))).on_hover_text(tr("The selection fills the view")).on_disabled_hover_text(tr("Select a part of the sound first")).clicked() {
                self.cmds.push(SoundCmd::ZoomSelection);
            }
            ui.checkbox(&mut self.snap, tr("Snap to zero crossings")).on_hover_text(tr("The cursor and selection edges move to where the wave crosses the middle line, so cuts don't click"));
        });
    }

    fn info_line(&mut self, ui: &mut Ui) {
        let w = &self.sound.wave;
        let rate = w.rate;
        let (a, b) = self.range();
        if self.stats.is_none_or(|s| s.0 != self.sound.revision || s.1 != a || s.2 != b) && b - a <= 20_000_000 {
            let part = w.slice(a, b);
            let count = part.iter().map(Vec::len).sum::<usize>().max(1);
            let peak = part.iter().flatten().fold(0.0f32, |m, v| m.max(v.abs()));
            let rms = (part.iter().flatten().map(|v| v * v).sum::<f32>() / count as f32).sqrt();
            self.stats = Some((self.sound.revision, a, b, peak, rms));
        }
        let (peak, rms) = self.stats.map_or((0.0, 0.0), |s| (s.3, s.4));
        let mut parts = vec![format!("{} Hz", rate.round()), if w.channels() == 1 { tr("mono").to_string() } else { tr("stereo").to_string() }, crate::sound::clock(w.seconds())];
        parts.push(tf!("{} frames", w.len()));
        parts.push(tf!("cursor {:.4} s (frame {})", self.cursor as f64 / rate, self.cursor));
        if let Some((a, b)) = self.sel {
            parts.push(tf!("selection {:.4} s to {:.4} s ({:.4} s)", a as f64 / rate, b as f64 / rate, (b - a) as f64 / rate));
        }
        parts.push(tf!("peak {} \u{b7} level {}", crate::sound_edit::db_text(peak), crate::sound_edit::db_text(rms)));
        if let Some(l) = self.link {
            let m = self.sound.meta;
            parts.push(tf!("sample {} \u{b7} base rate {} Hz \u{b7} relative note {} \u{b7} finetune {}", l.sample, rate.round(), m.relative, m.finetune));
            if m.kind != LoopKind::Off {
                parts.push(tf!("loop {} to {}", m.loop_start, m.loop_end));
            }
            if m.sus_kind != LoopKind::Off {
                parts.push(tf!("sustain loop {} to {}", m.sus_start, m.sus_end));
            }
        }
        if self.link.is_none() && self.lib_link.is_some() {
            let m = self.sound.meta;
            if m.kind != LoopKind::Off && m.loop_end > m.loop_start {
                parts.push(tf!("loop {} to {}", m.loop_start, m.loop_end));
            }
        }
        ui.add(egui::Label::new(egui::RichText::new(parts.join(" \u{b7} ")).color(theme::text_dim())).wrap());
    }

    /// Whether the loop strip is there: for a tracker sample, and for an instrument opened from the library (its loop is
    /// shown, can be dragged or typed, and goes back with it).
    pub(super) fn has_loop_strip(&self) -> bool {
        self.link.is_some() || self.lib_link.is_some()
    }

    /// For an instrument from the library: its loop kind and ends, to set as well as to drag.
    fn library_loop_row(&mut self, ui: &mut Ui) {
        if self.lib_link.is_none() {
            return;
        }
        let n = self.len();
        let mut m = self.sound.meta;
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Loop"));
            egui::ComboBox::from_id_salt("sound-lib-loop-kind")
                .selected_text(match m.kind {
                    LoopKind::Off => tr("Off"),
                    LoopKind::Forward => tr("Forward"),
                    LoopKind::PingPong => tr("Ping-pong"),
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut m.kind, LoopKind::Off, tr("Off"));
                    ui.selectable_value(&mut m.kind, LoopKind::Forward, tr("Forward"));
                    ui.selectable_value(&mut m.kind, LoopKind::PingPong, tr("Ping-pong"));
                });
            if m.kind != LoopKind::Off {
                if self.sound.meta.kind == LoopKind::Off && m.loop_end <= m.loop_start {
                    (m.loop_start, m.loop_end) = self.sel.unwrap_or((0, n));
                }
                ui.add(egui::DragValue::new(&mut m.loop_start).range(0..=n.saturating_sub(1)).speed(1.0).prefix(tr("from ")));
                ui.add(egui::DragValue::new(&mut m.loop_end).range(1..=n).speed(1.0).prefix(tr("to ")));
                m.loop_end = m.loop_end.max(m.loop_start + 1).min(n.max(1));
            }
        });
        if m != self.sound.meta {
            self.sound.set_meta(m);
        }
    }

    /// For a tracker sample: its loop kind and ends, and its tuning, to set as well as to drag.
    fn tracker_row(&mut self, ui: &mut Ui) {
        let Some(link) = self.link else { return self.library_loop_row(ui) };
        let n = self.len();
        let mut m = self.sound.meta;
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Loop"));
            egui::ComboBox::from_id_salt("sound-loop-kind").selected_text(match m.kind {
                LoopKind::Off => tr("Off"),
                LoopKind::Forward => tr("Forward"),
                LoopKind::PingPong => tr("Ping-pong"),
            }).show_ui(ui, |ui| {
                ui.selectable_value(&mut m.kind, LoopKind::Off, tr("Off"));
                ui.selectable_value(&mut m.kind, LoopKind::Forward, tr("Forward"));
                if !link.amiga {
                    ui.selectable_value(&mut m.kind, LoopKind::PingPong, tr("Ping-pong"));
                }
            });
            if m.kind != LoopKind::Off {
                if self.sound.meta.kind == LoopKind::Off && m.loop_end <= m.loop_start {
                    (m.loop_start, m.loop_end) = self.sel.unwrap_or((0, n));
                }
                ui.add(egui::DragValue::new(&mut m.loop_start).range(0..=n.saturating_sub(1)).speed(1.0).prefix(tr("from ")));
                ui.add(egui::DragValue::new(&mut m.loop_end).range(1..=n).speed(1.0).prefix(tr("to ")));
                m.loop_end = m.loop_end.max(m.loop_start + 1).min(n.max(1));
            }
            if !link.amiga {
                ui.separator();
                ui.label(tr("Sustain loop"));
                egui::ComboBox::from_id_salt("sound-sus-kind").selected_text(match m.sus_kind {
                    LoopKind::Off => tr("Off"),
                    LoopKind::Forward => tr("Forward"),
                    LoopKind::PingPong => tr("Ping-pong"),
                }).show_ui(ui, |ui| {
                    ui.selectable_value(&mut m.sus_kind, LoopKind::Off, tr("Off"));
                    ui.selectable_value(&mut m.sus_kind, LoopKind::Forward, tr("Forward"));
                    ui.selectable_value(&mut m.sus_kind, LoopKind::PingPong, tr("Ping-pong"));
                });
                if m.sus_kind != LoopKind::Off {
                    if self.sound.meta.sus_kind == LoopKind::Off && m.sus_end <= m.sus_start {
                        (m.sus_start, m.sus_end) = self.sel.unwrap_or((0, n));
                    }
                    ui.add(egui::DragValue::new(&mut m.sus_start).range(0..=n.saturating_sub(1)).speed(1.0).prefix(tr("from ")));
                    ui.add(egui::DragValue::new(&mut m.sus_end).range(1..=n).speed(1.0).prefix(tr("to ")));
                    m.sus_end = m.sus_end.max(m.sus_start + 1).min(n.max(1));
                }
            }
            ui.separator();
            ui.label(tf!("Base rate {} Hz", self.sound.wave.rate.round()));
            if !link.amiga {
                ui.add(egui::DragValue::new(&mut m.relative).range(-96..=95).prefix(tr("relative note ")));
            }
            let range = if link.amiga { -8..=7 } else { -128..=127 };
            ui.add(egui::DragValue::new(&mut m.finetune).range(range).prefix(tr("finetune ")));
        });
        if m != self.sound.meta {
            self.sound.set_meta(m);
        }
    }

    fn x_of(&self, rect: Rect, frame: f64) -> f32 {
        rect.min.x + ((frame - self.view_start) / self.spp) as f32
    }

    fn frame_at(&self, rect: Rect, x: f32) -> f64 {
        self.view_start + f64::from(x - rect.min.x) * self.spp
    }

    fn overview(&mut self, ui: &mut Ui, rect: Rect, input_on: bool) {
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 2.0, ui.visuals().extreme_bg_color);
        let n = self.len().max(1) as f64;
        let thumb_a = rect.min.x + (self.view_start / n) as f32 * rect.width();
        let thumb_b = rect.min.x + ((self.view_start + f64::from(self.canvas_w) * self.spp).min(n) / n) as f32 * rect.width();
        painter.rect_filled(Rect::from_min_max(pos2(thumb_a, rect.min.y), pos2(thumb_b.max(thumb_a + 4.0), rect.max.y)), 2.0, theme::accent().gamma_multiply(0.45));
        let response = ui.interact(rect, ui.make_persistent_id("sound-overview"), Sense::click_and_drag());
        if input_on && let Some(p) = response.interact_pointer_pos().filter(|_| response.dragged() || response.clicked()) {
            let at = f64::from((p.x - rect.min.x) / rect.width()) * n;
            self.view_start = at - f64::from(self.canvas_w) * self.spp / 2.0;
            self.clamp_view();
        }
    }

    fn ruler(&mut self, ui: &mut Ui, rect: Rect) {
        let painter = ui.painter_at(rect);
        // A click on the ruler moves the playback another player is making of this file.
        if self.follow.is_some() {
            let response = ui.interact(rect, ui.make_persistent_id("sound-ruler"), Sense::click());
            if let Some(p) = response.interact_pointer_pos().filter(|_| response.clicked()) {
                self.seek_wanted = Some(self.frame_at(rect, p.x).round().clamp(0.0, self.len() as f64) as usize);
            }
        }
        let rate = self.sound.wave.rate;
        let per_second = rate / self.spp;
        let steps = [0.0005, 0.001, 0.002, 0.005, 0.01, 0.02, 0.05, 0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0, 1800.0, 3600.0];
        let step = steps.iter().copied().find(|s| s * per_second >= 90.0).unwrap_or(7200.0);
        let first = (self.view_start / rate / step).floor() as i64;
        let last = ((self.view_start + f64::from(rect.width()) * self.spp) / rate / step).ceil() as i64;
        let decimals = if step >= 1.0 { 0 } else if step >= 0.1 { 1 } else if step >= 0.01 { 2 } else { 4 };
        let colour = theme::text_dim();
        for k in first..=last {
            let t = k as f64 * step;
            let x = self.x_of(rect, t * rate);
            if x < rect.min.x - 1.0 || x > rect.max.x + 1.0 {
                continue;
            }
            painter.line_segment([pos2(x, rect.max.y - 7.0), pos2(x, rect.max.y)], Stroke::new(1.0, colour));
            let label = if t >= 60.0 { format!("{}:{:0w$.d$}", (t / 60.0) as u64, t % 60.0, w = if decimals > 0 { 3 + decimals } else { 2 }, d = decimals) } else { format!("{t:.decimals$}") };
            painter.text(pos2(x + 3.0, rect.min.y), Align2::LEFT_TOP, label, FontId::proportional(11.0), colour);
        }
        painter.line_segment([pos2(rect.min.x, rect.max.y), pos2(rect.max.x, rect.max.y)], Stroke::new(1.0, colour));
    }

    /// The lane of a channel.
    fn lane(&self, rect: Rect, channel: usize) -> Rect {
        let n = self.sound.wave.channels().max(1);
        let h = rect.height() / n as f32;
        Rect::from_min_size(pos2(rect.min.x, rect.min.y + h * channel as f32), vec2(rect.width(), h))
    }

    fn lane_of_y(&self, rect: Rect, y: f32) -> usize {
        let n = self.sound.wave.channels().max(1);
        (((y - rect.min.y) / (rect.height() / n as f32)).floor().max(0.0) as usize).min(n - 1)
    }

    fn value_at(lane: Rect, y: f32) -> f32 {
        ((lane.center().y - y) / (lane.height() * 0.5 * 0.92)).clamp(-1.0, 1.0)
    }

    fn y_of(lane: Rect, v: f32) -> f32 {
        lane.center().y - v * lane.height() * 0.5 * 0.92
    }

    fn close_enough_to_draw(&self) -> bool {
        self.spp <= 2.0
    }

    fn waves(&mut self, ui: &mut Ui, rect: Rect, input_on: bool) {
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, ui.visuals().extreme_bg_color);
        let channels = self.sound.wave.channels();
        let colour = theme::accent();
        for ch in 0..channels {
            let lane = self.lane(rect, ch);
            painter.line_segment([pos2(lane.min.x, lane.center().y), pos2(lane.max.x, lane.center().y)], Stroke::new(1.0, theme::text_faint().gamma_multiply(0.6)));
            if ch > 0 {
                painter.line_segment([lane.left_top(), lane.right_top()], Stroke::new(1.0, theme::text_faint()));
            }
            self.paint_channel(&painter, lane, ch, colour);
        }
        // The loop of a tracker sample, in a strip along the top, and the selection over all.
        let loop_strip = Rect::from_min_size(rect.min, vec2(rect.width(), 12.0));
        let m = self.sound.meta;
        if self.has_loop_strip() {
            painter.rect_filled(loop_strip, 0.0, Color32::from_black_alpha(60));
            if m.kind != LoopKind::Off && m.loop_end > m.loop_start {
                let (xa, xb) = (self.x_of(rect, m.loop_start as f64), self.x_of(rect, m.loop_end as f64));
                let band = Rect::from_min_max(pos2(xa, rect.min.y), pos2(xb, rect.max.y));
                painter.rect_filled(band.intersect(rect), 0.0, Color32::from_rgb(90, 200, 120).gamma_multiply(0.14));
                painter.rect_filled(Rect::from_min_max(pos2(xa, loop_strip.min.y), pos2(xb, loop_strip.max.y)).intersect(rect), 0.0, Color32::from_rgb(90, 200, 120).gamma_multiply(0.6));
                for x in [xa, xb] {
                    painter.line_segment([pos2(x, rect.min.y), pos2(x, rect.max.y)], Stroke::new(2.0, Color32::from_rgb(90, 200, 120)));
                }
            } else {
                painter.text(loop_strip.left_center() + vec2(4.0, 0.0), Align2::LEFT_CENTER, tr("drag here to set a loop"), FontId::proportional(10.0), theme::text_dim());
            }
        }
        if self.link.is_some_and(|l| !l.amiga) {
            let strip = Rect::from_min_size(rect.min + vec2(0.0, 12.0), vec2(rect.width(), 12.0));
            let orange = Color32::from_rgb(235, 150, 50);
            painter.rect_filled(strip, 0.0, Color32::from_black_alpha(40));
            if m.sus_kind != LoopKind::Off && m.sus_end > m.sus_start {
                let (xa, xb) = (self.x_of(rect, m.sus_start as f64), self.x_of(rect, m.sus_end as f64));
                painter.rect_filled(Rect::from_min_max(pos2(xa, rect.min.y), pos2(xb, rect.max.y)).intersect(rect), 0.0, orange.gamma_multiply(0.12));
                painter.rect_filled(Rect::from_min_max(pos2(xa, strip.min.y), pos2(xb, strip.max.y)).intersect(rect), 0.0, orange.gamma_multiply(0.6));
                for x in [xa, xb] {
                    painter.line_segment([pos2(x, rect.min.y), pos2(x, rect.max.y)], Stroke::new(1.5, orange));
                }
            } else {
                painter.text(strip.left_center() + vec2(4.0, 0.0), Align2::LEFT_CENTER, tr("drag here to set a sustain loop"), FontId::proportional(10.0), theme::text_dim());
            }
        }
        if let Some((a, b)) = self.sel {
            let sel = Rect::from_min_max(pos2(self.x_of(rect, a as f64), rect.min.y), pos2(self.x_of(rect, b as f64), rect.max.y)).intersect(rect);
            painter.rect_filled(sel, 0.0, theme::accent().gamma_multiply(0.22));
        }
        let cx = self.x_of(rect, self.cursor as f64);
        if cx >= rect.min.x && cx <= rect.max.x {
            painter.line_segment([pos2(cx, rect.min.y), pos2(cx, rect.max.y)], Stroke::new(1.0, ui.visuals().text_color()));
        }
        self.fade_paint(&painter, rect, ui.visuals().extreme_bg_color);
        self.autotune_paint(&painter, rect);
        if let Some(at) = self.play_line() {
            let x = self.x_of(rect, at as f64);
            painter.line_segment([pos2(x, rect.min.y), pos2(x, rect.max.y)], Stroke::new(2.0, Color32::from_rgb(240, 180, 40)));
        }
        if matches!(self.tool, Tool::Pencil | Tool::Line) && !self.close_enough_to_draw() {
            painter.text(rect.center_top() + vec2(0.0, 16.0), Align2::CENTER_TOP, tr("Zoom in closer to draw."), FontId::proportional(13.0), theme::text_dim());
        }
        if let Some(Drag::Line { channel, from, to }) = &self.drag {
            let lane = self.lane(rect, *channel);
            let p = |(f, v): &(usize, f32)| pos2(self.x_of(rect, *f as f64), Self::y_of(lane, *v));
            painter.line_segment([p(from), p(to)], Stroke::new(1.5, Color32::from_rgb(240, 180, 40)));
        }
        let response = ui.interact(rect, ui.make_persistent_id("sound-waves"), Sense::click_and_drag());
        self.fade_handles(ui, rect, &painter);
        if self.sel.is_some() {
            crate::fit::context_menu(&response, |ui| {
                for cmd in SELECTION_MENU {
                    let Some(cmd) = cmd else {
                        ui.separator();
                        continue;
                    };
                    if ui.button(tr(cmd.label())).clicked() {
                        self.cmds.push(cmd);
                        ui.close();
                    }
                }
            });
        }
        if input_on {
            let sus_strip = Rect::from_min_size(rect.min + vec2(0.0, 12.0), vec2(rect.width(), 12.0));
            self.mouse(ui, rect, &response, loop_strip, sus_strip);
            if self.follow.is_some()
                && response.clicked_by(egui::PointerButton::Primary)
                && let Some(p) = response.interact_pointer_pos()
            {
                self.seek_wanted = Some(self.frame_at(rect, p.x).round().clamp(0.0, self.len() as f64) as usize);
            }
        }
    }

    fn paint_channel(&self, painter: &egui::Painter, lane: Rect, ch: usize, colour: Color32) {
        let data = &self.sound.wave.chans[ch];
        let n = data.len();
        if n == 0 {
            return;
        }
        let width = lane.width();
        let spp = self.spp;
        if spp < 1.0 {
            // Past single samples: the wave as a line through them, and a dot on each when they're far apart.
            let first = (self.view_start.floor() as usize).saturating_sub(1);
            let last = ((self.view_start + f64::from(width) * spp).ceil() as usize + 1).min(n);
            let pts: Vec<Pos2> = (first..last).map(|i| pos2(lane.min.x + ((i as f64 - self.view_start) / spp) as f32, Self::y_of(lane, data[i]))).collect();
            if pts.len() >= 2 {
                painter.add(egui::Shape::line(pts.clone(), Stroke::new(1.5, colour)));
            }
            if 1.0 / spp >= 6.0 {
                for (k, p) in pts.iter().enumerate() {
                    painter.line_segment([pos2(p.x, lane.center().y), *p], Stroke::new(1.0, colour.gamma_multiply(0.4)));
                    painter.circle_filled(*p, 2.5, colour);
                    let _ = k;
                }
            }
            return;
        }
        let blocks = self.peaks.as_ref().map(|p| &p.blocks[ch]);
        let mut shapes = Vec::with_capacity(width as usize);
        let stroke = Stroke::new(1.0, colour);
        let mut prev: Option<(f32, f32)> = None;
        for px in 0..width as usize {
            let f0 = (self.view_start + px as f64 * spp).floor() as usize;
            let f1 = ((self.view_start + (px as f64 + 1.0) * spp).ceil() as usize).min(n);
            if f0 >= n {
                break;
            }
            let (mut lo, mut hi) = (f32::MAX, f32::MIN);
            let mut i = f0;
            while i < f1 {
                if i.is_multiple_of(BLOCK) && i + BLOCK <= f1 && let Some(b) = blocks {
                    let (l, h) = b[i / BLOCK];
                    lo = lo.min(l);
                    hi = hi.max(h);
                    i += BLOCK;
                } else {
                    lo = lo.min(data[i]);
                    hi = hi.max(data[i]);
                    i += 1;
                }
            }
            if lo > hi {
                continue;
            }
            // A column joins the one before, so a steep wave has no gaps.
            if let Some((pl, ph)) = prev {
                if pl > hi {
                    hi = pl;
                } else if ph < lo {
                    lo = ph;
                }
            }
            prev = Some((lo, hi));
            let x = lane.min.x + px as f32 + 0.5;
            let (ya, yb) = (Self::y_of(lane, hi), Self::y_of(lane, lo));
            shapes.push(egui::Shape::line_segment([pos2(x, ya.min(yb - 1.0).max(lane.min.y)), pos2(x, yb.min(lane.max.y).max(ya + 1.0))], stroke));
        }
        painter.extend(shapes);
    }

    fn mouse(&mut self, ui: &mut Ui, rect: Rect, response: &egui::Response, loop_strip: Rect, sus_strip: Rect) {
        let ctx = ui.ctx().clone();
        // The wheel zooms, about the middle of the selection (or the pointer when nothing is selected); Shift and the
        // wheel, or scrolling sideways, moves along the sound.
        if response.hovered() {
            let (scroll, zoom, shift) = ctx.input(|i| (i.smooth_scroll_delta, i.zoom_delta(), i.modifiers.shift));
            if let Some(p) = response.hover_pos() {
                let pointer = self.frame_at(rect, p.x);
                // Shift turns the wheel sideways (egui may already have done so).
                let (along, up) = if shift { (scroll.x + scroll.y, 0.0) } else { (scroll.x, scroll.y) };
                if zoom != 1.0 {
                    self.zoom_about_focus(f64::from(zoom), pointer);
                } else if up != 0.0 {
                    // A smooth wheel sends a notch in pieces: zoom by each piece, a notch about a third.
                    self.zoom_about_focus((f64::from(up) / 120.0).exp2(), pointer);
                }
                if along != 0.0 {
                    self.view_start -= f64::from(along) * self.spp;
                    self.clamp_view();
                }
            }
        }
        let n = self.len();
        let pos = response.interact_pointer_pos().or(response.hover_pos());
        let shift = ctx.input(|i| i.modifiers.shift);
        if response.drag_started_by(egui::PointerButton::Middle) {
            self.drag = Some(Drag::Scroll);
        }
        if response.drag_started_by(egui::PointerButton::Primary)
            && let Some(p) = response.interact_pointer_pos()
        {
            let frame = self.frame_at(rect, p.x).round().clamp(0.0, n as f64) as usize;
            let m = self.sound.meta;
            let near = |f: usize| (self.x_of(rect, f as f64) - p.x).abs() < 6.0;
            let pc = self.link.is_some_and(|l| !l.amiga);
            self.drag = if pc && sus_strip.contains(p) {
                Some(if m.sus_kind != LoopKind::Off && near(m.sus_start) {
                    Drag::SusStart
                } else if m.sus_kind != LoopKind::Off && near(m.sus_end) {
                    Drag::SusEnd
                } else {
                    Drag::NewSus { anchor: frame }
                })
            } else if self.has_loop_strip() && loop_strip.contains(p) {
                Some(if m.kind != LoopKind::Off && near(m.loop_start) {
                    Drag::LoopStart
                } else if m.kind != LoopKind::Off && near(m.loop_end) {
                    Drag::LoopEnd
                } else {
                    Drag::NewLoop { anchor: frame, before: m }
                })
            } else if self.has_loop_strip() && m.kind != LoopKind::Off && (near(m.loop_start) || near(m.loop_end)) && self.tool == Tool::Select {
                Some(if near(m.loop_start) { Drag::LoopStart } else { Drag::LoopEnd })
            } else {
                match self.tool {
                    Tool::Select => {
                        let anchor = if shift { self.sel.map_or(self.cursor, |(a, b)| if self.cursor == a { b } else { a }) } else { self.snapped(frame) };
                        Some(Drag::Select { anchor })
                    }
                    Tool::Pencil | Tool::Line if self.close_enough_to_draw() => {
                        let channel = self.lane_of_y(rect, p.y);
                        let value = Self::value_at(self.lane(rect, channel), p.y);
                        if self.tool == Tool::Pencil {
                            Some(Drag::Pencil { channel, last: None, original: Default::default() })
                        } else {
                            Some(Drag::Line { channel, from: (frame.min(n.saturating_sub(1)), value), to: (frame.min(n.saturating_sub(1)), value) })
                        }
                    }
                    _ => None,
                }
            };
            if matches!(self.drag, Some(Drag::LoopStart | Drag::LoopEnd | Drag::NewLoop { .. } | Drag::SusStart | Drag::SusEnd | Drag::NewSus { .. })) {
                self.loop_before = Some(self.sound.meta);
            }
        }
        if response.dragged()
            && let (Some(p), Some(drag)) = (pos, self.drag.take())
        {
            self.drag = Some(self.drag_step(rect, p, drag));
            // Near an edge, the view moves on.
            if p.x < rect.min.x + 6.0 {
                self.view_start -= 12.0 * self.spp;
                self.clamp_view();
            } else if p.x > rect.max.x - 6.0 {
                self.view_start += 12.0 * self.spp;
                self.clamp_view();
            }
        }
        if response.drag_stopped() {
            self.finish_drag(rect, pos);
        } else if response.clicked_by(egui::PointerButton::Primary)
            && self.tool == Tool::Select
            && let Some(p) = pos
        {
            let frame = self.snapped(self.frame_at(rect, p.x).round().clamp(0.0, n as f64) as usize);
            if shift {
                let anchor = self.cursor;
                self.sel = (frame != anchor).then_some((anchor.min(frame), anchor.max(frame)));
            } else {
                self.sel = None;
                self.cursor = frame;
            }
        }
        if response.double_clicked() {
            self.select(0, n);
        }
    }

    fn drag_step(&mut self, rect: Rect, p: Pos2, drag: Drag) -> Drag {
        let n = self.len();
        let frame = self.frame_at(rect, p.x).round().clamp(0.0, n as f64) as usize;
        match drag {
            Drag::Select { anchor } => {
                let f = self.snapped(frame);
                self.sel = (f != anchor).then_some((anchor.min(f), anchor.max(f)));
                self.cursor = anchor.min(f);
                Drag::Select { anchor }
            }
            Drag::Scroll => Drag::Scroll,
            Drag::LoopStart => {
                self.sound.meta.loop_start = frame.min(self.sound.meta.loop_end.saturating_sub(1));
                Drag::LoopStart
            }
            Drag::LoopEnd => {
                self.sound.meta.loop_end = frame.max(self.sound.meta.loop_start + 1).min(n);
                Drag::LoopEnd
            }
            Drag::SusStart => {
                self.sound.meta.sus_start = frame.min(self.sound.meta.sus_end.saturating_sub(1));
                Drag::SusStart
            }
            Drag::SusEnd => {
                self.sound.meta.sus_end = frame.max(self.sound.meta.sus_start + 1).min(n);
                Drag::SusEnd
            }
            Drag::NewSus { anchor } => {
                let (a, b) = (anchor.min(frame), anchor.max(frame));
                if b > a {
                    self.sound.meta.sus_start = a;
                    self.sound.meta.sus_end = b;
                    if self.sound.meta.sus_kind == LoopKind::Off {
                        self.sound.meta.sus_kind = LoopKind::Forward;
                    }
                }
                Drag::NewSus { anchor }
            }
            Drag::NewLoop { anchor, before } => {
                let (a, b) = (anchor.min(frame), anchor.max(frame));
                if b > a {
                    self.sound.meta.loop_start = a;
                    self.sound.meta.loop_end = b;
                    if self.sound.meta.kind == LoopKind::Off {
                        self.sound.meta.kind = LoopKind::Forward;
                    }
                }
                Drag::NewLoop { anchor, before }
            }
            Drag::Pencil { channel, last, mut original } => {
                let lane = self.lane(rect, channel);
                let value = Self::value_at(lane, p.y);
                let f = frame.min(n.saturating_sub(1));
                let (from, v0) = last.unwrap_or((f, value));
                let (lo, hi) = (from.min(f), from.max(f));
                for (i, slot) in self.sound.wave.chans[channel].iter_mut().enumerate().take(hi + 1).skip(lo) {
                    let t = if hi == lo { 1.0 } else { (i - lo) as f32 / (hi - lo) as f32 };
                    // The stroke runs from the last point to this one.
                    let v = if from <= f { v0 + (value - v0) * t } else { value + (v0 - value) * t };
                    original.entry(i).or_insert(*slot);
                    *slot = v;
                }
                self.sound.revision += 1;
                Drag::Pencil { channel, last: Some((f, value)), original }
            }
            Drag::Line { channel, from, .. } => {
                let lane = self.lane(rect, channel);
                Drag::Line { channel, from, to: (frame.min(n.saturating_sub(1)), Self::value_at(lane, p.y)) }
            }
        }
    }

    fn finish_drag(&mut self, _rect: Rect, _pos: Option<Pos2>) {
        match self.drag.take() {
            Some(Drag::Pencil { channel, original, .. }) => {
                let (Some((&lo, _)), Some((&hi, _))) = (original.first_key_value(), original.last_key_value()) else { return };
                let drawn: Vec<f32> = self.sound.wave.chans[channel][lo..=hi].to_vec();
                for (&i, &v) in &original {
                    self.sound.wave.chans[channel][i] = v;
                }
                self.sound.draw(channel, lo, &drawn);
            }
            Some(Drag::Line { channel, from, to }) => {
                let ((f0, v0), (f1, v1)) = if from.0 <= to.0 { (from, to) } else { (to, from) };
                let values: Vec<f32> = (f0..=f1).map(|i| if f1 == f0 { v1 } else { v0 + (v1 - v0) * (i - f0) as f32 / (f1 - f0) as f32 }).collect();
                self.sound.draw(channel, f0, &values);
            }
            Some(Drag::LoopStart | Drag::LoopEnd | Drag::NewLoop { .. } | Drag::SusStart | Drag::SusEnd | Drag::NewSus { .. }) => {
                if let Some(before) = self.loop_before.take() {
                    let now = self.sound.meta;
                    self.sound.meta = before;
                    self.sound.set_meta(now);
                }
            }
            _ => {}
        }
    }

    // ---------- Boxes ----------

    /// The Tags window: the sound's tags and pictures, edited as they stand (they're saved with the sound).
    fn tags_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut state) = self.tags_window.take() else { return };
        let mut open = true;
        let dirty = self.tags_changed();
        let mut acts = Vec::new();
        crate::fit::Dialog::new(tr("Tags")).open(&mut open).default_width(480.0).default_height(560.0).show(ctx, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| {
                let out = crate::sound_tags_ui::show(ui, &mut self.tags, &mut state, dirty, dirty);
                for act in out.acts {
                    match act {
                        crate::sound_tags_ui::Act::Revert => self.tags = self.tags_was.clone(),
                        crate::sound_tags_ui::Act::SaveTags => self.cmds.push(SoundCmd::Save),
                        other => acts.push(other),
                    }
                }
            });
        });
        self.tag_acts.extend(acts);
        if open {
            self.tags_window = Some(state);
        }
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        let Some(mut dlg) = self.dialog.take() else { return };
        let (a, b) = self.range();
        let rate = self.sound.wave.rate;
        let mut done = false;
        let mut cancel = false;
        let mut hear = false;
        let title = match &dlg {
            Dlg::Gain(_) => tr("Gain"),
            Dlg::Normalise(_) => tr("Normalise"),
            Dlg::Fade(f) => match f.kind {
                FadeKind::In => tr("Fade in"),
                FadeKind::Out => tr("Fade out"),
                FadeKind::Both => tr("Fade in and out"),
            },
            Dlg::Silence(_) => tr("Insert silence"),
            Dlg::MixPaste(_) => tr("Mix paste"),
            Dlg::Resample(_) => tr("Resample"),
            Dlg::Depth { .. } => tr("Change the depth"),
            Dlg::Restore(_) => tr("Restore 8-bit to 16-bit"),
            Dlg::Pitch(_) => tr("Pitch"),
            Dlg::Autotune(_) => tr("Correct to a key"),
            Dlg::Length { .. } => tr("Change the length, keeping the pitch"),
            Dlg::Save { .. } => tr("Save the sound as"),
            Dlg::Record(_) => tr("Record"),
        };
        crate::fit::Dialog::new(title).collapsible(false).resizable(false).show(ctx, |ui| {
            ui.set_min_width(380.0);
            match &mut dlg {
                Dlg::Gain(db) => {
                    ui.horizontal(|ui| {
                        ui.label(tr("Change the level by"));
                        ui.add(egui::DragValue::new(db).range(-60.0..=40.0).speed(0.1).suffix(" dB"));
                    });
                }
                Dlg::Normalise(peak) => {
                    ui.horizontal(|ui| {
                        ui.label(tr("Bring the loudest peak to"));
                        ui.add(egui::DragValue::new(peak).range(-60.0..=0.0).speed(0.1).suffix(" dB"));
                    });
                }
                Dlg::Fade(f) => hear = f.show(ui).hear,
                Dlg::Autotune(ab) => hear = ab.show(ui).hear,
                Dlg::Silence(secs) => {
                    ui.horizontal(|ui| {
                        ui.label(tr("Insert at the cursor"));
                        ui.add(egui::DragValue::new(secs).range(0.0..=3600.0).speed(0.05).suffix(" s"));
                    });
                }
                Dlg::MixPaste(level) => {
                    ui.horizontal(|ui| {
                        ui.label(tr("Mix in at the cursor, at"));
                        ui.add(egui::DragValue::new(level).range(0.0..=4.0).speed(0.01));
                        ui.label(tr("times the level"));
                    });
                }
                Dlg::Resample(to) => {
                    ui.label(tf!("The sound is at {} Hz.", rate.round()));
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr("New rate"));
                        ui.add(egui::DragValue::new(to).range(1000.0..=384_000.0).speed(10.0).suffix(" Hz"));
                        for r in [8363.0, 11_025.0, 16_726.0, 22_050.0, 44_100.0, 48_000.0, 96_000.0] {
                            if ui.small_button(format!("{}", r as u32)).clicked() {
                                *to = r;
                            }
                        }
                    });
                    ui.label(egui::RichText::new(tr("The sound keeps its pitch and length; it just has more or fewer samples. Going down filters first, so nothing folds back as noise.")).small().color(theme::text_dim()));
                }
                Dlg::Depth { bits, dither } => {
                    ui.horizontal(|ui| {
                        ui.label(tr("Depth"));
                        for (v, l) in [(4u8, tr("4-bit")), (8, tr("8-bit")), (16, tr("16-bit")), (24, tr("24-bit"))] {
                            ui.selectable_value(bits, v, l);
                        }
                    });
                    egui::ComboBox::from_label(tr("Dither")).selected_text(dither.label()).show_ui(ui, |ui| {
                        for d in Dither::ALL {
                            ui.selectable_value(dither, d, d.label());
                        }
                    });
                    ui.label(egui::RichText::new(tr("The samples are rounded to that many bits, as a file of that depth would hold them. (32-bit float keeps everything, so there's nothing to change.)")).small().color(theme::text_dim()));
                }
                Dlg::Restore(o) => {
                    ui.horizontal(|ui| {
                        ui.label(tr("Upsample"));
                        for n in [1u32, 2, 4] {
                            ui.selectable_value(&mut o.upsample, n, format!("{n}x"));
                        }
                    });
                    ui.checkbox(&mut o.dequantise, tr("Smooth the 8-bit steps"));
                    ui.add(egui::Slider::new(&mut o.denoise, 0.0..=1.0).text(tr("Take out hiss")));
                    ui.checkbox(&mut o.normalise, tr("Bring it up to full volume"));
                }
                Dlg::Pitch(pb) => self.pitch_body(ui, pb, a, b),
                Dlg::Length { percent } => {
                    let secs = (b - a) as f64 / rate;
                    ui.label(tf!("The {} is {:.3} s long.", if self.sel.is_some() { tr("selection") } else { tr("sound") }, secs));
                    ui.horizontal(|ui| {
                        ui.label(tr("New length"));
                        ui.add(egui::DragValue::new(percent).range(10.0..=1000.0).speed(0.5).suffix(" %"));
                        let mut s = secs * *percent / 100.0;
                        if ui.add(egui::DragValue::new(&mut s).range(0.001..=3600.0).speed(0.01).suffix(" s")).changed() {
                            *percent = s / secs.max(1e-9) * 100.0;
                        }
                    });
                    ui.label(egui::RichText::new(tr("The pitch stays: the sound is stretched or squeezed by overlapping small pieces of it.")).small().color(theme::text_dim()));
                }
                Dlg::Save { settings, selection } => {
                    settings_form(ui, settings);
                    if self.sel.is_some() {
                        ui.checkbox(selection, tr("Save only the selection"));
                    }
                }
                Dlg::Record(rb) => record_body(ui, rb, self.sound.wave.is_empty()),
            }
            ui.separator();
            ui.horizontal(|ui| match &mut dlg {
                Dlg::Pitch(_) => cancel = ui.button(tr("Close")).clicked(),
                Dlg::Record(rb) => {
                    done = rb.done.is_some() && ui.button(tr("Use the recording")).clicked();
                    cancel = ui.button(tr("Cancel")).clicked();
                }
                other => {
                    let label = match other {
                        Dlg::Save { .. } => tr("Save"),
                        Dlg::Fade(_) | Dlg::Autotune(_) => tr("OK"),
                        _ => tr("Apply"),
                    };
                    done = ui.button(label).clicked();
                    cancel = ui.button(tr("Cancel")).clicked();
                }
            });
        });
        if hear && let Dlg::Fade(f) = &dlg {
            self.hear_fade(f, a, b);
        }
        if hear && let Dlg::Autotune(ab) = &dlg {
            self.hear_autotune(ab, a, b);
        }
        if cancel {
            if let Dlg::Record(rb) = &mut dlg
                && let Some(r) = &mut rb.recorder
            {
                r.stop();
            }
            return;
        }
        if done {
            self.apply_dialog(dlg, a, b);
            return;
        }
        if let Dlg::Record(rb) = &dlg
            && rb.recorder.is_some()
        {
            ctx.request_repaint_after(std::time::Duration::from_millis(40));
        }
        self.dialog = Some(dlg);
    }

    fn pitch_body(&mut self, ui: &mut Ui, pb: &mut PitchBox, a: usize, b: usize) {
        let rate = self.sound.wave.rate;
        ui.label(egui::RichText::new(if self.sel.is_some() { tr("The pitch of the selection:") } else { tr("The pitch of the whole sound:") }).strong());
        match pb.found {
            Some(p) => {
                let n = Note::of(p.hz);
                ui.label(tf!("{} {:+.0} cents ({:.2} Hz, {:.0}% clear)", n.name(), n.cents.round() + 0.0, p.hz, p.clarity * 100.0));
            }
            None => {
                ui.label(tr("No clear pitch was found: it may be noise, too quiet, or have no steady note."));
            }
        }
        if ui.button(tr("Find it again")).clicked() {
            pb.found = pitch::detect(&self.sound.wave.mixed(a, b), rate);
        }
        ui.separator();
        if let Some(p) = pb.found {
            let n = Note::of(p.hz);
            ui.label(egui::RichText::new(tr("Tune to the nearest note")).strong());
            if self.link.is_some() {
                ui.radio_value(&mut pb.by_tuning, true, tr("Set the sample's finetune and relative note (the sound isn't touched)"));
                ui.radio_value(&mut pb.by_tuning, false, tr("Resample the sound"));
            } else {
                ui.label(egui::RichText::new(tr("The sound is resampled so its pitch is the note's.")).small().color(theme::text_dim()));
            }
            if n.cents.abs() < 0.5 {
                ui.label(tf!("It is in tune: {} ({:.2} Hz).", n.name(), n.hz()));
            } else {
                let off = (-n.cents).round() + 0.0;
                if ui.button(tf!("Tune to {} ({:.2} Hz, {:+.0} cents)", n.name(), n.hz(), off)).clicked() {
                    self.tune(n, pb.by_tuning && self.link.is_some(), a, b);
                }
            }
            ui.separator();
        }
        if let Some(p) = pb.found {
            let found = Note::of(p.hz).exact;
            ui.label(egui::RichText::new(tr("Tune to a note")).strong());
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt("tune-class").width(60.0).selected_text(pitch::note_names()[pb.class.rem_euclid(12) as usize]).show_ui(ui, |ui| {
                    for (i, n) in pitch::note_names().iter().enumerate() {
                        ui.selectable_value(&mut pb.class, i as i32, *n);
                    }
                });
                egui::ComboBox::from_id_salt("tune-octave").width(110.0).selected_text(pb.octave.map_or_else(|| tr("nearest octave").to_string(), |o| tf!("octave {}", o))).show_ui(ui, |ui| {
                    ui.selectable_value(&mut pb.octave, None, tr("nearest octave"));
                    for o in -1..=9 {
                        ui.selectable_value(&mut pb.octave, Some(o), tf!("octave {}", o));
                    }
                });
                let target = tune_target(found, pb.class, pb.octave);
                let amiga = self.link.is_some_and(|l| l.amiga);
                if ui.button(tf!("Tune to {} ({:+.2} semitones)", pitch::midi_name(target), pitch::semitones_to(found, f64::from(target)))).clicked() {
                    self.tune_to(f64::from(target), found, pb.by_tuning && self.link.is_some() && !amiga, a, b);
                    pb.found = pitch::detect(&self.sound.wave.mixed(0, self.len()), self.sound.wave.rate);
                }
            });
            if self.link.is_some_and(|l| l.amiga) {
                ui.label(egui::RichText::new(tr("An Amiga sample has no relative note, so here the sound itself is resampled.")).small().color(theme::text_dim()));
            } else {
                ui.label(egui::RichText::new(tr("The sound is shifted so its pitch is that note: resampled, or, for a tracker sample with the first choice above, the relative note and finetune are set so the middle key plays that note and the sound isn't touched.")).small().color(theme::text_dim()));
            }
            ui.separator();
        }
        ui.label(egui::RichText::new(tr("Change the pitch")).strong());
        ui.horizontal(|ui| {
            ui.add(egui::DragValue::new(&mut pb.semitones).range(-48.0..=48.0).speed(0.1).suffix(tr(" semitones")));
            ui.add(egui::DragValue::new(&mut pb.cents).range(-100.0..=100.0).speed(0.5).suffix(tr(" cents")));
        });
        ui.radio_value(&mut pb.keep_length, false, tr("The length changes with it (played faster or slower)"));
        ui.radio_value(&mut pb.keep_length, true, tr("Keep the length (time-stretching)"));
        if ui.button(tr("Change the pitch")).clicked() {
            let semis = pb.semitones + pb.cents / 100.0;
            if semis.abs() > 1e-9 {
                self.change_pitch(semis, pb.keep_length, a, b);
                pb.found = pitch::detect(&self.sound.wave.mixed(0, self.len()), self.sound.wave.rate).filter(|_| false);
            }
        }
    }

    fn tune(&mut self, note: Note, by_tuning: bool, a: usize, b: usize) {
        if by_tuning {
            let mut m = self.sound.meta;
            if self.link.is_some_and(|l| l.amiga) {
                m.finetune = (-f64::from(note.cents) / 100.0 * 8.0).round().clamp(-8.0, 7.0) as i8;
                m.relative = 0;
            } else {
                let total = ((60.0 - note.exact) * 128.0).round();
                let relative = (total / 128.0).round().clamp(-96.0, 95.0);
                m.relative = relative as i8;
                m.finetune = (total - relative * 128.0).clamp(-128.0, 127.0) as i8;
            }
            self.sound.set_meta(m);
            self.said = tf!("Tuned: relative note {}, finetune {}.", m.relative, m.finetune);
        } else {
            self.change_pitch(-f64::from(note.cents) / 100.0, false, a, b);
        }
    }

    /// Shifts the sound so what was found at `found` (an exact MIDI number) is `target`: by resampling, or by
    /// setting the tracker sample's relative note and finetune so its middle key plays `target`.
    #[cfg(test)]
    pub fn tune_to_for_test(&mut self, target: f64, found: f64, by_tuning: bool, a: usize, b: usize) {
        self.tune_to(target, found, by_tuning, a, b);
    }

    fn tune_to(&mut self, target: f64, found: f64, by_tuning: bool, a: usize, b: usize) {
        let shift = pitch::semitones_to(found, target);
        if by_tuning {
            let (relative, finetune) = pitch::tuning_of(shift);
            let mut m = self.sound.meta;
            (m.relative, m.finetune) = (relative, finetune);
            self.sound.set_meta(m);
            self.said = tf!("Tuned: relative note {}, finetune {}.", relative, finetune);
        } else {
            self.change_pitch(shift, false, a, b);
        }
    }

    fn change_pitch(&mut self, semitones: f64, keep_length: bool, a: usize, b: usize) {
        let rate = self.sound.wave.rate;
        let end = self.sound.edit(a, b, |c| {
            *c = if keep_length { pitch::shift_keeping_length(c, semitones, rate) } else { pitch::shift_resampling(c, semitones, rate) };
        });
        if self.sel.is_some() {
            self.select(a, end);
        }
        self.said = tf!("The pitch is changed by {:+.2} semitones.", semitones);
    }

    /// Opens the fade box over the selection (the whole sound if nothing is selected), starting from the last settings.
    pub fn open_fade(&mut self, kind: FadeKind) {
        let (a, b) = self.range();
        let mono = self.sound.wave.mixed(a, b);
        self.dialog = Some(Dlg::Fade(Box::new(FadeBox::new(kind, b - a, self.sound.wave.rate, &mono, &crate::sound_fade_ui::last_used()))));
    }

    /// Plays the stretch with the fade as set, without changing the sound.
    pub fn hear_fade(&mut self, f: &FadeBox, a: usize, b: usize) {
        let mut wave = self.sound.wave.clone();
        let spec = f.spec();
        for ch in &mut wave.chans {
            spec.apply(&mut ch[a..b]);
        }
        let player = crate::sound_play::Player::new(&wave, a, b, false);
        match if cfg!(test) { Ok(Playback::silent(player)) } else { Playback::start(player) } {
            Ok(p) => {
                self.playing = Some(p);
                self.play_looped = false;
                self.said.clear();
            }
            Err(why) => self.said = why,
        }
    }

    /// Opens the Correct to a key box over the selection (the whole sound if nothing is selected), finding the pitch
    /// there, starting from the last settings.
    pub fn open_autotune(&mut self) {
        let (a, b) = self.range();
        let mono = self.sound.wave.mixed(a, b);
        self.dialog = Some(Dlg::Autotune(Box::new(crate::sound_autotune_ui::AutotuneBox::new(&mono, self.sound.wave.rate, crate::sound_autotune_ui::last_used()))));
    }

    /// The selection's channels as the box corrects them.
    fn autotuned(&self, ab: &crate::sound_autotune_ui::AutotuneBox, a: usize, b: usize) -> Vec<Vec<f32>> {
        let part = self.sound.wave.slice(a, b);
        let mono = self.sound.wave.mixed(a, b);
        crate::sound_autotune::correct_with(&part, &mono, &ab.track, &ab.params, &mut |_| {})
    }

    /// Plays the selection corrected as set, without changing the sound.
    pub fn hear_autotune(&mut self, ab: &crate::sound_autotune_ui::AutotuneBox, a: usize, b: usize) {
        let mut wave = self.sound.wave.clone();
        for (c, new) in wave.chans.iter_mut().zip(self.autotuned(ab, a, b)) {
            c[a..b].copy_from_slice(&new);
        }
        let player = crate::sound_play::Player::new(&wave, a, b, false);
        match if cfg!(test) { Ok(Playback::silent(player)) } else { Playback::start(player) } {
            Ok(p) => {
                self.playing = Some(p);
                self.play_looped = false;
                self.said.clear();
            }
            Err(why) => self.said = why,
        }
    }

    #[cfg(test)]
    pub fn apply_fade_for_test(&mut self, dlg: Dlg) {
        let (a, b) = self.range();
        self.apply_dialog(dlg, a, b);
    }

    fn apply_dialog(&mut self, dlg: Dlg, a: usize, b: usize) {
        let rate = self.sound.wave.rate;
        match dlg {
            Dlg::Gain(db) => self.sound.gain(a, b, db),
            Dlg::Normalise(peak) => self.sound.normalise(a, b, peak),
            Dlg::Fade(f) => {
                self.sound.fade_with(a, b, &f.spec());
                crate::sound_fade_ui::remember(f.last());
            }
            Dlg::Silence(secs) => {
                let end = self.sound.insert_silence(self.cursor.min(self.len()), (secs * rate).round() as usize);
                self.select(self.cursor, end);
            }
            Dlg::MixPaste(level) => self.cmds.push(SoundCmd::MixPasteNow(level.to_bits())),
            Dlg::Resample(to) => {
                self.sound.resample(to);
                self.sel = None;
                self.cursor = 0;
                self.zoom_fit();
            }
            Dlg::Depth { bits, dither } => self.sound.change_depth(a, b, bits, dither),
            Dlg::Restore(o) => self.restore(o),
            Dlg::Pitch(_) => {}
            Dlg::Autotune(ab) => {
                let new = self.autotuned(&ab, a, b);
                self.sound.edit(a, b, |c| *c = new);
                crate::sound_autotune_ui::remember(ab.params);
                self.said = tr("The notes are corrected.").to_string();
            }
            Dlg::Length { percent } => {
                let ratio = percent / 100.0;
                let end = self.sound.edit(a, b, |c| *c = pitch::stretch(c, ratio, rate));
                if self.sel.is_some() {
                    self.select(a, end);
                }
            }
            Dlg::Save { settings, selection } => {
                self.writes.push((*settings, selection));
            }
            Dlg::Record(rb) => {
                if let Some(wave) = rb.done {
                    if self.sound.wave.is_empty() {
                        self.sound.replace_whole(wave);
                        self.zoom_fit();
                    } else {
                        let at = self.cursor.min(self.len());
                        let end = self.sound.paste(at, &Clip { rate: wave.rate, chans: wave.chans });
                        self.select(at, end);
                    }
                }
            }
        }
    }

    /// Restore 8-bit sound to 16 bits (the same smoothing the tracker's and Convert's Restore do) for a stretch.
    fn restore(&mut self, o: RestoreBox) {
        let options = crate::sample_restore::Options { upsample: o.upsample, dequantise: o.dequantise, denoise: o.denoise, normalise: o.normalise };
        let chans: Vec<Vec<f32>> = self
            .sound
            .wave
            .chans
            .iter()
            .map(|c| {
                let bytes: Vec<i8> = c.iter().map(|&v| (v * 128.0).round().clamp(-128.0, 127.0) as i8).collect();
                let r = crate::sample_restore::restore(&bytes, None, &options);
                r.data.iter().map(|&v| f32::from(v) / 32768.0).collect()
            })
            .collect();
        let rate = self.sound.wave.rate * f64::from(o.upsample.max(1));
        let mut meta = self.sound.meta;
        meta.loop_start *= o.upsample.max(1) as usize;
        meta.loop_end *= o.upsample.max(1) as usize;
        self.sound.replace_whole_with(Wave { rate, chans }, meta);
        self.sel = None;
        self.zoom_fit();
        self.said = tr("The sound is restored to 16 bits.").to_string();
    }
}

/// A float shown to a few places, trimmed.
fn rate_text(r: f64) -> String {
    if (r - r.round()).abs() < 1e-6 { format!("{}", r as u64) } else { format!("{r:.1}") }
}

/// How raw samples are laid out: whole numbers or floating point, signed or unsigned, and the byte order of
/// samples wider than a byte. Several channels are written interleaved, a frame at a time.
pub fn raw_samples_row(ui: &mut Ui, s: &mut Settings) {
    ui.horizontal_wrapped(|ui| {
        if s.bits == 32 {
            ui.selectable_value(&mut s.raw_float, false, tr("Whole numbers"));
            ui.selectable_value(&mut s.raw_float, true, tr("Floating point"));
            ui.separator();
        }
        ui.add_enabled_ui(!(s.bits == 32 && s.raw_float), |ui| {
            ui.selectable_value(&mut s.raw_signed, true, tr("Signed"));
            ui.selectable_value(&mut s.raw_signed, false, tr("Unsigned"));
        });
        if s.bits > 8 {
            ui.separator();
            ui.selectable_value(&mut s.raw_big_endian, false, tr("Little-endian (Intel, PC)")).on_hover_text(tr("The low byte first"));
            ui.selectable_value(&mut s.raw_big_endian, true, tr("Big-endian (Motorola: Amiga, Atari ST, Mac)")).on_hover_text(tr("The high byte first"));
        }
        ui.label(egui::RichText::new(tr("Channels are interleaved")).small().color(theme::text_dim()));
    });
}

/// The choices for a file: format, rate, depth, channels and dither, as the Save as audio box has them.
pub fn settings_form(ui: &mut Ui, s: &mut Settings) {
    let before = s.clone();
    egui::Grid::new("sound-save-grid").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
        ui.label(tr("Machine"));
        let mut preset = s.preset;
        egui::ComboBox::from_id_salt("sound-preset").width(320.0).selected_text(tr(ao::PRESETS[preset].name)).show_ui(ui, |ui| {
            for (i, p) in ao::PRESETS.iter().enumerate() {
                ui.selectable_value(&mut preset, i, tr(p.name));
            }
        });
        if preset != s.preset {
            s.apply_preset(preset);
        }
        ui.end_row();
        ui.label(tr("Format"));
        ui.horizontal(|ui| {
            let mut format = s.format;
            egui::ComboBox::from_id_salt("sound-format").width(220.0).selected_text(tr(format.label())).show_ui(ui, |ui| {
                for f in Format::ALL {
                    ui.selectable_value(&mut format, f, tr(f.label()));
                }
            });
            if format != s.format {
                s.format = format;
                s.preset = ao::CUSTOM;
            }
            match s.format {
                Format::Mp3 => {
                    egui::ComboBox::from_id_salt("sound-kbps").selected_text(format!("{} kbit/s", s.mp3_kbps)).show_ui(ui, |ui| {
                        for &b in ao::mp3_bitrates(s.rate) {
                            ui.selectable_value(&mut s.mp3_kbps, b, format!("{b} kbit/s"));
                        }
                    });
                }
                Format::Vorbis => {
                    ui.add(egui::Slider::new(&mut s.vorbis_quality, 0.0..=10.0).step_by(0.5).text(tr("Quality")));
                }
                _ => {}
            }
        });
        ui.end_row();
        ui.label(tr("Rate"));
        ui.horizontal_wrapped(|ui| {
            let mut rate = s.rate;
            ui.add(egui::DragValue::new(&mut rate).range(1000.0..=192_000.0).speed(50.0).suffix(" Hz"));
            for r in [8363.0, 11_025.0, 16_726.0, 22_050.0, 44_100.0, 48_000.0, 96_000.0] {
                if ui.small_button(rate_text(r)).clicked() {
                    rate = r;
                }
            }
            if (rate - s.rate).abs() > f64::EPSILON {
                s.rate = rate;
                s.preset = ao::CUSTOM;
            }
        });
        ui.end_row();
        if !s.format.lossy() {
            ui.label(tr("Bits"));
            ui.horizontal(|ui| {
                let mut bits = s.bits;
                for &b in s.format.depths() {
                    let label = match b {
                        4 => tr("4-bit"),
                        8 => tr("8-bit"),
                        16 => tr("16-bit"),
                        24 => tr("24-bit"),
                        _ if s.format == Format::Raw => tr("32-bit"),
                        _ => tr("32-bit float"),
                    };
                    ui.selectable_value(&mut bits, b, label);
                }
                if bits != s.bits {
                    s.bits = bits;
                    s.preset = ao::CUSTOM;
                }
                if s.format.companded() {
                    ui.separator();
                    let mut coding = s.coding;
                    ui.selectable_value(&mut coding, Coding::Pcm, tr("Linear"));
                    ui.selectable_value(&mut coding, Coding::MuLaw, "\u{3BC}-law");
                    ui.selectable_value(&mut coding, Coding::ALaw, "A-law");
                    s.coding = coding;
                }
            });
            ui.end_row();
        }
        ui.label(tr("Channels"));
        let mut channels = s.channels;
        egui::ComboBox::from_id_salt("sound-channels").width(240.0).selected_text(tr(channels.label())).show_ui(ui, |ui| {
            for c in Channels::ALL {
                ui.selectable_value(&mut channels, c, tr(c.label()));
            }
        });
        s.channels = channels;
        ui.end_row();
        ui.label(tr("Dither"));
        egui::ComboBox::from_id_salt("sound-dither").selected_text(s.dither.label()).show_ui(ui, |ui| {
            for d in Dither::ALL {
                ui.selectable_value(&mut s.dither, d, d.label());
            }
        });
        ui.end_row();
        if s.format == Format::Svx {
            ui.label("8SVX");
            ui.checkbox(&mut s.svx_packed, tr("Fibonacci-delta packing"));
            ui.end_row();
        }
        if s.format == Format::Raw {
            ui.label(tr("Samples"));
            raw_samples_row(ui, s);
            ui.end_row();
        }
    });
    if *s != before {
        s.fix();
    }
}

fn record_body(ui: &mut Ui, rb: &mut RecordBox, empty: bool) {
    let recording = rb.recorder.as_ref().is_some_and(Recorder::recording);
    ui.add_enabled_ui(!recording, |ui| {
        egui::Grid::new("sound-record-grid").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
            ui.label(tr("Input"));
            let shown = rb.devices.get(rb.device).cloned().unwrap_or_else(|| tr("The default input").to_string());
            egui::ComboBox::from_id_salt("sound-input").width(300.0).selected_text(shown).show_ui(ui, |ui| {
                if rb.devices.is_empty() {
                    ui.label(tr("No inputs were found."));
                }
                for (i, d) in rb.devices.iter().enumerate() {
                    ui.selectable_value(&mut rb.device, i, d);
                }
            });
            ui.end_row();
            ui.label(tr("Channels"));
            ui.horizontal(|ui| {
                ui.selectable_value(&mut rb.stereo, false, tr("Mono"));
                ui.selectable_value(&mut rb.stereo, true, tr("Stereo"));
            });
            ui.end_row();
            ui.label(tr("Rate"));
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::DragValue::new(&mut rb.rate).range(1000.0..=192_000.0).speed(50.0).suffix(" Hz"));
                for r in [8363.0, 11_025.0, 22_050.0, 44_100.0, 48_000.0] {
                    if ui.small_button(rate_text(r)).clicked() {
                        rb.rate = r;
                    }
                }
            });
            ui.end_row();
        });
    });
    if ui.checkbox(&mut rb.monitor, tr("Hear the input as it comes (monitor)")).changed()
        && let Some(r) = &rb.recorder
    {
        r.set_monitor(rb.monitor);
    }
    // The meter, and what the input said.
    if let Some(r) = &rb.recorder {
        let (peak, seconds) = r.look();
        rb.level = (rb.level * 0.85).max(peak);
        if recording {
            rb.seconds = seconds;
        }
        if let Some(e) = r.error() {
            rb.error = e;
        }
    }
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width().max(280.0), 14.0), Sense::hover());
    ui.painter().rect_filled(rect, 2.0, ui.visuals().extreme_bg_color);
    let level = rb.level.clamp(0.0, 1.0);
    let colour = if level > 0.97 { Color32::from_rgb(230, 70, 60) } else { Color32::from_rgb(90, 200, 120) };
    ui.painter().rect_filled(Rect::from_min_size(rect.min, vec2(rect.width() * level, rect.height())), 2.0, colour);
    ui.label(tf!("Recorded {:.1} s", rb.seconds));
    if !rb.error.is_empty() {
        ui.colored_label(Color32::from_rgb(230, 90, 80), rb.error.clone());
    }
    ui.horizontal(|ui| {
        if recording {
            if ui.button(tr("Stop recording")).clicked()
                && let Some(r) = &mut rb.recorder
            {
                r.stop();
                rb.done = Some(r.wave(rb.stereo, rb.rate));
            }
        } else {
            let label = if rb.recorder.is_none() { tr("Start the input") } else if rb.done.is_some() { tr("Record again") } else { tr("Record") };
            if ui.button(label).clicked() {
                rb.error.clear();
                if rb.recorder.is_none() {
                    match Recorder::open(rb.devices.get(rb.device).map_or("", String::as_str), rb.monitor) {
                        Ok(r) => rb.recorder = Some(r),
                        Err(why) => rb.error = why,
                    }
                } else if let Some(r) = &mut rb.recorder {
                    r.start();
                    rb.done = None;
                    rb.seconds = 0.0;
                }
            }
        }
    });
    ui.label(egui::RichText::new(if empty { tr("The recording becomes the sound.") } else { tr("The recording is put in at the cursor.") }).small().color(theme::text_dim()));
}
