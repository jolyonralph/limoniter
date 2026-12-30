//! Between the piano roll and the tracker: the box that makes a module of a song, which says what would be lost before
//! anything's made, and a module's notes opened in the piano roll.

use super::*;
use crate::i18n::{tf, tr};
use crate::midi_arrange::{Options, Target};
use crate::midi_doc::MidiSong;
use crate::midi_module::Look;
use crate::midi_play::studio::Fonts;
use crate::roll::RollTab;
use crate::tracker::doc::Module;
use crate::tracker::ops::Editor;
use crate::tracker::play::notes::to_roll;
use egui::{ComboBox, RichText};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

const ROWS: [u8; 9] = [0, 2, 3, 4, 6, 8, 12, 16, 24];

enum Answer {
    Look(Box<Look>),
    Made(Box<Result<Option<Module>, String>>),
}

/// Work in a thread of its own, which is told to stop when this is let go of.
struct Job {
    stop: Arc<AtomicBool>,
    answer: Receiver<Answer>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Job {
    fn start(work: impl FnOnce(&AtomicBool) -> Answer + Send + 'static) -> Result<Job, String> {
        let (tell, answer) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let told = stop.clone();
        std::thread::Builder::new().name("module".into()).spawn(move || drop(tell.send(work(&told)))).map_err(|e| e.to_string())?;
        Ok(Job { stop, answer })
    }
}

pub struct ModuleMaker {
    song: Arc<MidiSong>,
    name: String,
    /// The folder the song's in, where its SoundFonts may be.
    beside: Option<PathBuf>,
    fonts: Fonts,
    pub options: Options,
    /// What it would be with the options it was looked at with.
    pub look: Option<Arc<Look>>,
    looked: Option<Options>,
    job: Option<Job>,
    making: bool,
    pub said: String,
}

impl ModuleMaker {
    fn new(tab: &RollTab, name: String) -> ModuleMaker {
        let beside = tab.path().and_then(Path::parent).map(Path::to_path_buf);
        // The rows and the target last chosen for MIDI files, as it's the same choice.
        let options = Options { channels: 0xFFFF, ..crate::midi_song::chosen().options };
        ModuleMaker { song: Arc::new(tab.song().clone()), name, beside, fonts: tab.playing.fonts.afresh(), options, look: None, looked: None, job: None, making: false, said: String::new() }
    }

    fn work(&mut self, work: impl FnOnce(&AtomicBool) -> Answer + Send + 'static) {
        match Job::start(work) {
            Ok(job) => self.job = Some(job),
            Err(why) => self.said = why,
        }
    }

    /// Looks again if anything's been chosen, and takes what's been done. The module, once it's made.
    fn look_after(&mut self) -> Option<Module> {
        if self.looked.as_ref() != Some(&self.options) && !self.making {
            self.looked = Some(self.options.clone());
            self.said.clear();
            let (song, options, mut fonts, beside) = (self.song.clone(), self.options.clone(), self.fonts.afresh(), self.beside.clone());
            self.work(move |_| Answer::Look(Box::new(Look::new(&song, &options, &mut fonts, beside.as_deref()))));
        }
        let answer = match self.job.as_ref()?.answer.try_recv() {
            Ok(answer) => answer,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => {
                (self.job, self.making) = (None, false);
                self.said = tr("Something went wrong in making the module.").to_string();
                return None;
            }
        };
        (self.job, self.making) = (None, false);
        match answer {
            Answer::Look(look) => self.look = Some(Arc::from(look)),
            Answer::Made(made) => match *made {
                Ok(made) => return made,
                Err(why) => self.said = why,
            },
        }
        None
    }

    fn is_ready(&self) -> bool {
        self.job.is_none() && self.look.as_ref().is_some_and(|l| !l.is_empty())
    }

    pub fn make(&mut self) {
        let Some(look) = self.look.clone() else { return };
        let name = self.name.clone();
        self.making = true;
        self.work(move |stop| Answer::Made(Box::new(look.make(&name, stop))));
    }

    fn choices(&mut self, ui: &mut Ui) {
        let rows_words = |rows: u8| if rows == 0 { tr("Chosen by the music").to_string() } else { tf!("{} rows to a beat", rows) };
        ui.label(tr("Made for"));
        ComboBox::from_id_salt("module-target").width(220.0).selected_text(tr(self.options.target.label())).show_ui(ui, |ui| {
            for t in Target::ALL {
                ui.selectable_value(&mut self.options.target, t, tr(t.label()));
            }
        });
        ui.end_row();
        ui.label(tr("Rows"));
        ComboBox::from_id_salt("module-rows").width(220.0).selected_text(rows_words(self.options.rows_per_beat)).show_ui(ui, |ui| {
            for rows in ROWS {
                ui.selectable_value(&mut self.options.rows_per_beat, rows, rows_words(rows));
            }
        });
        ui.end_row();
        ui.label(tr("Quantising"));
        let mut percent = (self.options.quantise * 100.0).round();
        let slider = ui.add(egui::Slider::new(&mut percent, 0.0..=100.0).suffix("%")).on_hover_text(tr("100% puts every note on a row; less keeps some of how it was played, with note delays"));
        if slider.changed() {
            self.options.quantise = percent / 100.0;
        }
        ui.end_row();
    }

    fn losses(&self, ui: &mut Ui) {
        let Some(look) = &self.look else {
            ui.spinner();
            return;
        };
        if look.is_empty() {
            ui.label(tr("There are no notes to put in a module."));
            return;
        }
        ui.label(tf!("{} tracks, {} patterns of 64 rows, {} rows to a beat, {} instruments.", look.tracks, look.patterns, look.rows_per_beat(), look.instruments()));
        ui.label(RichText::new(tr("What's lost")).strong());
        egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
            if look.lost.is_empty() {
                ui.label(tr("Nothing that can be heard."));
            }
            for line in &look.lost {
                ui.label(format!("\u{2022} {line}"));
            }
        });
    }
}

impl Limoniter {
    /// From the piano roll: the box that makes a module of its song.
    pub(super) fn make_module(&mut self, index: usize) {
        let name = self.docs[index].name();
        let Some(tab) = self.docs[index].roll.as_deref() else { return };
        let stem = Path::new(&name).file_stem().map_or_else(|| name.clone(), |s| s.to_string_lossy().into_owned());
        self.module_maker = Some(Box::new(ModuleMaker::new(tab, stem)));
    }

    pub(super) fn module_maker_window(&mut self, ctx: &egui::Context) {
        let Some(mut maker) = self.module_maker.take() else { return };
        if let Some(module) = maker.look_after() {
            let lost = maker.look.as_ref().map_or(0, |l| l.lost.len());
            let said = if lost == 0 { tr("Made from the piano roll's song.").to_string() } else { tr("Made from the piano roll's song, without what the box said would be lost.").to_string() };
            self.open_tracker(Editor::new(module), None, Some(format!("{}.x", maker.name)), Some(said));
            return;
        }
        let (mut open, mut cancel) = (true, false);
        crate::fit::Dialog::new(tr("Make a module")).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).default_width(520.0).show(ctx, |ui| {
            ui.set_max_width(520.0);
            ui.label(tf!("{} as a song for the tracker, with each track's own instrument in it.", maker.name));
            ui.add_enabled_ui(!maker.making, |ui| egui::Grid::new("module-maker").num_columns(2).spacing([14.0, 7.0]).show(ui, |ui| maker.choices(ui)));
            ui.separator();
            maker.losses(ui);
            if !maker.said.is_empty() {
                ui.label(RichText::new(&maker.said).color(theme::problem_mark()));
            }
            ui.separator();
            ui.horizontal(|ui| {
                if ui.add_enabled(maker.is_ready(), egui::Button::new(tr("Make it"))).on_hover_text(tr("It opens in the tracker in a tab of its own, and this song's left as it is")).clicked() {
                    maker.make();
                }
                cancel = ui.button(tr("Cancel")).clicked();
                if maker.making {
                    ui.spinner();
                    ui.label(tr("Making the instruments"));
                }
            });
        });
        if maker.job.is_some() {
            ctx.request_repaint_after(Duration::from_millis(60));
        }
        if open && !cancel {
            self.module_maker = Some(maker);
        }
    }

    /// The song in the tracker in front, or the module that's shown by its preview, as a song for the piano roll.
    pub(super) fn module_in_roll(&mut self) {
        let name = self.docs[self.active].name();
        let opened = match self.docs[self.active].tracker.as_deref() {
            Some(tab) => Ok((tab.editor.module.clone(), None)),
            None => Module::open(&self.front_bytes(), &name),
        };
        let made = opened.and_then(|(module, said)| {
            let (song, mut lost) = to_roll(&module, &name)?;
            // An .s3m or .it has been through the tracker's own format, which has fewer things in it.
            if said.is_some() {
                lost.insert(0, tf!("{} was read as a FastTracker 2 module, which doesn't have everything it has.", name));
            }
            Ok((song, lost))
        });
        match made {
            Ok((song, lost)) => {
                let stem = Path::new(&name).file_stem().map_or_else(|| name.clone(), |s| s.to_string_lossy().into_owned());
                let mut tab = RollTab::new(song, None, stem);
                tab.said = Some(if lost.is_empty() { (tf!("The notes and instruments of {}.", name), false) } else { (lost.join(" "), true) });
                self.silence_music();
                self.open_roll(tab);
            }
            Err(why) => self.message("Piano roll", why),
        }
    }

    /// For a picture: the box as it is once it has looked.
    pub(super) fn module_maker_screenshot_step(&mut self, value: &str) {
        let index = self.active;
        self.make_module(index);
        let Some(maker) = &mut self.module_maker else { return };
        if let Some(target) = Target::from_key(value) {
            maker.options.target = target;
        }
        maker.looked = Some(maker.options.clone());
        maker.look = Some(Arc::new(Look::new(&maker.song, &maker.options, &mut maker.fonts, None)));
    }
}

#[cfg(test)]
#[path = "roll_module_host_tests.rs"]
mod tests;
