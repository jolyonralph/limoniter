//! The window's side of Auto DJ's export and suggested order: the two boxes (Export the mix, Suggest an order), and
//! undoing an accepted order. They're opened from LimAmp's playlist menu (MISC ▸ Auto DJ) and from the Auto DJ tab.
//! The work is in `autodj_export` and `autodj_order`; both run on threads of their own.

use super::{Dialog, Limoniter, theme};
use crate::audio_out::{self as ao, Dither, Format};
use crate::autodj_export::{self as export, Outcome, Phase};
use crate::autodj_order::{self as order, Pending, Suggestion};
use crate::limamp::ListRef;
use eframe::egui::{self, Context, Key, RichText, Ui};
use std::collections::HashMap;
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
        self.dialog = Dialog::AutoDjOrder(Box::new(OrderBox { list: self.limamp.prefs.list.clone(), files, names, working: None, suggestion: None }));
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
        let Dialog::AutoDjOrder(state) = &mut self.dialog else { return false };
        let state: &mut OrderBox = state;
        if !state.files.is_empty() {
            let wake = ctx.clone();
            state.working = Some(order::start(std::mem::take(&mut state.files), move || wake.request_repaint()));
        }
        if let Some(pending) = &state.working {
            match pending.poll() {
                Some(made) => {
                    state.suggestion = made;
                    state.working = None;
                }
                None => ctx.request_repaint_after(std::time::Duration::from_millis(100)),
            }
        }
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape));
        let mut accept = false;
        crate::fit::Dialog::new(crate::i18n::tr("Suggest an order")).collapsible(false).resizable(true).default_width(760.0).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show_with_buttons(ctx, |ui, part| match part {
            crate::fit::Part::Body => order_body(ui, state),
            crate::fit::Part::Buttons => {
                ui.horizontal(|ui| {
                    let ready = state.suggestion.as_ref().is_some_and(|s| !s.is_same());
                    accept |= ui.add_enabled(ready, egui::Button::new(crate::i18n::tr("Accept"))).on_hover_text(crate::i18n::tr("Put the playlist in the new order. The old order can be brought back from the Auto DJ menu")).clicked();
                    close |= ui.button(if state.working.is_some() { crate::i18n::tr("Cancel") } else { crate::i18n::tr("Close") }).clicked();
                });
            }
        });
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
            let suggestion = order::suggest(&files, &traits);
            let names = files.iter().zip(names).map(|(f, n)| (f.clone(), n.to_string())).collect();
            self.dialog = Dialog::AutoDjOrder(Box::new(OrderBox { list: self.limamp.prefs.list.clone(), files: Vec::new(), names, working: None, suggestion: Some(suggestion) }));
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

fn order_body(ui: &mut Ui, state: &mut OrderBox) {
    ui.set_min_width(700.0);
    if let Some(p) = &state.working {
        let (done, of) = (p.progress.0.load(Ordering::Relaxed), p.progress.1);
        ui.label(crate::i18n::tf!("Listening to the tracks not yet analysed ({done} of {of})\u{2026}"));
        ui.add(egui::ProgressBar::new(done as f32 / of.max(1) as f32).desired_width(420.0));
        return;
    }
    let Some(s) = &state.suggestion else {
        ui.label(crate::i18n::tr("Stopped."));
        return;
    };
    ui.label(RichText::new(crate::i18n::tr("Suggested by tempo, key and loudness, as far as they're known (tempo and key from the files' tags, loudness from the analysis). The first track stays first. Nothing changes until you accept.")).color(theme::text_dim()));
    ui.add_space(4.0);
    if s.is_same() {
        ui.label(crate::i18n::tr("The playlist is already in the order that flows best, as far as anything is known about it."));
        return;
    }
    let name = |f: &str| state.names.get(f).cloned().unwrap_or_else(|| f.to_string());
    let why: HashMap<usize, &order::Move> = s.moves.iter().map(|m| (m.to, m)).collect();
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
                match why.get(&(i + 1)) {
                    Some(m) => {
                        ui.label(RichText::new(name(&s.new[i])).strong());
                        let from = m.from;
                        let reasons = m.why.join("; ");
                        ui.add(egui::Label::new(crate::i18n::tf!("Was {from}: {reasons}")).wrap());
                    }
                    None => {
                        ui.label(RichText::new(name(&s.new[i])).color(theme::text_dim()));
                        ui.label("");
                    }
                }
                ui.end_row();
            }
        });
    });
}

#[cfg(test)]
#[path = "autodj_export_host_tests.rs"]
mod tests;
