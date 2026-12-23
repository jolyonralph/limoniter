//! The window's side of Auto DJ's export and suggested order: the two boxes (Export the mix, Suggest an order), and
//! undoing an accepted order. They're opened from LimAmp's playlist menu (MISC ▸ Auto DJ) and from the Auto DJ tab.
//! The work is in `autodj_export` and `autodj_order`; both run on threads of their own.

use super::{Dialog, Limoniter, theme};
use crate::audio_out::{self as ao, Dither, Format};
use crate::autodj_export::{self as export, Outcome, Phase};
use super::autodj_swap_host::Want;
use crate::theme_audio::lock;
use crate::autodj_order::{self as order, Pending, Suggestion};
use crate::limamp::ListRef;
use eframe::egui::{self, Context, Key, RichText, Ui};
use std::collections::HashMap;
use crate::autodj_pairs::{Ends, Scores};
use crate::autodj_rules::{Rules, Shape};
use crate::autodj_swap::{self as swap, Mode, SwapShow};
use std::sync::Arc;
use std::sync::atomic::Ordering;

pub(super) struct ExportBox {
    /// The playlist's name, its files in order, and how each is called.
    list: String,
    files: Vec<String>,
    names: HashMap<String, (String, String)>,
    choice: crate::autodj::Choice,
    settings: ao::Settings,
    cue: bool,
    job: Option<export::Job>,
    note: String,
    /// Where the mix was saved, once it has been.
    saved: Option<std::path::PathBuf>,
}

pub(super) struct OrderBox {
    list: ListRef,
    /// The files to look at, until the work starts (it starts when the box is first drawn, which has the window to wake).
    files: Vec<String>,
    /// How each file is called.
    names: HashMap<String, String>,
    working: Option<Pending>,
    suggestion: Option<Suggestion>,
    /// The pair scores the suggestion was made from, the playlist's order it was made for, and the rules it keeps to.
    scores: Option<Arc<Scores>>,
    old: Vec<String>,
    rules: Rules,
    /// The track a swap or move is being suggested for, in the new order, and which.
    swap: Option<(String, Mode)>,
    note: String,
    /// The place in the playlist of the track playing, when something is, and whether only what comes after it is
    /// put in a new order.
    playing: Option<usize>,
    from_here: bool,
}

/// What a file is called in the boxes: its artist and title.
fn called(title: &str, artist: &str) -> String {
    if artist.is_empty() { title.to_string() } else { format!("{artist} \u{2013} {title}") }
}

impl Limoniter {
    /// Opens the Export the mix box for LimAmp's playlist.
    pub(super) fn open_autodj_export(&mut self) {
        let files = self.limamp_files();
        if files.is_empty() {
            self.limamp.note = crate::i18n::tr("LimAmp's playlist is empty: there's no mix to save.").to_string();
            return;
        }
        let list = self.limamp.prefs.list.clone();
        let choice = self.limamp.autodj.of(&list);
        let mut names = HashMap::new();
        for f in &files {
            let (title, artist, _) = self.limamp.title_artist(f);
            names.insert(f.clone(), (title, artist));
        }
        let mut settings = ao::remembered();
        if !export::FORMATS.contains(&settings.format) {
            settings.format = Format::Wav;
        }
        settings.bits = settings.bits.clamp(16, 24);
        settings.fix();
        self.dialog = Dialog::AutoDjExport(Box::new(ExportBox { list: list.name().to_string(), files, names, choice, settings, cue: true, job: None, note: String::new(), saved: None }));
    }

    /// Opens the Suggest an order box, which starts looking at the playlist.
    pub(super) fn open_autodj_order(&mut self) {
        let files = self.limamp_files();
        if files.len() < 2 {
            self.limamp.note = crate::i18n::tr("A playlist needs at least two tracks to be put in a new order.").to_string();
            return;
        }
        let mut names = HashMap::new();
        for f in &files {
            let (title, artist, _) = self.limamp.title_artist(f);
            names.insert(f.clone(), called(&title, &artist));
        }
        let rules = self.autodj_rules();
        // Offered when the playlist is playing: only what comes after the track playing is put in a new order.
        let playing = if self.limamp.state == super::limamp_host::Transport::Stopped { None } else { lock(&self.theme_music.engine.mixer).now_playing().and_then(|n| files.iter().position(|f| *f == n.about.file)) };
        self.dialog = Dialog::AutoDjOrder(Box::new(OrderBox { list: self.limamp.prefs.list.clone(), old: files.clone(), files, names, working: None, suggestion: None, scores: None, rules, swap: None, note: String::new(), playing, from_here: false }));
    }

    /// Puts the playlist back as it was before an accepted order, if it's still as that order left it.
    pub(super) fn autodj_undo_order(&mut self) {
        let Some((list, before, after)) = self.limamp.order_undo.clone() else { return };
        if self.limamp.prefs.list != list || self.limamp_files() != after {
            self.limamp.order_undo = None;
            self.limamp.note = crate::i18n::tr("The playlist has changed since the new order was accepted, so the old order isn't put back.").to_string();
            return;
        }
        if let Some(files) = self.limamp_files_mut() {
            *files = before;
        }
        self.limamp.sel.clear();
        self.limamp.order_undo = None;
        self.limamp.note = crate::i18n::tr("The old order is back.").to_string();
        self.save_settings_if_changed();
    }

    pub(super) fn autodj_export_dialog(&mut self, ctx: &Context) -> bool {
        let Dialog::AutoDjExport(state) = &mut self.dialog else { return false };
        let state: &mut ExportBox = state;
        if let Some(job) = &state.job {
            match job.poll() {
                Some(Outcome::Done(done)) => {
                    let (size, seconds) = (size_text(done.bytes), crate::sound::clock(done.seconds));
                    let mut note = crate::i18n::tf!("Saved {} ({size}, {seconds}).", done.path.display());
                    if let Some(cue) = &done.cue {
                        note = format!("{note} {}", crate::i18n::tf!("The cue sheet is {}.", cue.display()));
                    }
                    if !done.skipped.is_empty() {
                        let n = done.skipped.len();
                        note = format!("{note} {}", crate::i18n::tf!("{n} track(s) couldn't be played and were left out."));
                    }
                    state.note = note;
                    state.saved = Some(done.path);
                    state.job = None;
                }
                Some(Outcome::Cancelled) => {
                    state.note = crate::i18n::tr("Cancelled: nothing was saved.").to_string();
                    state.job = None;
                }
                Some(Outcome::Failed(why)) => {
                    state.note = why;
                    state.job = None;
                }
                None => ctx.request_repaint_after(std::time::Duration::from_millis(100)),
            }
        }
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape));
        let (mut go, mut cancel) = (false, false);
        crate::fit::Dialog::new(crate::i18n::tr("Export the mix")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show_with_buttons(ctx, |ui, part| match part {
            crate::fit::Part::Body => export_body(ui, state),
            crate::fit::Part::Buttons => {
                if let Some(job) = &state.job {
                    progress_row(ui, job.shared.phase());
                }
                if !state.note.is_empty() {
                    ui.label(RichText::new(&state.note).color(theme::text_dim()));
                }
                ui.horizontal(|ui| {
                    if state.job.is_some() {
                        cancel |= ui.button(crate::i18n::tr("Cancel")).on_hover_text(crate::i18n::tr("Stop and save nothing")).clicked();
                    } else {
                        go |= ui.button(crate::i18n::tr("Export\u{2026}")).on_hover_text(crate::i18n::tr("Choose where to save the mix, and make it")).clicked();
                        close |= ui.button(crate::i18n::tr("Close")).clicked();
                    }
                });
            }
        });
        if cancel && let Some(job) = &state.job {
            job.shared.cancel();
        }
        if go {
            let mut s = state.settings.clone();
            s.fix();
            let ending = s.ending();
            let stem = format!("{} mix", state.list);
            if let Some(path) = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Export the mix")).set_file_name(format!("{stem}.{ending}")).add_filter(crate::i18n::tr(s.format.label()), &[ending]).save_file() {
                let request = export::Request { files: state.files.clone(), names: state.names.clone(), choice: state.choice, settings: s, path, cue: state.cue };
                let wake = ctx.clone();
                state.job = Some(export::start(request, move || wake.request_repaint()));
                state.note.clear();
                state.saved = None;
            }
        }
        if close && state.job.is_none() {
            ao::remember(&state.settings);
            self.close_dialog();
        }
        true
    }

    pub(super) fn autodj_order_dialog(&mut self, ctx: &Context) -> bool {
        if !matches!(self.dialog, Dialog::AutoDjOrder(_)) {
            return false;
        }
        let shelf = crate::theme_audio::lock(&self.theme_music.engine.mixer).shelf();
        let (ends, wishes) = (self.limamp.autodj.ends_of(&self.limamp.prefs.list), self.limamp.autodj.wishes_of(&self.limamp.prefs.list));
        let Dialog::AutoDjOrder(state) = &mut self.dialog else { return false };
        let state: &mut OrderBox = state;
        let frozen = state.playing.filter(|_| state.from_here).map_or(0, |p| p + 1);
        state.rules = Rules { ends: ends.kept_in(&state.old), wishes: wishes.kept_in(&state.old), frozen };
        if !state.files.is_empty() {
            let wake = ctx.clone();
            state.working = Some(order::start(std::mem::take(&mut state.files), state.rules.clone(), shelf, move || wake.request_repaint()));
        }
        if let Some(pending) = &state.working {
            match pending.poll() {
                Some(made) => {
                    (state.suggestion, state.scores) = match made {
                        Some(m) => (Some(m.suggestion), Some(m.scores)),
                        None => (None, None),
                    };
                    state.swap = None;
                    state.working = None;
                }
                None => ctx.request_repaint_after(std::time::Duration::from_millis(100)),
            }
        }
        // Escape lets go of a swap first, and closes the box when there isn't one.
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape));
        if close && state.swap.take().is_some() {
            close = false;
        }
        let mut accept = false;
        let mut out = BoxOut::default();
        crate::fit::Dialog::new(crate::i18n::tr("Suggest an order")).collapsible(false).resizable(true).default_width(760.0).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show_with_buttons(ctx, |ui, part| match part {
            crate::fit::Part::Body => out = order_body(ui, state),
            crate::fit::Part::Buttons => {
                ui.horizontal(|ui| {
                    let ready = state.suggestion.as_ref().is_some_and(|s| !s.is_same());
                    accept |= ui.add_enabled(ready, egui::Button::new(crate::i18n::tr("Accept"))).on_hover_text(crate::i18n::tr("Put the playlist in the new order. The old order can be brought back from the Auto DJ menu")).clicked();
                    close |= ui.button(if state.working.is_some() { crate::i18n::tr("Cancel") } else { crate::i18n::tr("Close") }).clicked();
                });
            }
        });
        let mut again = out.restart;
        if let Some((a, b, mode)) = out.edit {
            // A swap or move made in the new order: the rules follow it as they do in the playlist.
            let notes = if mode == Mode::Move { self.autodj_rules_moved(&a) } else { self.autodj_rules_swapped(&a, &b) };
            if let Dialog::AutoDjOrder(state) = &mut self.dialog {
                state.note = notes.join(" ");
            }
        }
        for want in out.wants {
            // A track kept in place is kept where the new order has it.
            let want = match (&want, &self.dialog) {
                (Want::Pin(f), Dialog::AutoDjOrder(state)) => state.suggestion.as_ref().and_then(|s| s.new.iter().position(|x| x == f)).map_or(want.clone(), |p| Want::PinAt(f.clone(), p)),
                _ => want,
            };
            self.autodj_want(want);
            again = true;
        }
        if again && let Dialog::AutoDjOrder(state) = &mut self.dialog {
            // New rules: the order is worked out again (the pair scores are kept, so it's quick).
            state.files = state.old.clone();
            state.suggestion = None;
            state.swap = None;
            return true;
        }
        if accept && let Dialog::AutoDjOrder(state) = std::mem::replace(&mut self.dialog, Dialog::None) {
            if let Some(s) = state.suggestion {
                self.autodj_accept_order(&state.list, s);
            }
            self.pending_focus = true;
            return true;
        }
        if close {
            if let Dialog::AutoDjOrder(state) = &self.dialog
                && let Some(p) = &state.working
            {
                p.stop.store(true, Ordering::Relaxed);
            }
            self.close_dialog();
        }
        true
    }

    /// Puts the playlist in the suggested order, if it's still the one the suggestion was made for, and keeps the old
    /// order to bring back.
    fn autodj_accept_order(&mut self, list: &ListRef, s: Suggestion) {
        if self.limamp.prefs.list != *list || self.limamp_files() != s.old {
            self.limamp.note = crate::i18n::tr("The playlist changed while the order was being worked out, so it was left as it is.").to_string();
            return;
        }
        if let Some(files) = self.limamp_files_mut() {
            *files = s.new.clone();
        }
        self.limamp.sel.clear();
        self.limamp.order_undo = Some((list.clone(), s.old, s.new));
        self.limamp.note = crate::i18n::tr("The playlist is in the new order.").to_string();
        self.save_settings_if_changed();
    }
}

impl Limoniter {
    /// For a picture: the Export the mix box (`autodj-export:idle` or `:mixing`) or the Suggest an order box
    /// (`autodj-order`) with a made-up playlist.
    pub(super) fn autodj_box_screenshot_step(&mut self, which: &str, value: &str) {
        let names = ["Midnight Drive", "Neon Rain", "Slow Burn", "Hands Up", "Paper Planes", "Last Train Home"];
        let files: Vec<String> = names.iter().map(|n| format!("/music/{n}.mp3")).collect();
        if which == "order" {
            let t = |tempo: f64, key: &str, energy: f64| order::Traits { tempo: Some(tempo), key: crate::autodj_order::Camelot::parse(key), energy: Some(energy) };
            let traits = [t(122.0, "8A", -12.0), t(172.0, "3B", -8.0), t(124.0, "9A", -13.0), t(170.0, "4B", -8.5), t(121.0, "8A", -12.5), t(128.0, "9B", -11.0)];
            let list = self.limamp.prefs.list.clone();
            let ends = if value.contains("ends") { Ends { start: Some(files[2].clone()), end: Some(files[5].clone()) } } else { Ends::default() };
            let mut wishes = crate::autodj_rules::Wishes::default();
            if value.contains("pins") {
                wishes.pins.push((files[4].clone(), 3));
                wishes.groups.push(vec![files[0].clone(), files[1].clone()]);
                wishes.shape = Shape::BuildAndWind;
            }
            self.limamp.autodj.set_ends(&list, ends.clone());
            self.limamp.autodj.set_wishes(&list, wishes.clone());
            let scores = Scores::from_traits(&files, &traits);
            let rules = Rules { ends: ends.clone(), wishes, frozen: 0 };
            let suggestion = order::suggest_rules(&files, &scores, &rules, std::time::Duration::from_millis(200));
            let swap = value.contains("swap").then(|| (suggestion.new[3].clone(), Mode::Swap));
            let names = files.iter().zip(names).map(|(f, n)| (f.clone(), n.to_string())).collect();
            self.dialog = Dialog::AutoDjOrder(Box::new(OrderBox { list: list.clone(), files: Vec::new(), names, working: None, suggestion: Some(suggestion), scores: Some(Arc::new(scores)), old: files.clone(), rules, swap, note: String::new(), playing: Some(1), from_here: false }));
            return;
        }
        let phase = if value == "mixing" { Some(Phase::Mixing { made: 412.0, of: 1260.0 }) } else { None };
        let mut settings = ao::Settings { format: Format::Mp3, ..ao::Settings::default() };
        settings.fix();
        let choice = crate::autodj::Choice { mode: crate::autodj::Mode::Smooth, ..Default::default() };
        let job = phase.map(export::demo);
        self.dialog = Dialog::AutoDjExport(Box::new(ExportBox { list: "Friday night".into(), files, names: HashMap::new(), choice, settings, cue: true, job, note: String::new(), saved: None }));
    }
}

fn size_text(bytes: usize) -> String {
    if bytes >= 1 << 20 { format!("{:.1} MB", bytes as f64 / f64::from(1 << 20)) } else { format!("{:.0} KB", (bytes as f64 / 1024.0).max(1.0)) }
}

fn progress_row(ui: &mut Ui, phase: Phase) {
    let (fraction, words) = match phase {
        Phase::Starting => (0.0, crate::i18n::tr("Starting\u{2026}").to_string()),
        Phase::Analysing { done, of } => (done as f32 / of.max(1) as f32 * 0.2, crate::i18n::tf!("Listening to track {} of {of} (each is only analysed once)", done + 1)),
        Phase::Mixing { made, of } => {
            let (a, b) = (crate::sound::clock(made), crate::sound::clock(of));
            (0.2 + 0.7 * (made / of.max(1.0)).clamp(0.0, 1.0) as f32, crate::i18n::tf!("Mixing: {a} of about {b}"))
        }
        Phase::Encoding => (0.92, crate::i18n::tr("Making the file\u{2026}").to_string()),
        Phase::Writing => (0.98, crate::i18n::tr("Saving\u{2026}").to_string()),
    };
    ui.add(egui::ProgressBar::new(fraction).text(words).desired_width(420.0));
}

fn export_body(ui: &mut Ui, state: &mut ExportBox) {
    ui.set_min_width(460.0);
    let n = state.files.len();
    let list = state.list.clone();
    let mode = state.choice.mode.label();
    ui.label(crate::i18n::tf!("The playlist \"{list}\", {n} track(s), mixed as Auto DJ plays it ({mode})."));
    ui.label(RichText::new(crate::i18n::tr("It's the mix as LimAmp makes it, before your volume and LimAmp's equaliser, which aren't in the file. Tracks not yet analysed are analysed first.")).color(theme::text_dim()));
    ui.add_space(6.0);
    let busy = state.job.is_some();
    ui.add_enabled_ui(!busy, |ui| {
        let s = &mut state.settings;
        egui::Grid::new("autodj-export-grid").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
            ui.label(crate::i18n::tr("Format"));
            ui.horizontal(|ui| {
                for f in export::FORMATS {
                    ui.selectable_value(&mut s.format, f, crate::i18n::tr(f.label()));
                }
                if s.format == Format::Mp3 {
                    egui::ComboBox::from_id_salt("autodj-export-kbps").selected_text(format!("{} kbit/s", s.mp3_kbps)).show_ui(ui, |ui| {
                        for &b in ao::mp3_bitrates(f64::from(export::RATE)) {
                            ui.selectable_value(&mut s.mp3_kbps, b, format!("{b} kbit/s"));
                        }
                    });
                }
            });
            ui.end_row();
            if !s.format.lossy() {
                ui.label(crate::i18n::tr("Bits"));
                ui.horizontal(|ui| {
                    for b in [16u8, 24] {
                        ui.selectable_value(&mut s.bits, b, crate::i18n::tf!("{b}-bit"));
                    }
                });
                ui.end_row();
                ui.label(crate::i18n::tr("Dither"));
                egui::ComboBox::from_id_salt("autodj-export-dither").selected_text(crate::i18n::tr(s.dither.label())).show_ui(ui, |ui| {
                    for d in Dither::ALL {
                        ui.selectable_value(&mut s.dither, d, crate::i18n::tr(d.label()));
                    }
                });
                ui.end_row();
            }
            ui.label(crate::i18n::tr("Cue sheet"));
            ui.checkbox(&mut state.cue, crate::i18n::tr("Write a .cue file beside it, with where each track starts")).on_hover_text(crate::i18n::tr("Music players and CD tools can use it to jump from track to track in the one long file"));
            ui.end_row();
        });
    });
    ui.add_space(4.0);
}

/// What the box's body asks for.
#[derive(Default)]
struct BoxOut {
    /// Right-click choices that change the rules (the start and end, kept places and groups, the shape).
    wants: Vec<Want>,
    /// The order has to be worked out again (the person asked for only what comes after the track playing, or not).
    restart: bool,
    /// A swap or a move made in the new order: the two tracks, and which it was.
    edit: Option<(String, String, Mode)>,
}

/// The Suggest an order box's body. A swap or move in the new order is made here, in the suggestion, and nothing
/// is changed in the playlist until Accept.
fn order_body(ui: &mut Ui, state: &mut OrderBox) -> BoxOut {
    ui.set_min_width(700.0);
    let mut out = BoxOut::default();
    if let Some(p) = &state.working {
        let (done, of) = (p.progress.0.load(Ordering::Relaxed), p.progress.1);
        ui.label(crate::i18n::tf!("Listening to the tracks not yet analysed ({done} of {of})\u{2026}"));
        ui.add(egui::ProgressBar::new(done as f32 / of.max(1) as f32).desired_width(420.0));
        return out;
    }
    let Some(s) = &mut state.suggestion else {
        ui.label(crate::i18n::tr("Stopped."));
        return out;
    };
    ui.label(RichText::new(crate::i18n::tr("Suggested by how well each track would really mix into the next (Club's own scoring where the beats are sure, tempo, key and loudness where they aren't). The first track stays first, or the one you start the mix with, and the last is the one you end it with. Right click a track to choose those, to keep it in its place, or to suggest a swap or a move. Nothing changes until you accept.")).color(theme::text_dim()));
    ui.add_space(4.0);
    // The shape of the set, and (when something is playing) whether only what comes after it is put in a new order.
    ui.horizontal_wrapped(|ui| {
        ui.label(crate::i18n::tr("Shape of the set"));
        let now = state.rules.wishes.shape;
        for shape in Shape::ALL {
            if ui.selectable_label(now == shape, shape.label()).on_hover_text(shape.about()).clicked() && now != shape {
                out.wants.push(Want::Shape(shape));
            }
        }
        if let Some(p) = state.playing {
            ui.add_space(12.0);
            let number = p + 1;
            if ui.checkbox(&mut state.from_here, crate::i18n::tr("Only the tracks after the one playing")).on_hover_text(crate::i18n::tf!("Tracks 1 to {number} (what has played, and the track playing) stay as they are")).changed() {
                out.restart = true;
            }
        }
    });
    for note in &s.notes {
        ui.label(RichText::new(note).color(theme::git_deleted()));
    }
    if !state.note.is_empty() {
        ui.label(RichText::new(&state.note).color(theme::text_dim()));
    }
    // The tints of a swap or move being suggested, for the new order.
    let show: Option<SwapShow> = state.swap.as_ref().zip(state.scores.as_ref()).and_then(|((file, mode), scores)| {
        let chosen = s.new.iter().position(|f| f == file)?;
        let tints = if *mode == Mode::Move { swap::tints_move(scores, &s.new, chosen, &state.rules) } else { swap::tints(scores, &s.new, chosen, &state.rules) };
        Some(SwapShow { tints, order: s.new.clone(), chosen, scores: scores.clone(), mode: *mode })
    });
    if show.is_some() {
        ui.horizontal(|ui| {
            super::autodj_swap_host::legend(ui);
            if ui.button(crate::i18n::tr("Stop suggesting")).clicked() {
                state.swap = None;
            }
        });
    }
    if s.is_same() && state.rules.ends.is_empty() && show.is_none() && s.notes.is_empty() {
        ui.label(crate::i18n::tr("The playlist is already in the order that flows best, as far as anything is known about it."));
    }
    let name = |f: &str| state.names.get(f).cloned().unwrap_or_else(|| f.to_string());
    let why: HashMap<usize, &order::Move> = s.moves.iter().map(|m| (m.to, m)).collect();
    let mut edit: Option<(usize, usize, Mode)> = None;
    let mut begin: Option<(String, Mode)> = None;
    let mut stop = false;
    egui::ScrollArea::vertical().max_height(360.0).auto_shrink([false, true]).show(ui, |ui| {
        egui::Grid::new("autodj-order-grid").num_columns(4).spacing([14.0, 4.0]).striped(true).show(ui, |ui| {
            ui.label(RichText::new("#").strong());
            ui.label(RichText::new(crate::i18n::tr("Now")).strong());
            ui.label(RichText::new(crate::i18n::tr("Suggested")).strong());
            ui.label(RichText::new(crate::i18n::tr("Why")).strong());
            ui.end_row();
            for i in 0..s.new.len() {
                ui.label(format!("{}", i + 1));
                ui.label(RichText::new(name(&s.old[i])).color(if s.old[i] == s.new[i] { theme::text_dim() } else { theme::text() }));
                let file = s.new[i].clone();
                let tint = show.as_ref().and_then(|w| w.tint(i).copied());
                let mark = swap::place_mark(&state.rules.ends, &state.rules.wishes, &file);
                let tag = format!("{mark} {}", tint.map_or("", |t| t.mark())).trim().to_string();
                let text = if tag.is_empty() { name(&file) } else { format!("{} [{tag}]", name(&file)) };
                let moved = why.contains_key(&(i + 1));
                let rich = if moved { RichText::new(text).strong() } else { RichText::new(text).color(theme::text_dim()) };
                let backdrop = ui.painter().add(egui::Shape::Noop);
                let label = ui.add(egui::Label::new(rich).sense(egui::Sense::click()));
                if let Some(c) = tint.and_then(|t| t.colour()) {
                    ui.painter().set(backdrop, egui::Shape::rect_filled(label.rect.expand2(egui::vec2(3.0, 1.0)), 2.0, egui::Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 120)));
                }
                if tint.is_some_and(|t| t.kind == swap::Kind::Chosen) {
                    ui.painter().rect_stroke(label.rect.expand2(egui::vec2(3.0, 1.0)), 2.0, egui::Stroke::new(1.5, theme::text()), egui::StrokeKind::Inside);
                }
                let label = match &show {
                    Some(w) => {
                        if label.clicked() && let Some((a, b)) = w.click(i) {
                            edit = s.new.iter().position(|f| *f == a).zip(s.new.iter().position(|f| *f == b)).map(|(x, y)| (x, y, w.mode));
                        }
                        label.on_hover_text(w.words(i))
                    }
                    None => label,
                };
                let chosen = show.as_ref().map(|w| (w.order[w.chosen].clone(), name(&w.order[w.chosen]), w.mode));
                crate::fit::context_menu(&label, |ui| {
                    let mut asked = Vec::new();
                    let info = super::autodj_swap_host::MenuInfo { ends: &state.rules.ends, wishes: &state.rules.wishes, together: None, swapping: chosen.as_ref().map(|(f, n, m)| (f.as_str(), n.as_str(), *m)), tint: tint.as_ref() };
                    super::autodj_swap_host::menu_items(ui, &file, &info, &mut asked);
                    for want in asked {
                        match want {
                            Want::Swap(f) => begin = Some((f, Mode::Swap)),
                            Want::Move(f) => begin = Some((f, Mode::Move)),
                            Want::SwapOff => stop = true,
                            Want::SwapWith(a, b) => edit = s.new.iter().position(|f| *f == a).zip(s.new.iter().position(|f| *f == b)).map(|(x, y)| (x, y, Mode::Swap)),
                            Want::MoveTo(a, b) => edit = s.new.iter().position(|f| *f == a).zip(s.new.iter().position(|f| *f == b)).map(|(x, y)| (x, y, Mode::Move)),
                            // Here the rule is set; the playlist is only changed on Accept.
                            Want::Third(f, t) => out.wants.push(Want::ThirdRule(f, t)),
                            other => out.wants.push(other),
                        }
                    }
                });
                if moved && let Some(m) = why.get(&(i + 1)) {
                    let from = m.from;
                    let reasons = m.why.join("; ");
                    ui.add(egui::Label::new(crate::i18n::tf!("Was {from}: {reasons}")).wrap());
                } else {
                    ui.label("");
                }
                ui.end_row();
            }
        });
    });
    if stop {
        state.swap = None;
    }
    if let Some(b) = begin {
        state.swap = Some(b);
    }
    if let Some((a, b, mode)) = edit
        && let Some(scores) = &state.scores
    {
        // The change is made in the suggestion: it's the playlist that changes, and only on Accept.
        let (fa, fb) = (s.new[a].clone(), s.new[b].clone());
        if mode == Mode::Move {
            let x = s.new.remove(a);
            s.new.insert(b, x);
        } else {
            s.new.swap(a, b);
        }
        s.moves = order::moves_between(&s.old, &s.new, scores, &state.rules);
        state.swap = None;
        out.edit = Some((fa, fb, mode));
    }
    out
}

#[cfg(test)]
#[path = "autodj_export_host_tests.rs"]
mod tests;
