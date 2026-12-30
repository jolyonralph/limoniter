//! The box for an instrument's program in a song for the AAA Amiga (`tracker::program`): its steps in a list, each with
//! its numbers, and some ready-made ones to begin from.

use super::*;
use crate::i18n::{tf, tr};
use super::tracker_screen::Act;
use crate::tracker::doc::Module;
use crate::tracker::program::{self, Do, Ready};

pub struct ProgramBox {
    pub doc: u64,
    instrument: usize,
    /// As it's being changed: the song has it, as one step to undo, when the mouse lets go.
    steps: Vec<Do>,
    changed: bool,
}

/// What's asked of a step's row.
enum Asked {
    Insert(usize),
    Remove(usize),
    Up(usize),
}

impl Limoniter {
    pub(super) fn open_program_box(&mut self, index: usize) {
        let Some(tab) = self.docs[index].tracker.as_mut() else { return };
        if tab.editor.module.aaa.is_none() {
            tab.said = tr("Convert the song to an AAA Amiga one first.").to_string();
            return;
        }
        self.tracker_program = Some(Box::new(ProgramBox { doc: self.docs[index].id, instrument: 0, steps: Vec::new(), changed: false }));
    }

    pub(super) fn program_box(&mut self, ctx: &egui::Context) {
        let Some(mut b) = self.tracker_program.take() else { return };
        let Some(index) = self.docs.iter().position(|d| d.id == b.doc && d.tracker.is_some()) else { return };
        let Some(tab) = self.docs[index].tracker.as_mut() else { return };
        if tab.editor.module.aaa.is_none() {
            return;
        }
        // Nothing's kept until the mouse has let go, and then the song's own is shown again, whatever's been undone. It's
        // always of the instrument that's chosen.
        let held = ctx.input(|i| i.pointer.any_down()) || ctx.egui_wants_keyboard_input();
        if !held || b.instrument != tab.editor.sample {
            if std::mem::take(&mut b.changed) {
                tab.editor.set_program(b.instrument, &b.steps);
            }
            b.instrument = tab.editor.sample;
            b.steps = b.instrument.checked_sub(1).and_then(|n| tab.editor.module.instruments.get(n)).map(|i| i.program.clone()).unwrap_or_default();
        }
        let (mut keep, mut play) = (true, false);
        crate::fit::Dialog::new(tr("Instrument program")).open(&mut keep).collapsible(false).resizable(true).default_width(560.0).show(ctx, |ui| {
            let has = tab.slot_has_sample(b.instrument);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(format!("{:02} {}", b.instrument, tab.editor.module.slot_name(b.instrument))).strong());
                play = ui.add_enabled(has, egui::Button::new(tr("Play"))).clicked();
            });
            if !has {
                ui.label(tr("Load a sample into this instrument first: its program plays parts of it."));
                return;
            }
            let before = b.steps.clone();
            b.show(ui, &tab.editor.module);
            b.changed |= before != b.steps;
        });
        if play {
            let act = Act::Audition(tab.ins_own_note(), b.instrument);
            // As it's shown, not as it was before the click.
            if std::mem::take(&mut b.changed) {
                tab.editor.set_program(b.instrument, &b.steps);
            }
            self.tracker_act(index, act);
        }
        if keep {
            self.tracker_program = Some(b);
        }
    }
}

impl ProgramBox {
    fn show(&mut self, ui: &mut Ui, module: &Module) {
        let length = module.slot(self.instrument).map_or(0, |slot| slot.data.len());
        ui.label(tr("The steps run as each note plays, and those up to a Wait happen together. A tick is a fiftieth of a second at tempo 125."));
        ui.horizontal_wrapped(|ui| {
            crate::fit::menu_button(ui, tr("Start from"), |ui| {
                for ready in Ready::ALL {
                    if ui.button(ready_name(ready)).clicked() {
                        self.steps = ready.made(length);
                        ui.close();
                    }
                }
            });
            if ui.add_enabled(!self.steps.is_empty(), egui::Button::new(tr("Clear"))).clicked() {
                self.steps.clear();
            }
            if ui.button(tr("Add a step")).clicked() {
                let at = self.steps.len();
                program::insert(&mut self.steps, at, Do::Wait(1));
            }
        });
        let mut asked = None;
        egui::ScrollArea::vertical().max_height(360.0).auto_shrink([false, true]).show(ui, |ui| {
            egui::Grid::new("aaa-program").num_columns(4).striped(true).show(ui, |ui| {
                for n in 0..self.steps.len() {
                    ui.label(format!("{}", n + 1));
                    egui::ComboBox::from_id_salt(("aaa-do", n)).width(170.0).selected_text(name(self.steps[n])).show_ui(ui, |ui| {
                        for kind in kinds(length as u32) {
                            let same = std::mem::discriminant(&kind) == std::mem::discriminant(&self.steps[n]);
                            if ui.selectable_label(same, name(kind)).clicked() && !same {
                                self.steps[n] = kind;
                            }
                        }
                    });
                    let steps = self.steps.len();
                    ui.horizontal(|ui| numbers(ui, &mut self.steps[n], module, length as u32, steps));
                    ui.horizontal(|ui| {
                        if ui.add_enabled(n > 0, egui::Button::new("\u{2191}")).on_hover_text(tr("Move it up")).clicked() {
                            asked = Some(Asked::Up(n));
                        }
                        if ui.button("+").on_hover_text(tr("Put a step in before it")).clicked() {
                            asked = Some(Asked::Insert(n));
                        }
                        if ui.button("\u{D7}").on_hover_text(tr("Take it out")).clicked() {
                            asked = Some(Asked::Remove(n));
                        }
                    });
                    ui.end_row();
                }
            });
        });
        match asked {
            Some(Asked::Insert(n)) => program::insert(&mut self.steps, n, Do::Wait(1)),
            Some(Asked::Remove(n)) => program::remove(&mut self.steps, n),
            Some(Asked::Up(n)) => program::swap(&mut self.steps, n - 1),
            None => {}
        }
        if let Some(n) = program::never_waits(&self.steps) {
            ui.colored_label(ui.visuals().warn_fg_color, tf!("Step {} goes round without a Wait, so nothing after it happens.", n + 1));
        }
    }
}

fn ready_name(ready: Ready) -> &'static str {
    match ready {
        Ready::Sweep => tr("Sweep through the sample"),
        Ready::Chord => tr("Chord from one note"),
        Ready::Drum => tr("Drum with a falling pitch"),
        Ready::Echoes => tr("Echoes"),
        Ready::Late => tr("Vibrato that comes in late"),
        Ready::LetGo => tr("Fade when the key's let go"),
    }
}

fn name(step: Do) -> &'static str {
    match step {
        Do::Sample(_) => tr("Play instrument's sample"),
        Do::From(_) => tr("Play again from"),
        Do::Part { .. } => tr("Loop a part now"),
        Do::Loop { .. } => tr("Loop a part next"),
        Do::Move { .. } => tr("Move the looped part"),
        Do::Volume(_) => tr("Volume"),
        Do::Fade { .. } => tr("Fade"),
        Do::Note(_) => tr("Pitch above the note"),
        Do::Fixed { .. } => tr("Always this pitch"),
        Do::Slide(_) => tr("Slide the pitch"),
        Do::Glide { .. } => tr("Glide to a pitch"),
        Do::Vibrato { .. } => tr("Vibrato"),
        Do::Wait(_) => tr("Wait"),
        Do::Hold(_) => tr("Hold until the key's let go"),
        Do::Repeat { .. } => tr("Repeat"),
        Do::LetGo(_) => tr("When the key's let go"),
        Do::Stop => tr("Stop the note"),
    }
}

/// One of each, as it is when it's chosen.
fn kinds(length: u32) -> [Do; 17] {
    let part = 256.min(length.max(4)) & !3;
    [Do::Wait(1), Do::Part { start: 0, length: part }, Do::Loop { start: 0, length: part }, Do::Move { by: 16, ticks: 0 }, Do::From(0), Do::Sample(1), Do::Volume(64), Do::Fade { to: 0, ticks: 25 }, Do::Note(1_200), Do::Fixed { note: 49, above: 0 }, Do::Slide(-100), Do::Glide { to: 0, ticks: 10 }, Do::Vibrato { depth: 25, ticks: 8 }, Do::Hold(0), Do::Repeat { to: 0, times: 0 }, Do::LetGo(0), Do::Stop]
}

fn numbers(ui: &mut Ui, step: &mut Do, module: &Module, length: u32, steps: usize) {
    let ticks = |ui: &mut Ui, ticks: &mut u16| _ = ui.add(egui::DragValue::new(ticks).range(0..=9_999).speed(0.2).suffix(tr(" ticks")));
    // Steps are counted from 1 where they're shown. The one after the last is the end.
    let step_number = |ui: &mut Ui, to: &mut u16| {
        let mut shown = u32::from(*to) + 1;
        if ui.add(egui::DragValue::new(&mut shown).range(1..=steps as u32 + 1).speed(0.1)).changed() {
            *to = (shown - 1) as u16;
        }
    };
    let part = |ui: &mut Ui, start: &mut u32, long: &mut u32| {
        ui.label(tr("from"));
        ui.add(egui::DragValue::new(start).range(0..=length).speed(4.0));
        ui.label(tr("length"));
        ui.add(egui::DragValue::new(long).range(4..=length.max(4)).speed(4.0));
    };
    let semitones = |ui: &mut Ui, hundredths: &mut i16| {
        let mut shown = f64::from(*hundredths) / 100.0;
        if ui.add(egui::DragValue::new(&mut shown).range(-96.0..=96.0).speed(0.05).max_decimals(2).suffix(tr(" semitones"))).changed() {
            *hundredths = (shown * 100.0).round() as i16;
        }
    };
    match step {
        Do::Sample(n) => {
            ui.add(egui::DragValue::new(n).range(1..=module.slot_count().clamp(1, 255)).speed(0.1));
            ui.label(module.slot_name((*n).into()));
        }
        Do::From(at) => _ = ui.add(egui::DragValue::new(at).range(0..=length).speed(4.0)),
        Do::Part { start, length } | Do::Loop { start, length } => part(ui, start, length),
        Do::Move { by, ticks: turn } => {
            ui.label(tr("by"));
            ui.add(egui::DragValue::new(by).range(-99_999..=99_999).speed(0.5));
            ui.label(tr("a tick, back after"));
            ticks(ui, turn);
        }
        Do::Volume(to) => _ = ui.add(egui::DragValue::new(to).range(0..=64).speed(0.2)),
        Do::Fade { to, ticks: over } => {
            ui.label(tr("to"));
            ui.add(egui::DragValue::new(to).range(0..=64).speed(0.2));
            ui.label(tr("over"));
            ticks(ui, over);
        }
        Do::Note(by) => semitones(ui, by),
        Do::Fixed { note, above } => {
            ui.add(egui::DragValue::new(note).range(1..=96).speed(0.1));
            ui.label(module.note_name(*note));
            semitones(ui, above);
        }
        Do::Slide(by) => {
            semitones(ui, by);
            ui.label(tr("a tick"));
        }
        Do::Vibrato { depth, ticks: round } => {
            semitones(ui, depth);
            ui.label(tr("every"));
            ticks(ui, round);
        }
        Do::Glide { to, ticks: over } => {
            ui.label(tr("to"));
            semitones(ui, to);
            ui.label(tr("over"));
            ticks(ui, over);
        }
        Do::Wait(n) => ticks(ui, n),
        Do::Hold(n) => {
            ui.label(tr("at most"));
            ui.add(egui::DragValue::new(n).range(0..=9_999).speed(0.2).custom_formatter(|n, _| if n == 0.0 { tr("for ever").into() } else { tf!("{} ticks", n as u32) }));
        }
        Do::Repeat { to, times } => {
            ui.label(tr("from step"));
            step_number(ui, to);
            ui.add(egui::DragValue::new(times).range(0..=9_999).speed(0.1).custom_formatter(|n, _| if n == 0.0 { tr("for ever").into() } else { tf!("{} times", n as u32) }));
        }
        Do::LetGo(to) => {
            ui.label(tr("go to step"));
            step_number(ui, to);
        }
        Do::Stop => {}
    }
}

#[cfg(test)]
#[path = "tracker_program_tests.rs"]
mod tests;
