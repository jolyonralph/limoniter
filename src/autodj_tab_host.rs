//! The Auto DJ tab: LimAmp's playlist as a mix, with the two decks, the crossfader that moves by itself, the mode
//! dial, the next transition and its countdown, Preview, the decade display (for looking at only) and the mix as a
//! row of blocks with each transition to change. It's a view of LimAmp's current playlist, not a player of its own:
//! one list, one queue and one "now playing". What it shows is worked out in `autodj_tab`; this draws it and does
//! what it asks.
//!
//! Colours are the skin's own (`pledit.txt` for a classic skin in use, LimAmp's for its own).

use super::music_display::Display;
use super::{Document, Limoniter};
use crate::autodj::{Choice, Kind, Mode, Plan};
use crate::autodj_store::Hand;
use crate::autodj_tab::{self, Model, Row};
use crate::decade_display::{Controls, Decade};
use crate::sound_stretch::Way;
use crate::theme_audio::lock;
use eframe::egui::{self, Color32, Painter, Pos2, Rect, Sense, TextureHandle, Ui, pos2, vec2};
use std::collections::HashMap;

/// Wide enough for the two decks side by side with the controls between them.
pub(super) const WIDE_FROM: f32 = 760.0;
const DECK_H: f32 = 264.0;
const CENTRE_W: f32 = 212.0;
/// How many seconds of a track the decks' waveforms show, and how much of it is behind the playhead.
const WINDOW: f64 = 24.0;
const BEHIND: f64 = 0.3;

#[path = "autodj_list_host.rs"]
mod list;

/// What the tab keeps from one frame to the next.
pub(super) struct AutoDjTab {
    display: Display,
    /// Each deck's track's cover, read from the track's own file (None: it has none).
    covers: HashMap<String, Option<TextureHandle>>,
    pictures: HashMap<String, Option<crate::sound::Picture>>,
    /// Covers being read on threads, and where they come back.
    asked: std::collections::HashSet<String>,
    read: (std::sync::mpsc::Sender<(String, Option<crate::sound::Picture>)>, std::sync::mpsc::Receiver<(String, Option<crate::sound::Picture>)>),
    /// The track whose name the decade looks were last given, and the one whose cover.
    shown_for: Option<String>,
    cover_for: Option<String>,
    /// Where the tab was last drawn, for files dropped on it.
    pub(super) rect: Rect,
    /// The track playing when the mix was last scrolled to it.
    scrolled_for: Option<usize>,
    /// A suggested order was accepted and can be undone.
    can_undo: bool,
    /// A song of the list being dragged to another place.
    drag: Option<list::Drag>,
    /// Where each song's line (and the foot of the last) was last drawn, from the top of the screen.
    row_tops: Vec<f32>,
    /// For a picture: a drag of this song held over the place of that one.
    demo_drag: Option<(usize, usize)>,
}

impl AutoDjTab {
    fn new() -> AutoDjTab {
        // For looking at only: no look has controls here.
        let display = Display { display_only: true, ..Display::default() };
        AutoDjTab { display, covers: HashMap::new(), pictures: HashMap::new(), asked: Default::default(), read: std::sync::mpsc::channel(), shown_for: None, cover_for: None, rect: Rect::NOTHING, scrolled_for: None, can_undo: false, drag: None, row_tops: Vec::new(), demo_drag: None }
    }
}

/// What the tab asks for.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Ask {
    Mode(Mode),
    Preview,
    /// A transition set by hand (or, with None, back to automatic), for the track going out.
    Hand(String, Option<Hand>),
    /// The tempo and the first downbeat of a track corrected by hand: each None to leave it, Some(None) to put it back
    /// to what was heard.
    Rhythm(String, Option<Option<f64>>, Option<Option<f64>>),
    /// The key of a track set by hand (None puts it back to what was heard).
    Key(String, Option<crate::autodj_order::Camelot>),
    Play(String),
    Decade(Decade),
    /// Export the mix as a file, suggest a new order, or bring the old order back.
    Export,
    Suggest,
    UndoOrder,
    SaveSet,
    OpenSet,
    /// A right click on a track chose the start or end of the mix, or a swap.
    Want(super::autodj_swap_host::Want),
    /// The pointer is on a track while a swap is suggested (a press elsewhere lets go of the swap).
    Touch,
    /// A song dragged to a new place in the list (its file, and its place in the new order).
    Reorder(String, usize),
    /// Something to tell the person (a drag the rules refused).
    Said(String),
    /// Play, Pause, Next or Previous, as LimAmp's own buttons do them.
    Transport(super::limamp_host::Act),
    /// Play a track that has played again, where it fits best in what's still to come; or take that back.
    Replay(String),
    ReplayCancel(String),
    /// A transition rated (the outgoing track, the incoming one, the transition as it was planned, and its stars; None
    /// takes the rating away).
    Rate(String, String, Plan, Option<u8>),
    /// How the incoming track's speed is changed in a beatmatched join (the outgoing track, the incoming one, the way).
    Way(String, String, Way),
}

/// The skin's colours, and the shades worked out from them.
#[derive(Clone, Copy)]
struct Look {
    text: Color32,
    current: Color32,
    bg: Color32,
    selected: Color32,
    panel: Color32,
    dim: Color32,
    faint: Color32,
    lit: Color32,
    warn: Color32,
}

impl Look {
    fn of(pl: crate::limamp_skin::PlColours) -> Look {
        let c = |p: [u8; 3]| Color32::from_rgb(p[0], p[1], p[2]);
        let (text, current, bg, selected) = (c(pl.normal), c(pl.current), c(pl.normal_bg), c(pl.selected_bg));
        let mix = |a: Color32, b: Color32, t: f32| {
            let m = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
            Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
        };
        // On a light skin the lit colours are darker, so they read on it.
        let light = u32::from(bg.r()) + u32::from(bg.g()) + u32::from(bg.b()) > 384;
        Look { text, current, bg, selected, panel: mix(bg, text, 0.09), dim: mix(bg, text, 0.62), faint: mix(bg, text, 0.28), lit: if light { Color32::from_rgb(0x12, 0x8a, 0x32) } else { Color32::from_rgb(0x3c, 0xe0, 0x5c) }, warn: if light { Color32::from_rgb(0xc8, 0x3c, 0x10) } else { Color32::from_rgb(0xff, 0x6a, 0x3c) } }
    }
}

impl Limoniter {
    /// Shows the Auto DJ tab: the one already open, or a new one.
    pub(super) fn open_autodj_tab(&mut self) {
        if let Some(i) = self.docs.iter().position(|d| d.autodj.is_some()) {
            self.active = i;
            self.pending_focus = true;
            return;
        }
        if self.no_file() {
            self.docs.clear();
        }
        let mut doc = Document::new(crate::i18n::tr("Auto DJ").to_string());
        doc.text.read_only = true;
        doc.autodj = Some(Box::new(AutoDjTab::new()));
        if self.docs.len() == 1 && self.docs[0].is_blank() {
            self.docs.clear();
        }
        self.docs.push(doc);
        self.active = self.docs.len() - 1;
        self.pending_focus = true;
    }

    /// What the tab shows right now: LimAmp's list, and what Auto DJ is doing with it.
    pub(super) fn autodj_model(&mut self) -> Model {
        let files = self.limamp_files();
        let list = self.limamp.prefs.list.clone();
        let choice = self.limamp.autodj.of(&list);
        if self.limamp.demo_tab.is_some() {
            let mut model = autodj_tab::demo(choice);
            if self.limamp.demo_swap {
                self.autodj_demo_swap(&mut model);
            }
            return model;
        }
        let tracks: Vec<(String, String, String, Option<f64>)> = files
            .iter()
            .map(|f| {
                let (title, artist, seconds) = self.limamp.title_artist(f);
                (f.clone(), title, artist, seconds)
            })
            .collect();
        let (view, now, shelf) = {
            let mixer = lock(&self.theme_music.engine.mixer);
            let transport = self.limamp.state != super::limamp_host::Transport::Stopped;
            (if transport { mixer.dj_view() } else { None }, if transport { mixer.now_playing() } else { None }, mixer.shelf())
        };
        let playing = now.as_ref().map(|n| (n.about.file.clone(), n.heard));
        let analysis = {
            let shelf = shelf.clone();
            move |file: &str| shelf.peek(file)
        };
        let listen = move |file: &str| shelf.listening(file);
        let mut model = autodj_tab::build(autodj_tab::Inputs { tracks, playing, view, choice, analysis: &analysis, listen: &listen, transport_playing: self.limamp.state == super::limamp_host::Transport::Playing });
        model.ends = self.autodj_ends();
        model.wishes = self.autodj_wishes();
        model.swap = self.limamp.swap.as_ref().filter(|s| s.order == files).and_then(|s| s.show());
        model.paused = self.limamp.state == super::limamp_host::Transport::Paused;
        model.looping = self.limamp.prefs.repeat == crate::theme_music::Repeat::List;
        model.repeat_one = self.limamp.prefs.repeat == crate::theme_music::Repeat::Track;
        model.shuffle = self.limamp.prefs.shuffle;
        model.requests.clone_from(&self.limamp.requests);
        // The line after the track a request follows says what will play there.
        for r in model.requests.iter().filter(|r| !r.started) {
            if let Some(i) = model.rows.iter().position(|row| row.file == r.after)
                && let Some(link) = model.links.get_mut(i)
            {
                let name = model.rows.iter().find(|row| row.file == r.file).map_or_else(|| r.file.clone(), crate::autodj_tab::Row::name);
                link.says.words = crate::i18n::tf!("Replay request: {name} plays here");
            }
        }
        model.note.clone_from(&self.limamp.note);
        model
    }

    /// The tab in front, in the middle of the window.
    pub(super) fn autodj_tab_view(&mut self, ui: &mut Ui) {
        let index = self.active;
        self.autodj_tab_draw(ui, index);
    }

    /// The tab beside the one in front.
    pub(super) fn autodj_tab_beside(&mut self, ui: &mut Ui, index: usize) {
        self.autodj_tab_draw(ui, index);
    }

    fn autodj_tab_draw(&mut self, ui: &mut Ui, index: usize) {
        let Some(mut tab) = self.docs[index].autodj.take() else { return };
        let model = self.autodj_model();
        tab.can_undo = self.limamp.order_undo.as_ref().is_some_and(|(list, _, after)| *list == self.limamp.prefs.list && *after == self.limamp_files());
        let look = Look::of(self.limamp.skin().pl);
        let prefs = self.prefs.theme_music;
        // The mix as heard, from LimAmp's own tap (after its equaliser and balance).
        let (left, right, rate) = if self.limamp.demo_tab.is_some() {
            demo_sound(ui.ctx().input(|i| i.time))
        } else {
            let tap = lock(&self.theme_music.engine.mixer).tap();
            let tap = lock(&tap);
            let (l, r) = tap.latest_stereo(crate::limamp_vis::TAP_FRAMES);
            (l, r, tap.rate.max(8000))
        };
        let controls = Controls { time: model.mix_time, length: None, paused: !model.playing, looping: false, volume: 100, muted: false, scope: prefs.decade_scope, car_colour: prefs.car_colour, spatial: prefs.spatial, keys: Default::default(), car_name: false, remaining: false };
        tab.display.update(if model.playing { left } else { Vec::new() }, if model.playing { right } else { Vec::new() }, rate, model.playing, prefs.decade, &controls, false);
        // Each deck's cover is read from its own track's file, once, on a thread. (Not from what the player says is
        // playing: that runs ahead of what's heard, and is only ever the one track.)
        let wanted: Vec<String> = model.decks.iter().filter_map(|d| d.row).chain(model.current).map(|i| model.rows[i].file.clone()).collect();
        for f in wanted {
            if tab.asked.insert(f.clone()) {
                let (send, wake, path) = (tab.read.0.clone(), ui.ctx().clone(), f.clone());
                let started = std::thread::Builder::new().name("autodj-cover".into()).spawn(move || {
                    let name = std::path::Path::new(&path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    let picture = std::fs::read(&path).ok().and_then(|bytes| crate::sound::info(&bytes, &name).ok()).and_then(|info| info.cover);
                    let _ = send.send((path, picture));
                    wake.request_repaint();
                });
                if started.is_err() {
                    tab.pictures.insert(f.clone(), None);
                    tab.covers.insert(f, None);
                }
            }
        }
        while let Ok((f, picture)) = tab.read.1.try_recv() {
            let texture = picture.as_ref().and_then(|p| crate::cover_art::small(p, 96)).map(|small| ui.ctx().load_texture(format!("autodj-cover-{f}"), egui::ColorImage::from_rgba_unmultiplied([small.width, small.height], &small.rgba), egui::TextureOptions::LINEAR));
            tab.covers.insert(f.clone(), texture);
            tab.pictures.insert(f, picture);
        }
        // The decade looks that show a name and a cover are given the track playing, and its cover once it's read.
        let file = model.current.map(|i| model.rows[i].file.clone());
        if tab.shown_for != file {
            tab.shown_for.clone_from(&file);
            tab.cover_for = None;
            tab.display.looks.set_cover(None);
            if let Some(i) = model.current {
                let row = &model.rows[i];
                tab.display.looks.set_track(crate::decade_display::Track { title: row.title.clone(), artist: row.artist.clone(), tagged: !row.artist.is_empty() });
            }
        }
        if let Some(f) = &file
            && tab.cover_for.as_ref() != Some(f)
            && let Some(picture) = tab.pictures.get(f)
        {
            tab.display.looks.set_cover(picture.clone());
            tab.cover_for = Some(f.clone());
        }
        // A picture can ask for the tab no wider than some width, to show it as it is beside another.
        let (narrowest, scrolled) = self.limamp.demo_tab.unwrap_or((None, None));
        let asks = ui.scope(|ui| {
            if let Some(w) = narrowest {
                ui.set_max_width(w);
            }
            draw(ui, &mut tab, &model, look, prefs.decade, prefs.crt, prefs.decade_scope, rate, scrolled)
        }).inner;
        if model.playing || tab.display.settling(prefs.decade) {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
        } else {
            // The time bar's clock still ticks with the music stopped.
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
        }
        self.docs[index].autodj = Some(tab);
        for ask in asks {
            self.autodj_ask(ask);
        }
    }

    /// A song dragged to a new place: the playlist is put in the new order, the rules the person has set kept (or the
    /// move refused, with a note), and undone like an accepted order. The song playing goes on playing.
    pub(super) fn autodj_reorder(&mut self, file: &str, to: usize) {
        let files = self.limamp_files();
        let Some(from) = files.iter().position(|f| f == file) else { return };
        if to >= files.len() || to == from {
            return;
        }
        if let Some(why) = crate::autodj_list::refused(&self.autodj_rules(), &files, from, to) {
            self.limamp.note = why;
            return;
        }
        let target = files[to].clone();
        self.autodj_move_do(file, &target);
    }

    /// Does what the tab asked.
    pub(super) fn autodj_ask(&mut self, ask: Ask) {
        match ask {
            Ask::Mode(mode) => {
                let list = self.limamp.prefs.list.clone();
                let now = self.limamp.autodj.of(&list);
                self.limamp_set_autodj(Choice { mode, ..now });
            }
            Ask::Preview => {
                lock(&self.theme_music.engine.mixer).preview_next(autodj_tab::PREVIEW_LEAD);
            }
            Ask::Hand(file, hand) => {
                let shelf = lock(&self.theme_music.engine.mixer).shelf();
                shelf.set_transition(&file, hand);
            }
            Ask::Rhythm(file, tempo, downbeat) => {
                let shelf = lock(&self.theme_music.engine.mixer).shelf();
                shelf.set_rhythm(&file, tempo, downbeat);
            }
            Ask::Key(file, key) => {
                let shelf = lock(&self.theme_music.engine.mixer).shelf();
                shelf.set_key(&file, key);
            }
            Ask::Rate(from, to, plan, stars) => {
                let shelf = lock(&self.theme_music.engine.mixer).shelf();
                if !shelf.rate(&from, &to, &plan, stars) {
                    self.limamp.note = crate::i18n::tr("Auto DJ hasn't listened to both of these yet, so the rating couldn't be kept.").to_string();
                }
            }
            Ask::Way(from, to, way) => {
                let shelf = lock(&self.theme_music.engine.mixer).shelf();
                if !shelf.set_way(&from, &to, way) {
                    self.limamp.note = crate::i18n::tr("Auto DJ hasn't listened to both of these yet, so the choice couldn't be kept.").to_string();
                }
            }
            Ask::Play(file) => self.limamp_play(Some(file)),
            Ask::Export => {
                self.limamp_ensure_list();
                self.open_autodj_export();
            }
            Ask::Suggest => {
                self.limamp_ensure_list();
                self.open_autodj_order();
            }
            Ask::UndoOrder => self.autodj_undo_order(),
            Ask::SaveSet => self.save_dj_set(),
            Ask::OpenSet => self.open_dj_set(),
            Ask::Want(want) => self.autodj_want(want),
            Ask::Touch => {
                if let Some(s) = self.limamp.swap.as_mut() {
                    s.touched = true;
                }
            }
            Ask::Reorder(file, to) => self.autodj_reorder(&file, to),
            Ask::Said(words) => self.limamp.note = words,
            Ask::Transport(act) => self.limamp_run(act),
            Ask::Replay(file) => self.autodj_replay(file),
            Ask::ReplayCancel(file) => self.autodj_replay_cancel(&file),
            Ask::Decade(decade) => {
                self.prefs.theme_music.decade = decade;
                self.save_settings_if_changed();
            }
        }
    }

    /// For a picture: the tab open on a made-up mix in the middle of a transition. `+` joins what to show: a decade
    /// ("1970s" to "2020s"), a mode ("radio", "smooth", "album"), "width=420" for the tab no wider than that, and
    /// "scope" for the 1990s look's oscilloscopes, "drag=0-3" for the first song being dragged over the fourth.
    pub(super) fn autodj_screenshot_step(&mut self, value: &str) {
        let mut width = None;
        let mut scrolled = None;
        let mut drag = None;
        let mut mode = Mode::Smooth;
        for part in value.split('+') {
            if let Some(d) = Decade::from_id(part) {
                self.prefs.theme_music.decade = d;
            } else if let Some(m) = Mode::from_word(part) {
                mode = m;
            } else if let Some(w) = part.strip_prefix("width=") {
                width = w.parse::<f32>().ok();
            } else if let Some(y) = part.strip_prefix("scroll=") {
                scrolled = y.parse::<f32>().ok();
            } else if part == "swap" {
                self.limamp.demo_swap = true;
            } else if let Some(d) = part.strip_prefix("drag=") {
                // "drag=0-3": the first song held over the fourth.
                drag = d.split_once('-').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)));
            } else if part == "scope" {
                self.prefs.theme_music.decade_scope = true;
            }
        }
        self.limamp_ensure_list();
        let list = self.limamp.prefs.list.clone();
        self.limamp.autodj.set(&list, Choice { mode, ..Choice::default() });
        self.limamp.demo_tab = Some((width, scrolled));
        self.open_autodj_tab();
        if let Some(tab) = self.docs.iter_mut().find_map(|d| d.autodj.as_mut()) {
            tab.demo_drag = drag;
        }
    }

    /// Files dropped on the tab join LimAmp's playlist, where its blocks end.
    pub(super) fn drop_on_autodj_tab(&mut self, ctx: &egui::Context, paths: &[std::path::PathBuf]) -> bool {
        if paths.is_empty() {
            return false;
        }
        let Some(at) = ctx.input(|i| i.pointer.hover_pos().or(i.pointer.latest_pos())) else { return false };
        // (Only a tab that's on show: the front one, or the one beside it.)
        let beside = self.beside.as_ref().map(|b| b.other);
        let over = self.docs.iter().enumerate().any(|(i, d)| (i == self.active || Some(d.id) == beside) && d.autodj.as_ref().is_some_and(|t| t.rect.contains(at)));
        if !over {
            return false;
        }
        self.limamp_add_dropped(paths);
        true
    }
}

/// For a picture: a made-up sound for the decade looks, a chord that breathes, at the time given.
fn demo_sound(time: f64) -> (Vec<f32>, Vec<f32>, u32) {
    let rate = 44_100u32;
    let make = |pan: f32| -> Vec<f32> {
        (0..crate::limamp_vis::TAP_FRAMES)
            .map(|i| {
                let t = time + i as f64 / f64::from(rate);
                let swell = 0.55 + 0.35 * (t * 2.2).sin();
                let tone = |hz: f64, level: f64| (t * hz * std::f64::consts::TAU).sin() * level;
                ((tone(110.0, 0.4) + tone(220.0, 0.25) + tone(660.0, 0.15 * (1.0 + (t * 0.7).sin())) + tone(2400.0, 0.06) + tone(5200.0, 0.04)) * swell) as f32 * pan
            })
            .collect()
    };
    (make(0.9), make(0.75), rate)
}

// ---------------------------------------------------------------------------------------------------------------
// Drawing

#[allow(clippy::too_many_arguments)]
fn draw(ui: &mut Ui, tab: &mut AutoDjTab, model: &Model, look: Look, decade: Decade, crt: u8, scope: bool, rate: u32, scrolled: Option<f32>) -> Vec<Ask> {
    let mut asks = Vec::new();
    tab.rect = ui.available_rect_before_wrap();
    ui.painter().rect_filled(tab.rect, 0.0, look.bg);
    let wide = ui.available_width() >= WIDE_FROM;
    let mut area = egui::ScrollArea::vertical().auto_shrink([false, false]);
    // (A picture can ask for it scrolled down.)
    if let Some(y) = scrolled {
        area = area.vertical_scroll_offset(y);
    }
    area.show(ui, |ui| {
        ui.visuals_mut().override_text_color = Some(look.text);
        let origin = ui.cursor().top();
        ui.add_space(8.0);
        let width = ui.available_width() - 16.0;
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            ui.vertical(|ui| {
                ui.set_width(width);
                time_bar(ui, model, look);
                ui.add_space(8.0);
                if wide {
                    let deck_w = ((width - CENTRE_W - 24.0) / 2.0).floor();
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        deck(ui, tab, model, 0, vec2(deck_w, DECK_H), look, &mut asks);
                        centre(ui, model, vec2(CENTRE_W, DECK_H), look, &mut asks);
                        deck(ui, tab, model, 1, vec2(deck_w, DECK_H), look, &mut asks);
                    });
                } else {
                    deck(ui, tab, model, 0, vec2(width, DECK_H), look, &mut asks);
                    ui.add_space(8.0);
                    centre(ui, model, vec2(width, DECK_H), look, &mut asks);
                    ui.add_space(8.0);
                    deck(ui, tab, model, 1, vec2(width, DECK_H), look, &mut asks);
                }
                ui.add_space(10.0);
                display(ui, tab, model, look, decade, crt, scope, rate, &mut asks);
                ui.add_space(10.0);
                let used = ui.cursor().top() - origin;
                mix(ui, tab, model, look, wide, used, &mut asks);
            });
        });
        ui.add_space(12.0);
    });
    asks
}

/// The time bar: the time of day, how long the whole list plays for, when it will end and how much is left. With
/// nothing playing, the end and what's left are dashes; with the music paused, the end moves on as the clock does.
fn time_bar(ui: &mut Ui, model: &Model, look: Look) {
    let times = model.times();
    let now = chrono::Local::now();
    let dashes = "--:--:--".to_string();
    let end = times.left.map_or(dashes.clone(), |left| {
        let end = now + chrono::Duration::milliseconds((left * 1000.0) as i64);
        let days = (end.date_naive() - now.date_naive()).num_days();
        let time = end.format("%H:%M:%S").to_string();
        if days > 0 { format!("{time} +{days}") } else { time }
    });
    let left = times.left.map_or(dashes, autodj_tab::clock);
    let fields = [
        (crate::i18n::tr("Current Time:"), now.format("%H:%M:%S").to_string()),
        (crate::i18n::tr("Total Play Time:"), autodj_tab::clock(times.total)),
        (crate::i18n::tr("End Time:"), end),
        (crate::i18n::tr("Time Left:"), left),
    ];
    egui::Frame::new().fill(look.panel).corner_radius(4.0).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (i, (label, value)) in fields.into_iter().enumerate() {
                if i > 0 {
                    ui.add_space(18.0);
                }
                ui.label(egui::RichText::new(label).color(look.dim));
                ui.label(egui::RichText::new(value).font(egui::FontId::monospace(15.0)).color(look.text));
            }
            if times.unknown > 0 {
                ui.add_space(18.0);
                ui.label(egui::RichText::new(if times.unknown == 1 { crate::i18n::tr("(1 track's length not known yet)").to_string() } else { crate::i18n::tf!("({count} tracks' lengths not known yet)", count = times.unknown) }).color(look.dim))
                    .on_hover_text(crate::i18n::tr("The times leave out the tracks whose lengths LimAmp doesn't know yet, so they're short by those."));
            }
        });
    });
}

/// The decade display: the Decade slider and the chosen look, for looking at only.
#[allow(clippy::too_many_arguments)]
fn display(ui: &mut Ui, tab: &mut AutoDjTab, model: &Model, look: Look, decade: Decade, crt: u8, scope: bool, rate: u32, asks: &mut Vec<Ask>) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(crate::i18n::tr("The mix as it is heard")).color(look.dim));
        let mut chosen = decade;
        ui.add_space(8.0);
        if crate::decade_display::slider(ui, &mut chosen).changed() {
            asks.push(Ask::Decade(chosen));
        }
    });
    let controls = Controls { time: model.mix_time, length: None, paused: !model.playing, ..Controls::default() };
    let _ = tab.display.draw(ui, decade, rate, model.playing, &controls, false, crt, scope);
}

/// One deck: its letter, cover, name, the readouts that wait for the beat analysis, the times, and the waveform.
fn deck(ui: &mut Ui, tab: &AutoDjTab, model: &Model, which: usize, size: egui::Vec2, look: Look, asks: &mut Vec<Ask>) {
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect(rect, 6.0, look.panel, egui::Stroke::new(1.0, if model.decks[which].audible { look.current } else { look.faint }), egui::StrokeKind::Inside);
    let d = &model.decks[which];
    let row = d.row.map(|i| &model.rows[i]);
    let pad = 10.0;
    // The letter, lit while the deck is heard.
    let badge = Rect::from_min_size(rect.min + vec2(pad, pad), vec2(30.0, 30.0));
    painter.rect_filled(badge, 4.0, if d.audible { look.current } else { look.faint });
    painter.text(badge.center(), egui::Align2::CENTER_CENTER, if which == 0 { "A" } else { "B" }, egui::FontId::proportional(20.0), look.bg);
    // The deck's CUE button (DJ routing, see audio_bus): lit while the deck is heard in the headphones.
    crate::audio_bus::panel::cue_button(ui, Rect::from_min_size(rect.min + vec2(pad, pad + 34.0), vec2(30.0, 18.0)), crate::audio_bus::Strip::deck(which), [look.lit, look.faint, look.bg, look.dim]);
    // The cover, or a note where it has none.
    let cover = Rect::from_min_size(rect.min + vec2(pad + 38.0, pad), vec2(54.0, 54.0));
    match row.and_then(|r| tab.covers.get(&r.file)).and_then(Option::as_ref) {
        Some(texture) => {
            painter.image(texture.id(), cover, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        None => {
            painter.rect_filled(cover, 4.0, look.bg);
            painter.rect_stroke(cover, 4.0, egui::Stroke::new(1.0, look.faint), egui::StrokeKind::Inside);
            painter.text(cover.center(), egui::Align2::CENTER_CENTER, "\u{266A}", egui::FontId::proportional(24.0), look.faint);
        }
    }
    let name_x = cover.right() + 10.0;
    let room = rect.right() - pad - name_x;
    let title = row.map_or_else(|| crate::i18n::tr("Nothing here").to_string(), |r| r.title.clone());
    fitted(&painter, pos2(name_x, rect.top() + pad + 14.0), &title, egui::FontId::proportional(15.0), if row.is_some() { look.text } else { look.faint }, room);
    if let Some(r) = row {
        fitted(&painter, pos2(name_x, rect.top() + pad + 36.0), &r.artist, egui::FontId::proportional(12.5), look.dim, room);
    }
    let state = if d.audible { crate::i18n::tr("ON AIR") } else if row.is_some() { crate::i18n::tr("CUED") } else { "" };
    painter.text(pos2(rect.right() - pad, rect.top() + pad + 54.0), egui::Align2::RIGHT_BOTTOM, state, egui::FontId::proportional(10.5), if d.audible { look.lit } else { look.dim });
    // The tempo as heard (or as the person corrected it), and the key, which Auto DJ doesn't measure yet.
    let y = rect.top() + 78.0;
    let seg_h = 24.0;
    let grid = row.and_then(|r| r.analysis.as_deref()).and_then(crate::autodj_beats::Grid::of);
    painter.text(pos2(rect.left() + pad, y), egui::Align2::LEFT_TOP, crate::i18n::tr("BPM"), egui::FontId::proportional(10.0), look.dim);
    let sure = grid.as_ref().is_some_and(|g| g.confidence >= crate::autodj_beats::SURE);
    let tempo_text = grid.as_ref().map_or_else(|| "---".to_string(), |g| format!("{:.1}", g.bpm));
    let w = seven_segment(&painter, pos2(rect.left() + pad, y + 13.0), seg_h, &tempo_text, if sure { look.lit } else { look.dim }, look.faint);
    if let Some(g) = &grid {
        // How sure it is, and whether the person set it or half or double is as likely.
        let words = if g.by_hand {
            crate::i18n::tr("by hand").to_string()
        } else if let Some(d) = g.doubt.filter(|d| d.confidence >= 50) {
            crate::i18n::tf!("{percent}% or {other}", percent = g.bpm_confidence, other = format!("{:.0}", d.value))
        } else {
            crate::i18n::tf!("{percent}%", percent = g.bpm_confidence)
        };
        painter.text(pos2(rect.left() + pad + w + 6.0, y + 13.0 + seg_h), egui::Align2::LEFT_BOTTOM, words, egui::FontId::proportional(10.0), look.dim);
    }
    let key_x = rect.left() + pad + w.max(seg_h * 2.4) + 62.0;
    painter.text(pos2(key_x, y), egui::Align2::LEFT_TOP, crate::i18n::tr("KEY"), egui::FontId::proportional(10.0), look.dim);
    // The key at the place the deck has reached (a track can change key), and how sure it is.
    let analysis = row.and_then(|r| r.analysis.as_deref());
    let key = analysis.and_then(|a| a.key_at(d.position).or_else(|| a.key_overall()));
    let by_hand = analysis.is_some_and(|a| a.key_by_hand().is_some());
    let key_text = key.map_or_else(|| "---".to_string(), |(k, _)| k.name());
    let key_w = seven_segment(&painter, pos2(key_x, y + 13.0), seg_h, &key_text, if key.is_some() { look.lit } else { look.dim }, look.faint);
    if let Some((k, c)) = key {
        let words = if by_hand { crate::i18n::tr("by hand").to_string() } else { crate::i18n::tf!("{percent}%", percent = c) };
        painter.text(pos2(key_x + key_w + 6.0, y + 13.0 + seg_h), egui::Align2::LEFT_BOTTOM, words, egui::FontId::proportional(10.0), look.dim);
        let _ = k;
    }
    let key_box = ui.interact(Rect::from_min_size(pos2(key_x, y), vec2(key_w.max(seg_h * 2.4) + 40.0, seg_h + 14.0)), egui::Id::unique(("autodj-key", which)), Sense::click());
    key_box.clone().on_hover_text(match key {
        Some((k, _)) if by_hand => crate::i18n::tf!("{key}, which you set. Right-click to change it or to go back to what Auto DJ heard", key = k.words()),
        Some((k, _)) => crate::i18n::tf!("{key}, as Auto DJ heard it (on the Camelot wheel, a key mixes with the same number, the numbers either side, and the other letter). Right-click to set it by hand", key = k.words()),
        None if row.is_some() => crate::i18n::tr("No sure key was found in this track (or it isn't listened to yet). Right-click to set it by hand").to_string(),
        None => crate::i18n::tr("The key of the track on this deck").to_string(),
    });
    if let Some(r) = row.filter(|r| r.analysis.is_some()) {
        let file = r.file.clone();
        crate::fit::context_menu(&key_box, |ui| key_menu(ui, &file, by_hand, asks));
    }
    let readouts = Rect::from_min_size(rect.min + vec2(pad, y - rect.top()), vec2(key_x - rect.left() - pad - 8.0, seg_h + 14.0));
    let tempo_box = ui.interact(readouts, egui::Id::unique(("autodj-readouts", which)), Sense::click());
    tempo_box.clone().on_hover_text(match &grid {
        Some(g) if g.by_hand => crate::i18n::tr("The tempo or the first beat of a bar was set by hand. Right-click to change it or to go back to what Auto DJ heard"),
        Some(_) => crate::i18n::tr("The tempo Auto DJ heard, and how sure it is. Right-click to correct the tempo or the first beat of a bar"),
        None if row.is_some() => crate::i18n::tr("No steady beat was found in this track (or it isn't listened to yet)"),
        None => crate::i18n::tr("The tempo of the track on this deck"),
    });
    if let (Some(r), true) = (row, row.is_some_and(|r| r.analysis.is_some())) {
        let (file, position) = (r.file.clone(), d.position);
        crate::fit::context_menu(&tempo_box, |ui| rhythm_menu(ui, &file, grid.as_ref(), position, asks));
    }
    // The time played and the time left.
    let length = row.and_then(Row::length);
    let played = crate::limamp::clock(d.position);
    let left = length.map_or_else(|| "-?:??".to_string(), |l| format!("-{}", crate::limamp::clock((l - d.position).max(0.0))));
    painter.text(pos2(rect.right() - pad, y + 2.0), egui::Align2::RIGHT_TOP, played, egui::FontId::monospace(18.0), look.text);
    painter.text(pos2(rect.right() - pad, y + 24.0), egui::Align2::RIGHT_TOP, left, egui::FontId::monospace(13.0), look.dim);
    // The four beat lights: the one the heard sound is on (the bar's first is bigger), dark where there's no grid.
    let lights_y = y + seg_h + 24.0;
    let on_beat = grid.as_ref().filter(|g| d.audible && g.covers(d.position)).map(|g| beat_in_bar(g, d.position));
    for k in 0..4 {
        let at = pos2(rect.left() + pad + 8.0 + k as f32 * 20.0, lights_y);
        painter.circle_filled(at, if k == 0 { 6.0 } else { 4.5 }, if on_beat == Some(k) { look.lit } else { look.faint });
        painter.circle_stroke(at, if k == 0 { 6.0 } else { 4.5 }, egui::Stroke::new(1.0, look.bg));
    }
    let bars_known = grid.as_ref().is_some_and(|g| !g.bars.is_empty());
    let grid_words = match &grid {
        Some(_) if !bars_known => crate::i18n::tr("bars not told"),
        Some(_) => "",
        None => crate::i18n::tr("no beat grid"),
    };
    painter.text(pos2(rect.left() + pad + 92.0, lights_y), egui::Align2::LEFT_CENTER, grid_words, egui::FontId::proportional(10.0), look.faint);
    // How loud the track is, as measured (the integrated loudness, in LUFS).
    let loudness = row.and_then(|r| r.analysis.as_ref()).map(|a| a.loudness.integrated).filter(|l| l.confidence > 0);
    let words = loudness.map_or_else(|| crate::i18n::tr("--- LUFS").to_string(), |l| crate::i18n::tf!("{value} LUFS", value = format!("{:.1}", l.value)));
    painter.text(pos2(rect.right() - pad, lights_y), egui::Align2::RIGHT_CENTER, words, egui::FontId::monospace(11.0), look.dim);
    let wave = Rect::from_min_max(pos2(rect.left() + pad, lights_y + 14.0), pos2(rect.right() - pad, rect.bottom() - pad));
    waveform(&painter, wave, d, row, grid.as_ref(), look);
    // The equaliser moving, and the effect in play, laid over the corners of the waveform.
    let eq = if model.out_deck == Some(which) { model.fx.out } else if model.out_deck.is_some() { model.fx.inc } else { None };
    if let Some(gains) = eq {
        eq_bars(&painter, wave.left_top() + vec2(4.0, 4.0), gains, look);
    }
    if model.out_deck == Some(which)
        && let Some(effect) = model.fx.effect
    {
        let plate = Rect::from_min_size(pos2(wave.right() - 112.0, wave.top() + 4.0), vec2(108.0, 18.0));
        painter.rect(plate, 3.0, look.panel, egui::Stroke::new(1.0, look.lit), egui::StrokeKind::Inside);
        fitted_centre(&painter, plate.center(), &effect.label(), egui::FontId::proportional(11.0), look.lit, plate.width() - 6.0);
    }
    response.on_hover_text(match row {
        Some(r) => r.name(),
        None => crate::i18n::tr("Empty").to_string(),
    });
}

/// Three small bars for a deck's equaliser (low, mid and high), as tall as the band is turned up.
fn eq_bars(painter: &Painter, at: Pos2, gains: [f32; 3], look: Look) {
    let plate = Rect::from_min_size(at, vec2(50.0, 38.0));
    painter.rect(plate, 3.0, look.panel, egui::Stroke::new(1.0, look.faint), egui::StrokeKind::Inside);
    for (k, (g, name)) in gains.iter().zip(["L", "M", "H"]).enumerate() {
        let x = plate.left() + 6.0 + k as f32 * 15.0;
        let slot = Rect::from_min_max(pos2(x, plate.top() + 4.0), pos2(x + 9.0, plate.bottom() - 12.0));
        painter.rect_filled(slot, 1.0, look.bg);
        let height = slot.height() * g.clamp(0.0, 1.0);
        painter.rect_filled(Rect::from_min_max(pos2(slot.left(), slot.bottom() - height), slot.right_bottom()), 1.0, if *g < 0.15 { look.dim } else { look.lit });
        painter.text(pos2(slot.center().x, plate.bottom() - 6.0), egui::Align2::CENTER_CENTER, name, egui::FontId::proportional(8.5), look.dim);
    }
}

/// Which beat of its bar a time is on, 0 to 3 (counted from the first beat of the grid when bars aren't known).
fn beat_in_bar(g: &crate::autodj_beats::Grid, at: f64) -> usize {
    let beat = g.beat_at(at).floor();
    let first = g.bars.iter().rev().find(|b| **b <= at + 1e-6).map_or(0.0, |b| g.beat_at(*b).round());
    (beat - first).rem_euclid(4.0) as usize
}

/// What right-clicking the tempo offers: half, double, a step either way, the first beat of a bar set to where the
/// deck is now, and back to what Auto DJ heard. Each goes in the track's by-hand part, which analysis never touches.
fn rhythm_menu(ui: &mut Ui, file: &str, grid: Option<&crate::autodj_beats::Grid>, position: f64, asks: &mut Vec<Ask>) {
    // What was chosen: a tempo and a downbeat to set (None leaves it, Some(None) puts it back).
    let mut chosen: Option<(Option<Option<f64>>, Option<Option<f64>>)> = None;
    if let Some(g) = grid {
        let bpm = g.bpm;
        for (label, to, hover) in [
            ("Half the tempo", bpm / 2.0, "Counts every second beat as one: for a track whose beat was found at double speed"),
            ("Double the tempo", bpm * 2.0, "Counts each beat as two: for a track whose beat was found at half speed"),
            ("Slower by 0.1", bpm - 0.1, "A little slower, for a tempo that is nearly right"),
            ("Faster by 0.1", bpm + 0.1, "A little faster, for a tempo that is nearly right"),
        ] {
            if ui.button(crate::i18n::tr(label)).on_hover_text(crate::i18n::tr(hover)).clicked() {
                chosen = Some((Some(Some(to)), None));
            }
        }
    }
    if ui.button(crate::i18n::tr("The first beat of a bar is here")).on_hover_text(crate::i18n::tr("Sets the first beat of a bar to the beat nearest to where this deck is now, and counts the bars from it")).clicked() {
        let near = grid.and_then(|g| g.beats.iter().copied().min_by(|a, b| (a - position).abs().total_cmp(&(b - position).abs()))).unwrap_or(position);
        chosen = Some((None, Some(Some(near))));
    }
    ui.separator();
    if ui.button(crate::i18n::tr("Back to what Auto DJ heard")).on_hover_text(crate::i18n::tr("Takes away what you set for this track's tempo and first beat")).clicked() {
        chosen = Some((Some(None), Some(None)));
    }
    if let Some((tempo, downbeat)) = chosen {
        asks.push(Ask::Rhythm(file.to_string(), tempo, downbeat));
        ui.close();
    }
}

/// The menu of a deck's key: the 24 keys to set it to by hand, and the way back to what was heard.
fn key_menu(ui: &mut Ui, file: &str, by_hand: bool, asks: &mut Vec<Ask>) {
    ui.label(crate::i18n::tr("This track is in the key of..."));
    let mut chosen = None;
    egui::Grid::new("autodj-key-grid").spacing(vec2(6.0, 2.0)).show(ui, |ui| {
        for number in 1..=12u8 {
            for minor in [true, false] {
                let key = crate::autodj_order::Camelot { number, minor };
                if ui.button(format!("{}  {}", key.name(), key.words())).clicked() {
                    chosen = Some(Some(key));
                }
            }
            ui.end_row();
        }
    });
    ui.separator();
    if ui.add_enabled(by_hand, egui::Button::new(crate::i18n::tr("Back to what Auto DJ heard"))).on_hover_text(crate::i18n::tr("Takes away the key you set for this track")).clicked() {
        chosen = Some(None);
    }
    if let Some(key) = chosen {
        asks.push(Ask::Key(file.to_string(), key));
        ui.close();
    }
}

/// The deck's waveform: the loudness of the track scrolling past a playhead, with the mix-in and mix-out points and
/// the stretch of a transition marked, and the beat grid (the first beat of each bar taller) where there is one.
fn waveform(painter: &Painter, rect: Rect, d: &autodj_tab::DeckModel, row: Option<&Row>, grid: Option<&crate::autodj_beats::Grid>, look: Look) {
    painter.rect_filled(rect, 3.0, look.bg);
    let painter = painter.with_clip_rect(rect);
    let head_x = rect.left() + rect.width() * BEHIND as f32;
    let per_second = f64::from(rect.width()) / WINDOW;
    let x_of = |t: f64| head_x + ((t - d.position) * per_second) as f32;
    let curve = row.and_then(|r| r.analysis.as_ref()).map(|a| &a.curve);
    let Some(curve) = curve.filter(|c| !c.values.is_empty() && c.step > 0.0) else {
        painter.line_segment([pos2(rect.left(), rect.center().y), pos2(rect.right(), rect.center().y)], egui::Stroke::new(1.0, look.faint));
        let words = if row.is_some() { crate::i18n::tr("not listened to yet") } else { "" };
        painter.text(rect.center() - vec2(0.0, 8.0), egui::Align2::CENTER_CENTER, words, egui::FontId::proportional(11.0), look.dim);
        return;
    };
    // A transition's stretch, shaded behind the sound.
    if let Some((from, to)) = d.mix_out {
        painter.rect_filled(Rect::from_min_max(pos2(x_of(from).max(rect.left()), rect.top()), pos2(x_of(to).max(rect.left()), rect.bottom())), 0.0, look.selected);
    }
    // The song's sections as faint bands behind the sound, and where its phrases begin.
    if let Some(a) = row.and_then(|r| r.analysis.as_deref()) {
        bands(&painter, rect, a, d.position, head_x, per_second, look, false);
    }
    // One bar for every two pixels, each the loudness at its time.
    let mid = rect.center().y;
    let half = rect.height() / 2.0 - 2.0;
    let mut x = rect.left();
    while x < rect.right() {
        let t = d.position + f64::from(x - head_x) / per_second;
        if t >= 0.0 {
            let i = (t / curve.step) as usize;
            if let Some(v) = curve.values.get(i) {
                let height = ((f64::from(*v) + 60.0) / 55.0).clamp(0.02, 1.0) as f32 * half;
                let heard = t <= d.position;
                painter.rect_filled(Rect::from_min_max(pos2(x, mid - height), pos2(x + 1.5, mid + height)), 0.0, if heard { look.dim } else { look.text });
            }
        }
        x += 2.0;
    }
    // The sections' names go over the sound, so that they can be read.
    if let Some(a) = row.and_then(|r| r.analysis.as_deref()) {
        bands(&painter, rect, a, d.position, head_x, per_second, look, true);
    }
    // The beats, as thin lines, and the first beat of each bar longer.
    if let Some(g) = grid {
        let (from, to) = (d.position - f64::from(head_x - rect.left()) / per_second, d.position + f64::from(rect.right() - head_x) / per_second);
        let first = g.beats.partition_point(|b| *b < from);
        for b in g.beats[first..].iter().take_while(|b| **b <= to) {
            let at = x_of(*b);
            let bar = g.bars.binary_search_by(|x| x.total_cmp(b)).is_ok();
            let reach = if bar { rect.height() } else { rect.height() * 0.3 };
            painter.line_segment([pos2(at, rect.bottom() - reach), pos2(at, rect.bottom())], egui::Stroke::new(if bar { 1.5 } else { 1.0 }, look.lit.gamma_multiply(if bar { 0.8 } else { 0.5 })));
        }
    }
    // The mix-in point where the sound starts, and the mix-out point where the transition begins.
    if let Some(t) = d.mix_in {
        let at = x_of(t);
        painter.line_segment([pos2(at, rect.top()), pos2(at, rect.bottom())], egui::Stroke::new(1.5, look.lit));
        let galley = painter.layout_no_wrap(crate::i18n::tr("IN").to_string(), egui::FontId::proportional(9.5), look.lit);
        painter.rect_filled(Rect::from_min_size(pos2(at + 2.0, rect.top() + 1.0), galley.size()).expand(1.0), 2.0, look.bg);
        painter.galley(pos2(at + 2.0, rect.top() + 1.0), galley, look.lit);
    }
    if let Some((from, _)) = d.mix_out {
        let at = x_of(from);
        painter.line_segment([pos2(at, rect.top()), pos2(at, rect.bottom())], egui::Stroke::new(1.5, look.warn));
        let galley = painter.layout_no_wrap(crate::i18n::tr("OUT").to_string(), egui::FontId::proportional(9.5), look.warn);
        let place = pos2(at - 2.0 - galley.size().x, rect.top() + 1.0);
        painter.rect_filled(Rect::from_min_size(place, galley.size()).expand(1.0), 2.0, look.bg);
        painter.galley(place, galley, look.warn);
    }
    painter.line_segment([pos2(head_x, rect.top()), pos2(head_x, rect.bottom())], egui::Stroke::new(1.5, look.current));
}

/// The sections of a track (intro, build, drop, breakdown, outro) as faint coloured bands over the waveform, each named
/// where there is room, and a dotted line where each phrase begins. Drawn lightly, so the sound still reads.
#[allow(clippy::too_many_arguments)]
fn bands(painter: &Painter, rect: Rect, a: &crate::autodj_store::Analysis, position: f64, head_x: f32, per_second: f64, look: Look, names: bool) {
    use crate::autodj_phrase::Section;
    let x_of = |t: f64| head_x + ((t - position) * per_second) as f32;
    let marks = &a.later.sections.marks;
    for (i, m) in marks.iter().enumerate() {
        let Some(section) = Section::from_word(&m.what) else { continue };
        let end = marks.get(i + 1).map_or(a.silence.length.max(m.at), |n| n.at);
        let (from, to) = (x_of(m.at).max(rect.left()), x_of(end).min(rect.right()));
        if to <= from || m.confidence < 25 {
            continue;
        }
        let colour = match section {
            Section::Drop => look.lit,
            Section::Build => look.warn,
            Section::Breakdown => look.current,
            Section::Intro | Section::Outro => look.dim,
            Section::Verse => look.faint,
        };
        if names {
            if to - from > 46.0 && section != Section::Verse {
                painter.text(pos2(from + 3.0, rect.bottom() - 2.0), egui::Align2::LEFT_BOTTOM, section.label(), egui::FontId::proportional(9.0), colour);
            }
        } else {
            let fill = if section == Section::Verse { 0.06 } else { 0.16 };
            painter.rect_filled(Rect::from_min_max(pos2(from, rect.top()), pos2(to, rect.bottom())), 0.0, colour.gamma_multiply(fill));
        }
    }
    if names {
        return;
    }
    for p in crate::autodj_phrase::phrases_of(a) {
        let at = x_of(p.at);
        if at < rect.left() || at > rect.right() {
            continue;
        }
        let strength = if p.confidence >= crate::autodj_phrase::SURE { 0.55 } else { 0.25 };
        let mut y = rect.top();
        while y < rect.bottom() {
            painter.line_segment([pos2(at, y), pos2(at, (y + 3.0).min(rect.bottom()))], egui::Stroke::new(1.0, look.text.gamma_multiply(strength)));
            y += 6.0;
        }
    }
}

/// Between the decks: the crossfader, the mode dial, the next transition with its countdown, and Preview.
fn centre(ui: &mut Ui, model: &Model, size: egui::Vec2, look: Look, asks: &mut Vec<Ask>) {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter_at(rect);
    let cx = rect.center().x;
    // The crossfader: a rail with its cap, which Auto DJ moves.
    let rail = Rect::from_center_size(pos2(cx, rect.top() + 22.0), vec2(150.0, 6.0));
    painter.rect_filled(rail, 3.0, look.bg);
    painter.rect_stroke(rail, 3.0, egui::Stroke::new(1.0, look.faint), egui::StrokeKind::Inside);
    for k in 0..=8 {
        let x = rail.left() + rail.width() * k as f32 / 8.0;
        painter.line_segment([pos2(x, rail.bottom() + 3.0), pos2(x, rail.bottom() + if k % 4 == 0 { 8.0 } else { 6.0 })], egui::Stroke::new(1.0, look.faint));
    }
    painter.text(pos2(rail.left() - 12.0, rail.center().y), egui::Align2::CENTER_CENTER, "A", egui::FontId::proportional(14.0), look.text);
    painter.text(pos2(rail.right() + 12.0, rail.center().y), egui::Align2::CENTER_CENTER, "B", egui::FontId::proportional(14.0), look.text);
    let cap = Rect::from_center_size(pos2(rail.left() + rail.width() * model.crossfader.clamp(0.0, 1.0), rail.center().y), vec2(14.0, 24.0));
    painter.rect(cap, 3.0, look.current, egui::Stroke::new(1.0, look.bg), egui::StrokeKind::Inside);
    painter.line_segment([pos2(cap.center().x, cap.top() + 4.0), pos2(cap.center().x, cap.bottom() - 4.0)], egui::Stroke::new(1.5, look.bg));
    ui.interact(rail.expand2(vec2(20.0, 14.0)), egui::Id::unique("autodj-crossfader"), Sense::hover()).on_hover_text(crate::i18n::tr("The crossfader: Auto DJ moves it by itself through each transition"));
    // The mode dial.
    let dial = pos2(cx, rect.top() + 94.0);
    mode_dial(ui, &painter, dial, 30.0, model.choice.mode, look, asks);
    // The next transition and the countdown to it.
    let info_y = rect.top() + 150.0;
    match (&model.going_plan, &model.next) {
        (Some(plan), _) => {
            // Going on now: what it is, and how long is left of it.
            painter.text(pos2(cx, info_y), egui::Align2::CENTER_TOP, crate::i18n::tr("MIXING"), egui::FontId::proportional(10.0), look.lit);
            fitted_centre(&painter, pos2(cx, info_y + 13.0), &autodj_tab::describe(plan), egui::FontId::proportional(12.5), look.text, rect.width() - 8.0);
            let text = autodj_tab::countdown(autodj_tab::overlap_seconds(plan) * f64::from(1.0 - model.going.unwrap_or(0.0)));
            let w = seven_segment_width(18.0, &text);
            seven_segment(&painter, pos2(cx - w / 2.0, info_y + 32.0), 18.0, &text, look.lit, look.faint);
        }
        (None, Some(next)) if model.choice.mode != Mode::Off => {
            let hand = model.links.get(next.from).is_some_and(|l| l.hand.is_some());
            let mut line = autodj_tab::describe(&next.plan);
            if hand {
                line = crate::i18n::tf!("{line} (set by hand)");
            }
            painter.text(pos2(cx, info_y), egui::Align2::CENTER_TOP, crate::i18n::tr("NEXT"), egui::FontId::proportional(10.0), look.dim);
            fitted_centre(&painter, pos2(cx, info_y + 13.0), &line, egui::FontId::proportional(12.5), look.text, rect.width() - 8.0);
            let text = autodj_tab::countdown(next.seconds);
            let w = seven_segment_width(18.0, &text);
            seven_segment(&painter, pos2(cx - w / 2.0, info_y + 32.0), 18.0, &text, look.lit, look.faint);
        }
        (None, _) => {
            let words = if model.choice.mode == Mode::Off { crate::i18n::tr("Auto DJ is off") } else { crate::i18n::tr("No transition to come") };
            painter.text(pos2(cx, info_y + 14.0), egui::Align2::CENTER_TOP, words, egui::FontId::proportional(12.5), look.dim);
        }
    }
    // Preview: a few seconds before the next transition.
    let button = Rect::from_center_size(pos2(cx - 40.0, rect.bottom() - 48.0), vec2(96.0, 22.0));
    let usable = model.next.is_some() && model.going_plan.is_none() && model.choice.mode != Mode::Off;
    let response = ui.interact(button, egui::Id::unique("autodj-preview"), if usable { Sense::click() } else { Sense::hover() });
    let fill = if !usable { look.faint } else if response.hovered() { look.selected } else { look.panel };
    painter.rect(button, 4.0, fill, egui::Stroke::new(1.0, if usable { look.current } else { look.faint }), egui::StrokeKind::Inside);
    painter.text(button.center(), egui::Align2::CENTER_CENTER, crate::i18n::tr("Preview"), egui::FontId::proportional(13.0), if usable { look.text } else { look.dim });
    let response = response.on_hover_text(crate::i18n::tr("Jump to a few seconds before the next transition, to hear it"));
    if usable && response.clicked() {
        asks.push(Ask::Preview);
    }
    ends(ui, &painter, Rect::from_center_size(pos2(cx + 62.0, rect.bottom() - 48.0), vec2(76.0, 22.0)), model, look, asks);
    transport(ui, &painter, pos2(cx, rect.bottom() - 17.0), model, look, asks);
}

/// How the list ends: Play once (the last track plays out, then silence) or Loop (the list starts again), which is
/// LimAmp's Repeat. A click turns it over.
fn ends(ui: &mut Ui, painter: &Painter, button: Rect, model: &Model, look: Look, asks: &mut Vec<Ask>) {
    use super::limamp_host::Act;
    let response = ui.interact(button, egui::Id::unique("autodj-ends"), Sense::click());
    let fill = if response.hovered() { look.selected } else { look.panel };
    painter.rect(button, 4.0, fill, egui::Stroke::new(1.0, if model.looping { look.lit } else { look.current }), egui::StrokeKind::Inside);
    let (word, ink) = if model.looping { (crate::i18n::tr("Loop"), look.lit) } else if model.repeat_one { (crate::i18n::tr("Repeat one"), look.lit) } else { (crate::i18n::tr("Play once"), look.text) };
    fitted_centre(painter, button.center() - vec2(0.0, 7.0), word, egui::FontId::proportional(12.5), ink, button.width() - 6.0);
    let about = if model.looping {
        crate::i18n::tr("Loop: after the last track the list starts again, mixed in as any other. Click to play the list once instead")
    } else if model.repeat_one {
        crate::i18n::tr("LimAmp repeats the track playing. Click to play the list once")
    } else {
        crate::i18n::tr("Play once: the last track plays out to its end, then silence. Click to loop the list instead")
    };
    if response.on_hover_text(about).clicked() {
        asks.push(Ask::Transport(if model.looping || model.repeat_one { Act::PlayOnce } else { Act::LoopList }));
    }
}

/// Previous, Play, Pause and Next, as LimAmp's own buttons do them. With Auto DJ on, a pause fades out and play fades in.
fn transport(ui: &mut Ui, painter: &Painter, centre: Pos2, model: &Model, look: Look, asks: &mut Vec<Ask>) {
    use super::limamp_host::Act;
    let on = model.choice.mode != Mode::Off;
    let buttons = [
        (Act::Previous, crate::i18n::tr("Previous"), crate::i18n::tr("Back to the start of this song, or to the one before it")),
        (Act::Play, crate::i18n::tr("Play"), if on { crate::i18n::tr("Play: after a pause the sound fades in from where it stopped") } else { crate::i18n::tr("Play: after a pause the sound carries on from where it stopped") }),
        (Act::Pause, crate::i18n::tr("Pause"), if on { crate::i18n::tr("Pause: the sound fades out and then stops. Press it again to stop at once, or Play to fade back in") } else { crate::i18n::tr("Pause, or carry on if it's paused") }),
        (Act::Next, crate::i18n::tr("Next"), crate::i18n::tr("On to the next song, mixed in as it would be")),
    ];
    for (k, (act, _name, about)) in buttons.into_iter().enumerate() {
        let r = Rect::from_center_size(centre + vec2((k as f32 - 1.5) * 46.0, 0.0), vec2(40.0, 24.0));
        // (Play does nothing while the music plays: it would start the song again.)
        let usable = act != Act::Play || !model.playing;
        let response = ui.interact(r, egui::Id::unique(("autodj-transport", k)), if usable { Sense::click() } else { Sense::hover() });
        let lit = (act == Act::Play && model.playing) || (act == Act::Pause && model.paused);
        let fill = if lit || (response.hovered() && usable) { look.selected } else { look.panel };
        painter.rect(r, 4.0, fill, egui::Stroke::new(1.0, if lit { look.lit } else if usable { look.current } else { look.faint }), egui::StrokeKind::Inside);
        let ink = if lit { look.lit } else if usable { look.text } else { look.dim };
        let c = r.center();
        let triangle = |at: Pos2, right: bool| {
            let s = if right { 1.0 } else { -1.0 };
            painter.add(egui::Shape::convex_polygon(vec![at + vec2(-4.0 * s, -6.0), at + vec2(-4.0 * s, 6.0), at + vec2(5.0 * s, 0.0)], ink, egui::Stroke::NONE));
        };
        match act {
            Act::Previous => {
                painter.rect_filled(Rect::from_center_size(c + vec2(-6.0, 0.0), vec2(2.0, 12.0)), 0.0, ink);
                triangle(c + vec2(2.0, 0.0), false);
            }
            Act::Play => triangle(c, true),
            Act::Pause => {
                painter.rect_filled(Rect::from_center_size(c + vec2(-3.5, 0.0), vec2(3.5, 12.0)), 0.0, ink);
                painter.rect_filled(Rect::from_center_size(c + vec2(3.5, 0.0), vec2(3.5, 12.0)), 0.0, ink);
            }
            _ => {
                triangle(c + vec2(-2.0, 0.0), true);
                painter.rect_filled(Rect::from_center_size(c + vec2(6.0, 0.0), vec2(2.0, 12.0)), 0.0, ink);
            }
        }
        let response = response.on_hover_text(about);
        if usable && response.clicked() {
            asks.push(Ask::Transport(act));
        }
    }
}

/// The mode dial: seven stops round a knob (a stop for a mode not built yet is shown greyed).
fn mode_dial(ui: &mut Ui, painter: &Painter, centre: Pos2, radius: f32, mode: Mode, look: Look, asks: &mut Vec<Ask>) {
    let stops = autodj_tab::dial_stops();
    painter.circle(centre, radius, look.bg, egui::Stroke::new(1.5, look.faint));
    let chosen = autodj_tab::stop_of(mode);
    let around = |angle: f32, r: f32| centre + vec2(angle.sin(), -angle.cos()) * r;
    for (i, (name, built)) in stops.iter().enumerate() {
        let angle = autodj_tab::dial_angle(i);
        let on = i == chosen;
        let colour = if built.is_none() { look.faint } else if on { look.current } else { look.text };
        painter.line_segment([around(angle, radius + 2.0), around(angle, radius + 7.0)], egui::Stroke::new(if on { 2.5 } else { 1.5 }, colour));
        // The name outside the stop; those at the sides are set to the side of it.
        let out = around(angle, radius + 12.0);
        let align = if angle.sin() > 0.3 { egui::Align2::LEFT_CENTER } else if angle.sin() < -0.3 { egui::Align2::RIGHT_CENTER } else if angle.cos() > 0.0 { egui::Align2::CENTER_BOTTOM } else { egui::Align2::CENTER_TOP };
        let galley = painter.layout_no_wrap((*name).to_string(), egui::FontId::proportional(11.0), colour);
        let place = align.align_size_within_rect(galley.size(), Rect::from_min_size(out, egui::Vec2::ZERO)).min;
        let label_rect = Rect::from_min_size(place, galley.size());
        painter.galley(place, galley, colour);
        let hit = label_rect.union(Rect::from_center_size(around(angle, radius), vec2(14.0, 14.0))).expand(3.0);
        let response = ui.interact(hit, egui::Id::unique(("autodj-stop", i)), if built.is_some() { Sense::click() } else { Sense::hover() });
        match built {
            Some(m) => {
                let response = response.on_hover_text(m.about());
                if response.clicked() && *m != mode {
                    asks.push(Ask::Mode(*m));
                }
            }
            None => {
                response.on_hover_text(autodj_tab::later_words(name));
            }
        }
    }
    // The knob and its pointer.
    let angle = autodj_tab::dial_angle(chosen);
    painter.circle(centre, radius * 0.62, look.panel, egui::Stroke::new(1.0, look.dim));
    painter.line_segment([around(angle, radius * 0.15), around(angle, radius * 0.62)], egui::Stroke::new(2.5, look.current));
    painter.circle_filled(around(angle, radius * 0.62), 2.5, look.current);
}

/// The mix: the playlist as a vertical list, a song to a line, with each transition on a line between two of them.
fn mix(ui: &mut Ui, tab: &mut AutoDjTab, model: &Model, look: Look, wide: bool, used: f32, asks: &mut Vec<Ask>) {
    ui.horizontal_wrapped(|ui| {
        ui.label(egui::RichText::new(crate::i18n::tr("The mix")).strong().color(look.text));
        ui.add_space(12.0);
        if ui.button(crate::i18n::tr("Export the mix\u{2026}")).on_hover_text(crate::i18n::tr("The playlist mixed as Auto DJ plays it, saved as one WAV, FLAC or MP3 file")).clicked() {
            asks.push(Ask::Export);
        }
        if ui.add_enabled(!model.rows.is_empty(), egui::Button::new(crate::i18n::tr("Save the DJ set\u{2026}"))).on_hover_text(crate::i18n::tr("The playlist saved as an ordinary M3U8 file any player can play, with what Auto DJ was told about it (start, end, kept places, groups, shape) and what you set by hand for each track")).clicked() {
            asks.push(Ask::SaveSet);
        }
        if ui.button(crate::i18n::tr("Open a DJ set\u{2026}")).on_hover_text(crate::i18n::tr("A saved DJ set becomes a playlist of its own, with its Auto DJ choice and rules and the settings you made by hand for its tracks")).clicked() {
            asks.push(Ask::OpenSet);
        }
        if ui.add_enabled(model.rows.len() > 1, egui::Button::new(crate::i18n::tr("Suggest an order\u{2026}"))).on_hover_text(crate::i18n::tr("A new order by tempo, key and loudness, shown beside the old one to accept or not")).clicked() {
            asks.push(Ask::Suggest);
        }
        if model.swap.is_some() {
            ui.add_space(8.0);
            super::autodj_swap_host::legend(ui);
        }
        if tab.can_undo && ui.button(crate::i18n::tr("Undo the new order")).on_hover_text(crate::i18n::tr("Put the playlist back in the order it had before the suggested one was accepted")).clicked() {
            asks.push(Ask::UndoOrder);
        }
    });
    // What the list comes to in the mode chosen (it changes at once with the dial), and the last thing said about it.
    ui.label(egui::RichText::new(&model.summary).color(look.dim));
    if !model.note.is_empty() {
        ui.label(egui::RichText::new(&model.note).color(look.warn));
    }
    if model.rows.is_empty() {
        ui.label(egui::RichText::new(crate::i18n::tr("LimAmp's playlist is empty. Drop music here to add it.")).color(look.dim));
        return;
    }
    ui.add_space(4.0);
    list::show(ui, tab, model, look, wide, used, asks);
}

/// What the person has tied a track down with, as a mark on it (start, end, kept place, group), or nothing.
fn end_mark(model: &Model, i: usize) -> String {
    let Some(row) = model.rows.get(i) else { return String::new() };
    let mut mark = crate::autodj_swap::place_mark(&model.ends, &model.wishes, &row.file);
    if let Some(r) = model.requests.iter().find(|r| r.file == row.file) {
        if !mark.is_empty() {
            mark.push_str(", ");
        }
        mark.push_str(if r.started { crate::i18n::tr("replay") } else { crate::i18n::tr("requested") }.as_ref());
    }
    mark
}

/// A tint's colour made see-through, so the writing on it reads.
fn tinted(c: Color32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 110)
}

/// What a track's block or row answers to: hovering (the words of a swap, or how to play it), the right click menu
/// (start and end of the mix, suggest a swap) and a click on a tinted track, which makes the swap.
fn track_response(ui: &mut Ui, response: egui::Response, model: &Model, i: usize, row: &Row, tint: Option<&crate::autodj_swap::Tint>, asks: &mut Vec<Ask>) -> egui::Response {
    let response = match &model.swap {
        Some(s) => {
            if response.hovered() {
                asks.push(Ask::Touch);
            }
            if response.clicked() && let Some((a, b)) = s.click(i) {
                asks.push(Ask::Want(if s.mode == crate::autodj_swap::Mode::Move { super::autodj_swap_host::Want::MoveTo(a, b) } else { super::autodj_swap_host::Want::SwapWith(a, b) }));
            }
            response.on_hover_text(s.words(i))
        }
        None => response.on_hover_text(crate::i18n::tr("Double-click to play it")),
    };
    let chosen = model.swap.as_ref().map(|s| &model.rows[s.chosen.min(model.rows.len() - 1)]);
    let chosen_name = chosen.map(Row::name);
    let mut wants = Vec::new();
    crate::fit::context_menu(&response, |ui| {
        let mode = model.swap.as_ref().map(|s| s.mode).unwrap_or_default();
        let info = super::autodj_swap_host::MenuInfo { ends: &model.ends, wishes: &model.wishes, together: None, swapping: chosen.map(|c| c.file.as_str()).zip(chosen_name.as_deref()).map(|(f, n)| (f, n, mode)), tint };
        super::autodj_swap_host::menu_items(ui, &row.file, &info, &mut wants);
        replay_items(ui, model, i, row, asks);
    });
    asks.extend(wants.into_iter().map(Ask::Want));
    let _ = ui;
    response
}

/// A track that has played can be asked for again (or the request taken back), for this run only.
fn replay_items(ui: &mut Ui, model: &Model, i: usize, row: &Row, asks: &mut Vec<Ask>) {
    if model.requests.iter().any(|r| r.file == row.file && !r.started) {
        ui.separator();
        if ui.button(crate::i18n::tr("Cancel replay request")).on_hover_text(crate::i18n::tr("It won't play again after all")).clicked() {
            asks.push(Ask::ReplayCancel(row.file.clone()));
            ui.close();
        }
        return;
    }
    if !model.current.is_some_and(|c| i < c) {
        return;
    }
    ui.separator();
    let usable = !model.shuffle;
    let about = if usable {
        crate::i18n::tr("Play it again later in the mix, where it fits best with the tracks still to come (never last). For now only: it isn't kept with the playlist")
    } else {
        crate::i18n::tr("Turn shuffle off first: with it on there's no order to fit the track into")
    };
    if ui.add_enabled(usable, egui::Button::new(crate::i18n::tr("Replay request"))).on_hover_text(about).on_disabled_hover_text(about).clicked() {
        asks.push(Ask::Replay(row.file.clone()));
        ui.close();
    }
}

/// What a click on a transition opens: its type, length and start, and a way back to automatic.
fn transition_editor(ui: &mut Ui, model: &Model, i: usize, asks: &mut Vec<Ask>) {
    let (Some(link), Some(from), Some(to)) = (model.links.get(i), model.rows.get(i), model.rows.get(i + 1)) else { return };
    ui.set_min_width(260.0);
    ui.label(egui::RichText::new(crate::i18n::tf!("{from} into {to}", from = from.title, to = to.title)).strong());
    if !link.analysed {
        ui.label(egui::RichText::new(crate::i18n::tr("Auto DJ hasn't listened to the first of these yet, so there's nothing to change. It listens as the list plays.")).weak());
        return;
    }
    if let Some(plan) = link.plan.filter(|_| link.rateable) {
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tr("Your rating"));
            let (rect, _) = ui.allocate_exact_size(vec2(STARS_W, 18.0), Sense::hover());
            if let Some(stars) = star_picker(ui, rect, egui::Id::unique(("autodj-rate-menu", i)), link.rating, LookStars::menu(ui)) {
                asks.push(Ask::Rate(from.file.clone(), to.file.clone(), plan, stars));
            }
        });
        ui.label(egui::RichText::new(crate::i18n::tr("Kept with the two songs, so later orders and transitions remember how this one went.")).weak().small());
        ui.separator();
    }
    if let Some(why) = link.plan.as_ref().and_then(autodj_tab::why_text).filter(|_| link.hand.is_none()) {
        ui.label(egui::RichText::new(why).weak());
        ui.separator();
    }
    if link.rateable && link.plan.is_some_and(|p| p.beat.is_some()) {
        ui.label(crate::i18n::tr("Matching the speed")).on_hover_text(crate::i18n::tr("How the second song is sped up or slowed down to match the first one's beat. Each join has its own, used from the next time it plays"));
        ui.horizontal(|ui| {
            for way in Way::ALL {
                if ui.radio(link.way == way, way.label()).on_hover_text(way.about()).clicked() && link.way != way {
                    asks.push(Ask::Way(from.file.clone(), to.file.clone(), way));
                }
            }
        });
        ui.separator();
    }
    let hand = autodj_tab::hand_of(link);
    let by_hand = link.hand.is_some();
    let file = from.file.clone();
    let mut ask = |hand: Option<Hand>| asks.push(Ask::Hand(file.clone(), hand));
    if ui.radio(!by_hand, crate::i18n::tr("Automatic")).on_hover_text(crate::i18n::tr("Auto DJ chooses how this one goes, from what it has heard of both tracks")).clicked() && by_hand {
        ask(None);
        ui.close();
    }
    for kind in [Kind::Crossfade, Kind::Overlap, Kind::Gapless] {
        let about = match kind {
            Kind::Crossfade => crate::i18n::tr("Both tracks fade against each other at equal power"),
            Kind::Overlap => crate::i18n::tr("The next starts as this one dies away, and this one is left as it is"),
            Kind::Gapless => crate::i18n::tr("The next starts the moment this one ends"),
        };
        if ui.radio(by_hand && hand.kind == kind, kind.label()).on_hover_text(about).clicked() && !(by_hand && hand.kind == kind) {
            ask(Some(autodj_tab::with_kind(hand, kind)));
        }
    }
    ui.separator();
    // (An overlap placed by hand runs to the end of the sound, so it has no length of its own to set.)
    if hand.kind != Kind::Gapless && !(hand.kind == Kind::Overlap && hand.at.is_some()) {
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tr("Length"));
            if ui.small_button("\u{2212}").on_hover_text(crate::i18n::tr("Half a second shorter")).clicked() {
                ask(Some(autodj_tab::with_length(hand, -1)));
            }
            ui.label(egui::RichText::new(format!("{:.1} s", hand.length)).monospace());
            if ui.small_button("+").on_hover_text(crate::i18n::tr("Half a second longer")).clicked() {
                ask(Some(autodj_tab::with_length(hand, 1)));
            }
        });
    }
    let own_start = link.plan.map_or(0.0, |p| p.mix_at);
    ui.horizontal(|ui| {
        ui.label(crate::i18n::tr("Starts at"));
        let placed = hand.at.is_some();
        if ui.checkbox(&mut placed.clone(), crate::i18n::tr("Placed by me")).on_hover_text(crate::i18n::tr("Otherwise Auto DJ places it, at the end of the sound")).clicked() {
            ask(Some(Hand { at: if placed { None } else { Some(own_start) }, ..hand }));
        }
    });
    if let Some(at) = hand.at {
        let longest = from.length().unwrap_or(f64::MAX);
        ui.horizontal(|ui| {
            if ui.small_button("\u{2212}").on_hover_text(crate::i18n::tr("A second earlier")).clicked() {
                ask(Some(autodj_tab::with_start(hand, own_start, -1, longest)));
            }
            ui.label(egui::RichText::new(crate::i18n::tf!("{when} into the first", when = crate::limamp::clock(at))).monospace());
            if ui.small_button("+").on_hover_text(crate::i18n::tr("A second later")).clicked() {
                ask(Some(autodj_tab::with_start(hand, own_start, 1, longest)));
            }
        });
    }
    ui.separator();
    ui.add_enabled_ui(by_hand, |ui| {
        if ui.button(crate::i18n::tr("Set back to automatic")).clicked() {
            ask(None);
            ui.close();
        }
    });
}

// ---------------------------------------------------------------------------------------------------------------
// Small drawing helpers

/// How wide the five stars of a rating are.
pub(super) const STARS_W: f32 = 84.0;

/// The colours of a row of stars: lit, unlit, and the outline.
#[derive(Clone, Copy)]
pub(super) struct LookStars {
    pub on: Color32,
    pub off: Color32,
    pub edge: Color32,
}

impl LookStars {
    fn of(look: Look) -> LookStars {
        LookStars { on: look.lit, off: Color32::TRANSPARENT, edge: look.dim }
    }

    /// In a menu, in the window theme's own colours.
    fn menu(ui: &Ui) -> LookStars {
        let v = ui.visuals();
        LookStars { on: Color32::from_rgb(0xF2, 0xB7, 0x05), off: Color32::TRANSPARENT, edge: v.weak_text_color() }
    }
}

/// A five-pointed star's ten corners, outer and inner in turn, the first pointing up.
fn star_corners(centre: Pos2, outer: f32) -> [Pos2; 10] {
    let inner = outer * 0.42;
    std::array::from_fn(|k| {
        let r = if k % 2 == 0 { outer } else { inner };
        let angle = -std::f32::consts::FRAC_PI_2 + k as f32 * std::f32::consts::PI / 5.0;
        pos2(centre.x + r * angle.cos(), centre.y + r * angle.sin())
    })
}

/// One star, filled with `fill` and outlined. (A star isn't convex, so it's filled as its inner pentagon and five
/// points.)
fn star(painter: &Painter, centre: Pos2, outer: f32, fill: Color32, edge: Color32) {
    let c = star_corners(centre, outer);
    if fill.a() > 0 {
        let inner: Vec<Pos2> = (0..5).map(|k| c[2 * k + 1]).collect();
        painter.add(egui::Shape::convex_polygon(inner, fill, egui::Stroke::NONE));
        for k in 0..5 {
            painter.add(egui::Shape::convex_polygon(vec![c[(2 * k + 9) % 10], c[2 * k], c[2 * k + 1]], fill, egui::Stroke::NONE));
        }
    }
    painter.add(egui::Shape::closed_line(c.to_vec(), egui::Stroke::new(1.0, edge)));
}

/// Five stars across `rect`, the first `lit` filled.
pub(super) fn stars(painter: &Painter, rect: Rect, lit: u8, colours: LookStars) {
    let step = rect.width() / 5.0;
    let outer = (step * 0.45).min(rect.height() * 0.5);
    for k in 0..5u8 {
        let centre = pos2(rect.left() + step * (f32::from(k) + 0.5), rect.center().y);
        star(painter, centre, outer, if k < lit { colours.on } else { colours.off }, if k < lit { colours.on } else { colours.edge });
    }
}

/// Five stars the person can click: the pointer lights the stars up to where it is, and a click gives that many
/// (Some(Some(n))), or takes the rating away when it's the one already given (Some(None)).
pub(super) fn star_picker(ui: &mut Ui, rect: Rect, id: egui::Id, rating: Option<u8>, colours: LookStars) -> Option<Option<u8>> {
    let response = ui.interact(rect, id, Sense::click());
    let over = response.hover_pos().map(|p| (((p.x - rect.left()) / (rect.width() / 5.0)).floor() as i32 + 1).clamp(1, 5) as u8);
    stars(&ui.painter_at(rect.expand(2.0)), rect, over.or(rating).unwrap_or(0), colours);
    let about = match rating {
        Some(n) => crate::i18n::tf!("You rated this transition {n} out of 5. Click a star to change it, or the same one again to take the rating away"),
        None => crate::i18n::tr("Rate this transition from 1 to 5 stars: Auto DJ remembers it for these two songs, keeps transitions you liked and finds another way for ones you didn't, and Suggest an order puts the pairs you liked together").to_string(),
    };
    let response = response.on_hover_text(about);
    let clicked = over.filter(|_| response.clicked())?;
    Some(if rating == Some(clicked) { None } else { Some(clicked) })
}

/// Text in one line from `at` (its left, vertically centred), cut short with an ellipsis if it's wider than `most`.
fn fitted(painter: &Painter, at: Pos2, text: &str, font: egui::FontId, colour: Color32, most: f32) {
    let mut shown = text.to_string();
    loop {
        let galley = painter.layout_no_wrap(shown.clone(), font.clone(), colour);
        if galley.size().x <= most || shown.chars().count() <= 1 {
            painter.galley(pos2(at.x, at.y - galley.size().y / 2.0), galley, colour);
            return;
        }
        let mut chars: Vec<char> = shown.trim_end_matches('\u{2026}').chars().collect();
        chars.pop();
        shown = chars.into_iter().collect::<String>() + "\u{2026}";
    }
}

/// As `fitted`, centred on `at.x`.
fn fitted_centre(painter: &Painter, at: Pos2, text: &str, font: egui::FontId, colour: Color32, most: f32) {
    let mut shown = text.to_string();
    loop {
        let galley = painter.layout_no_wrap(shown.clone(), font.clone(), colour);
        if galley.size().x <= most || shown.chars().count() <= 1 {
            painter.galley(pos2(at.x - galley.size().x / 2.0, at.y), galley, colour);
            return;
        }
        let mut chars: Vec<char> = shown.trim_end_matches('\u{2026}').chars().collect();
        chars.pop();
        shown = chars.into_iter().collect::<String>() + "\u{2026}";
    }
}

/// Which of a seven-segment digit's bars are lit: a, b, c, d, e, f, g as bits 0 to 6.
fn segments_of(c: char) -> u8 {
    match c {
        '0' => 0b011_1111,
        '1' => 0b000_0110,
        '2' => 0b101_1011,
        '3' => 0b100_1111,
        '4' => 0b110_0110,
        '5' => 0b110_1101,
        '6' => 0b111_1101,
        '7' => 0b000_0111,
        '8' => 0b111_1111,
        '9' => 0b110_1111,
        '-' => 0b100_0000,
        'A' => 0b111_0111,
        'B' => 0b111_1100,
        _ => 0,
    }
}

fn seven_segment_width(height: f32, text: &str) -> f32 {
    let w = height * 0.55;
    text.chars().map(|c| if c == ':' || c == '.' { height * 0.3 } else { w + height * 0.2 }).sum::<f32>() - height * 0.2
}

/// Text in seven-segment digits from `at` (its top left), the bars not lit shown faintly behind: the digits 0 to 9,
/// the minus sign and the colon. The width it took.
fn seven_segment(painter: &Painter, at: Pos2, height: f32, text: &str, on: Color32, off: Color32) -> f32 {
    let (w, t) = (height * 0.55, (height * 0.12).max(1.5));
    let mut x = at.x;
    for c in text.chars() {
        if c == '.' {
            painter.rect_filled(Rect::from_min_size(pos2(x, at.y + height - t * 1.4), vec2(t * 1.4, t * 1.4)), 0.0, on);
            x += height * 0.3;
            continue;
        }
        if c == ':' {
            for y in [0.3, 0.7] {
                painter.rect_filled(Rect::from_center_size(pos2(x + height * 0.1, at.y + height * y), vec2(t, t)), 0.0, on);
            }
            x += height * 0.3;
            continue;
        }
        let lit = segments_of(c);
        let half = (height - t) / 2.0;
        // a, b, c, d, e, f, g
        let bars = [
            Rect::from_min_size(pos2(x + t * 0.5, at.y), vec2(w - t, t)),
            Rect::from_min_size(pos2(x + w - t, at.y + t * 0.5), vec2(t, half)),
            Rect::from_min_size(pos2(x + w - t, at.y + half + t * 0.5), vec2(t, half)),
            Rect::from_min_size(pos2(x + t * 0.5, at.y + height - t), vec2(w - t, t)),
            Rect::from_min_size(pos2(x, at.y + half + t * 0.5), vec2(t, half)),
            Rect::from_min_size(pos2(x, at.y + t * 0.5), vec2(t, half)),
            Rect::from_min_size(pos2(x + t * 0.5, at.y + half), vec2(w - t, t)),
        ];
        for (bit, bar) in bars.into_iter().enumerate() {
            painter.rect_filled(bar, 0.0, if lit & (1 << bit) != 0 { on } else { off });
        }
        x += w + height * 0.2;
    }
    x - at.x - height * 0.2
}

#[cfg(test)]
#[path = "autodj_tab_host_tests.rs"]
mod tests;

impl Limoniter {
    /// For a picture: a swap suggested for the second track of the tab's made-up mix, with a start, an end and a kept place.
    fn autodj_demo_swap(&mut self, model: &mut Model) {
        let files: Vec<String> = model.rows.iter().map(|r| r.file.clone()).collect();
        let n = files.len();
        let traits: Vec<crate::autodj_order::Traits> = (0..n).map(|i| crate::autodj_order::Traits { tempo: Some(if i == 3 { 172.0 } else { 120.0 + 2.0 * i as f64 }), key: crate::autodj_order::Camelot::parse(["8A", "9A", "8A", "3B", "9A"][i % 5]), energy: Some(if i == 3 { -7.0 } else { -13.0 }) }).collect();
        let scores = std::sync::Arc::new(crate::autodj_pairs::Scores::from_traits(&files, &traits));
        model.ends = crate::autodj_pairs::Ends { start: Some(files[0].clone()), end: Some(files[n - 1].clone()) };
        model.wishes = crate::autodj_rules::Wishes { pins: vec![(files[2].clone(), 2)], ..Default::default() };
        let rules = crate::autodj_rules::Rules { ends: model.ends.clone(), wishes: model.wishes.clone(), frozen: 0 };
        let tints = crate::autodj_swap::tints(&scores, &files, 1, &rules);
        model.swap = Some(std::sync::Arc::new(crate::autodj_swap::SwapShow { order: files, chosen: 1, tints, scores, mode: crate::autodj_swap::Mode::Swap }));
    }
}
