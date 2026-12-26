//! The box that makes samples of a synthesizer's sound: from the synthesizer's own tab, for a song, the library or as
//! files; and from a tracker's sample menu, of any sound there is. Whatever's chosen is made at once in a thread of
//! its own, so its size and how well it loops are there to see, and it can be heard, before it goes anywhere.

use super::*;
use crate::fm::patch::Patch;
use crate::fm::sounds;
use crate::i18n::{tf, tr};
use crate::sound_pitch::midi_name;
use crate::synth::sampler::{How, Made, Shape, make};
use crate::synth::{file, library, syx};
use crate::tracker::doc::{KEY_OFF, Module, Step, Target};
use egui::{ComboBox, DragValue, RichText};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

/// No document's number: what's heard from here isn't a tab's song.
const NOBODYS: u64 = u64::MAX;
/// What's chosen is left this long before it's made, so that a number being dragged isn't made at every step.
const SETTLED: Duration = Duration::from_millis(if cfg!(test) { 0 } else { 300 });

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum To {
    /// The song in the tab with this number.
    Song(u64),
    Library,
    Files,
}

/// Samples being made. It's told to stop when it's let go of.
struct Job {
    stop: Arc<AtomicBool>,
    answer: Receiver<Option<Made>>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

pub struct SampleMaker {
    patch: Patch,
    pub name: String,
    /// Any sound can be chosen, and not only the one it was opened for.
    choose: bool,
    groups: Vec<library::Group>,
    bank: Option<syx::Bank>,
    pub to: To,
    /// Which instrument of the song.
    pub slot: usize,
    pub how: How,
    /// What's being made or has been, to see when something's changed.
    wanted: Option<(Patch, How, String)>,
    changed: Instant,
    job: Option<Job>,
    pub made: Option<Made>,
    pub said: String,
}

impl SampleMaker {
    fn new(patch: Patch, name: String, choose: bool, to: To, shape: Shape, slot: usize) -> SampleMaker {
        let groups = if choose { library::read(&library::folder()) } else { Vec::new() };
        SampleMaker { patch, name, choose, groups, bank: None, to, slot, how: How::usual(shape), wanted: None, changed: Instant::now(), job: None, made: None, said: String::new() }
    }

    /// Has it made again if anything's been changed, and takes it when it's done.
    fn look_after(&mut self) {
        let now = (self.patch.clone(), self.how.clone(), self.name.clone());
        if self.wanted.as_ref() != Some(&now) {
            (self.wanted, self.changed) = (Some(now), Instant::now());
            (self.job, self.made) = (None, None);
        } else if self.made.is_none() && self.job.is_none() && self.changed.elapsed() >= SETTLED && self.said.is_empty() {
            let (patch, how, name) = now;
            let (tell, answer) = channel();
            let stop = Arc::new(AtomicBool::new(false));
            let told = stop.clone();
            let began = std::thread::Builder::new().name("samples".into()).spawn(move || drop(tell.send(make(&patch, &name, &how, &told))));
            match began {
                Ok(_) => self.job = Some(Job { stop, answer }),
                Err(e) => self.said = e.to_string(),
            }
        }
        match self.job.as_ref().map(|job| job.answer.try_recv()) {
            Some(Ok(made)) => (self.job, self.made) = (None, made),
            Some(Err(TryRecvError::Disconnected)) => {
                self.job = None;
                self.said = tr("Something went wrong in making the samples of this sound.").to_string();
            }
            _ => {}
        }
    }

    pub fn is_making(&self) -> bool {
        self.made.is_none() && self.said.is_empty()
    }

    fn choose_sound(&mut self, patch: Patch, name: String) {
        (self.patch, self.name) = (patch, name);
        self.said.clear();
    }

    /// Ours, the person's own, a file's, or a DX7's.
    fn sounds_menu(&mut self, ui: &mut Ui) {
        let mut open = false;
        let mut chosen = None;
        ComboBox::from_id_salt("sampled-sound").width(240.0).height(360.0).selected_text(&self.name).show_ui(ui, |ui| {
            let heading = |ui: &mut Ui, words: &str| drop(ui.label(RichText::new(words).color(theme::text_dim())));
            heading(ui, tr("Limoniter's"));
            for (sound, patch) in sounds::ALL.iter().zip(sounds::patches().iter()) {
                if ui.selectable_label(sound.name() == self.name, sound.name()).clicked() {
                    chosen = Some((patch.clone(), sound.name().to_string()));
                }
            }
            for group in &self.groups {
                heading(ui, if group.name.is_empty() { tr("Yours") } else { &group.name });
                for (name, path) in &group.sounds {
                    if ui.selectable_label(*name == self.name, name).clicked() {
                        match file::load(path) {
                            Ok(read) => chosen = Some((read.patch, name.clone())),
                            Err(why) => self.said = why,
                        }
                    }
                }
            }
            if let Some(bank) = &self.bank {
                heading(ui, &bank.name);
                for voice in &bank.voices {
                    let name = voice.name();
                    if ui.selectable_label(name == self.name, &name).clicked() {
                        chosen = Some((voice.patch().0, name));
                    }
                }
            }
        });
        if ui.button(tr("Open\u{2026}")).on_hover_text(tr("A sound's own file, or a DX7's sounds")).clicked() {
            open = true;
        }
        if let Some((patch, name)) = chosen {
            self.choose_sound(patch, name);
        }
        if open && let Some(path) = crate::sys_dialogs::file_dialog().set_title(tr("Open a sound")).add_filter(tr("Synthesizer sounds"), &["limfm", "syx", "SYX"]).pick_file() {
            self.open_file(&path);
        }
    }

    pub fn open_file(&mut self, path: &Path) {
        if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("syx")) {
            match syx::load(path) {
                Ok(bank) => {
                    if let Some(voice) = bank.voices.first() {
                        self.choose_sound(voice.patch().0, voice.name());
                    }
                    self.bank = Some(bank);
                }
                Err(why) => self.said = why,
            }
        } else {
            match file::load(path) {
                Ok(read) => self.choose_sound(read.patch, read.name),
                Err(why) => self.said = why,
            }
        }
    }

    fn choices(&mut self, ui: &mut Ui) {
        let how = &mut self.how;
        let key = |ui: &mut Ui, value: &mut u8, range: std::ops::RangeInclusive<u8>| ui.add(DragValue::new(value).range(range).speed(0.15).custom_formatter(|n, _| midi_name(n as i32)).custom_parser(|t| (0..128).find(|n| midi_name(*n).eq_ignore_ascii_case(t.trim())).map(f64::from)));
        if how.shape != Shape::Files {
            ui.label(if how.shape == Shape::Amiga { tr("The song's C-2 plays") } else { tr("The song's C-4 plays") });
            ui.horizontal(|ui| {
                let before = how.middle;
                key(ui, &mut how.middle, 24..=96).on_hover_text(tr("Which of the synthesizer's notes it is. Lower suits a bass"));
                if how.shape == Shape::Amiga {
                    how.low = (i16::from(how.low) + i16::from(how.middle) - i16::from(before)).clamp(12, 119) as u8;
                }
            });
            ui.end_row();
        }
        if how.shape == Shape::Amiga {
            ui.label(tr("Sampled at"));
            let names = [(0u8, "C-2"), (7, "G-2"), (12, "C-3"), (16, "E-3"), (21, "A-3")];
            let now = how.low.saturating_sub(how.middle);
            let words = |up: u8, name: &str, how: &How| tf!("{}: {} Hz", name, How { low: how.middle + up, ..how.clone() }.rate_of(how.middle + up).round());
            let shown = names.iter().find(|(up, _)| *up == now).map_or_else(String::new, |(up, name)| words(*up, name, how));
            ComboBox::from_id_salt("sampled-at").selected_text(shown).show_ui(ui, |ui| {
                for (up, name) in names {
                    let label = words(up, name, how);
                    if ui.selectable_label(now == up, label).clicked() {
                        how.low = how.middle + up;
                    }
                }
            })
            .response
            .on_hover_text(tr("A higher note is brighter and takes more room. An Amiga song has one sample for every key, so keys far from this one sound faster or slower than the synthesizer's"));
        } else {
            ui.label(tr("Notes sampled"));
            ui.horizontal(|ui| {
                key(ui, &mut how.low, 12..=108);
                ui.label(tr("to"));
                key(ui, &mut how.high, 12..=108);
                how.high = how.high.max(how.low);
                ui.label(tr("every"));
                ui.add(DragValue::new(&mut how.apart).range(1..=24).speed(0.1).suffix(tr(" semitones")));
            });
        }
        ui.end_row();
        ui.label(tr("How hard it's struck"));
        ui.add(egui::Slider::new(&mut how.velocity, 1..=127));
        ui.end_row();
        ui.label(tr("The longest a sample is"));
        ui.add(egui::Slider::new(&mut how.seconds, 0.2..=8.0).step_by(0.1).suffix(tr(" seconds")));
        ui.end_row();
        if how.shape != Shape::Amiga {
            ui.label(tr("Samples a second"));
            ComboBox::from_id_salt("sampled-rate").selected_text(how.rate.to_string()).show_ui(ui, |ui| {
                for rate in [11_025, 22_050, 32_000, 44_100, 48_000] {
                    ui.selectable_value(&mut how.rate, rate, rate.to_string());
                }
            });
            ui.end_row();
        }
        ui.label("");
        ui.checkbox(&mut how.loops, tr("Loop the sounds that hold"));
        ui.end_row();
        ui.label("");
        ui.checkbox(&mut how.no_effects, tr("Leave out the phaser, the chorus, the echo and the reverb")).on_hover_text(tr("They rarely come round to where they were, so a sound loops better without them"));
        ui.end_row();
        ui.label("");
        ui.checkbox(&mut how.no_copies, tr("Leave out the doubling")).on_hover_text(tr("Detuned copies beat together slowly, and a loop has to wait for them to come round"));
        ui.end_row();
    }

    fn results(&self, ui: &mut Ui) {
        let Some(made) = &self.made else {
            if self.said.is_empty() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(tf!("Making the samples. They'll come to {} at most.", size(self.how.at_most())));
                });
            }
            return;
        };
        let sizes = match made.samples.len() {
            1 => tf!("One sample, {}.", size(made.bytes())),
            n => tf!("{} samples, {}.", n, size(made.bytes())),
        };
        ui.strong(sizes);
        for (words, wrong) in made.words() {
            ui.label(if wrong { RichText::new(format!("\u{26A0} {words}")).color(theme::accent()) } else { RichText::new(words) });
        }
        if made.how.shape == Shape::Amiga {
            ui.label(RichText::new(tr("What an Amiga song loses: a looped sound goes on until the track's next note or a volume of 0, as there's no note off to play its release; and every key is this one sample, in 8 bits.")).color(theme::text_dim()));
        }
    }
}

fn size(bytes: usize) -> String {
    if bytes < 1 << 20 { tf!("{} KB", (bytes as f64 / 1024.0).ceil()) } else { tf!("{} MB", format!("{:.1}", bytes as f64 / f64::from(1 << 20))) }
}

/// A little tune on the samples: three notes over the keyboard, and then a held one let go.
fn tune(made: &Made) -> Option<Module> {
    let amiga = made.how.shape == Shape::Amiga;
    let mut m = Module::new(if amiga { Target::Amiga(4) } else { Target::Pc(4) });
    // Files are heard as an instrument of a PC song.
    if amiga { m.slots[0] = made.slot()? } else { m.instruments[0] = made.instrument(125)? }
    let middle = made.samples.get(made.samples.len() / 2)?.key;
    let middle = made.how.note_of(middle).unwrap_or(if amiga { 13 } else { 49 });
    let most = m.target.caps().max_note;
    for (row, up) in [(0, 0), (6, 4), (12, 7), (18, 0)] {
        let note = if middle + up <= most { middle + up } else { middle };
        m.patterns[0].steps[row * 4] = Step { note, sample: 1, ..Step::default() };
    }
    m.patterns[0].steps[42 * 4] = if amiga { Step { effect: 0xC, ..Step::default() } } else { Step { note: KEY_OFF, ..Step::default() } };
    Some(m)
}

impl Limoniter {
    /// From the synthesizer's tab: the sound as it is there.
    pub(super) fn make_samples(&mut self, index: usize) {
        let Some(tab) = self.docs[index].synth.as_deref() else { return };
        let (patch, name) = (tab.patch().clone(), tab.name().to_string());
        // The song last opened, if there is one: that's what most would be for.
        let song = self.docs.iter().rev().find_map(|d| d.tracker.as_ref().map(|t| (d.id, t)));
        let maker = match song {
            Some((id, tab)) => SampleMaker::new(patch, name, false, To::Song(id), shape_for(tab), first_empty(tab)),
            None => SampleMaker::new(patch, name, false, To::Library, Shape::Files, 1),
        };
        self.sample_maker = Some(Box::new(maker));
    }

    /// From a tracker's sample menu: any sound, for the slot that's chosen.
    pub(super) fn sample_from_synth(&mut self, index: usize) {
        let Some(tab) = self.docs[index].tracker.as_ref() else { return };
        let (patch, name) = (sounds::patches()[0].clone(), sounds::ALL[0].name().to_string());
        self.sample_maker = Some(Box::new(SampleMaker::new(patch, name, true, To::Song(self.docs[index].id), shape_for(tab), tab.editor.sample.max(1))));
    }

    /// The box, over whichever tab is in front.
    pub(super) fn sample_maker_window(&mut self, ctx: &egui::Context) {
        let Some(mut maker) = self.sample_maker.take() else { return };
        // The song may have been closed since.
        if let To::Song(id) = maker.to
            && !self.docs.iter().any(|d| d.id == id && d.tracker.is_some())
        {
            (maker.to, maker.how) = (To::Library, How::usual(Shape::Files));
        }
        maker.look_after();
        let (mut open, mut go, mut hear) = (true, false, false);
        let songs: Vec<(u64, String, Shape, usize, usize)> = self.docs.iter().filter_map(|d| d.tracker.as_ref().map(|t| (d.id, d.name(), shape_for(t), first_empty(t), t.editor.module.slot_count()))).collect();
        let hearing = self.music.as_ref().is_some_and(|m| m.belongs_to(NOBODYS) && m.sounding());
        crate::fit::Dialog::new(if maker.choose { tr("A sample from the synthesizer") } else { tr("Make samples") }).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).default_width(520.0).show(ctx, |ui| {
            ui.set_max_width(520.0);
            egui::Grid::new("sample-maker").num_columns(2).spacing([14.0, 7.0]).show(ui, |ui| {
                ui.label(tr("The sound"));
                ui.horizontal(|ui| {
                    if maker.choose {
                        maker.sounds_menu(ui);
                    } else {
                        ui.strong(&maker.name);
                    }
                });
                ui.end_row();
                ui.label(tr("For"));
                ui.horizontal(|ui| destination(ui, &mut maker, &songs));
                ui.end_row();
                maker.choices(ui);
            });
            ui.separator();
            maker.results(ui);
            if let To::Song(id) = maker.to
                && let Some(name) = self.docs.iter().find(|d| d.id == id).and_then(|d| d.tracker.as_ref()).filter(|t| t.slot_has_sample(maker.slot)).map(|t| t.editor.module.slot_name(maker.slot))
            {
                ui.label(RichText::new(tf!("It takes the place of instrument {}, {}. Undo in the song brings that back.", format!("{:02}", maker.slot), if name.is_empty() { tr("which has no name").to_string() } else { name })).color(theme::text_dim()));
            }
            if !maker.said.is_empty() {
                ui.label(RichText::new(&maker.said).color(theme::accent()));
            }
            ui.separator();
            ui.horizontal(|ui| {
                let ready = maker.made.is_some();
                hear = ui.add_enabled(ready || hearing, egui::Button::new(if hearing { tr("Stop") } else { tr("Hear it") })).on_hover_text(tr("The samples themselves, as a song plays them")).clicked();
                let words = match maker.to {
                    To::Song(_) => tr("Put it in the song"),
                    To::Library => tr("Add to the library"),
                    To::Files => tr("Save as WAV files\u{2026}"),
                };
                go = ui.add_enabled(ready, egui::Button::new(words)).clicked();
            });
        });
        if hear {
            self.hear_samples(&mut maker, hearing);
        }
        let mut done = false;
        if go && let Some(made) = maker.made.clone() {
            match self.put_samples(&made, maker.to, maker.slot) {
                Ok(true) => done = true,
                Ok(false) => {}
                Err(why) => maker.said = why,
            }
        }
        if maker.is_making() || hearing {
            ctx.request_repaint_after(Duration::from_millis(60));
        }
        if open && !done {
            if self.sample_maker.is_none() {
                self.sample_maker = Some(maker);
            }
        } else if hearing {
            self.music = None;
        }
    }

    fn hear_samples(&mut self, maker: &mut SampleMaker, stop: bool) {
        if self.music.as_ref().is_some_and(|m| m.belongs_to(NOBODYS)) {
            self.music = None;
        }
        // Tests never open a sound device.
        if stop || cfg!(test) {
            return;
        }
        let Some(song) = maker.made.as_ref().and_then(tune) else { return };
        self.music = None;
        match song.to_song().and_then(|song| music_host::Music::start_song(NOBODYS, Arc::new(song), (0, 0), &[], false)) {
            Ok(music) => self.music = Some(music),
            Err(why) => maker.said = why,
        }
    }

    /// Puts them where they're for. False if it was thought better of, or the library has to be given a place first.
    fn put_samples(&mut self, made: &Made, to: To, slot: usize) -> Result<bool, String> {
        match to {
            To::Song(id) => {
                let Some(tab) = self.docs.iter_mut().find(|d| d.id == id).and_then(|d| d.tracker.as_deref_mut()) else { return Err(tr("The song has been closed.").to_string()) };
                tab.editor.sample = slot.clamp(1, tab.editor.module.slot_count());
                if tab.editor.module.target.is_amiga() {
                    tab.editor.load_sample(made.slot().ok_or_else(String::new)?);
                } else {
                    let instrument = made.instrument(tab.editor.module.tempo).ok_or_else(String::new)?;
                    tab.editor.change_sample(|m, n| {
                        if let Some(place) = n.checked_sub(1).and_then(|i| m.instruments.get_mut(i)) {
                            *place = instrument;
                        }
                    });
                }
                tab.said = tf!("{} is instrument {}.", made.name, format!("{:02}", tab.editor.sample));
                let (said, number) = (tab.said.clone(), tab.editor.sample);
                let _ = number;
                self.synth_told(said);
                Ok(true)
            }
            To::Library => {
                if !self.library_ready() {
                    self.ask_library_setup(instrument_library_host::Then::Nothing);
                    return Err(tr("Set up the sample library first, and then add them.").to_string());
                }
                let library = self.library();
                library.ensure()?;
                let files = made.files();
                // Several go in a folder of their own.
                let folder = if files.len() > 1 { library.new_folder(Path::new(""), &made.name)? } else { PathBuf::new() };
                for file in &files {
                    library.save(&folder, file)?;
                }
                self.synth_told(if files.len() > 1 { tf!("{} samples are in the library, in the folder {}.", files.len(), folder.display()) } else { tf!("{} is in the sample library.", made.name) });
                Ok(true)
            }
            To::Files => {
                let stem = library::file_name(&made.name);
                let stem = stem.trim_end_matches(".limfm");
                let Some(path) = crate::sys_dialogs::file_dialog().set_title(tr("Save the samples as WAV")).set_file_name(format!("{stem}.wav")).add_filter("WAV", &["wav"]).save_file() else { return Ok(false) };
                let saved = write_files(made, &path)?;
                self.synth_told(if saved == 1 { tf!("Saved {}.", path.display()) } else { tf!("Saved {} files beside {}.", saved, path.display()) });
                Ok(true)
            }
        }
    }

    /// Said in the synthesizer's tab, if that's what's in front.
    fn synth_told(&mut self, what: String) {
        if let Some(tab) = self.synth_tab() {
            tab.said = Some((what, false));
        }
    }

    /// For a picture: the box with a sound chosen, made before it's drawn.
    pub(super) fn sample_maker_screenshot_step(&mut self, value: &str) {
        let index = self.active;
        if self.docs[index].tracker.is_some() { self.sample_from_synth(index) } else { self.make_samples(index) }
        let Some(maker) = &mut self.sample_maker else { return };
        if let Some(at) = value.parse::<usize>().ok().filter(|at| maker.choose && *at < sounds::ALL.len()) {
            maker.choose_sound(sounds::patches()[at].clone(), sounds::ALL[at].name().to_string());
        }
        maker.wanted = Some((maker.patch.clone(), maker.how.clone(), maker.name.clone()));
        maker.made = make(&maker.patch, &maker.name, &maker.how, &AtomicBool::new(false));
    }
}

/// One file by the name given, or one for each key, with its name at the end. Nothing of those is written over.
fn write_files(made: &Made, path: &Path) -> Result<usize, String> {
    let files = made.files();
    let wrong = |path: &Path, e: std::io::Error| tf!("Couldn't save {}: {}", path.display(), e);
    let path = if path.extension().is_none() { path.with_extension("wav") } else { path.to_path_buf() };
    if let [one] = files.as_slice() {
        std::fs::write(&path, one.to_wav()).map_err(|e| wrong(&path, e))?;
        return Ok(1);
    }
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let paths: Vec<PathBuf> = made.samples.iter().map(|s| path.with_file_name(format!("{stem} {}.wav", midi_name(s.key.into())))).collect();
    if let Some(there) = paths.iter().find(|p| p.exists()) {
        return Err(tf!("There's a file called {} already. Choose another name.", there.display()));
    }
    for (file, path) in files.iter().zip(&paths) {
        std::fs::write(path, file.to_wav()).map_err(|e| wrong(path, e))?;
    }
    Ok(files.len())
}

fn destination(ui: &mut Ui, maker: &mut SampleMaker, songs: &[(u64, String, Shape, usize, usize)]) {
    let (before, shape) = (maker.to, maker.how.shape);
    let song = songs.iter().find(|s| To::Song(s.0) == maker.to);
    if maker.choose {
        ui.label(song.map_or("", |s| &s.1));
    } else {
        let words = match maker.to {
            To::Song(_) => song.map_or_else(String::new, |s| s.1.clone()),
            To::Library => tr("The sample library").to_string(),
            To::Files => tr("WAV files").to_string(),
        };
        ComboBox::from_id_salt("samples-for").width(200.0).selected_text(words).show_ui(ui, |ui| {
            for (id, name, ..) in songs {
                ui.selectable_value(&mut maker.to, To::Song(*id), name);
            }
            ui.selectable_value(&mut maker.to, To::Library, tr("The sample library"));
            ui.selectable_value(&mut maker.to, To::Files, tr("WAV files"));
        });
    }
    if let Some((_, _, shape, empty, _)) = songs.iter().find(|s| To::Song(s.0) == maker.to).filter(|_| maker.to != before) {
        maker.slot = *empty;
        if *shape != maker.how.shape {
            maker.how = How::usual(*shape);
        }
    } else if maker.to != before && shape != Shape::Files {
        maker.how = How::usual(Shape::Files);
    }
    if let Some((.., most)) = songs.iter().find(|s| To::Song(s.0) == maker.to) {
        ui.label(tr("instrument"));
        ui.add(DragValue::new(&mut maker.slot).range(1..=*most).speed(0.1).custom_formatter(|n, _| format!("{n:02}")));
    }
}

fn shape_for(tab: &tracker_screen::TrackerTab) -> Shape {
    if tab.editor.module.target.is_amiga() { Shape::Amiga } else { Shape::Pc }
}

/// The song's first instrument with nothing in it, or the one that's chosen.
pub(super) fn first_empty(tab: &tracker_screen::TrackerTab) -> usize {
    (1..=tab.editor.module.slot_count()).find(|n| !tab.slot_has_sample(*n)).unwrap_or(tab.editor.sample.max(1))
}

#[cfg(test)]
#[path = "sample_maker_tests.rs"]
mod tests;
