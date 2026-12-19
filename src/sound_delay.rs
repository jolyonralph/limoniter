//! Settings, Sound, Measure the delay: how long a key takes to be heard, so anyone can see whether playing live will
//! feel right on their computer. Silent test notes are sent through the sound engine at each block size the system
//! allows, then the person can press keys and hear a click for each. It stops when its page is left.

use crate::engine::delay::{self, AIM_MS, Report, Row, figures};
use crate::engine::instrument::{Part, Sine};
use crate::engine::speakers::Speakers;
use crate::i18n::{tf, tr};
use crate::midi_in::{Hold, Plan, Playing};
use crate::theme;
use eframe::egui::{self, Button, Context, Event, Key, RichText, Ui};
use std::time::{Duration, Instant};

/// Test notes sent at each size, and how long the speakers have to settle first.
const NOTES: usize = 40;
const SETTLE: Duration = Duration::from_millis(400);
/// How long a size is given before going on with the answers there are.
const ENOUGH: Duration = Duration::from_secs(4);
/// Keys remembered, so holding the test open all day doesn't grow.
const KEYS: usize = 200;

#[derive(Default)]
enum Doing {
    #[default]
    Nothing,
    Measuring {
        size: Option<u32>,
        begun: Instant,
        sent: usize,
        next: Instant,
        /// The sizes still to come, the next one last.
        rest: Vec<u32>,
        /// Whether `rest` is still to be filled, once the system has said what it allows.
        all: bool,
    },
    Listening,
}

#[derive(Default)]
pub struct Tester {
    doing: Doing,
    /// While keys are listened for, the MIDI keyboards' notes too. Before the speakers, so they leave first.
    midi: Option<(Playing, Hold)>,
    speakers: Option<Speakers>,
    report: Option<Report>,
    trouble: Option<String>,
    /// The block size the keys are played at.
    size: Option<u32>,
    /// Whether its row was drawn since the last frame began.
    drawn: bool,
}

impl Tester {
    /// Whether it has the speakers.
    pub fn sounding(&self) -> bool {
        self.speakers.is_some()
    }

    pub fn stop(&mut self) {
        self.doing = Doing::Nothing;
        self.midi = None;
        self.speakers = None;
    }

    fn open(&mut self, size: Option<u32>) -> Result<(), String> {
        // The last ones close first: two streams at once would be another thing than is being measured.
        self.midi = None;
        self.speakers = None;
        self.speakers = Some(Speakers::open(vec![Part::new(Sine::click())], size)?);
        Ok(())
    }

    /// Makes the report about the device that's open, keeping what it has if it's the same one.
    fn report_on_device(&mut self) {
        let Some(s) = &self.speakers else { return };
        if self.report.as_ref().is_none_or(|r| r.device != s.device || r.rate != s.rate) {
            self.report = Some(Report { device: s.device.clone(), rate: s.rate, channels: s.channels, choice: s.choice, ..Report::default() });
        }
    }

    fn measure(&mut self, size: Option<u32>, rest: Vec<u32>, all: bool) {
        let opened = self.open(size);
        self.report_on_device();
        match opened {
            Ok(()) => {
                self.trouble = None;
                let now = Instant::now();
                self.doing = Doing::Measuring { size, begun: now, sent: 0, next: now + SETTLE, rest, all };
            }
            Err(e) if size.is_some() => {
                // A size the system says it allows and then refuses: that's worth knowing, and the rest go on.
                self.keep_row(Row { asked: size, trouble: Some(e), ..Row::default() });
                self.measure_next(rest);
            }
            Err(e) => {
                self.stop();
                self.trouble = Some(e);
            }
        }
    }

    fn measure_next(&mut self, mut rest: Vec<u32>) {
        match rest.pop() {
            Some(size) => self.measure(Some(size), rest, false),
            None => self.stop(),
        }
    }

    fn keep_row(&mut self, row: Row) {
        if let Some(report) = &mut self.report {
            match report.rows.iter_mut().find(|r| r.asked == row.asked) {
                Some(old) => *old = row,
                None => report.rows.push(row),
            }
        }
    }

    fn listen(&mut self) {
        match self.open(self.size) {
            Ok(()) => {
                self.trouble = None;
                self.report_on_device();
                if let Some(report) = &mut self.report {
                    report.keys.clear();
                    report.midi_keys.clear();
                    report.keys_at = self.size;
                }
                if let Some(s) = &self.speakers {
                    let (inputs, _) = crate::midi_keys::own_inputs();
                    self.midi = Some((inputs.play(s.remote.lines(), Some(s.clock()), Plan::Click), inputs.hold()));
                }
                self.doing = Doing::Listening;
            }
            Err(e) => {
                self.stop();
                self.trouble = Some(e);
            }
        }
    }

    /// At the start of each frame, before anything else looks at the keys: while it's listening, each key pressed is a
    /// click and goes no further. Escape stops it.
    pub fn take_keys(&mut self, ctx: &Context) {
        // Another page of Settings is showing: it mustn't go on taking keys from there.
        if !std::mem::take(&mut self.drawn) && !matches!(self.doing, Doing::Nothing) {
            self.stop();
        }
        if !matches!(self.doing, Doing::Listening) {
            return;
        }
        let pressed = keys_pressed(ctx);
        if pressed.contains(&Key::Escape) {
            self.stop();
            return;
        }
        if let Some(s) = &mut self.speakers {
            for _ in pressed {
                let now = s.now();
                s.remote.note_on_measured(0, 84, 110, now);
            }
        }
    }

    /// Sends the test notes and gathers their answers.
    fn go_on(&mut self, ctx: &Context) {
        let Some(s) = &mut self.speakers else { return };
        s.remote.tidy();
        if s.blocks.lost() {
            self.stop();
            self.trouble = Some(tr("The sound device stopped.").to_string());
            return;
        }
        match &mut self.doing {
            Doing::Nothing => {}
            Doing::Listening => {
                if let Some(report) = &mut self.report {
                    while let Some(answer) = s.remote.answer() {
                        let keys = if answer.from == 0 { &mut report.keys } else { &mut report.midi_keys };
                        if keys.len() == KEYS {
                            keys.remove(0);
                        }
                        keys.push(answer);
                    }
                }
                ctx.request_repaint_after(Duration::from_millis(15));
            }
            Doing::Measuring { size, begun, sent, next, rest, all } => {
                let now = Instant::now();
                if *sent < NOTES && now >= *next {
                    // Velocity 0 makes no sound, and takes the same road as any other note.
                    let stamp = s.now();
                    s.remote.note_on_measured(0, 84, 0, stamp);
                    *sent += 1;
                    // Unevenly spaced, so they don't fall at the same place in every block.
                    *next = now + Duration::from_millis(11 + (*sent as u64 * 7) % 13);
                }
                if (*sent == NOTES && now > *next + Duration::from_millis(250)) || begun.elapsed() > ENOUGH {
                    let answers = std::iter::from_fn(|| s.remote.answer()).collect();
                    let row = Row { asked: *size, block: s.blocks.sizes(), answers, ran_dry: s.blocks.ran_dry(), trouble: None };
                    let mut rest = std::mem::take(rest);
                    if *all {
                        rest = delay::sizes(s.choice);
                    }
                    self.keep_row(row);
                    self.measure_next(rest);
                }
                ctx.request_repaint_after(Duration::from_millis(5));
            }
        }
    }

    pub fn draw(&mut self, ui: &mut Ui) {
        self.drawn = true;
        self.go_on(ui.ctx());
        let dim = |text: &str| egui::Label::new(RichText::new(text).color(theme::text_dim())).wrap();
        ui.add(dim(tr("How long a key takes to be heard, for playing music live. Limoniter sends silent test notes to the speakers and times them, at the system's own block size and at each other size it allows.")));
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            match &self.doing {
                Doing::Measuring { .. } => {
                    ui.label(RichText::new(tr("Measuring\u{2026}")).color(theme::accent()));
                    if ui.button(tr("Stop")).clicked() {
                        self.stop();
                    }
                }
                Doing::Listening => {
                    if ui.add(Button::selectable(true, tr("Press a key"))).clicked() {
                        self.stop();
                    }
                    ui.label(RichText::new(tr("Each key you press now makes a click, on a MIDI keyboard too. Escape stops it.")).color(theme::accent()));
                }
                Doing::Nothing => {
                    if ui.button(tr("Measure the delay")).clicked() {
                        self.measure(None, Vec::new(), true);
                    }
                    if ui.button(tr("Press a key")).on_hover_text(tr("Then press any keys, here or on a MIDI keyboard: each plays a short click, so you can feel the delay as well as read it")).clicked() {
                        self.listen();
                    }
                }
            }
            if let Some(report) = self.report.as_ref().filter(|r| r.any())
                && ui.button(tr("Copy")).on_hover_text(tr("Copies the figures as text")).clicked()
            {
                ui.ctx().copy_text(report.text());
            }
        });
        if let Some(trouble) = &self.trouble {
            ui.add(egui::Label::new(RichText::new(trouble).color(theme::problem_mark())).wrap());
        }
        let Some(report) = &self.report else { return };
        ui.add_space(4.0);
        ui.add(egui::Label::new(report.device_words()).wrap());
        ui.add(dim(&report.choice_words()));
        let mut chosen = None;
        for row in &report.rows {
            ui.add_space(6.0);
            let can_choose = report.rows.len() > 1 && row.trouble.is_none() && matches!(self.doing, Doing::Nothing);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(tf!("Block size asked for: {}", row.name())).strong());
                if can_choose && ui.radio(self.size == row.asked, tr("Use it for Press a key")).clicked() {
                    chosen = Some(row.asked);
                }
            });
            draw_row(ui, row, report.rate);
        }
        for words in report.key_words().into_iter().chain(report.midi_words()) {
            ui.add_space(6.0);
            ui.add(egui::Label::new(words).wrap());
        }
        if report.any() {
            ui.add_space(6.0);
            ui.add(dim(&tf!("For playing live, Limoniter aims for under {:.0} ms.", AIM_MS)));
            ui.add(dim(delay::not_counted()));
            if !report.midi_keys.is_empty() {
                ui.add(dim(delay::midi_not_counted()));
            }
        }
        if let Some(size) = chosen {
            self.size = size;
        }
    }

    /// Listening for keys, with no speakers.
    #[cfg(test)]
    pub fn listening_for_test() -> Tester {
        Tester { doing: Doing::Listening, drawn: true, ..Tester::default() }
    }

    #[cfg(test)]
    pub fn listens(&self) -> bool {
        matches!(self.doing, Doing::Listening)
    }

    /// For a picture: made-up figures, as a computer that allows three sizes might give.
    pub fn made_up(&mut self) {
        let row = |asked: Option<u32>, block: u32, dry| {
            let ms = u64::from(block) * 1_000_000 / 48;
            let answers = (0..NOTES as u64).map(|i| crate::engine::remote::Answer { from: 0, stamp: i + 1, wait: ms * (i % 10) / 10 + 300_000, delay: ms * 2 }).collect();
            Row { asked, block: Some((block, block)), answers, ran_dry: dry, trouble: None }
        };
        let rows = vec![row(None, 480, 0), row(Some(128), 128, 3), row(Some(256), 256, 0)];
        let keys = rows[0].answers[..7].to_vec();
        let midi_keys = rows[0].answers[2..6].to_vec();
        self.report = Some(Report { device: "Made-up speakers".into(), rate: 48_000, channels: 2, choice: Some((128, 480)), rows, keys, keys_at: None, midi_keys });
    }
}

/// The keys pressed since the last frame (not those held down and repeating), taken away with the text they typed.
fn keys_pressed(ctx: &Context) -> Vec<Key> {
    ctx.input_mut(|i| {
        let mut pressed = Vec::new();
        i.events.retain(|event| match event {
            Event::Key { key, pressed: down, repeat, .. } => {
                if *down && !*repeat {
                    pressed.push(*key);
                }
                false
            }
            Event::Text(_) => false,
            _ => true,
        });
        pressed
    })
}

/// One size's figures, each marked as measured or as the system's own word.
fn draw_row(ui: &mut Ui, row: &Row, rate: u32) {
    if let Some(trouble) = &row.trouble {
        ui.add(egui::Label::new(RichText::new(trouble).color(theme::problem_mark())).wrap());
        return;
    }
    egui::Grid::new(("sound-delay", row.asked)).num_columns(3).spacing([14.0, 3.0]).show(ui, |ui| {
        let mut line = |name: &str, value: String, whose: &str| {
            ui.label(RichText::new(name).color(theme::text_dim()));
            ui.label(value);
            ui.label(RichText::new(whose).color(theme::text_faint()));
            ui.end_row();
        };
        line(tr("Block the system gives"), row.block_words(rate), tr("measured"));
        let Some(f) = figures(&row.answers) else {
            line(tr("Key to its block"), tr("No test note was answered.").to_string(), "");
            return;
        };
        line(tr("Key to its block"), tf!("{:.1} ms, {:.1} ms at the longest", f.wait, f.longest_wait), tr("measured"));
        line(tr("Output delay"), tf!("{:.1} ms", f.delay), tr("the system's own word"));
        line(tr("Together"), tf!("{:.1} ms, {:.1} ms at the longest", f.total, f.longest_total), tr("both"));
        if row.ran_dry > 0 {
            line(tr("The sound ran out"), tf!("{} times", row.ran_dry), tr("the system's own word"));
        }
    });
}

#[cfg(test)]
#[path = "sound_delay_tests.rs"]
mod tests;
