//! Tools, Send to Slack: the box that shows what will be sent and where, and the notices for commands and AI agents that
//! have finished. The sending is in `slack`.

use super::{Limoniter, theme};
use crate::i18n::{tf, tr};
use crate::slack::{self, Post};
use eframe::egui::{self, Button, Context, Key, RichText};
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};

/// The most of the text the box shows: it's all sent, and the box says how much there is.
const SHOWN: usize = 4000;

pub(super) struct SlackBox {
    channel: String,
    note: String,
    file: Option<String>,
    with_file: bool,
    text: String,
    code: bool,
    sending: Option<Receiver<Result<(), String>>>,
    problem: Option<String>,
    sent: bool,
}

pub(super) struct State {
    open: Option<Box<SlackBox>>,
    /// The command running now, when it began and what it's called.
    run: Option<(Instant, String)>,
    /// Each AI agent at work, by its session's number, and since when.
    agents: HashMap<u64, Instant>,
    /// Notices that couldn't be sent.
    failed: (Sender<String>, Receiver<String>),
    post: Post,
}

impl Default for State {
    fn default() -> Self {
        // Tests never reach the network.
        State { open: None, run: None, agents: HashMap::new(), failed: channel(), post: if cfg!(test) { |_, _| Err("Tests don't send.".to_string()) } else { slack::post } }
    }
}

impl Limoniter {
    pub(super) fn open_slack_box(&mut self) {
        let config = slack::config();
        let (file, text) = if self.no_file() {
            (None, String::new())
        } else {
            let doc = &self.docs[self.active];
            let name = doc.path_or_name().file_name().map(|n| n.to_string_lossy().into_owned());
            (name, if doc.hex_mode { String::new() } else { doc.text.selection_text() })
        };
        self.slack.open = Some(Box::new(SlackBox {
            channel: config.first_choice().cloned().unwrap_or_default(),
            note: String::new(),
            with_file: file.is_some(),
            file,
            code: true,
            text,
            sending: None,
            problem: None,
            sent: false,
        }));
    }

    /// Settings with only Slack's part showing, as it's far down a long page.
    fn open_slack_settings(&mut self) {
        self.dialog = super::Dialog::Settings(crate::settings::WindowState { section: crate::settings::section_with("Slack"), find: "Slack".into(), ..Default::default() });
    }

    pub(super) fn slack_dialog(&mut self, ctx: &Context) {
        while let Ok(problem) = self.slack.failed.1.try_recv() {
            self.script_print(tf!("Slack: {problem}"), false);
        }
        let Some(mut state) = self.slack.open.take() else { return };
        if let Some(receive) = &state.sending {
            match receive.try_recv() {
                Ok(Ok(())) => state.sent = true,
                Ok(Err(problem)) => state.problem = Some(problem),
                Err(TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(150)),
                Err(TryRecvError::Disconnected) => state.problem = Some(tr("The sending stopped.").into()),
            }
            if state.sent || state.problem.is_some() {
                state.sending = None;
            }
        }
        let channels = slack::config().channels;
        if !channels.contains(&state.channel) {
            state.channel = channels.first().cloned().unwrap_or_default();
        }
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape));
        let (mut send, mut settings) = (false, false);
        let idle = state.sending.is_none() && !state.sent;
        crate::fit::Dialog::new(tr("Send to Slack")).collapsible(false).resizable(false).default_width(540.0).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show_with_buttons(ctx, |ui, part| match part {
            crate::fit::Part::Body => {
                ui.set_max_width(520.0);
                if channels.is_empty() {
                    ui.add(egui::Label::new(tr("No Slack channel has been added yet. Settings, Slack says how to make an address for one and keeps it.")).wrap());
                    return;
                }
                ui.add_enabled_ui(idle, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(tr("Channel"));
                        egui::ComboBox::from_id_salt("slack-channel").width(260.0).selected_text(state.channel.as_str()).show_ui(ui, |ui| {
                            for each in &channels {
                                ui.selectable_value(&mut state.channel, each.clone(), each.as_str());
                            }
                        });
                    });
                    ui.label(tr("Message"));
                    ui.add(egui::TextEdit::multiline(&mut state.note).desired_rows(3).desired_width(f32::INFINITY));
                    if let Some(file) = &state.file {
                        ui.checkbox(&mut state.with_file, tf!("With the file's name, {file}"));
                    }
                    if state.text.trim().is_empty() {
                        ui.add(egui::Label::new(RichText::new(tr("Nothing is selected, so only this is sent. Select text in a file first to send that too.")).color(theme::text_dim())).wrap());
                    } else {
                        ui.checkbox(&mut state.code, tr("The selected text as code"));
                        let shown: String = state.text.chars().take(SHOWN).collect();
                        egui::ScrollArea::both().max_height(220.0).auto_shrink([false, true]).show(ui, |ui| {
                            ui.add(egui::Label::new(RichText::new(shown.as_str()).monospace().size(12.0)).extend());
                        });
                        if shown.len() < state.text.len() {
                            let all = state.text.chars().count();
                            ui.label(RichText::new(tf!("The first {SHOWN} of {all} characters are shown. All of them are sent.")).color(theme::text_dim()));
                        }
                    }
                });
                if state.sending.is_some() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(tr("Sending\u{2026}"));
                    });
                }
                if state.sent {
                    ui.label(tf!("Sent to {}.", state.channel));
                }
                if let Some(problem) = &state.problem {
                    ui.add(egui::Label::new(RichText::new(problem.as_str()).color(theme::problem_mark())).wrap());
                }
            }
            crate::fit::Part::Buttons => {
                ui.separator();
                ui.horizontal(|ui| {
                    if channels.is_empty() {
                        settings = ui.button(tr("Settings\u{2026}")).clicked();
                    } else if !state.sent {
                        let anything = !state.note.trim().is_empty() || !state.text.trim().is_empty() || state.with_file;
                        send = ui.add_enabled(idle && anything, Button::new(tr("Send"))).clicked();
                    }
                    close |= ui.button(tr("Close")).clicked();
                });
            }
        });
        if send {
            state.problem = None;
            match slack::address_of(&state.channel) {
                Ok(address) => {
                    let words = slack::compose(&state.note, state.file.as_deref().filter(|_| state.with_file), &state.text, state.code);
                    let channel_used = state.channel.clone();
                    slack::update(|c| c.last = channel_used);
                    let (tell, receive) = channel();
                    let (ctx, post) = (ctx.clone(), self.slack.post);
                    std::thread::spawn(move || {
                        let _ = tell.send(slack::send(&address, &words, post));
                        ctx.request_repaint();
                    });
                    state.sending = Some(receive);
                }
                Err(problem) => state.problem = Some(problem),
            }
        }
        if settings {
            self.open_slack_settings();
            return;
        }
        if !close {
            self.slack.open = Some(state);
        }
    }

    // ---------- Notices ----------

    pub(super) fn slack_run_began(&mut self, line: &str) {
        self.slack.run = Some((Instant::now(), slack::short_command(line)));
    }

    /// A command run from Limoniter has finished. One the person stopped themselves isn't news.
    pub(super) fn slack_run_finished(&mut self, went_well: bool, stopped: bool) {
        let Some((began, name)) = self.slack.run.take() else { return };
        let config = slack::config();
        if stopped || !config.builds {
            return;
        }
        let time = slack::took(began.elapsed());
        let place = self.slack_place();
        self.slack_notice(&config, began.elapsed(), if went_well { tf!("{name} finished{place}, after {time}.") } else { tf!("{name} failed{place}, after {time}.") });
    }

    /// Each time round: which AI agents have started and which have finished.
    pub(super) fn slack_agents_tick(&mut self) {
        let config = slack::config();
        let mut done = Vec::new();
        for tab in &self.agents.tabs {
            if tab.session.busy {
                self.slack.agents.entry(tab.number).or_insert_with(Instant::now);
            } else if let Some(began) = self.slack.agents.remove(&tab.number)
                && config.agents
            {
                done.push((began.elapsed(), tab.session.tool.name(), tab.session.finished.is_some()));
            }
        }
        let tabs = &self.agents.tabs;
        self.slack.agents.retain(|number, _| tabs.iter().any(|t| t.number == *number));
        for (elapsed, name, ended) in done {
            let (place, time) = (self.slack_place(), slack::took(elapsed));
            self.slack_notice(&config, elapsed, if ended { tf!("{name} stopped{place}, after {time}.") } else { tf!("{name} finished its work{place}, after {time}.") });
        }
    }

    /// " in" and the project's folder's name, for a notice.
    fn slack_place(&self) -> String {
        self.project.as_ref().and_then(|p| p.folder().file_name().map(|n| tf!(" in {}", n.to_string_lossy()))).unwrap_or_default()
    }

    fn slack_notice(&mut self, config: &slack::Config, elapsed: Duration, words: String) {
        if elapsed < Duration::from_secs(u64::from(config.minutes) * 60) {
            return;
        }
        let Some(name) = config.told() else { return };
        let (address, failed, post) = (slack::address_of(name), self.slack.failed.0.clone(), self.slack.post);
        let wake = self.waker.clone();
        std::thread::spawn(move || {
            if let Err(problem) = address.and_then(|address| slack::send(&address, &slack::escape(&words), post)) {
                let _ = failed.send(problem);
                if let Some(ctx) = wake {
                    ctx.request_repaint();
                }
            }
        });
    }

    pub(super) fn slack_screenshot_step(&mut self, value: &str) {
        if value == "settings" {
            return self.open_slack_settings();
        }
        self.open_slack_box();
        if value == "filled"
            && let Some(open) = &mut self.slack.open
        {
            open.note = "Can someone look at this?".into();
            open.text = "fn main() {\n    println!(\"Hello\");\n}".into();
        }
    }
}

#[cfg(test)]
#[path = "slack_host_tests.rs"]
mod tests;
