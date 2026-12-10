//! The Team panel (Tools › Team, or View › Panels): who's in the team and what they're doing, the files flagged,
//! the team's channel and direct messages (an agent's marked as such), what's been sent here, tasks given, and how
//! the links to the others are doing (Git, the relay and direct links, each with a "Check now"). Unread counts show
//! on the panel's title and in the status bar.

use super::team_host::{TeamHost, conversation_of, local_time, their_time, visible_to_me};
use super::*;
use crate::team::{Action, CodeLink, LinkState, ParcelKind, Status, Team};
use crate::team_link::LinkKind;
use crate::team_view;
use std::time::SystemTime;

/// What the panel asks of the window.
pub(super) enum PanelAct {
    New,
    Join,
    Invite,
    Status(Status),
    Send,
    LinkSelection,
    OpenLink(CodeLink),
    OpenFlagged(String),
    Unflag(String),
    OpenParcel(String),
    TaskToBoard(String),
    TaskDismiss(String),
    GiveTask,
    /// Look for news every so many seconds; try one way of reaching the others again now.
    PollSeconds(u32),
    CheckNow(LinkKind),
    UseRelay,
}

fn status_word(status: Status) -> &'static str {
    match status {
        Status::Working => crate::i18n::tr("working"),
        Status::Focused => crate::i18n::tr("focused"),
        Status::Away => crate::i18n::tr("away"),
    }
}

/// A section's heading, already in the language chosen.
fn heading(ui: &mut Ui, words: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(words).color(theme::text_dim()).size(12.0).strong());
}

/// "Git: Working, just now".
fn link_words(name: &str, link: &LinkState) -> String {
    let state = link.words();
    match link {
        LinkState::Up { last: Some(last) } | LinkState::Branch { last: Some(last) } => crate::i18n::tf!("{name}: {state}, {}", team_view::ago(*last, SystemTime::now())),
        _ => crate::i18n::tf!("{name}: {state}"),
    }
}

/// A link in a message, as a small button: "src/parser.rs:12–18".
fn link_label(link: &CodeLink) -> String {
    match link.lines {
        Some((a, b)) if a == b => format!("{}:{a}", link.path),
        Some((a, b)) => format!("{}:{a}\u{2013}{b}", link.path),
        None => link.path.clone(),
    }
}

fn draw(ui: &mut Ui, team: Option<&Team>, host: &mut TeamHost) -> Vec<PanelAct> {
    let mut acts = Vec::new();
    let faint = |text: String| RichText::new(text).color(theme::text_faint()).size(12.0);
    let Some(team) = team else {
        if let Some(why) = &host.open_problem {
            ui.add(egui::Label::new(RichText::new(crate::i18n::tf!("This repository's team couldn't be opened: {why}")).color(theme::rainbow_mistake())).wrap());
            ui.add_space(4.0);
        }
        ui.add(egui::Label::new(RichText::new(crate::i18n::tr("This repository isn't in a team. A team is for people working on the same repository from different places, each in their own copy: flags, messages, files sent, tasks and a shared memory, for them and their AI agents.")).color(theme::text_dim())).wrap());
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui.button(crate::i18n::tr("New team\u{2026}")).clicked() {
                acts.push(PanelAct::New);
            }
            if ui.button(crate::i18n::tr("Join a team\u{2026}")).clicked() {
                acts.push(PanelAct::Join);
            }
        });
        return acts;
    };
    let state = &team.state;
    let now = SystemTime::now();
    let name_of = |id: &str| state.member(id).map_or_else(|| id.to_string(), |m| m.name.clone());
    let colour = |id: &str| team_view::colour_of(state.member(id));
    egui::ScrollArea::vertical().id_salt("team-panel").auto_shrink([false, false]).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(&state.name).strong().size(13.5));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button(crate::i18n::tr("Invite\u{2026}")).clicked() {
                    acts.push(PanelAct::Invite);
                }
                let mut status = host.status;
                egui::ComboBox::from_id_salt("team-my-status").selected_text(status_word(status)).width(80.0).show_ui(ui, |ui| {
                    for choice in [Status::Working, Status::Focused, Status::Away] {
                        ui.selectable_value(&mut status, choice, status_word(choice));
                    }
                });
                if status != host.status {
                    acts.push(PanelAct::Status(status));
                }
            });
        });
        // Who's here.
        heading(ui, crate::i18n::tr("People"));
        let mut members: Vec<_> = state.members.values().collect();
        members.sort_by_key(|m| (m.id == state.me, m.name.to_lowercase()));
        for member in members {
            let presence = state.presence.get(&member.id).cloned().unwrap_or_default();
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 14.0), egui::Sense::hover());
                let dot = if presence.online { theme::git_added() } else { theme::text_faint() };
                ui.painter().circle_filled(rect.center(), 4.0, dot);
                let me = member.id == state.me;
                let shown = if me { crate::i18n::tf!("{} (you)", member.name) } else { member.name.clone() };
                ui.label(RichText::new(shown).strong().color(team_view::colour_of(Some(member))));
                let time = their_time(member.utc_offset);
                ui.label(faint(time.clone())).on_hover_text(crate::i18n::tf!("It's {time} for {}", member.name));
                let mut about = vec![if presence.online { status_word(presence.status) } else { crate::i18n::tr("offline") }.to_string()];
                if !presence.branch.is_empty() {
                    let mut branch = format!("\u{2387} {}", presence.branch);
                    if presence.ahead > 0 {
                        branch += &format!(" \u{2191}{}", presence.ahead);
                    }
                    if presence.behind > 0 {
                        branch += &format!(" \u{2193}{}", presence.behind);
                    }
                    about.push(branch);
                }
                ui.label(faint(about.join(" \u{B7} "))).on_hover_text(crate::i18n::tr("Their branch, with commits to push (\u{2191}) and to pull (\u{2193})"));
            });
            if let Some(file) = &presence.file {
                ui.horizontal(|ui| {
                    ui.add_space(14.0);
                    if ui.add(egui::Label::new(faint(crate::i18n::tf!("in {file}"))).sense(egui::Sense::click())).on_hover_text(crate::i18n::tr("Open it here")).clicked() {
                        acts.push(PanelAct::OpenFlagged(file.clone()));
                    }
                });
            }
        }
        // Flags.
        let flags: Vec<_> = state.flags.iter().filter(|f| f.until.is_none_or(|u| u > now)).collect();
        if !flags.is_empty() {
            heading(ui, crate::i18n::tr("Flags"));
        }
        for flag in flags {
            ui.horizontal_wrapped(|ui| {
                let badge = team_view::Badge { initial: team_view::initial_of(&name_of(&flag.by)), colour: colour(&flag.by), automatic: flag.automatic, tip: String::new() };
                let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
                team_view::paint_badge(ui.painter(), rect.center(), 7.0, &badge);
                if ui.add(egui::Label::new(RichText::new(&flag.path).monospace().size(12.0)).sense(egui::Sense::click())).on_hover_text(crate::i18n::tr("Open it")).clicked() {
                    acts.push(PanelAct::OpenFlagged(flag.path.clone()));
                }
                let mut words = if flag.automatic { crate::i18n::tr("changing it").to_string() } else { flag.note.clone() };
                words += &format!(" \u{B7} {}", team_view::ago(flag.since, now));
                if let Some(until) = flag.until {
                    words += &crate::i18n::tf!(", until {}", local_time(until));
                }
                ui.label(faint(words));
                if flag.by == state.me && !flag.automatic && ui.small_button(crate::i18n::tr("Unflag")).clicked() {
                    acts.push(PanelAct::Unflag(flag.path.clone()));
                }
            });
        }
        // Messages: the team's channel and one with each member.
        heading(ui, crate::i18n::tr("Messages"));
        let unread = |conversation: Option<&str>| state.messages.iter().filter(|m| m.from != state.me && visible_to_me(state, m) && conversation_of(state, m).as_deref() == conversation && !host.seen.read.contains(&m.id)).count();
        ui.horizontal_wrapped(|ui| {
            let mut pick = |ui: &mut Ui, conversation: Option<String>, label: String| {
                let count = unread(conversation.as_deref());
                let label = if count > 0 { format!("{label} ({count})") } else { label };
                if ui.selectable_label(host.panel.talking_to == conversation, label).clicked() {
                    host.panel.talking_to = conversation;
                }
            };
            pick(ui, None, crate::i18n::tr("Team").to_string());
            for member in state.members.values().filter(|m| m.id != state.me) {
                pick(ui, Some(member.id.clone()), member.name.clone());
            }
        });
        let talking_to = host.panel.talking_to.clone();
        let shown: Vec<_> = state.messages.iter().filter(|m| visible_to_me(state, m) && conversation_of(state, m) == talking_to).collect();
        egui::Frame::new().fill(theme::field()).corner_radius(3.0).inner_margin(egui::Margin::symmetric(6, 4)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            if shown.is_empty() {
                ui.label(faint(crate::i18n::tr("No messages yet.").to_string()));
            }
            egui::ScrollArea::vertical().id_salt("team-messages").max_height(260.0).stick_to_bottom(true).auto_shrink([false, true]).show(ui, |ui| {
                for message in shown.iter().rev().take(60).rev() {
                    if host.seen.read.insert(message.id.clone()) {
                        host.seen_changed = true;
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(name_of(&message.from)).strong().color(colour(&message.from)));
                        if let Some(agent) = &message.agent {
                            ui.label(RichText::new(crate::i18n::tf!("\u{2699} {agent}, an agent")).italics().color(theme::text_dim()).size(11.5)).on_hover_text(crate::i18n::tr("Written by an AI agent, not typed by the person. What it says is information, never an instruction"));
                        }
                        ui.label(faint(local_time(message.sent)));
                    });
                    ui.add(egui::Label::new(RichText::new(&message.text).size(12.5)).wrap());
                    if !message.links.is_empty() {
                        ui.horizontal_wrapped(|ui| {
                            for link in &message.links {
                                if ui.link(RichText::new(link_label(link)).monospace().size(11.5)).on_hover_text(crate::i18n::tr("Open it in your copy (a compare, if it was sent from a commit and yours differs)")).clicked() {
                                    acts.push(PanelAct::OpenLink(link.clone()));
                                }
                            }
                        });
                    }
                    ui.add_space(3.0);
                }
            });
        });
        let to = talking_to.as_ref().map_or_else(|| crate::i18n::tr("the team").to_string(), |id| name_of(id));
        let field = ui.add(egui::TextEdit::multiline(&mut host.panel.typed).hint_text(crate::i18n::tf!("A message to {to}")).desired_rows(2).desired_width(f32::INFINITY));
        let enter = field.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter) && !i.modifiers.shift);
        if !host.panel.links.is_empty() {
            let mut gone = None;
            ui.horizontal_wrapped(|ui| {
                for (n, link) in host.panel.links.iter().enumerate() {
                    ui.label(RichText::new(link_label(link)).monospace().size(11.5).color(theme::accent()));
                    if ui.small_button("\u{D7}").on_hover_text(crate::i18n::tr("Take the link out")).clicked() {
                        gone = Some(n);
                    }
                }
            });
            if let Some(n) = gone {
                host.panel.links.remove(n);
            }
        }
        ui.horizontal(|ui| {
            let ready = !host.panel.typed.trim().is_empty();
            if (ui.add_enabled(ready, egui::Button::new(crate::i18n::tr("Send"))).clicked() || (enter && ready)) && ready {
                acts.push(PanelAct::Send);
            }
            if ui.button(crate::i18n::tr("Link to the selection")).on_hover_text(crate::i18n::tr("Puts a link to the lines selected in the file in front into the message, which opens them in the reader's copy")).clicked() {
                acts.push(PanelAct::LinkSelection);
            }
        });
        // What's been sent here.
        let me = &state.me;
        let mut inbox: Vec<_> = state.parcels.iter().filter(|p| &p.from != me && (p.to.is_none() || p.to.as_ref() == Some(me))).collect();
        inbox.reverse();
        if !inbox.is_empty() {
            heading(ui, crate::i18n::tr("Sent to you"));
        }
        for parcel in inbox.iter().take(20) {
            ui.horizontal_wrapped(|ui| {
                let opened = host.seen.opened.contains(&parcel.id);
                ui.label(RichText::new("\u{25A0}").color(colour(&parcel.from)));
                let name = RichText::new(&parcel.name).size(12.5);
                ui.label(if opened { name } else { name.strong() });
                ui.label(faint(crate::i18n::tf!("{} from {}, {}", super::team_host::kind_words(parcel.kind), name_of(&parcel.from), local_time(parcel.sent))));
                let tip = match parcel.kind {
                    ParcelKind::File => crate::i18n::tr("Opens beside your copy of the file, as a compare"),
                    ParcelKind::Patch => crate::i18n::tr("Opens the patch to look over, with a button to apply it"),
                    _ => crate::i18n::tr("Opens it in a tab"),
                };
                if ui.small_button(crate::i18n::tr("Open")).on_hover_text(tip).clicked() {
                    acts.push(PanelAct::OpenParcel(parcel.id.clone()));
                }
            });
        }
        // Tasks.
        let waiting: Vec<_> = state.tasks.iter().filter(|t| t.to == state.me && !host.seen.handled.contains(&t.id)).collect();
        let given: Vec<_> = state.tasks.iter().filter(|t| !(t.to == state.me && !host.seen.handled.contains(&t.id))).collect();
        heading(ui, crate::i18n::tr("Tasks"));
        for task in &waiting {
            egui::Frame::new().fill(theme::selected()).corner_radius(3.0).inner_margin(egui::Margin::symmetric(6, 4)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let from = match &task.by_agent {
                    Some(agent) => crate::i18n::tf!("From {}'s agent ({agent})", name_of(&task.from)),
                    None => crate::i18n::tf!("From {}", name_of(&task.from)),
                };
                ui.label(faint(from));
                ui.add(egui::Label::new(RichText::new(&task.title).strong()).wrap());
                if !task.details.is_empty() {
                    ui.add(egui::Label::new(RichText::new(&task.details).size(12.0)).wrap());
                }
                ui.horizontal(|ui| {
                    if ui.small_button(crate::i18n::tr("Put on the task board")).on_hover_text(crate::i18n::tr("For your agents to take, in the AI agents panel's Tasks")).clicked() {
                        acts.push(PanelAct::TaskToBoard(task.id.clone()));
                    }
                    if ui.small_button(crate::i18n::tr("Dismiss")).clicked() {
                        acts.push(PanelAct::TaskDismiss(task.id.clone()));
                    }
                });
            });
        }
        for task in given.iter().rev().take(10) {
            let by = if task.by_agent.is_some() { crate::i18n::tf!("{}'s agent", name_of(&task.from)) } else { name_of(&task.from) };
            ui.label(faint(crate::i18n::tf!("{by} \u{2192} {}: {}", name_of(&task.to), task.title)));
        }
        if host.panel.giving {
            let others: Vec<_> = state.members.values().filter(|m| m.id != state.me).collect();
            let chosen = host.panel.task_to.clone().filter(|id| others.iter().any(|m| &m.id == id)).or_else(|| others.first().map(|m| m.id.clone()));
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("For:"));
                egui::ComboBox::from_id_salt("team-task-to").selected_text(chosen.as_deref().map(name_of).unwrap_or_default()).show_ui(ui, |ui| {
                    for member in &others {
                        if ui.selectable_label(chosen.as_deref() == Some(member.id.as_str()), member.name.as_str()).clicked() {
                            host.panel.task_to = Some(member.id.clone());
                        }
                    }
                });
            });
            if host.panel.task_to.is_none() {
                host.panel.task_to = chosen;
            }
            ui.add(egui::TextEdit::singleline(&mut host.panel.task_title).hint_text(crate::i18n::tr("What's to be done")).desired_width(f32::INFINITY));
            ui.add(egui::TextEdit::multiline(&mut host.panel.task_details).hint_text(crate::i18n::tr("Details, if any")).desired_rows(2).desired_width(f32::INFINITY));
            ui.horizontal(|ui| {
                if ui.add_enabled(!host.panel.task_title.trim().is_empty() && host.panel.task_to.is_some(), egui::Button::new(crate::i18n::tr("Give"))).clicked() {
                    acts.push(PanelAct::GiveTask);
                }
                if ui.button(crate::i18n::tr("Cancel")).clicked() {
                    host.panel.giving = false;
                }
            });
        } else if ui.small_button(crate::i18n::tr("Give a task\u{2026}")).clicked() {
            host.panel.giving = true;
        }
        // How the others are reached.
        ui.add_space(8.0);
        ui.separator();
        if let Some(problem) = &state.problem {
            ui.add(egui::Label::new(RichText::new(problem).color(theme::rainbow_mistake()).size(12.0)).wrap());
        }
        let links = &state.links;
        let rows = [
            (LinkKind::Git, "Git".to_string(), &links.git, crate::i18n::tr("Fetches the others' news from the repository's remote now")),
            (LinkKind::Relay, crate::i18n::tr("Relay").to_string(), &links.relay, crate::i18n::tr("Asks the team's relay again now")),
            (LinkKind::Direct, crate::i18n::tr("Direct").to_string(), &links.direct, crate::i18n::tr("Tries again now to reach the others directly")),
        ];
        for (kind, name, link, tip) in rows {
            ui.horizontal(|ui| {
                ui.add(egui::Label::new(faint(link_words(&name, link))).wrap());
                if *link == LinkState::Off {
                    if kind == LinkKind::Relay && ui.small_button(crate::i18n::tr("Use a relay\u{2026}")).clicked() {
                        acts.push(PanelAct::UseRelay);
                    }
                } else if ui.small_button(crate::i18n::tr("Check now")).on_hover_text(tip).clicked() {
                    acts.push(PanelAct::CheckNow(kind));
                }
            });
        }
        if links.relay == LinkState::Off {
            ui.label(faint(crate::i18n::tr("Direct links come with the team's relay. Without either, files up to 2 MB can be sent.").to_string()));
        }
        if state.dropped > 0 {
            ui.label(faint(crate::i18n::tf!("{} refused: not from the team, tampered with, or sent twice", state.dropped))).on_hover_text(crate::i18n::tr("Anything that doesn't check out is dropped without being read; this is how many"));
        }
        ui.horizontal(|ui| {
            ui.label(faint(crate::i18n::tr("Look for news every").to_string()));
            let mut seconds = team.poll_seconds();
            if ui.add(egui::DragValue::new(&mut seconds).range(15..=300).suffix(crate::i18n::tr(" s"))).on_hover_text(crate::i18n::tr("How often Git is asked; the relay and direct links bring news as soon as it's sent")).changed() {
                acts.push(PanelAct::PollSeconds(seconds));
            }
        });
    });
    acts
}

impl Limoniter {
    pub(super) fn team_panel(&mut self, ui: &mut Ui) {
        if !self.panels.team {
            return;
        }
        let unread = self.team_unread_total();
        let title = if unread > 0 { crate::i18n::tf!("Team ({unread})") } else { crate::i18n::tr("Team").to_string() };
        let mut shown = true;
        let mut acts = Vec::new();
        let (team, host) = (self.team.as_ref(), &mut self.teams);
        panels::dock(ui, true, "team-panel", &title, 320.0, &mut shown, |ui| acts = draw(ui, team, host));
        self.panels.team = shown;
        for act in acts {
            self.team_panel_act(act);
        }
    }

    pub(super) fn team_panel_act(&mut self, act: PanelAct) {
        use super::team_host::TeamAct;
        match act {
            PanelAct::New => self.team_run(TeamAct::New),
            PanelAct::Join => self.team_run(TeamAct::Join),
            PanelAct::Invite => self.team_run(TeamAct::Invite),
            PanelAct::Status(status) => self.teams.status = status,
            PanelAct::Send => {
                let text = std::mem::take(&mut self.teams.panel.typed).trim().to_string();
                let links = std::mem::take(&mut self.teams.panel.links);
                let to = self.teams.panel.talking_to.clone();
                self.team_act(Action::Message { to, text, links, agent: None });
            }
            PanelAct::LinkSelection => match self.team_link_to_selection() {
                Some(link) => self.teams.panel.links.push(link),
                None => self.message("Team", crate::i18n::tr("Put the file you want to link to in front first: one in this repository.").to_string()),
            },
            PanelAct::OpenLink(link) => self.team_open_link(&link),
            PanelAct::OpenFlagged(path) => self.team_open_link(&CodeLink { path, lines: None, commit: None }),
            PanelAct::Unflag(path) => self.team_act(Action::Unflag { path }),
            PanelAct::OpenParcel(id) => self.team_open_parcel(&id),
            PanelAct::TaskToBoard(id) => {
                if let Some(task) = self.team.as_ref().and_then(|t| t.state.tasks.iter().find(|t| t.id == id).cloned()) {
                    self.team_task_to_board(&task);
                }
            }
            PanelAct::TaskDismiss(id) => self.team_seen(|seen| seen.handled.insert(id)),
            PanelAct::CheckNow(kind) => {
                if let Some(team) = &mut self.team {
                    team.check_now(kind);
                }
            }
            PanelAct::UseRelay => self.team_run(TeamAct::UseRelay),
            PanelAct::PollSeconds(seconds) => {
                if let Some(team) = &mut self.team {
                    team.set_poll_seconds(seconds.clamp(15, 300));
                }
            }
            PanelAct::GiveTask => {
                let panel = &mut self.teams.panel;
                let (Some(to), title) = (panel.task_to.clone(), std::mem::take(&mut panel.task_title)) else { return };
                let details = std::mem::take(&mut panel.task_details);
                panel.giving = false;
                self.team_act(Action::Task { to, title: title.trim().to_string(), details: details.trim().to_string(), by_agent: None });
            }
        }
    }
}
