//! The window's side of choosing the tracks a mix starts and ends with, and of "Suggest a swap": what a right click on a
//! track in the playlist, the Auto DJ tab's mix row or the Suggest an order box can ask for, and the state of a swap
//! being suggested. The scoring is in `autodj_pairs` and `autodj_swap`.

use super::Limoniter;
use crate::theme_audio::lock;
use crate::autodj_order::Traits;
use crate::autodj_pairs::{Ends, Scores};
use crate::autodj_rules::{Rules, Shape, Wishes};
use crate::autodj_swap::{self as swap, Mode, SwapShow, Tint};
use crate::limamp::ListRef;
use eframe::egui::{Context, Key, Ui};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// What a right click on a track can ask for.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Want {
    /// Start the mix with this track, or end it with this one.
    Start(String),
    End(String),
    ClearStart,
    ClearEnd,
    /// Suggest a swap for this track, and stop suggesting one.
    Swap(String),
    SwapOff,
    /// Swap these two tracks (the one the swap was suggested for, and the one chosen).
    SwapWith(String, String),
    /// Suggest where to move this track (the same tints, for moving it to each place).
    Move(String),
    /// Move the first track to the place of the second, the ones between shifting along.
    MoveTo(String, String),
    /// Keep this track in the place it is at, and let it move again.
    Pin(String),
    /// The same at a place chosen (in the box, where the new order has it).
    PinAt(String, usize),
    Unpin(String),
    /// Keep these tracks together, back to back in this order, and let the group the track is in go.
    Group(Vec<String>),
    Ungroup(String),
    /// The shape of the set.
    Shape(Shape),
    /// Keep this track in a third of the set (0 the first, 1 the middle, 2 the last), moving it there now, or (None)
    /// let it go anywhere. `ThirdRule` is the same without the move, for the box that suggests an order.
    Third(String, Option<u8>),
    ThirdRule(String, Option<u8>),
}

/// The scores being worked out for a swap: the tracks not yet analysed are analysed first.
struct Scoring {
    progress: Arc<(AtomicUsize, usize)>,
    stop: Arc<AtomicBool>,
    result: std::sync::mpsc::Receiver<Option<Scores>>,
}

/// A swap being suggested for one track of a playlist.
pub(super) struct SwapState {
    list: ListRef,
    /// The playlist's order the tints are for, and the track the swap is for.
    pub order: Vec<String>,
    pub chosen: String,
    pub mode: Mode,
    work: Option<Scoring>,
    pub scores: Option<Arc<Scores>>,
    /// A tint for each track of `order`.
    pub tints: Vec<Tint>,
    /// A press of the mouse this frame, and whether it was on something that belongs to the swap (or a menu was open).
    pressed: bool,
    pub touched: bool,
}

impl SwapState {
    /// What the tab and the playlist show: the tints and what to say of them.
    pub fn show(&self) -> Option<Arc<SwapShow>> {
        let scores = self.scores.clone()?;
        let chosen = self.order.iter().position(|f| *f == self.chosen)?;
        Some(Arc::new(SwapShow { order: self.order.clone(), chosen, tints: self.tints.clone(), scores, mode: self.mode }))
    }
}

/// The tint's small mark and colour as the playlist and the tab draw them, from a track's place.
pub(super) fn legend(ui: &mut Ui) {
    ui.horizontal_wrapped(|ui| {
        let swatch = |ui: &mut Ui, heat: f32, mark: &str, text: String| {
            let tint = Tint { kind: swap::Kind::Swap, delta: 0.0, heat };
            let (rect, _) = ui.allocate_exact_size(eframe::egui::vec2(26.0, 14.0), eframe::egui::Sense::hover());
            if let Some(c) = tint.colour() {
                ui.painter().rect_filled(rect, 3.0, c);
            }
            ui.painter().text(rect.center(), eframe::egui::Align2::CENTER_CENTER, mark, eframe::egui::FontId::monospace(11.0), eframe::egui::Color32::BLACK);
            ui.label(text);
        };
        swatch(ui, 0.0, "+", crate::i18n::tr("easy to swap with").to_string());
        swatch(ui, 1.0, "x", crate::i18n::tr("hard: the mix would flow much worse").to_string());
    });
}

/// What a right click on a track knows about the playlist, for the items it offers.
pub(super) struct MenuInfo<'a> {
    pub ends: &'a Ends,
    pub wishes: &'a Wishes,
    /// Tracks selected together with this one (in the playlist's order), which can be kept together.
    pub together: Option<Vec<String>>,
    /// The track a swap or move is suggested for, what it is called, and which of the two.
    pub swapping: Option<(&'a str, &'a str, Mode)>,
    /// How this track is tinted for it.
    pub tint: Option<&'a Tint>,
}

/// The items a right click on a track offers for the start and end of the mix, tracks kept in place or together, and
/// a swap or move.
pub(super) fn menu_items(ui: &mut Ui, file: &str, info: &MenuInfo, wants: &mut Vec<Want>) {
    let mut asked = Vec::new();
    let mut item = |ui: &mut Ui, text: String, hover: String, want: Want| {
        if ui.button(text).on_hover_text(hover).clicked() {
            asked.push(want);
            ui.close();
        }
    };
    let (ends, wishes) = (info.ends, info.wishes);
    if ends.start.as_deref() == Some(file) {
        item(ui, crate::i18n::tr("Don't start the mix with this").to_string(), crate::i18n::tr("Suggest an order goes back to keeping the playlist's first track first").to_string(), Want::ClearStart);
    } else {
        item(ui, crate::i18n::tr("Start the mix with this").to_string(), crate::i18n::tr("Suggest an order puts this track first").to_string(), Want::Start(file.to_string()));
    }
    if ends.end.as_deref() == Some(file) {
        item(ui, crate::i18n::tr("Don't end the mix with this").to_string(), crate::i18n::tr("Suggest an order goes back to ending wherever it ends").to_string(), Want::ClearEnd);
    } else {
        item(ui, crate::i18n::tr("End the mix with this").to_string(), crate::i18n::tr("Suggest an order puts this track last").to_string(), Want::End(file.to_string()));
    }
    if wishes.pin_of(file).is_some() {
        item(ui, crate::i18n::tr("Let this track move again").to_string(), crate::i18n::tr("Suggest an order may put it anywhere again").to_string(), Want::Unpin(file.to_string()));
    } else {
        item(ui, crate::i18n::tr("Keep in this place").to_string(), crate::i18n::tr("Suggest an order leaves this track at the place it has now").to_string(), Want::Pin(file.to_string()));
    }
    if wishes.group_of(file).is_some() {
        item(ui, crate::i18n::tr("Don't keep these together").to_string(), crate::i18n::tr("Let the group this track is in be put anywhere again").to_string(), Want::Ungroup(file.to_string()));
    } else if let Some(files) = &info.together {
        item(ui, crate::i18n::tr("Keep these together").to_string(), crate::i18n::tr("Suggest an order keeps the selected tracks back to back, in their order").to_string(), Want::Group(files.clone()));
    }
    super::autodj_thirds_host::menu_items(ui, file, wishes, &mut item);
    ui.separator();
    if let Some((chosen, name, mode)) = info.swapping {
        if chosen == file {
            item(ui, crate::i18n::tr("Stop suggesting").to_string(), crate::i18n::tr("Take the green and red tints away").to_string(), Want::SwapOff);
        } else if info.tint.is_some_and(Tint::offered) {
            match mode {
                Mode::Swap => item(ui, crate::i18n::tf!("Swap with {name}"), crate::i18n::tr("Put the two tracks in each other's places. This can be undone").to_string(), Want::SwapWith(chosen.to_string(), file.to_string())),
                Mode::Move => item(ui, crate::i18n::tf!("Move {name} here"), crate::i18n::tr("Put it at this place, the tracks between shifting along. This can be undone").to_string(), Want::MoveTo(chosen.to_string(), file.to_string())),
            }
        }
    }
    item(ui, crate::i18n::tr("Suggest a swap").to_string(), crate::i18n::tr("Tint every other track from green (easy to swap with this one) to red (hard)").to_string(), Want::Swap(file.to_string()));
    item(ui, crate::i18n::tr("Suggest a move").to_string(), crate::i18n::tr("Tint every place from green (easy to move this track to) to red (hard), the others shifting along").to_string(), Want::Move(file.to_string()));
    wants.extend(asked);
}

impl Limoniter {
    /// The tracks the playlist shown starts and ends with, without any that aren't in it any more.
    pub(super) fn autodj_ends(&self) -> Ends {
        self.limamp.autodj.ends_of(&self.limamp.prefs.list).kept_in(&self.limamp_files())
    }

    /// The tracks kept in their places or together, without any that aren't in the playlist any more.
    pub(super) fn autodj_wishes(&self) -> Wishes {
        self.limamp.autodj.wishes_of(&self.limamp.prefs.list).kept_in(&self.limamp_files())
    }

    /// All the rules the playlist shown has (the tracks already played are left as they are only in the box).
    pub(super) fn autodj_rules(&self) -> Rules {
        Rules { ends: self.autodj_ends(), wishes: self.autodj_wishes(), frozen: 0 }
    }

    /// Puts new wishes in place, or says why they can't be.
    fn autodj_set_wishes(&mut self, list: &ListRef, wishes: Result<Wishes, String>) {
        match wishes {
            Ok(w) => {
                self.limamp.autodj.set_wishes(list, w);
                self.limamp.note.clear();
                self.limamp.swap = None;
            }
            Err(why) => self.limamp.note = why,
        }
    }

    /// Does what a right click on a track asked.
    pub(super) fn autodj_want(&mut self, want: Want) {
        let list = self.limamp.prefs.list.clone();
        let ends = self.autodj_ends();
        let wishes = self.autodj_wishes();
        let files = self.limamp_files();
        match want {
            Want::Pin(file) => {
                let place = files.iter().position(|f| *f == file).unwrap_or(0);
                self.autodj_want(Want::PinAt(file, place));
            }
            Want::PinAt(file, place) => {
                // A track in a group is kept with it: the group has to be let go first.
                let result = if wishes.group_of(&file).is_some() { Err(crate::i18n::tr("This track is kept together with others. Let that group go first.").to_string()) } else { wishes.with_pin(&file, place, &ends, files.len()) };
                self.autodj_set_wishes(&list, result);
            }
            Want::Unpin(file) => self.autodj_set_wishes(&list, Ok(wishes.without_pin(&file))),
            Want::Group(tracks) => self.autodj_set_wishes(&list, wishes.with_group(&tracks)),
            Want::Ungroup(file) => self.autodj_set_wishes(&list, Ok(wishes.without_group(&file))),
            Want::Shape(shape) => self.autodj_set_wishes(&list, Ok(Wishes { shape, ..wishes })),
            Want::Third(file, third) => self.autodj_third(&file, third, true),
            Want::ThirdRule(file, third) => self.autodj_third(&file, third, false),
            Want::Move(file) => self.autodj_swap_begin(file, Mode::Move),
            Want::MoveTo(a, b) => self.autodj_move_do(&a, &b),
            Want::Start(file) => self.autodj_set_ends(&list, ends.with_start(&file)),
            Want::End(file) => self.autodj_set_ends(&list, ends.with_end(&file)),
            Want::ClearStart => self.autodj_set_ends(&list, Ok(Ends { start: None, ..ends })),
            Want::ClearEnd => self.autodj_set_ends(&list, Ok(Ends { end: None, ..ends })),
            Want::Swap(file) => self.autodj_swap_begin(file, Mode::Swap),
            Want::SwapOff => self.limamp.swap = None,
            Want::SwapWith(a, b) => self.autodj_swap_do(&a, &b),
        }
    }

    fn autodj_set_ends(&mut self, list: &ListRef, ends: Result<Ends, String>) {
        match ends {
            Ok(ends) => {
                self.limamp.autodj.set_ends(list, ends);
                self.limamp.note.clear();
                // The tints were for the old choice.
                self.limamp.swap = None;
            }
            Err(why) => self.limamp.note = why,
        }
    }

    /// Starts working out the scores for a swap for `file` (analysing what isn't yet analysed).
    fn autodj_swap_begin(&mut self, file: String, mode: Mode) {
        let order = self.limamp_files();
        if order.len() < 3 || !order.contains(&file) {
            self.limamp.note = crate::i18n::tr("A swap needs a playlist of at least three tracks.").to_string();
            return;
        }
        let shelf = lock(&self.theme_music.engine.mixer).shelf();
        let progress = Arc::new((AtomicUsize::new(0), order.len()));
        let stop = Arc::new(AtomicBool::new(false));
        let (send, result) = std::sync::mpsc::channel();
        let (files, seen, halt) = (order.clone(), progress.clone(), stop.clone());
        std::thread::spawn(move || {
            let stopped = || halt.load(Ordering::Relaxed);
            let _ = send.send(crate::autodj_order::score_files(&files, &shelf, &seen.0, &stopped));
        });
        self.limamp.swap = Some(SwapState { list: self.limamp.prefs.list.clone(), order, chosen: file, mode, work: Some(Scoring { progress, stop, result }), scores: None, tints: Vec::new(), pressed: false, touched: true });
    }

    /// Each frame: the scores of a swap coming in, the tints kept up to date, and a swap let go of when the person
    /// presses Escape or clicks elsewhere.
    pub(super) fn autodj_swap_tick(&mut self, ctx: &Context) {
        let Some(mut state) = self.limamp.swap.take() else { return };
        let files = self.limamp_files();
        let (pressed, escape) = ctx.input(|i| (i.pointer.primary_pressed(), i.key_pressed(Key::Escape)));
        if state.list != self.limamp.prefs.list || escape || (state.pressed && !state.touched) || !files.contains(&state.chosen) {
            if let Some(w) = &state.work {
                w.stop.store(true, Ordering::Relaxed);
            }
            self.limamp.note.clear();
            return;
        }
        if let Some(work) = &state.work {
            match work.result.try_recv() {
                Ok(Some(scores)) => {
                    state.scores = Some(Arc::new(scores));
                    state.work = None;
                    self.limamp.note.clear();
                }
                Ok(None) | Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.limamp.note.clear();
                    return;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    let (done, of) = (work.progress.0.load(Ordering::Relaxed), work.progress.1);
                    self.limamp.note = crate::i18n::tf!("Listening to the tracks ({done} of {of})\u{2026}");
                    ctx.request_repaint_after(std::time::Duration::from_millis(100));
                }
            }
        }
        if let Some(scores) = state.scores.clone() {
            // A playlist that changed under the tints (a track added or taken out) lets go of them.
            if files.iter().any(|f| scores.index(f).is_none()) {
                return;
            }
            let rules = self.autodj_rules();
            if let Some(at) = files.iter().position(|f| *f == state.chosen) {
                state.tints = if state.mode == Mode::Move { swap::tints_move(&scores, &files, at, &rules) } else { swap::tints(&scores, &files, at, &rules) };
            }
            state.order = files;
        }
        state.pressed = pressed;
        // A menu being open counts as being on the swap: its items are clicked a frame or two after being pressed.
        state.touched = eframe::egui::Popup::is_any_open(ctx);
        self.limamp.swap = Some(state);
    }

    /// Swaps two tracks of the playlist shown, which can be undone like an accepted order.
    fn autodj_swap_do(&mut self, a: &str, b: &str) {
        let list = self.limamp.prefs.list.clone();
        let before = self.limamp_files();
        let (Some(i), Some(j)) = (before.iter().position(|f| f == a), before.iter().position(|f| f == b)) else { return };
        let mut after = before.clone();
        after.swap(i, j);
        let notes = self.autodj_rules_swapped(a, b);
        self.autodj_put_order(list, before, after, notes);
    }

    /// Moves a track to another's place, the ones between shifting along.
    pub(super) fn autodj_move_do(&mut self, a: &str, b: &str) {
        let list = self.limamp.prefs.list.clone();
        let before = self.limamp_files();
        let (Some(i), Some(j)) = (before.iter().position(|f| f == a), before.iter().position(|f| f == b)) else { return };
        let mut after = before.clone();
        let x = after.remove(i);
        after.insert(j, x);
        let wishes = self.autodj_wishes();
        let (w, notes) = wishes.moved(a);
        self.limamp.autodj.set_wishes(&list, w);
        self.autodj_put_order(list, before, after, notes);
    }

    /// What the rules become when two tracks swap places: the first and last places and kept places keep their roles
    /// (a mark goes to the track that takes the place), and a group either was in is let go. Says what was let go.
    pub(super) fn autodj_rules_moved(&mut self, file: &str) -> Vec<String> {
        let list = self.limamp.prefs.list.clone();
        let (w, notes) = self.limamp.autodj.wishes_of(&list).moved(file);
        self.limamp.autodj.set_wishes(&list, w);
        notes
    }

    pub(super) fn autodj_rules_swapped(&mut self, a: &str, b: &str) -> Vec<String> {
        let list = self.limamp.prefs.list.clone();
        let ends = self.limamp.autodj.ends_of(&list);
        self.limamp.autodj.set_ends(&list, ends.swapped(a, b));
        let (w, notes) = self.limamp.autodj.wishes_of(&list).swapped(a, b);
        self.limamp.autodj.set_wishes(&list, w);
        notes
    }

    fn autodj_put_order(&mut self, list: ListRef, before: Vec<String>, after: Vec<String>, notes: Vec<String>) {
        if let Some(files) = self.limamp_files_mut() {
            *files = after.clone();
        }
        self.limamp.sel.clear();
        self.limamp.order_undo = Some((list, before, after));
        self.limamp.swap = None;
        let done = crate::i18n::tr("The order has changed. The old order can be brought back from the Auto DJ menu.").to_string();
        self.limamp.note = if notes.is_empty() { done } else { format!("{done} {}", notes.join(" ")) };
        self.save_settings_if_changed();
    }
}

/// Made-up traits for a picture: a calm run of tracks with one odd one.
fn demo_traits(n: usize) -> Vec<Traits> {
    let keys = ["8A", "9A", "8A", "3B", "9A", "10A", "9B", "8B"];
    (0..n).map(|i| Traits { tempo: Some(if i == 3 { 172.0 } else { 120.0 + 2.0 * (i % 4) as f64 }), key: crate::autodj_order::Camelot::parse(keys[i % keys.len()]), energy: Some(if i == 3 { -7.0 } else { -13.0 + (i % 3) as f64 }) }).collect()
}

impl Limoniter {
    /// For a picture: a swap or a move suggested for a track of the playlist shown, on made-up scores, with a start,
    /// an end, and (from the fourth track on) a kept place and a group.
    pub(super) fn autodj_swap_screenshot(&mut self, mode: Mode) {
        self.limamp_ensure_list();
        let files = self.limamp_files();
        let n = files.len();
        if n < 5 {
            return;
        }
        let list = self.limamp.prefs.list.clone();
        self.limamp.autodj.set_ends(&list, Ends { start: Some(files[0].clone()), end: Some(files[n - 1].clone()) });
        self.limamp.autodj.set_wishes(&list, Wishes { pins: vec![(files[2].clone(), 2)], groups: vec![vec![files[n - 3].clone(), files[n - 2].clone()]], shape: Shape::Steady, ..Default::default() });
        let scores = Arc::new(Scores::from_traits(&files, &demo_traits(n)));
        let chosen = files[1].clone();
        let rules = self.autodj_rules();
        let tints = if mode == Mode::Move { swap::tints_move(&scores, &files, 1, &rules) } else { swap::tints(&scores, &files, 1, &rules) };
        self.limamp.swap = Some(SwapState { list, order: files, chosen, mode, work: None, scores: Some(scores), tints, pressed: false, touched: true });
    }
}
