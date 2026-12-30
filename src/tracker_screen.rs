//! What a tracker tab looks like, drawn in the later ProTrackers' manner with Limoniter's own pixel font: the panel
//! at the top (fields with arrows, buttons, the names, a quadrascope for each track), the meters and mute switches,
//! and the pattern with its edit row fixed in the middle. Everything is laid out in screen pixels by
//! `tracker::view` and put on the window a whole number of window pixels to each, so it stays crisp.
//! The song and what editing does to it are `tracker::doc` and `tracker::ops`; this shows them and turns the mouse into them.

use super::*;
use super::sound_edit_host::SoundCmd;
use crate::i18n::tr;
use crate::tracker::doc::KEY_OFF;
use crate::tracker::ops::Editor;
use crate::tracker::view::{self, BUTTONS, Btn, CHAR_W, FIELDS, Fld, Layout, R, ROW_H, STRIP_H, ScaleMode, TOP_H};
use egui::{Color32, Mesh, Pos2, Rect, Sense, pos2, vec2};
use std::collections::HashMap;

#[path = "tracker_look.rs"]
mod look;
#[path = "tracker_insmenu.rs"]
mod ins_menu;

// The palette: ProTracker 2.3D's grey panels with light and dark bevels, a black quadrascope and black text, as its
// screenshots show them and as pt2-clone (BSD-3, by 8bitbubsy) names its colours: background, border, general
// background (grey), second general background (darker grey), quadrascope, pattern cursor, general and pattern
// text. The values here are Limoniter's own reading of those twelve-bit greys, written out in full.
pub(super) const PANEL: Color32 = Color32::from_rgb(0x88, 0x88, 0x88);
pub(super) const LIGHT: Color32 = Color32::from_rgb(0xdd, 0xdd, 0xdd);
pub(super) const DARK: Color32 = Color32::from_rgb(0x44, 0x44, 0x44);
pub(super) const INSET: Color32 = Color32::from_rgb(0x00, 0x00, 0x00);
pub(super) const INK: Color32 = Color32::from_rgb(0x00, 0x00, 0x00);
pub(super) const PAPER: Color32 = Color32::from_rgb(0xee, 0xee, 0xee);
pub(super) const PATTERN: Color32 = Color32::from_rgb(0x99, 0x99, 0x99);
pub(super) const SHADED: Color32 = Color32::from_rgb(0xaa, 0xaa, 0xaa);
/// What the rows before the pattern's start and after its end are shaded.
pub(super) const BEFORE: Color32 = Color32::from_rgb(0x72, 0x72, 0x72);
pub(super) const FAINT: Color32 = Color32::from_rgb(0x66, 0x66, 0x66);
pub(super) const EDIT_ROW: Color32 = Color32::from_rgb(0xe4, 0xe4, 0xe4);
pub(super) const PLAIN_ROW: Color32 = Color32::from_rgb(0xc4, 0xc4, 0xc4);
/// The cursor box: blue while looking, red while editing.
pub(super) const CURSOR: Color32 = Color32::from_rgb(0x55, 0x99, 0xee);
pub(super) const CURSOR_EDIT: Color32 = Color32::from_rgb(0xe8, 0x55, 0x55);
pub(super) const SELECTION: Color32 = Color32::from_rgb(0x77, 0x88, 0xcc);
pub(super) const WAVE: Color32 = Color32::from_rgb(0xf4, 0xf4, 0xf4);
/// The rule between a scope and its neighbours, and the one through the middle of it.
pub(super) const SCOPE_RULE: Color32 = Color32::from_rgb(0x30, 0x30, 0x30);

/// How many of `total` segments a level lights.
pub(super) fn meter_segments(level: f32, total: i32) -> i32 {
    ((level.clamp(0.0, 1.0) * total as f32).ceil() as i32).min(total)
}

/// The song's length in seconds, going through its order once at its starting speed and tempo.
pub(super) fn song_seconds(m: &crate::tracker::doc::Module) -> f32 {
    let rows: usize = (0..m.length).map(|p| m.patterns.get(m.pattern_at(p)).map_or(64, |x| x.rows)).sum();
    rows as f32 * f32::from(m.speed.max(1)) * 2.5 / f32::from(m.tempo.max(32))
}

/// About how many bytes the song takes: its samples (8-bit on the Amiga) and four bytes to each step.
pub(super) fn song_bytes(m: &crate::tracker::doc::Module) -> usize {
    let samples: usize = (1..=m.slot_count()).map(|n| m.slot(n).map_or(0, |s| s.data.len())).sum();
    let steps: usize = m.patterns.iter().map(|p| p.rows * m.channels()).sum();
    samples + steps * 4
}

/// A meter's colour at a fraction of its length: green through yellow to red, as ProTracker's meters run.
pub(super) fn meter_colour(at: f32) -> Color32 {
    let at = at.clamp(0.0, 1.0);
    if at < 0.6 {
        Color32::from_rgb((at / 0.6 * 255.0) as u8, 0xe0, 0x20)
    } else {
        Color32::from_rgb(0xf0, (0xe0 as f32 * (1.0 - (at - 0.6) / 0.4)) as u8, 0x20)
    }
}

/// What the tab asks of the window around it.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// A sample made from one of the synthesizer's sounds.
    FromSynth,
    PlaySong,
    PlayPattern,
    PlayRow,
    Stop,
    Audition(u8, usize),
    Save,
    SaveAs,
    Convert,
    /// The AAA Amiga's box: channels, rates and the export.
    Aaa,
    /// The instrument's program, in a song for that.
    Program,
    PianoRoll,
    LoadSample,
    RestoreSample,
    ClearSample,
    SaveSampleWav,
    /// The sound editor: edit this sample, or make a new one.
    Sound(super::sound_edit_host::SoundCmd),
    /// An instrument dragged from the library onto this sample slot (the instrument's place in the library).
    LibraryDrop(usize, std::path::PathBuf),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuAct {
    Copy,
    Cut,
    Paste,
    Mark,
    ClearBlock,
    Up(i32),
    Down(i32),
    ClonePattern,
    NewPattern,
    InsertPosition,
    DeletePosition,
    Undo,
    Redo,
    Longer,
    Shorter,
    Save,
    SaveAs,
    Convert,
    Aaa,
    Program,
    PianoRoll,
    LoadSample,
    RestoreSample,
    ClearSample,
    SaveSampleWav,
    Sound(super::sound_edit_host::SoundCmd),
    MidiKeyboard,
    FromSynth,
}

impl MenuAct {
    fn label(self) -> String {
        match self {
            MenuAct::Copy => tr("Copy block"),
            MenuAct::Cut => tr("Cut block"),
            MenuAct::Paste => tr("Paste"),
            MenuAct::Mark => tr("Mark or unmark a block"),
            MenuAct::ClearBlock => tr("Clear block"),
            MenuAct::Up(1) => tr("Transpose up a note"),
            MenuAct::Down(1) => tr("Transpose down a note"),
            MenuAct::Up(_) => tr("Transpose up an octave"),
            MenuAct::Down(_) => tr("Transpose down an octave"),
            MenuAct::ClonePattern => tr("Clone this pattern"),
            MenuAct::NewPattern => tr("New pattern"),
            MenuAct::InsertPosition => tr("Insert a position"),
            MenuAct::DeletePosition => tr("Delete the position"),
            MenuAct::Undo => tr("Undo"),
            MenuAct::Redo => tr("Redo"),
            MenuAct::Longer => tr("Make the pattern 16 rows longer (PC)"),
            MenuAct::Shorter => tr("Make the pattern 16 rows shorter (PC)"),
            MenuAct::Save => tr("Save"),
            MenuAct::SaveAs => tr("Save as"),
            MenuAct::Convert => tr("Convert to another machine"),
            MenuAct::Aaa => tr("AAA Amiga: channels, rates and export"),
            MenuAct::Program => tr("Instrument program"),
            MenuAct::PianoRoll => tr("Open in the piano roll"),
            MenuAct::LoadSample => tr("Load a sample"),
            MenuAct::RestoreSample => tr("Restore to 16-bit"),
            MenuAct::ClearSample => tr("Clear the sample"),
            MenuAct::SaveSampleWav => tr("Save the sample as WAV"),
            MenuAct::Sound(cmd) => tr(cmd.label()),
            MenuAct::MidiKeyboard => tr("MIDI keyboard"),
            MenuAct::FromSynth => tr("Sample from the synthesizer"),
        }
        .to_string()
    }
}

const EDIT_MENU: [MenuAct; 18] = [MenuAct::Copy, MenuAct::Cut, MenuAct::Paste, MenuAct::Mark, MenuAct::ClearBlock, MenuAct::Up(1), MenuAct::Down(1), MenuAct::Up(12), MenuAct::Down(12), MenuAct::ClonePattern, MenuAct::NewPattern, MenuAct::InsertPosition, MenuAct::DeletePosition, MenuAct::Longer, MenuAct::Shorter, MenuAct::Undo, MenuAct::Redo, MenuAct::MidiKeyboard];
const DISK_MENU: [MenuAct; 19] = [MenuAct::Save, MenuAct::SaveAs, MenuAct::Convert, MenuAct::Aaa, MenuAct::Program, MenuAct::PianoRoll, MenuAct::LoadSample, MenuAct::FromSynth, MenuAct::RestoreSample, MenuAct::ClearSample, MenuAct::SaveSampleWav, MenuAct::Sound(SoundCmd::TrackerEdit), MenuAct::Sound(SoundCmd::TrackerNewEmpty), MenuAct::Sound(SoundCmd::TrackerNewFile), MenuAct::Sound(SoundCmd::TrackerNewRecord), MenuAct::Sound(SoundCmd::TrackerFromLibrary), MenuAct::Sound(SoundCmd::TrackerToLibrary), MenuAct::Sound(SoundCmd::TrackerAllToLibrary), MenuAct::Sound(SoundCmd::Library)];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Naming {
    Song,
    Sample,
}

/// Where the song is playing from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayKind {
    Song,
    Pattern,
}

pub struct TrackerTab {
    pub editor: Editor,
    pub scale: ScaleMode,
    pub four_at_a_time: bool,
    pub first: usize,
    /// For a picture: the meters and the playing state are held as set, not let fall.
    pub hold: bool,
    pub sampler: bool,
    pub menu: Option<(Btn, Vec<MenuAct>)>,
    pub naming: Option<(Naming, String)>,
    /// The instrument whose right-click menu is open, and whether it was shown last frame.
    pub ins_menu: Option<usize>,
    ins_shown: bool,
    /// Where the drawing began on screen and its size of a pixel, as last drawn (so the mouse can be placed).
    shot: Option<(Pos2, f32)>,
    /// What's playing, for the window to keep: how it began, and the revision of the song as it was handed on.
    pub playing: Option<PlayKind>,
    /// Another player (LimAmp, the preview) has this song, and the tab's markers follow it: what it says, as the status line has it.
    pub following: Option<String>,
    pub played_revision: u64,
    /// The same for what's not in its patterns.
    pub played_settings: u64,
    /// The position a pattern being played goes round.
    pub play_start: usize,
    pub said: String,
    pub vu: Vec<f32>,
    /// The sample each track last played, for its scope.
    pub scope: Vec<usize>,
    pub last_row: Option<(usize, usize)>,
    pub drag_from: Option<usize>,
    pub acts: Vec<Act>,
    atlas: Option<(egui::TextureHandle, HashMap<char, Rect>)>,
    layout: Option<Layout>,
    /// Which look, and what the new one remembers about the sample panel, density and banks.
    pub prefs: crate::tracker::prefs::Prefs,
    /// The new look's layout as last drawn, kept until the size, the channel count or a choice changes it.
    geo: Option<crate::tracker::geo::Geometry>,
    fonts: Option<look::Fonts>,
    /// The new look's pattern-only view: a single thin transport strip over the rows.
    pub pattern_only: bool,
    /// The tracker took a Tab last frame (channel to channel); egui will have moved its keyboard focus with it.
    pub took_tab: bool,
    /// The cursor's channel as the view last followed it.
    seen_channel: usize,
    splitting: bool,
    /// A drag in the pattern: the row offset it began on and how many rows it has moved since.
    drag_pat: Option<(i32, i32)>,
    /// The MIDI keyboards, while the tab's in front.
    pub midi: super::tracker_midi::Midi,
}

impl TrackerTab {
    pub fn new(editor: Editor) -> TrackerTab {
        let channels = editor.module.channels();
        TrackerTab { editor, scale: ScaleMode::Fill, four_at_a_time: false, first: 0, hold: false, sampler: false, menu: None, naming: None, ins_menu: None, ins_shown: false, shot: None, playing: None, following: None, played_revision: 0, played_settings: 0, play_start: 0, said: String::new(), vu: vec![0.0; channels], scope: vec![0; channels], last_row: None, drag_from: None, acts: Vec::new(), atlas: None, layout: None, prefs: crate::tracker::prefs::Prefs::remembered(), geo: None, fonts: None, pattern_only: false, took_tab: false, seen_channel: 0, splitting: false, drag_pat: None, midi: Default::default() }
    }

    pub fn status_words(&self) -> String {
        let m = &self.editor.module;
        let target = m.target.label();
        let at = crate::i18n::tf!("{target} \u{B7} position {} of {} \u{B7} pattern {:02X} \u{B7} row {:02X}", self.editor.position, m.length, self.editor.pattern_number(), self.editor.row);
        let at = match &self.following {
            Some(says) => format!("{says} \u{B7} {at}"),
            None => at,
        };
        match self.midi.words() {
            // What's wrong with the keyboard is said beside anything else.
            Some((words, true)) if !self.said.is_empty() => format!("{at} \u{B7} {} \u{B7} {words}", self.said),
            _ if !self.said.is_empty() => format!("{at} \u{B7} {}", self.said),
            Some((words, _)) => format!("{at} \u{B7} {words}"),
            None => at,
        }
    }

    /// Meters fall away, and rise as the song reaches a note.
    pub fn tick_meters(&mut self, playing_at: Option<(usize, usize)>) {
        if self.hold {
            return;
        }
        for v in &mut self.vu {
            *v *= 0.9;
        }
        let here = playing_at;
        if here != self.last_row {
            self.last_row = here;
            if let Some((position, row)) = here {
                let pattern = self.editor.module.pattern_at(position);
                for c in 0..self.editor.module.channels() {
                    let s = self.editor.module.step(pattern, row, c);
                    if s.note > 0 && s.note != KEY_OFF {
                        let sample = if s.sample > 0 { usize::from(s.sample) } else { self.scope[c] };
                        let volume = self.editor.module.slot(sample).map_or(64, |x| x.volume);
                        self.vu[c] = if s.effect == 0xC { f32::from(s.param.min(64)) / 64.0 } else { f32::from(volume) / 64.0 };
                        self.scope[c] = sample;
                    }
                }
            }
        }
    }

    pub fn heard(&mut self, channel: usize, sample: usize) {
        if let Some(v) = self.vu.get_mut(channel) {
            *v = 1.0;
            self.scope[channel] = sample;
        }
    }

    // ---------- Drawing ----------

    fn atlas(&mut self, ctx: &egui::Context) -> (egui::TextureId, HashMap<char, Rect>) {
        if self.atlas.is_none() {
            self.atlas = Some(build_atlas(ctx));
        }
        let (t, uvs) = self.atlas.as_ref().expect("made above");
        (t.id(), uvs.clone())
    }

    /// Draws the tab in the space the window gives it.
    pub fn draw(&mut self, ui: &mut Ui, input_on: bool) {
        if self.prefs.modern {
            self.draw_modern(ui, input_on);
            return;
        }
        let rect = ui.available_rect_before_wrap();
        // An id of its own: one counted from what's drawn before it changes when a bar comes or goes above, and a click
        // begun before that (or a menu open) is lost.
        ui.allocate_rect(rect, Sense::hover());
        let response = ui.interact(rect, ui.scope_id().with("tracker"), Sense::click_and_drag());
        let ppp = ui.ctx().pixels_per_point();
        let scale = match self.scale {
            ScaleMode::Fill => {
                let caps = self.editor.caps();
                view::fill_scale(rect.width() * ppp, rect.height() * ppp, caps.channels, view::track_width(&caps))
            }
            fixed => view::scale_for(fixed, rect.width() * ppp, rect.height() * ppp),
        };
        let unit = scale as f32 / ppp;
        let origin = pos2((rect.min.x * ppp).round() / ppp, (rect.min.y * ppp).round() / ppp);
        let (w, h) = (((rect.width() / unit).floor()) as i32, ((rect.height() / unit).floor()) as i32);
        let caps = self.editor.caps();
        let limit = self.four_at_a_time.then_some(4);
        let mut layout = Layout::new(w, h, caps, self.first, limit);
        layout.follow(self.editor.channel);
        self.first = layout.first;
        // The mouse.
        let to_screen = |p: Pos2| ((p.x - origin.x) / unit).floor() as i32;
        let to_screen_y = |p: Pos2| ((p.y - origin.y) / unit).floor() as i32;
        if input_on && let Some(p) = response.interact_pointer_pos().or(response.hover_pos()) {
            {
                let (x, y) = (to_screen(p), to_screen_y(p));
                if response.hovered() {
                    let scroll = ui.input(|i| i.smooth_scroll_delta.y);
                    if scroll.abs() > 1.0 && view_in_pattern(&layout, x, y) {
                        self.editor.move_rows(if scroll > 0.0 { -1 } else { 1 });
                    }
                }
                if response.drag_started_by(egui::PointerButton::Primary) && self.sampler && Self::wave_area(&layout).has(x, y) {
                    self.drag_from = Some(self.frame_at(&layout, x));
                }
                if response.dragged_by(egui::PointerButton::Primary)
                    && let Some(from) = self.drag_from
                {
                    let to = self.frame_at(&layout, x);
                    self.editor.set_sample_loop(from.min(to), from.abs_diff(to));
                } else if response.clicked_by(egui::PointerButton::Primary) {
                    self.click(&layout, x, y, ui.input(|i| i.modifiers.shift));
                } else if response.clicked_by(egui::PointerButton::Secondary) {
                    self.right_click(&layout, x, y);
                }
                if response.drag_stopped() {
                    self.drag_from = None;
                }
            }
        }
        self.shot = Some((origin, unit));
        self.ins_menu_ui(&response);
        let slot = layout.sample_list().and_then(|list| {
            let p = ui.input(|i| i.pointer.latest_pos())?;
            let (x, y) = (to_screen(p), to_screen_y(p));
            let n = self.list_first(&list) + ((y - list.y) / ROW_H).max(0) as usize;
            (list.has(x, y) && n >= 1 && n <= self.editor.module.slot_count()).then_some(n)
        });
        self.library_drop(ui.ctx(), &response, slot);
        let (texture, uvs) = self.atlas(ui.ctx());
        let mut c = Canvas { painter: ui.painter_at(rect), origin, unit, mesh: Mesh::with_texture(texture), uvs };
        self.paint(&mut c, &layout, rect);
        self.layout = Some(layout);
        if self.playing.is_some() || self.vu.iter().any(|&v| v > 0.02) {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(30));
        }
    }

    /// Where the sample's wave is drawn: under the sample list when there's a side panel, else in the scopes' place.
    fn wave_area(layout: &Layout) -> R {
        layout.side_wave().unwrap_or_else(|| view::scope_area(layout.width))
    }

    fn frame_at(&self, layout: &Layout, x: i32) -> usize {
        let area = Self::wave_area(layout);
        let len = self.editor.module.slot(self.editor.sample).map_or(0, |s| s.data.len());
        (((x - area.x).max(0) as usize) * len / area.w.max(1) as usize).min(len)
    }

    fn click(&mut self, layout: &Layout, x: i32, y: i32, shift: bool) {
        // A menu in front takes the click.
        if let Some((_, items)) = self.menu.take() {
            let rect = self.menu_rect(items.len());
            if rect.has(x, y) {
                let i = ((y - rect.y - 2) / (ROW_H + 2)).clamp(0, items.len() as i32 - 1) as usize;
                self.menu_act(items[i]);
            }
            return;
        }
        if self.naming.is_some() {
            self.naming = None;
        }
        for (i, &(fld, _)) in FIELDS.iter().enumerate() {
            let (_, _, left, right) = view::field_rows(i);
            if left.has(x, y) {
                self.field_step(fld, -(if shift { 10 } else { 1 }));
            } else if right.has(x, y) {
                self.field_step(fld, if shift { 10 } else { 1 });
            }
        }
        for fld in [Fld::Tempo, Fld::Speed, Fld::Octave, Fld::Step] {
            if let Some((_, _, left, right)) = view::extra_field(fld) {
                if left.has(x, y) {
                    self.field_step(fld, -1);
                } else if right.has(x, y) {
                    self.field_step(fld, 1);
                }
            }
        }
        for (i, &(btn, _)) in BUTTONS.iter().enumerate() {
            if view::button_rect(i).has(x, y) {
                self.button(btn);
            }
        }
        if view::SONG_NAME.has(x, y) {
            self.naming = Some((Naming::Song, self.editor.module.title_text()));
        } else if view::SAMPLE_NAME.has(x, y) {
            self.naming = Some((Naming::Sample, self.editor.module.slot_name(self.editor.sample)));
        } else if view::SCALE_BUTTON.has(x, y) {
            let all = ScaleMode::ALL;
            let at = all.iter().position(|&m| m == self.scale).unwrap_or(0);
            self.scale = all[(at + 1) % all.len()];
        } else if view::LOOK_BUTTON.has(x, y) {
            self.use_modern();
        } else if view::TRACKS_BUTTON.has(x, y) {
            self.four_at_a_time = !self.four_at_a_time;
        }
        if let Some(r) = Self::save_all_rect(layout) && r.has(x, y) {
            self.acts.push(Act::Sound(SoundCmd::TrackerAllToLibrary));
            return;
        }
        if let Some(list) = layout.sample_list()
            && list.has(x, y)
        {
            let first = self.list_first(&list);
            let n = first + ((y - list.y) / ROW_H) as usize;
            if n <= self.editor.module.slot_count() {
                self.editor.select_sample(n as i32 - self.editor.sample as i32);
            }
            return;
        }
        if (TOP_H..TOP_H + STRIP_H).contains(&y) {
            for channel in layout.first..layout.first + layout.visible {
                if layout.mute_rect(channel).has(x, y)
                    && let Some(m) = self.editor.muted.get_mut(channel)
                {
                    *m = !*m;
                }
            }
            return;
        }
        if let Some((offset, channel, field)) = layout.hit(x, y) {
            self.editor.move_rows(offset);
            self.editor.channel = channel;
            self.editor.field = field;
            self.editor.unmark();
        }
    }

    fn right_click(&mut self, layout: &Layout, x: i32, y: i32) {
        // A right click on an instrument in the list opens that instrument's menu.
        self.ins_menu = None;
        if let Some(list) = layout.sample_list()
            && list.has(x, y)
        {
            let n = self.list_first(&list) + ((y - list.y) / ROW_H) as usize;
            if n <= self.editor.module.slot_count() {
                self.open_ins_menu(n);
            }
            return;
        }
        // A right click in the pattern marks the block's far corner, as dragging a block does.
        if let Some((offset, channel, field)) = layout.hit(x, y) {
            if self.editor.anchor.is_none() {
                self.editor.mark();
            }
            self.editor.move_rows(offset);
            self.editor.channel = channel;
            self.editor.field = field;
        }
    }

    fn menu_rect(&self, items: usize) -> R {
        R::new(104, 28, 160, items as i32 * (ROW_H + 2) + 4)
    }

    fn button(&mut self, btn: Btn) {
        match btn {
            Btn::Play => self.acts.push(Act::PlaySong),
            Btn::PlayPattern => self.acts.push(Act::PlayPattern),
            Btn::Edit => self.editor.edit_mode = !self.editor.edit_mode,
            Btn::Record => {
                self.editor.edit_mode = true;
                self.acts.push(Act::PlayRow);
            }
            Btn::Stop => self.acts.push(Act::Stop),
            Btn::Clear => {
                let at = self.editor.position;
                self.editor.unmark();
                self.editor.clear_block();
                self.editor.goto(at, 0, self.editor.channel, self.editor.field);
            }
            Btn::EditOp => self.menu = Some((btn, EDIT_MENU.to_vec())),
            Btn::DiskOp => {
                // The AAA Amiga's boxes are for its own songs.
                let aaa = self.editor.module.aaa.is_some();
                self.menu = Some((btn, DISK_MENU.into_iter().filter(|&act| aaa || !matches!(act, MenuAct::Aaa | MenuAct::Program)).collect()));
            }
            Btn::Sampler => self.sampler = !self.sampler,
        }
    }

    pub fn menu_act(&mut self, act: MenuAct) {
        let e = &mut self.editor;
        match act {
            MenuAct::Copy => e.copy(),
            MenuAct::Cut => e.cut(),
            MenuAct::Paste => e.paste(),
            MenuAct::Mark => {
                if e.anchor.is_some() {
                    e.unmark();
                } else {
                    e.mark();
                }
            }
            MenuAct::ClearBlock => e.clear_block(),
            MenuAct::Up(n) => e.transpose(n),
            MenuAct::Down(n) => e.transpose(-n),
            MenuAct::ClonePattern => e.clone_pattern(),
            MenuAct::NewPattern => e.new_pattern(),
            MenuAct::InsertPosition => e.insert_position(),
            MenuAct::DeletePosition => e.delete_position(),
            MenuAct::Undo => {
                e.undo();
            }
            MenuAct::Redo => {
                e.redo();
            }
            MenuAct::Longer => e.set_pattern_rows(e.rows() + 16),
            MenuAct::Shorter => e.set_pattern_rows(e.rows().saturating_sub(16)),
            MenuAct::Save => self.acts.push(Act::Save),
            MenuAct::SaveAs => self.acts.push(Act::SaveAs),
            MenuAct::Convert => self.acts.push(Act::Convert),
            MenuAct::Aaa => self.acts.push(Act::Aaa),
            MenuAct::Program => self.acts.push(Act::Program),
            MenuAct::PianoRoll => self.acts.push(Act::PianoRoll),
            MenuAct::LoadSample => self.acts.push(Act::LoadSample),
            MenuAct::RestoreSample => self.acts.push(Act::RestoreSample),
            MenuAct::ClearSample => self.acts.push(Act::ClearSample),
            MenuAct::SaveSampleWav => self.acts.push(Act::SaveSampleWav),
            MenuAct::Sound(cmd) => self.acts.push(Act::Sound(cmd)),
            MenuAct::MidiKeyboard => self.midi.open = !self.midi.open,
            MenuAct::FromSynth => self.acts.push(Act::FromSynth),
        }
    }

    /// An arrow of a field pressed: the field's number up or down.
    pub fn field_step(&mut self, fld: Fld, by: i32) {
        let e = &mut self.editor;
        let sample = e.module.slot(e.sample).cloned();
        match fld {
            Fld::Pos => e.goto((e.position as i32 + by).clamp(0, e.module.length as i32 - 1) as usize, 0, e.channel, e.field),
            Fld::Pattern => e.step_pattern_number(by),
            Fld::Length => {
                let (table, length) = (e.module.order.clone(), e.module.length);
                let _ = table;
                let target = (length as i32 + by).clamp(1, e.module.order.len() as i32) as usize;
                e.set_length(target);
            }
            Fld::Finetune => {
                if let Some(s) = sample {
                    e.set_finetune(i32::from(s.finetune) + by);
                }
            }
            Fld::Sample => e.select_sample(by),
            Fld::Volume => {
                if let Some(s) = sample {
                    e.set_volume((i32::from(s.volume) + by).clamp(0, 64) as u8);
                }
            }
            Fld::SampleLength => {}
            Fld::Repeat => {
                if let Some(s) = sample {
                    let step = if e.module.target.is_amiga() { 2 } else { 1 };
                    let start = (s.loop_start as i32 + by * step).clamp(0, s.data.len() as i32) as usize;
                    e.set_sample_loop(start, s.loop_len.max(if e.module.target.is_amiga() { 4 } else { 1 }));
                }
            }
            Fld::RepLen => {
                if let Some(s) = sample {
                    let step = if e.module.target.is_amiga() { 2 } else { 1 };
                    let len = (s.loop_len as i32 + by * step).max(0) as usize;
                    e.set_sample_loop(s.loop_start, len);
                }
            }
            Fld::Tempo => e.set_tempo(i32::from(e.module.tempo) + by),
            Fld::Speed => e.set_speed(i32::from(e.module.speed) + by),
            Fld::Octave => e.change_octave(by),
            Fld::Step => e.step = (e.step as i32 + by).clamp(0, 16) as usize,
        }
    }

    fn field_value(&self, fld: Fld) -> String {
        let e = &self.editor;
        let s = e.module.slot(e.sample);
        let amiga = e.module.target.is_amiga();
        match fld {
            Fld::Pos => format!("{:03}", e.position),
            Fld::Pattern => format!("{:03}", e.pattern_number()),
            Fld::Length => format!("{:03}", e.module.length),
            Fld::Finetune => s.map_or("0".into(), |s| format!("{}", s.finetune)),
            Fld::Sample => format!("{:02}", e.sample),
            Fld::Volume => s.map_or("00".into(), |s| format!("{:02}", s.volume)),
            Fld::SampleLength => s.map_or("0".into(), |s| format!("{}", s.data.len())),
            Fld::Repeat => s.map_or("0".into(), |s| format!("{}", s.loop_start)),
            Fld::RepLen => s.map_or("0".into(), |s| format!("{}", if amiga && s.loop_len <= 2 { 0 } else { s.loop_len })),
            Fld::Tempo => format!("{:03}", e.module.tempo),
            Fld::Speed => format!("{:02}", e.module.speed),
            Fld::Octave => format!("{}", e.octave),
            Fld::Step => format!("{}", e.step),
        }
    }

    fn paint(&mut self, c: &mut Canvas, layout: &Layout, rect: Rect) {
        let (w, h) = (layout.width, layout.height);
        c.fill(R::new(0, 0, w, h), PANEL);
        c.painter.rect_filled(rect, 0.0, PANEL);
        // The panel.
        c.bevel(R::new(0, 0, w, TOP_H), true, PANEL);
        for (i, &(fld, label)) in FIELDS.iter().enumerate() {
            let (l, v, left, right) = view::field_rows(i);
            c.text(l.x + 1, l.y + 1, tr(label), INK);
            c.inset(v, &self.field_value(fld));
            c.button(left, "<", false);
            c.button(right, ">", false);
        }
        self.paint_status(c, layout);
        for (fld, label) in [(Fld::Tempo, "TEMPO"), (Fld::Speed, "SPEED"), (Fld::Octave, "OCT"), (Fld::Step, "STEP")] {
            if let Some((l, v, left, right)) = view::extra_field(fld) {
                c.text(l.x + 1, l.y + 1, tr(label), INK);
                c.inset(v, &self.field_value(fld));
                c.button(left, "<", false);
                c.button(right, ">", false);
            }
        }
        for (i, &(btn, label)) in BUTTONS.iter().enumerate() {
            let on = match btn {
                Btn::Play => self.playing == Some(PlayKind::Song),
                Btn::PlayPattern => self.playing == Some(PlayKind::Pattern),
                Btn::Edit => self.editor.edit_mode,
                Btn::Sampler => self.sampler,
                _ => false,
            };
            c.button(view::button_rect(i), tr(label), on);
        }
        // The names.
        let song = match &self.naming {
            Some((Naming::Song, t)) => format!("{t}_"),
            _ => self.editor.module.title_text(),
        };
        let sample = match &self.naming {
            Some((Naming::Sample, t)) => format!("{t}_"),
            _ => self.editor.module.slot_name(self.editor.sample),
        };
        c.inset(view::SONG_NAME, &song);
        c.inset(view::SAMPLE_NAME, &sample);
        c.button(view::SCALE_BUTTON, &match self.scale {
            ScaleMode::Fill => tr("FILL").to_string(),
            ScaleMode::X1 => "1X".into(),
            ScaleMode::X2 => "2X".into(),
            ScaleMode::X3 => "3X".into(),
        }, false);
        c.button(view::LOOK_BUTTON, tr("LOOK"), false);
        c.button(view::TRACKS_BUTTON, &if self.four_at_a_time { tr("4 TRACKS").to_string() } else { tr("ALL TRACKS").to_string() }, self.four_at_a_time);
        self.paint_scopes(c, layout);
        self.paint_strip(c, layout);
        self.paint_pattern(c, layout);
        c.flush();
        self.paint_side(c, layout);
        c.flush();
        if let Some((btn, items)) = &self.menu {
            let r = self.menu_rect(items.len());
            let _ = btn;
            c.bevel(r, true, PANEL);
            for (i, item) in items.iter().enumerate() {
                c.text(r.x + 6, r.y + 3 + i as i32 * (ROW_H + 2), &item.label(), INK);
            }
            c.flush();
        }
    }

    /// The Save all button in the side panel's header, when the panel is wide enough to hold it beside its title.
    fn save_all_rect(layout: &Layout) -> Option<R> {
        let side = layout.side()?;
        let w = ins_menu::save_all_label().chars().count() as i32 * CHAR_W + 5;
        let x = side.x + side.w - 4 - w;
        (x >= side.x + 4 + 7 * CHAR_W + 4).then(|| R::new(x, side.y + 1, w, 9))
    }

    /// The first sample number in the side panel's list: the list scrolls to keep the chosen sample in view.
    fn list_first(&self, list: &R) -> usize {
        let rows = (list.h / ROW_H) as usize;
        (self.editor.sample + 1).saturating_sub(rows).max(1).min(self.editor.sample.max(1))
    }

    /// The side panel: the samples listed with their lengths and volumes, and the chosen one's wave under them.
    fn paint_side(&mut self, c: &mut Canvas, layout: &Layout) {
        let (Some(side), Some(list)) = (layout.side(), layout.sample_list()) else { return };
        c.bevel(R::new(side.x - 2, side.y, side.w + 2, side.h), true, PANEL);
        c.text(side.x + 4, side.y + 2, tr("SAMPLES"), INK);
        if let Some(r) = Self::save_all_rect(layout) {
            c.button(r, &ins_menu::save_all_label(), false);
        }
        c.fill(list, INSET);
        let e = &self.editor;
        let first = self.list_first(&list);
        let rows = list.h / ROW_H;
        for i in 0..rows {
            let n = first + i as usize;
            if n > e.module.slot_count() {
                break;
            }
            let y = list.y + i * ROW_H;
            let here = n == e.sample;
            if here {
                c.fill(R::new(list.x, y, list.w, ROW_H), PAPER);
            }
            let (len, vol) = e.module.slot(n).map_or((0, 0), |s| (s.data.len(), s.volume));
            let name = e.module.slot_name(n);
            let room = ((list.w - 2) / CHAR_W - 9).max(0) as usize;
            // A name being typed in this row shows its end, with the cursor.
            let line: String = match &self.naming {
                Some((Naming::Sample, t)) if here => format!("{n:02X} {}", t.chars().rev().take(room.saturating_sub(1)).collect::<Vec<_>>().into_iter().rev().collect::<String>() + "_"),
                _ => format!("{n:02X} {}", name.chars().take(room).collect::<String>()),
            };
            let ink = if here { INK } else if len == 0 { FAINT } else { PAPER };
            c.text(list.x + 2, y, &line, ink);
            if len > 0 {
                c.text(list.x + list.w - 2 - 2 * CHAR_W, y, &format!("{vol:02X}"), ink);
            }
        }
        c.flush();
        // The sample's wave is shown beside the pattern whenever there's room.
        if let Some(area) = layout.side_wave() {
            self.paint_wave(c, layout, area);
        }
    }

    fn paint_wave(&mut self, c: &mut Canvas, _layout: &Layout, area: R) {
        c.fill(area, INSET);
        let e = &self.editor;
        if let Some(s) = e.module.slot(e.sample).filter(|s| !s.data.is_empty()) {
            let mid = area.y + area.h / 2;
            for x in 0..area.w {
                let from = x as usize * s.data.len() / area.w as usize;
                let to = (((x + 1) as usize * s.data.len() / area.w as usize).max(from + 1)).min(s.data.len());
                let (lo, hi) = s.data[from..to].iter().fold((i16::MAX, i16::MIN), |(lo, hi), &v| (lo.min(v), hi.max(v)));
                let scale = |v: i16| i32::from(v) * (area.h / 2 - 1) / 32768;
                let (top, bottom) = (mid - scale(hi), mid - scale(lo));
                let looped = s.loops(e.module.target.is_amiga()) && from >= s.loop_start && from < s.loop_start + s.loop_len;
                if looped {
                    c.fill(R::new(area.x + x, area.y, 1, area.h), SCOPE_RULE);
                }
                c.fill(R::new(area.x + x, top, 1, (bottom - top).max(1)), WAVE);
            }
            c.fill(R::new(area.x, mid, area.w, 1), FAINT);
        } else {
            c.text(area.x + 4, area.y + 4, tr("NO SAMPLE"), PAPER);
        }
    }

    /// ProTracker's status line along the bottom of the panel.
    fn paint_status(&self, c: &mut Canvas, layout: &Layout) {
        let r = view::status_rect(layout.width);
        let following = self.following.as_ref().map(|s| s.to_uppercase());
        let what = if let Some(says) = &following {
            says.as_str()
        } else if self.playing.is_some() {
            tr("PLAYING")
        } else if self.editor.edit_mode {
            tr("EDITING")
        } else {
            tr("ALL RIGHT")
        };
        let secs = song_seconds(&self.editor.module) as u32;
        let line = crate::i18n::tf!("STATUS: {what}   TIME: {:02}:{:02}   SIZE: {} BYTES", secs / 60, secs % 60, song_bytes(&self.editor.module));
        c.bevel(r, false, PANEL);
        c.text(r.x + 3, r.y + 1, &line, INK);
    }

    fn paint_scopes(&mut self, c: &mut Canvas, layout: &Layout) {
        let area = view::scope_area(layout.width);
        c.fill(area, INSET);
        let e = &self.editor;
        if self.sampler && layout.side_x.is_none() {
            self.paint_wave(c, layout, area);
            return;
        }
        let n = e.module.channels();
        let gap = 3;
        let bw = ((area.w - gap * (n as i32 + 1)) / n as i32).clamp(8, 120);
        // The scopes are centred in their area, one for each track, each in a bevelled black box.
        let total = n as i32 * (bw + gap) - gap;
        let left = area.x + ((area.w - total) / 2).max(gap);
        for ch in 0..n {
            let x = left + ch as i32 * (bw + gap);
            if x + bw > area.x + area.w {
                break;
            }
            let b = R::new(x, area.y + 3, bw, area.h - 6);
            c.bevel(R::new(b.x - 1, b.y - 1, b.w + 2, b.h + 2), false, INSET);
            let muted = e.muted.get(ch).copied().unwrap_or(false);
            let mid = b.y + b.h / 2;
            c.fill(R::new(b.x, mid, bw, 1), SCOPE_RULE);
            let vu = self.vu.get(ch).copied().unwrap_or(0.0);
            if let Some(s) = e.module.slot(self.scope[ch]).filter(|s| !s.data.is_empty() && vu > 0.02) {
                let mut last = mid;
                for px in 0..bw {
                    let v = s.data[px as usize * s.data.len() / bw as usize];
                    let y = (mid - (i32::from(v) * (b.h / 2 - 1) / 32768 * (vu * 100.0) as i32 / 100)).clamp(b.y, b.y + b.h - 1);
                    let (top, bottom) = (y.min(last), y.max(last));
                    c.fill(R::new(b.x + px, top, 1, bottom - top + 1), if muted { FAINT } else { WAVE });
                    last = y;
                }
            }
        }
    }

    fn paint_strip(&self, c: &mut Canvas, layout: &Layout) {
        for ch in layout.first..layout.first + layout.visible {
            let x = layout.track_x(ch);
            let vu = self.vu.get(ch).copied().unwrap_or(0.0);
            let muted = self.editor.muted.get(ch).copied().unwrap_or(false);
            c.button(layout.mute_rect(ch), &format!("{}", ch + 1), muted);
            c.meter(R::new(x + 18, TOP_H + 3, layout.track_w - 20, STRIP_H - 6), vu, muted);
        }
    }

    /// The pattern and position a number of rows from the edit row falls in (rows of the next and the one before
    /// it showing as the song goes through them).
    fn row_at(&self, offset: i32) -> Option<(usize, usize)> {
        let e = &self.editor;
        let (mut position, mut row) = (e.position as i32, e.row as i32 + offset);
        loop {
            let rows = e.module.patterns.get(e.module.pattern_at(position as usize)).map_or(64, |p| p.rows) as i32;
            if row < 0 {
                if position == 0 {
                    return None;
                }
                position -= 1;
                row += e.module.patterns.get(e.module.pattern_at(position as usize)).map_or(64, |p| p.rows) as i32;
            } else if row >= rows {
                if position + 1 >= e.module.length as i32 {
                    return None;
                }
                position += 1;
                row -= rows;
            } else {
                return Some((position as usize, row as usize));
            }
        }
    }

    fn paint_pattern(&self, c: &mut Canvas, layout: &Layout) {
        let e = &self.editor;
        let y0 = layout.pattern_y();
        c.fill(R::new(0, y0, layout.width, layout.height - y0), PATTERN);
        let block = e.anchor.map(|_| e.block());
        for offset in -(layout.rows / 2)..=(layout.rows / 2) {
            let y = layout.row_y(offset);
            let Some((position, row)) = self.row_at(offset) else {
                // Before the song's start and after its end: a darker shade and nothing in it.
                c.fill(R::new(0, y, layout.width, ROW_H), BEFORE);
                continue;
            };
            let pattern = e.module.pattern_at(position);
            let here = offset == 0;
            if here {
                c.fill(R::new(0, y, layout.width, ROW_H), if e.edit_mode { EDIT_ROW } else { PLAIN_ROW });
            } else if row % 4 == 0 {
                c.fill(R::new(0, y, layout.width, ROW_H), SHADED);
            }
            let dim = position != e.position;
            c.text(3, y, &format!("{row:02X}"), if dim { FAINT } else { INK });
            for ch in layout.first..layout.first + layout.visible {
                let x = layout.track_x(ch);
                if let Some((r0, c0, rows, chans)) = block
                    && position == e.position
                    && (r0..r0 + rows).contains(&row)
                    && (c0..c0 + chans).contains(&ch)
                {
                    c.fill(R::new(x, y, layout.track_w, ROW_H), SELECTION);
                }
                let step = e.module.step(pattern, row, ch);
                let muted = e.muted.get(ch).copied().unwrap_or(false);
                let ink = if muted || dim { FAINT } else { INK };
                if here && ch == e.channel {
                    let (_, n) = view::field_chars(&layout.caps, e.field);
                    c.fill(R::new(layout.field_x(ch, e.field) - 1, y, n * CHAR_W + 1, ROW_H), if e.edit_mode { CURSOR_EDIT } else { CURSOR });
                }
                self.paint_step(c, layout, x + 5 + layout.pad, y, &step, ink, here && ch == e.channel);
                if ch > layout.first {
                    c.fill(R::new(x - 2, y, 1, ROW_H), DARK);
                }
            }
        }
    }

    fn paint_step(&self, c: &mut Canvas, layout: &Layout, x: i32, y: i32, s: &crate::tracker::doc::Step, ink: Color32, cursor_track: bool) {
        let m = &self.editor.module;
        let dots = |n: usize| "\u{B7}".repeat(n);
        let note = if s.note == 0 { dots(3) } else { m.note_name(s.note) };
        let sample = if s.sample == 0 { dots(2) } else { format!("{:02X}", s.sample) };
        let effect = if s.effect == 0 && s.param == 0 { dots(3) } else { format!("{}{:02X}", char::from_digit(u32::from(s.effect), 36).unwrap_or('?').to_ascii_uppercase(), s.param) };
        let mut text = format!("{note} {sample} ");
        if layout.caps.volume_column {
            text += &if s.volume == 0 { format!("{} ", dots(2)) } else { format!("{:02X} ", s.volume) };
        }
        text += &effect;
        let _ = cursor_track;
        c.text(x, y, &text, ink);
    }
}

fn view_in_pattern(layout: &Layout, x: i32, y: i32) -> bool {
    layout.hit(x, y).is_some()
}

/// Draws in screen pixels.
pub(super) struct Canvas {
    pub(super) painter: egui::Painter,
    pub(super) origin: Pos2,
    pub(super) unit: f32,
    pub(super) mesh: Mesh,
    pub(super) uvs: HashMap<char, Rect>,
}

impl Canvas {
    pub(super) fn rect_of(&self, r: R) -> Rect {
        Rect::from_min_size(self.origin + vec2(r.x as f32, r.y as f32) * self.unit, vec2(r.w as f32, r.h as f32) * self.unit)
    }

    pub(super) fn fill(&self, r: R, color: Color32) {
        self.painter.rect_filled(self.rect_of(r), 0.0, color);
    }

    /// Text over what's been drawn so far: kept to go on top when flushed.
    pub(super) fn text(&mut self, x: i32, y: i32, text: &str, color: Color32) {
        for (i, ch) in text.chars().enumerate() {
            if ch == ' ' {
                continue;
            }
            let key = if self.uvs.contains_key(&ch.to_ascii_uppercase()) { ch.to_ascii_uppercase() } else { '\0' };
            let uv = self.uvs[&key];
            let r = self.rect_of(R::new(x + i as i32 * CHAR_W, y, CHAR_W, 8));
            self.mesh.add_rect_with_uv(r, uv, color);
        }
    }

    pub(super) fn flush(&mut self) {
        let id = self.mesh.texture_id;
        let mesh = std::mem::replace(&mut self.mesh, Mesh::with_texture(id));
        if !mesh.is_empty() {
            self.painter.add(mesh);
        }
    }

    /// A bevelled box: raised, or pressed in.
    pub(super) fn bevel(&mut self, r: R, raised: bool, fill: Color32) {
        self.flush();
        self.fill(r, fill);
        let (a, b) = if raised { (LIGHT, DARK) } else { (DARK, LIGHT) };
        self.fill(R::new(r.x, r.y, r.w, 1), a);
        self.fill(R::new(r.x, r.y, 1, r.h), a);
        self.fill(R::new(r.x, r.y + r.h - 1, r.w, 1), b);
        self.fill(R::new(r.x + r.w - 1, r.y, 1, r.h), b);
    }

    /// A level meter: a dark trough lit in segments that run from green to red.
    pub(super) fn meter(&mut self, r: R, level: f32, muted: bool) {
        self.fill(r, DARK);
        let total = (r.w / 3).max(1);
        let lit = meter_segments(level, total);
        for i in 0..lit {
            let x = i * 3;
            self.fill(R::new(r.x + x, r.y, 2.min(r.w - x), r.h), if muted { FAINT } else { meter_colour(i as f32 / total as f32) });
        }
    }

    pub(super) fn button(&mut self, r: R, label: &str, on: bool) {
        self.bevel(r, !on, if on { Color32::from_rgb(0xb4, 0xb4, 0xb4) } else { PANEL });
        let w = label.chars().count() as i32 * CHAR_W - 1;
        self.text(r.x + (r.w - w) / 2, r.y + (r.h - 7) / 2, label, INK);
    }

    pub(super) fn inset(&mut self, r: R, text: &str) {
        self.bevel(r, false, INSET);
        self.text(r.x + 2, r.y + 1, text, PAPER);
    }
}


/// The pixel font as a texture, and where each character is in it.
pub(super) fn build_atlas(ctx: &egui::Context) -> (egui::TextureHandle, HashMap<char, Rect>) {
    let chars = crate::tracker::font::chars();
    let (cols, cell_w, cell_h) = (16usize, 6usize, 8usize);
    let rows = chars.len().div_ceil(cols);
    let (w, h) = (cols * cell_w, rows * cell_h);
    let mut pixels = vec![Color32::TRANSPARENT; w * h];
    let mut uvs = HashMap::new();
    for (i, &c) in chars.iter().enumerate() {
        let (cx, cy) = ((i % cols) * cell_w, (i / cols) * cell_h);
        for (y, row) in crate::tracker::font::glyph(c).iter().enumerate() {
            for x in 0..5 {
                if row >> (4 - x) & 1 == 1 {
                    pixels[(cy + y) * w + cx + x] = Color32::WHITE;
                }
            }
        }
        uvs.insert(c, Rect::from_min_max(pos2(cx as f32 / w as f32, cy as f32 / h as f32), pos2((cx + cell_w) as f32 / w as f32, (cy + cell_h) as f32 / h as f32)));
    }
    let image = egui::ColorImage::new([w, h], pixels);
    (ctx.load_texture("tracker-font", image, egui::TextureOptions::NEAREST), uvs)
}
