//! The window's side of restoring 8-bit samples (Tools, Music, Restore 8-bit samples): an 8-bit sound or the samples
//! of a module opened, the restoring options, the sample before and after as waveforms (zoom with the wheel, move by
//! dragging) and spectra, either listened to through Limoniter's sound output, and the result saved as 16-bit WAV.
//! The restoring is `sample_restore`; it runs in the background so the window stays alive.

use super::{Dialog, Limoniter, theme};
use crate::sample_restore::{self as sr, Loaded, Options, Restored};
use crate::theme_audio::{Engine, Settings, lock};
use crate::theme_music::{Music, Place};
use eframe::egui::{self, Color32, Context, Key, Pos2, RichText, Sense, Stroke, Ui, vec2};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

/// What one restoring made, with what's drawn from it.
struct Done {
    options: Options,
    restored: Restored,
    /// The restored sample as -1 to 1.
    after: Vec<f32>,
    spectrum_before: Vec<f32>,
    spectrum_after: Vec<f32>,
}

/// A sample in the box.
struct Item {
    name: String,
    data: Vec<i8>,
    looped: Option<(usize, usize)>,
    rate: u32,
    /// The bytes of a file with no format of its own, which the choice of signed or unsigned reads.
    raw: Option<Vec<u8>>,
    unsigned: bool,
    /// The original as -1 to 1.
    before: Vec<f32>,
    done: Option<Done>,
}

impl Item {
    fn new(loaded: Loaded) -> Item {
        let mut item = Item { name: loaded.name, data: loaded.data, looped: loaded.looped, rate: loaded.rate, raw: None, unsigned: false, before: Vec::new(), done: None };
        item.refresh();
        item
    }

    fn refresh(&mut self) {
        self.before = self.data.iter().map(|&v| f32::from(v) / 128.0).collect();
        self.done = None;
    }

    fn read_raw(&mut self) {
        if let Some(raw) = &self.raw {
            self.data = raw.iter().map(|&b| if self.unsigned { (i16::from(b) - 128) as i8 } else { b as i8 }).collect();
            self.looped = None;
            self.refresh();
        }
    }
}

struct Job {
    item: usize,
    rx: Receiver<(Options, Restored, Vec<f32>, Vec<f32>)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Before,
    After,
}

pub(super) struct RestoreBox {
    source: String,
    items: Vec<Item>,
    selected: usize,
    options: Options,
    /// What's drawn: the first fraction of the sample in view and how much of it.
    view: (f32, f32),
    job: Option<Job>,
    note: String,
    engine: Engine,
    playing: Option<Side>,
    repeat: bool,
    folder: PathBuf,
}

impl RestoreBox {
    fn new() -> RestoreBox {
        RestoreBox {
            source: String::new(),
            items: Vec::new(),
            selected: 0,
            options: Options::default(),
            view: (0.0, 1.0),
            job: None,
            note: String::new(),
            engine: Engine::default(),
            playing: None,
            repeat: false,
            folder: std::env::temp_dir().join(format!("limoniter-restore-{}", std::process::id())),
        }
    }

    fn load(&mut self, name: &str, bytes: &[u8]) {
        match load_bytes(name, bytes) {
            Ok(items) if !items.is_empty() => {
                self.source = name.to_string();
                self.items = items;
                self.selected = 0;
                self.view = (0.0, 1.0);
                self.note.clear();
                self.stop();
            }
            Ok(_) => self.note = crate::i18n::tr("There's no sample in that file.").into(),
            Err(why) => self.note = why,
        }
    }

    fn stop(&mut self) {
        self.playing = None;
        lock(&self.engine.mixer).set_front(None);
    }

    /// The files A and B are heard from, written when asked.
    fn write_listening(&self) -> Result<(PathBuf, PathBuf), String> {
        let item = self.items.get(self.selected).ok_or(crate::i18n::tr("Open a sample first."))?;
        let done = item.done.as_ref().ok_or(crate::i18n::tr("The sample isn't restored yet."))?;
        std::fs::create_dir_all(&self.folder).map_err(|e| crate::i18n::tf!("Couldn't make a place for the sound ({e})."))?;
        let (a, b) = (self.folder.join("original.wav"), self.folder.join("restored.wav"));
        // The original at the level the restored one was made, so what's heard differs in the sound, not the volume.
        let gain = 10f32.powf(done.restored.gain_db / 20.0);
        let before: Vec<i16> = item.data.iter().map(|&v| (f32::from(v) * 256.0 * gain).round().clamp(-32768.0, 32767.0) as i16).collect();
        std::fs::write(&a, sr::wav16(&before, item.rate)).map_err(|e| crate::i18n::tf!("Couldn't write the sound ({e})."))?;
        std::fs::write(&b, sr::wav16(&done.restored.data, item.rate * sr::factor(done.options.upsample) as u32)).map_err(|e| crate::i18n::tf!("Couldn't write the sound ({e})."))?;
        Ok((a, b))
    }

    /// Plays the original or the restored sample, from where the other was if it was playing.
    fn listen(&mut self, side: Side) {
        let (a, b) = match self.write_listening() {
            Ok(files) => files,
            Err(why) => {
                self.note = why;
                return;
            }
        };
        if let Err(why) = self.engine.open() {
            self.note = why;
            return;
        }
        let mut mixer = lock(&self.engine.mixer);
        let heard = mixer.now_playing().map_or(0.0, |n| n.heard);
        mixer.configure(Settings { volume: 0.8, fade: 0.05, ducked: false, paused: false });
        let (name, file) = match side {
            Side::Before => ("original", a),
            Side::After => ("restored", b),
        };
        let file = file.to_string_lossy().into_owned();
        let mut places = std::collections::HashMap::new();
        places.insert(name.to_string(), Place { file: file.clone(), seconds: if self.playing.is_some() { heard } else { 0.0 }, order: 0, row: 0 });
        mixer.set_places(places);
        mixer.set_front(Some((name, &Music { files: vec![file], shuffle: false, looping: self.repeat, repeat_one: self.repeat, volume: 100, requests: Vec::new() })));
        drop(mixer);
        self.playing = Some(side);
    }
}

/// Reads whatever 8-bit sound or module the bytes are.
fn load_bytes(name: &str, bytes: &[u8]) -> Result<Vec<Item>, String> {
    let own = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let lower = own.to_ascii_lowercase();
    let stem = Path::new(own).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    if bytes.starts_with(b"RIFF") {
        let mut loaded = sr::read_wav8(bytes)?;
        loaded.name = stem;
        return Ok(vec![Item::new(loaded)]);
    }
    if bytes.starts_with(b"FORM") {
        let mut loaded = sr::read_8svx8(bytes)?;
        if loaded.name.is_empty() {
            loaded.name = stem;
        }
        return Ok(vec![Item::new(loaded)]);
    }
    if crate::protracker::named_as_module(&lower) || crate::protracker::has_module_tag(bytes) {
        let samples = sr::module_samples(bytes, &lower)?;
        return Ok(samples
            .into_iter()
            .enumerate()
            .filter(|(_, s)| s.data.len() > 2)
            .map(|(i, mut s)| {
                s.name = if s.name.trim().is_empty() { crate::i18n::tf!("Sample {}", i + 1) } else { format!("{:02} {}", i + 1, s.name.trim()) };
                Item::new(s)
            })
            .collect());
    }
    // Anything else: raw bytes, signed to begin with, at the rate Amiga samples are usually played at.
    let mut item = Item::new(Loaded { data: Vec::new(), looped: None, rate: 8363, name: stem });
    item.raw = Some(bytes.to_vec());
    item.read_raw();
    Ok(vec![item])
}

impl Limoniter {
    /// Opens the box, with a module's bytes to restore if there are any (from a module's preview).
    pub(super) fn open_restore_samples(&mut self, module: Option<(String, Vec<u8>)>) {
        let mut state = RestoreBox::new();
        if let Some((name, bytes)) = module {
            state.load(&name, &bytes);
        }
        self.dialog = Dialog::RestoreSamples(Box::new(state));
    }

    pub(super) fn restore_samples_dialog(&mut self, ctx: &Context) -> bool {
        let Dialog::RestoreSamples(state) = &mut self.dialog else {
            return false;
        };
        let state: &mut RestoreBox = state;
        // A finished job.
        if let Some(job) = &state.job {
            match job.rx.try_recv() {
                Ok((options, restored, spectrum_before, spectrum_after)) => {
                    let index = job.item;
                    if let Some(item) = state.items.get_mut(index) {
                        let after = restored.data.iter().map(|&v| f32::from(v) / 32768.0).collect();
                        item.done = Some(Done { options, restored, after, spectrum_before, spectrum_after });
                    }
                    state.job = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => state.job = None,
                Err(_) => ctx.request_repaint_after(std::time::Duration::from_millis(100)),
            }
        }
        // Start one if what's in front isn't restored as the options say.
        if state.job.is_none()
            && let Some(item) = state.items.get(state.selected)
            && item.done.as_ref().is_none_or(|d| d.options != state.options)
            && !item.data.is_empty()
        {
            let (data, looped, options, rate, index) = (item.data.clone(), item.looped, state.options, item.rate, state.selected);
            let (send, receive) = channel();
            let ctx2 = ctx.clone();
            std::thread::spawn(move || {
                let restored = sr::restore(&data, looped, &options);
                let before: Vec<f32> = data.iter().map(|&v| f32::from(v) / 128.0).collect();
                let after: Vec<f32> = restored.data.iter().map(|&v| f32::from(v) / 32768.0).collect();
                let _ = rate;
                let _ = send.send((options, restored.clone(), sr::spectrum(&before, 256), sr::spectrum(&after, 256)));
                ctx2.request_repaint();
            });
            state.job = Some(Job { item: index, rx: receive });
        }
        if state.playing.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(150));
            let mixer = lock(&state.engine.mixer);
            if !mixer.is_playing("original") && !mixer.is_playing("restored") {
                drop(mixer);
                state.playing = None;
                lock(&state.engine.mixer).set_front(None);
            }
        }
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape));
        let mut open: Option<PathBuf> = None;
        let mut save: Option<bool> = None;
        crate::fit::Dialog::new(crate::i18n::tr("Restore 8-bit samples")).collapsible(false).resizable(true).default_width(760.0).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show_with_buttons(ctx, |ui, part| match part {
            crate::fit::Part::Body => body(ui, state, &mut open),
            crate::fit::Part::Buttons => {
                if !state.note.is_empty() {
                    ui.label(RichText::new(&state.note).color(theme::text_dim()));
                }
                ui.horizontal(|ui| {
                    let ready = state.items.get(state.selected).is_some_and(|i| i.done.is_some());
                    if ui.add_enabled(ready, egui::Button::new(crate::i18n::tr("Save as WAV\u{2026}"))).on_hover_text(crate::i18n::tr("Save the restored sample as a 16-bit WAV file")).clicked() {
                        save = Some(false);
                    }
                    if state.items.len() > 1 && ui.button(crate::i18n::tr("Save all\u{2026}")).on_hover_text(crate::i18n::tr("Restore every sample and save each as a 16-bit WAV file in a folder")).clicked() {
                        save = Some(true);
                    }
                    close |= ui.button(crate::i18n::tr("Close")).clicked();
                });
            }
        });
        if let Some(path) = open {
            match std::fs::read(&path) {
                Ok(bytes) => {
                    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    if let Dialog::RestoreSamples(state) = &mut self.dialog {
                        state.load(&name, &bytes);
                    }
                }
                Err(e) => {
                    if let Dialog::RestoreSamples(state) = &mut self.dialog {
                        state.note = crate::i18n::tf!("The file couldn't be read ({e}).");
                    }
                }
            }
        }
        if let (Some(all), Dialog::RestoreSamples(state)) = (save, &mut self.dialog) {
            state.note = save_wavs(state, all);
        }
        if close {
            if let Dialog::RestoreSamples(state) = &mut self.dialog {
                state.stop();
                let _ = std::fs::remove_dir_all(&state.folder);
            }
            self.dialog = Dialog::None;
            self.pending_focus = true;
        }
        true
    }
}

/// Saves the restored sample, or all of them, as WAV files; what to say about it.
fn save_wavs(state: &mut RestoreBox, all: bool) -> String {
    let file_name = |item: &Item| {
        let clean: String = item.name.chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' || c == '_' { c } else { '_' }).collect();
        format!("{}.wav", if clean.trim().is_empty() { "sample" } else { clean.trim() })
    };
    if !all {
        let Some(item) = state.items.get(state.selected) else { return String::new() };
        let Some(done) = &item.done else { return String::new() };
        let Some(path) = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Save as WAV")).set_file_name(file_name(item)).add_filter("WAV", &["wav"]).save_file() else {
            return String::new();
        };
        let rate = item.rate * sr::factor(done.options.upsample) as u32;
        return match std::fs::write(&path, sr::wav16(&done.restored.data, rate)) {
            Ok(()) => crate::i18n::tf!("Saved {}.", path.display()),
            Err(e) => crate::i18n::tf!("Couldn't save {}: {e}", path.display()),
        };
    }
    let Some(folder) = crate::sys_dialogs::folder_dialog().set_title(crate::i18n::tr("Where to put the samples")).pick_folder() else {
        return String::new();
    };
    let jobs: Vec<_> = state.items.iter().map(|i| (i.data.clone(), i.looped)).collect();
    let restored = sr::restore_all(&jobs, &state.options);
    let mut count = 0;
    for (item, r) in state.items.iter().zip(&restored) {
        let rate = item.rate * sr::factor(state.options.upsample) as u32;
        if let Err(e) = std::fs::write(folder.join(file_name(item)), sr::wav16(&r.data, rate)) {
            return crate::i18n::tf!("Couldn't save {}: {e}", file_name(item));
        }
        count += 1;
    }
    crate::i18n::tf!("Saved {} samples in {}.", count, folder.display())
}

fn body(ui: &mut Ui, state: &mut RestoreBox, open: &mut Option<PathBuf>) {
    ui.set_min_width(700.0);
    ui.horizontal(|ui| {
        if ui.button(crate::i18n::tr("Open\u{2026}")).on_hover_text(crate::i18n::tr("An 8-bit WAV, an IFF 8SVX sound, a ProTracker module, or any file of raw 8-bit samples")).clicked()
            && let Some(path) = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Open an 8-bit sample or module")).pick_file()
        {
            *open = Some(path);
        }
        if state.source.is_empty() {
            ui.label(RichText::new(crate::i18n::tr("Open an 8-bit sound, or a module to restore all of its samples.")).color(theme::text_dim()));
        } else {
            ui.label(RichText::new(&state.source).strong());
        }
    });
    if state.items.is_empty() {
        return;
    }
    if state.items.len() > 1 {
        ui.add_space(4.0);
        egui::ScrollArea::vertical().id_salt("restore-list").max_height(110.0).show(ui, |ui| {
            for i in 0..state.items.len() {
                let label = crate::i18n::tf!("{}  ({} bytes)", state.items[i].name, state.items[i].data.len());
                if ui.selectable_label(state.selected == i, label).clicked() {
                    state.selected = i;
                    state.view = (0.0, 1.0);
                    state.stop();
                }
            }
        });
    }
    ui.separator();
    // The options.
    ui.horizontal_wrapped(|ui| {
        ui.label(crate::i18n::tr("Rate times"));
        for n in [1u32, 2, 4] {
            ui.selectable_value(&mut state.options.upsample, n, format!("{n}\u{D7}"));
        }
        ui.checkbox(&mut state.options.dequantise, crate::i18n::tr("Smooth the steps")).on_hover_text(crate::i18n::tr("The smoothest sound that still fits every 8-bit step the sample went through"));
        ui.checkbox(&mut state.options.normalise, crate::i18n::tr("Use the 16-bit range")).on_hover_text(crate::i18n::tr("Make quiet samples louder and remove any offset; lower the instrument's volume by the gain shown to keep the mix"));
        ui.label(crate::i18n::tr("Hiss"));
        ui.add(egui::Slider::new(&mut state.options.denoise, 0.0..=1.0).custom_formatter(|v, _| format!("{:.0}%", v * 100.0)).custom_parser(|s| s.trim_end_matches('%').trim().parse::<f64>().ok().map(|v| v / 100.0))).on_hover_text(crate::i18n::tr("How much of the hiss left over from the 8 bits to take away"));
    });
    let selected = state.selected;
    let mut changed_raw = false;
    if let Some(item) = state.items.get_mut(selected) {
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tr("Played at"));
            changed_raw |= false;
            ui.add(egui::DragValue::new(&mut item.rate).range(1000..=96_000).suffix(" Hz"));
            if item.raw.is_some() {
                changed_raw |= ui.checkbox(&mut item.unsigned, crate::i18n::tr("Unsigned bytes")).changed();
            }
            if let Some((s, l)) = item.looped {
                ui.label(RichText::new(crate::i18n::tf!("Loop: {} to {}", s, s + l)).color(theme::text_dim()));
            }
            if let Some(d) = &item.done {
                ui.label(RichText::new(crate::i18n::tf!("Band: {} Hz; gain {:+.1} dB; note {:+}", (sr::band_limit(&item.data, item.looped) * item.rate as f32 / 2.0).round() as u32, d.restored.gain_db, d.restored.note_shift)).color(theme::text_dim()));
            }
        });
        if changed_raw {
            item.read_raw();
        }
    }
    ui.add_space(4.0);
    // The listening.
    ui.horizontal(|ui| {
        let ready = state.items.get(state.selected).is_some_and(|i| i.done.is_some());
        let busy = state.job.is_some();
        if ui.add_enabled(ready, egui::Button::new(crate::i18n::tr("\u{25B6} Original"))).on_hover_text(crate::i18n::tr("Listen to the 8-bit sample (A)")).clicked() {
            state.listen(Side::Before);
        }
        if ui.add_enabled(ready, egui::Button::new(crate::i18n::tr("\u{25B6} Restored"))).on_hover_text(crate::i18n::tr("Listen to the restored sample (B); pressing the other one carries on from the same place")).clicked() {
            state.listen(Side::After);
        }
        if ui.add_enabled(state.playing.is_some(), egui::Button::new(crate::i18n::tr("\u{25A0} Stop"))).clicked() {
            state.stop();
        }
        ui.checkbox(&mut state.repeat, crate::i18n::tr("Repeat"));
        if busy {
            ui.spinner();
            ui.label(RichText::new(crate::i18n::tr("Restoring\u{2026}")).color(theme::text_faint()));
        }
    });
    let Some(item) = state.items.get(state.selected) else { return };
    // The waveforms, one above the other, with the one view.
    let width = ui.available_width().max(400.0);
    let after = item.done.as_ref().map(|d| (&d.after[..], d.restored.looped));
    let (view, looped_before) = (&mut state.view, item.looped);
    wave(ui, width, 110.0, &item.before, looped_before, view, pick(0), crate::i18n::tr("Original"));
    match after {
        Some((samples, looped)) => wave(ui, width, 110.0, samples, looped, view, pick(2), crate::i18n::tr("Restored")),
        None => {
            ui.allocate_space(vec2(width, 110.0));
        }
    }
    ui.label(RichText::new(crate::i18n::tr("Wheel to zoom, drag to move, double-click to see it all.")).color(theme::text_faint()).size(11.5));
    if let Some(done) = &item.done {
        spectra(ui, width, 120.0, item.rate, sr::factor(done.options.upsample) as u32, &done.spectrum_before, &done.spectrum_after);
    }
}

/// A waveform, as the tallest and lowest of each pixel's samples, and the loop marked.
#[allow(clippy::too_many_arguments)]
fn wave(ui: &mut Ui, width: f32, height: f32, samples: &[f32], looped: Option<(usize, usize)>, view: &mut (f32, f32), colour: Color32, label: &str) {
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 2.0, ui.visuals().extreme_bg_color);
    painter.line_segment([Pos2::new(rect.left(), rect.center().y), Pos2::new(rect.right(), rect.center().y)], Stroke::new(1.0, theme::text_faint().gamma_multiply(0.4)));
    // Zoom around the pointer, move by dragging.
    if response.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y + (i.zoom_delta() - 1.0) * 200.0);
        if scroll != 0.0 {
            let at = response.hover_pos().map_or(0.5, |p| ((p.x - rect.left()) / rect.width()).clamp(0.0, 1.0));
            let focus = view.0 + view.1 * at;
            let span = (view.1 * (-scroll * 0.004).exp()).clamp(8.0 / samples.len().max(8) as f32, 1.0);
            *view = ((focus - span * at).clamp(0.0, 1.0 - span), span);
        }
    }
    if response.dragged() {
        let moved = -response.drag_delta().x / rect.width() * view.1;
        view.0 = (view.0 + moved).clamp(0.0, 1.0 - view.1);
    }
    if response.double_clicked() {
        *view = (0.0, 1.0);
    }
    let n = samples.len();
    if n > 0 {
        let first = (view.0 * n as f32) as usize;
        let count = ((view.1 * n as f32) as usize).max(1);
        let mid = rect.center().y;
        let scale = rect.height() / 2.0 - 2.0;
        let columns = rect.width() as usize;
        if count <= columns / 3 {
            // Zoomed in: the samples joined up, with a dot on each.
            let at = |i: usize| Pos2::new(rect.left() + (i as f32 + 0.5 - first as f32) / count as f32 * rect.width(), mid - samples[i.min(n - 1)] * scale);
            let points: Vec<Pos2> = (first.saturating_sub(1)..(first + count + 1).min(n)).map(at).collect();
            painter.add(egui::Shape::line(points.clone(), Stroke::new(1.2, colour)));
            for p in points {
                painter.circle_filled(p, 2.0, colour);
            }
        } else {
            for c in 0..columns {
                let a = first + c * count / columns;
                let z = (first + (c + 1) * count / columns).max(a + 1).min(n);
                if a >= n {
                    break;
                }
                let (lo, hi) = samples[a..z].iter().fold((f32::MAX, f32::MIN), |(lo, hi), &v| (lo.min(v), hi.max(v)));
                let x = rect.left() + c as f32 + 0.5;
                painter.line_segment([Pos2::new(x, mid - hi * scale), Pos2::new(x, mid - lo * scale - 0.0)], Stroke::new(1.0, colour));
            }
        }
        if let Some((s, l)) = looped {
            for at in [s, s + l] {
                let x = rect.left() + (at as f32 / n as f32 - view.0) / view.1 * rect.width();
                if (rect.left()..=rect.right()).contains(&x) {
                    painter.line_segment([Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())], Stroke::new(1.0, pick(4)));
                }
            }
        }
    }
    painter.text(rect.left_top() + vec2(6.0, 4.0), egui::Align2::LEFT_TOP, label, egui::FontId::proportional(12.0), theme::text_dim());
}

/// The two spectra on one scale in Hz and dB.
fn spectra(ui: &mut Ui, width: f32, height: f32, rate: u32, up: u32, before: &[f32], after: &[f32]) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 2.0, ui.visuals().extreme_bg_color);
    let top = f64::from(rate * up) / 2.0;
    let (low, high) = (-110.0f32, 0.0f32);
    let y = |db: f32| rect.bottom() - ((db.clamp(low, high) - low) / (high - low)) * rect.height();
    for db in [-20.0, -40.0, -60.0, -80.0, -100.0] {
        painter.line_segment([Pos2::new(rect.left(), y(db)), Pos2::new(rect.right(), y(db))], Stroke::new(1.0, theme::text_faint().gamma_multiply(0.25)));
        painter.text(Pos2::new(rect.right() - 4.0, y(db)), egui::Align2::RIGHT_BOTTOM, format!("{db:.0} dB"), egui::FontId::proportional(10.0), theme::text_faint());
    }
    for (spectrum, nyquist, colour) in [(before, f64::from(rate) / 2.0, pick(0)), (after, top, pick(2))] {
        let points: Vec<Pos2> = spectrum.iter().enumerate().map(|(i, &db)| Pos2::new(rect.left() + ((i as f64 + 0.5) / spectrum.len() as f64 * nyquist / top) as f32 * rect.width(), y(db))).collect();
        painter.add(egui::Shape::line(points, Stroke::new(1.3, colour)));
    }
    painter.text(rect.left_top() + vec2(6.0, 4.0), egui::Align2::LEFT_TOP, crate::i18n::tf!("Spectrum, 0 to {} Hz", top as u32), egui::FontId::proportional(12.0), theme::text_dim());
}

/// One of the theme's colours.
fn pick(i: usize) -> Color32 {
    theme::rainbow()[i % 6]
}
