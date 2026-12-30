//! Retro, Machines, Tests: the box that lists the programs worth trying on the built-in PCs, asks the person to
//! confirm they understand whose they are, downloads one, and starts it on its own saved machine. The logic is in
//! `pc_tests`.

use super::{Limoniter, theme};
use crate::i18n::{tf, tr};
use crate::machine_store::{Saved, Store};
use crate::pc_tests::{self, TESTS, Test};
use crate::running::{Format, Machine, Runnable};
use eframe::egui::{self, Button, Context, Key, RichText};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

pub(super) struct TestsBox {
    chosen: usize,
    ticked: bool,
    getting: Option<Receiver<Result<Saved, String>>>,
    problem: Option<String>,
}

/// The downloads: none in tests, which never reach the network.
fn getter() -> fn(&str) -> Result<Vec<u8>, String> {
    if cfg!(test) { |_| Err("Tests don't download.".to_string()) } else { crate::emulator_get::get }
}

impl Limoniter {
    /// Retro, Machines, Tests.
    pub(super) fn open_pc_tests(&mut self) {
        self.running.pc_tests = Some(Box::new(TestsBox { chosen: 0, ticked: crate::bios_get::agreed(), getting: None, problem: None }));
    }

    pub(super) fn pc_tests_dialog(&mut self, ctx: &Context) {
        let Some(mut state) = self.running.pc_tests.take() else { return };
        let mut ready: Option<Saved> = None;
        if let Some(receive) = &state.getting {
            match receive.try_recv() {
                Ok(Ok(saved)) => ready = Some(saved),
                Ok(Err(problem)) => state.problem = Some(problem),
                Err(TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(150)),
                Err(TryRecvError::Disconnected) => state.problem = Some(tr("The download stopped.").into()),
            }
            if ready.is_some() || state.problem.is_some() {
                state.getting = None;
            }
        }
        let store = Store::standard();
        let test: &Test = &TESTS[state.chosen];
        let made = store.as_ref().and_then(|s| pc_tests::made(s, test));
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape));
        let mut start = false;
        crate::fit::Dialog::new(tr("Tests for the built-in PCs")).collapsible(false).resizable(false).default_width(560.0).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show_with_buttons(ctx, |ui, part| match part {
            crate::fit::Part::Body => {
                ui.set_max_width(540.0);
                ui.add(egui::Label::new(tr("Each is downloaded, put on a machine of its own with FreeDOS, and started. The machine is kept, so the next time it starts at once.")).wrap());
                ui.add_space(6.0);
                ui.add_enabled_ui(state.getting.is_none(), |ui| {
                    for (i, each) in TESTS.iter().enumerate() {
                        if ui.radio(state.chosen == i, each.name).clicked() {
                            state.chosen = i;
                            state.problem = None;
                        }
                    }
                });
                ui.add_space(6.0);
                ui.add(egui::Label::new(tr(test.about)).wrap());
                ui.add(egui::Label::new(RichText::new(tr(test.terms)).color(theme::text_dim())).wrap());
                if made.is_none() {
                    ui.add_space(6.0);
                    ui.add(egui::Label::new(tr("This and FreeDOS are other people's software, not Limoniter's, and are downloaded from where they or an archive keep them. You are responsible for your own checks that you are authorised to use them.")).wrap());
                    ui.checkbox(&mut state.ticked, tr("I understand"));
                }
                if state.getting.is_some() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(tr("Downloading and making its machine\u{2026}"));
                    });
                }
                if let Some(problem) = &state.problem {
                    ui.add(egui::Label::new(RichText::new(problem.as_str()).color(theme::problem_mark())).wrap());
                }
            }
            crate::fit::Part::Buttons => {
                ui.separator();
                ui.horizontal(|ui| {
                    let label = if made.is_some() { tr("Start") } else { tr("Download and start") };
                    start = ui.add_enabled((made.is_some() || state.ticked) && state.getting.is_none(), Button::new(label)).on_disabled_hover_text(tr("Tick I understand first")).clicked();
                    close |= ui.button(tr("Close")).clicked();
                });
            }
        });
        if start {
            state.problem = None;
            match (made, store) {
                (Some(saved), _) => ready = Some(saved),
                (None, Some(store)) => {
                    crate::bios_get::agree();
                    let (send, receive) = channel();
                    let (ctx, get) = (ctx.clone(), getter());
                    std::thread::spawn(move || {
                        let result = pc_tests::cache().ok_or_else(|| tr("Limoniter has no folder to keep the file in.").to_string()).and_then(|cache| pc_tests::make(test, &get, &cache, &store));
                        let _ = send.send(result);
                        ctx.request_repaint();
                    });
                    state.getting = Some(receive);
                }
                (None, None) => state.problem = Some(tr("There's nowhere to keep machines: Limoniter's settings folder couldn't be found.").into()),
            }
        }
        if let Some(saved) = ready {
            match self.start_pc_test(test, saved) {
                Ok(()) => return,
                Err(problem) => state.problem = Some(problem),
            }
        }
        // Closed while it downloads, the box goes and the machine is there the next time.
        if !close {
            self.running.pc_tests = Some(state);
        }
    }

    /// Starts a test's machine beside a tab that says what it is and what to press.
    fn start_pc_test(&mut self, test: &Test, saved: Saved) -> Result<(), String> {
        let path = saved.folder.join(pc_tests::FLOPPY);
        let bytes = std::fs::read(&path).map_err(|e| tf!("{} couldn't be read: {e}", path.display()))?;
        if self.no_file() {
            self.docs.clear();
        }
        let mut doc = super::Document::untitled(test.name.to_string(), &crate::codec::PRESETS[0]);
        doc.text.set_content(pc_tests::words(test).lines().map(str::to_string).collect());
        self.docs.push(doc);
        self.active = self.docs.len() - 1;
        self.run_pc_with(Runnable { machine: Machine::Pc, format: Format::Img, name: test.name.into(), bytes: Arc::new(bytes) }, Some(saved))
    }
}

/// The PC a saved machine starts as, for the tests of `pc_tests`.
#[cfg(test)]
pub(crate) fn pc_for_test(saved: &Saved) -> Box<crate::pc::machine::Pc> {
    let bytes = std::fs::read(saved.folder.join(pc_tests::FLOPPY)).unwrap();
    let run = Runnable { machine: Machine::Pc, format: Format::Img, name: "test".into(), bytes: Arc::new(bytes) };
    super::pc_host::PcRun::start(&run, Some(saved.clone()), None, None).unwrap().take_pc()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_download_waits_for_i_understand_and_a_problem_is_said() {
        let (mut app, ctx) = crate::app::tests::app_with("");
        app.running.pc_tests = Some(Box::new(TestsBox { chosen: 0, ticked: false, getting: None, problem: None }));
        let draw = |app: &mut Limoniter| {
            let _ = ctx.run_ui(egui::RawInput::default(), |ui| app.pc_tests_dialog(ui.ctx()));
        };
        draw(&mut app);
        let state = app.running.pc_tests.as_mut().expect("it stays open");
        assert!(state.getting.is_none());
        let (send, receive) = channel();
        send.send(Err("no such place".to_string())).unwrap();
        state.getting = Some(receive);
        draw(&mut app);
        let state = app.running.pc_tests.as_ref().unwrap();
        assert!(state.getting.is_none() && state.problem.as_deref() == Some("no such place"));
    }
}
